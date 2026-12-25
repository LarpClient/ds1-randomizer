//! Nakładka z trackerem: osobne okno bez ramki, przepuszczające kliknięcia.

use ds1_randomizer::{lang::tr, t, tracker, win};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontId, Rect, Stroke, pos2, vec2};
use std::path::PathBuf;
use std::time::{Duration, Instant};

const GOLD: Color32 = Color32::from_rgb(201, 170, 113);
const TEXT: Color32 = Color32::from_rgb(214, 205, 189);
const MUTED: Color32 = Color32::from_rgb(128, 120, 106);
const EMBER: Color32 = Color32::from_rgb(214, 104, 40);
const BACK: Color32 = Color32::from_rgb(10, 9, 8);
/// Krycie całego okna (255 to nieprzezroczyste).
const OPACITY: u8 = 215;

const F8: i32 = 0x77;
const F9: i32 = 0x78;
const F10: i32 = 0x79;

#[derive(Clone, Copy, PartialEq)]
enum View {
    Small,
    Full,
    Hidden,
}

struct Overlay {
    watch: tracker::Watch,
    game: Option<tracker::Game>,
    /// Numer procesu gry, także wtedy, gdy nie da się go czytać.
    pid: Option<u32>,
    /// Kiedy ostatnio gra działała (albo start nakładki).
    last_seen: Instant,
    seen_game: bool,
    last_attach: Instant,
    /// Okno aktywne przed startem: nakładka mu je oddaje.
    previous: isize,
    frames: u32,
    /// Ostatnio ustawione położenie i rozmiar. Każda komenda okna wymusza
    /// przerysowanie, więc wysyłamy tylko zmiany.
    at: Option<egui::Pos2>,
    sized: egui::Vec2,
    /// (pokonane walki, znalezione klucze)
    state: Option<(Vec<bool>, Vec<bool>)>,
    view: View,
    corner: usize,
    keys_held: [bool; 3],
    last_read: Instant,
    /// Przykładowe dane zamiast gry, do sprawdzania wyglądu.
    demo: bool,
    /// Do testów: widoczna także bez gry na wierzchu.
    always: bool,
    /// Zwykłe okno (dla OBS) zamiast nakładki na grze.
    window: bool,
    shot: Option<(PathBuf, u32)>,
}

impl Overlay {
    fn update_state(&mut self) {
        if self.demo {
            let fights = (0..self.watch.fights.len()).map(|i| i < 4).collect();
            let keys = (0..self.watch.keys.len()).map(|i| i % 3 == 0).collect();
            self.state = Some((fights, keys));
            return;
        }
        if self.game.as_ref().is_some_and(|g| !g.running()) {
            self.game = None;
        }
        self.pid = self.game.as_ref().map(|g| g.pid()).or_else(|| win::find_pid(tracker::GAME_EXE));
        if self.pid.is_some() {
            self.seen_game = true;
            self.last_seen = Instant::now();
            // Podłączenie czyta cały plik gry z pamięci, więc nie za często.
            if self.game.is_none() && self.last_attach.elapsed() >= Duration::from_secs(5) {
                self.last_attach = Instant::now();
                self.game = tracker::Game::attach();
            }
        }
        self.state = self.game.as_ref().and_then(|g| g.progress(&self.watch));
    }

    /// Po zamknięciu gry nakładka znika; nie czeka też na nią w nieskończoność.
    fn abandoned(&self) -> bool {
        let patience = if self.seen_game { 15 } else { 600 };
        !self.demo && !self.window && self.pid.is_none() && self.last_seen.elapsed() >= Duration::from_secs(patience)
    }

    fn hotkeys(&mut self, ctx: &egui::Context) {
        let mut pressed = [false; 3];
        for (i, key) in [F8, F9, F10].into_iter().enumerate() {
            let down = win::key_down(key);
            pressed[i] = down && !self.keys_held[i];
            self.keys_held[i] = down;
        }
        // Skróty działają tylko, gdy gra jest na wierzchu.
        if self.window || !self.pid.is_some_and(win::in_front) {
            return;
        }
        if pressed[0] {
            self.view = match self.view {
                View::Small => View::Full,
                View::Full => View::Hidden,
                View::Hidden => View::Small,
            };
        }
        if pressed[1] {
            self.corner = (self.corner + 1) % 4;
        }
        if pressed[2] {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    fn size(&self) -> egui::Vec2 {
        match self.view {
            View::Full => {
                let rows = self.watch.fights.len().max(self.watch.keys.len()) as f32;
                vec2(520.0, 62.0 + rows * 17.0)
            }
            _ => vec2(250.0, 46.0),
        }
    }

    /// Przykleja okno do wybranego rogu gry (domyślnie prawy górny, gdzie HUD jest pusty).
    fn place(&mut self, ctx: &egui::Context) {
        let Some(r) = self.pid.and_then(win::window_rect) else { return };
        let scale = ctx.pixels_per_point();
        let size = self.size();
        let (left, top) = (r.left as f32 / scale + 16.0, r.top as f32 / scale + 40.0);
        let (right, bottom) = (r.right as f32 / scale - size.x - 16.0, r.bottom as f32 / scale - size.y - 16.0);
        let at = [pos2(right, top), pos2(right, bottom), pos2(left, bottom), pos2(left, top)][self.corner];
        if self.at != Some(at) {
            self.at = Some(at);
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(at));
        }
    }

    fn visible(&self) -> bool {
        self.window || self.demo || (self.view != View::Hidden && self.pid.is_some_and(|p| self.always || win::in_front(p)))
    }

    fn paint(&self, painter: &egui::Painter, area: Rect) {
        let text = |at: egui::Pos2, value: &str, size: f32, color: Color32| {
            painter.text(at, Align2::LEFT_CENTER, value, FontId::proportional(size), color);
        };
        let mark = |at: egui::Pos2, done: bool| {
            let d = |r: f32| vec![at + vec2(0.0, -r), at + vec2(r, 0.0), at + vec2(0.0, r), at + vec2(-r, 0.0)];
            painter.add(egui::Shape::closed_line(d(5.0), Stroke::new(1.0, if done { GOLD } else { MUTED })));
            if done {
                painter.add(egui::Shape::convex_polygon(d(3.0), EMBER, Stroke::NONE));
            }
        };
        painter.rect_filled(area, CornerRadius::same(4), BACK);
        let origin = area.min + vec2(12.0, 14.0);
        let count = |v: &[bool]| format!("{}/{}", v.iter().filter(|&&x| x).count(), v.len());
        let Some((fights, keys)) = &self.state else {
            text(origin, tr("Tracker czeka na wczytanie postaci"), 13.0, MUTED);
            return;
        };
        text(origin, &t!("Bossowie {b}   ·   Klucze {k}", "Bosses {b}   ·   Keys {k}", b = count(fights), k = count(keys)), 15.0, GOLD);
        if !self.window {
            text(origin + vec2(0.0, 18.0), tr("F8 lista   F9 róg   F10 zamknij"), 11.0, MUTED);
        }
        for (i, f) in self.watch.fights.iter().enumerate() {
            let at = origin + vec2(0.0, 44.0 + i as f32 * 17.0);
            mark(at + vec2(5.0, 0.0), fights[i]);
            // Kto stał na arenie, pokazujemy dopiero po wygranej, żeby nie psuć niespodzianki.
            let name = match (&f.stands, fights[i]) {
                (Some(other), true) => t!("{f} (był: {other})", "{f} (was: {other})", f = tr(f.name)),
                _ => tr(f.name).to_string(),
            };
            text(at + vec2(16.0, 0.0), &name, 13.0, if fights[i] { TEXT } else { MUTED });
        }
        for (i, k) in self.watch.keys.iter().enumerate() {
            let at = origin + vec2(330.0, 44.0 + i as f32 * 17.0);
            mark(at + vec2(5.0, 0.0), keys[i]);
            text(at + vec2(16.0, 0.0), tr(k.name), 13.0, if keys[i] { TEXT } else { MUTED });
        }
    }
}

impl eframe::App for Overlay {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        BACK.to_normalized_gamma_f32()
    }

    fn ui(&mut self, root: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        ctx.request_repaint_after(Duration::from_millis(100));
        // Okno pojawia się po kilku klatkach i zabiera fokus: oddajemy go.
        self.frames = self.frames.saturating_add(1);
        if !self.window && self.frames < 20 && win::in_front(std::process::id()) {
            win::set_foreground(self.previous);
        }
        let (view, corner) = (self.view, self.corner);
        self.hotkeys(&ctx);
        let changed = (view, corner) != (self.view, self.corner);
        let tick = self.last_read.elapsed() >= Duration::from_secs(1);
        if tick {
            self.last_read = Instant::now();
            self.update_state();
            if self.abandoned() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        if (tick || changed) && !self.window {
            self.place(&ctx);
        }
        let size = self.size();
        if size != self.sized {
            self.sized = size;
            ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        }
        self.paint(root.painter(), root.max_rect());
        // Chowanie i pokazywanie to sama przezroczystość okna.
        if !self.window {
            win::make_overlay(std::process::id(), if self.visible() { OPACITY } else { 0 });
        }
        if let Some((path, frames)) = &mut self.shot {
            *frames += 1;
            ctx.request_repaint();
            if *frames == 60 {
                let (path, done) = (path.clone(), ctx.clone());
                ctx.request_screenshot(move |img| {
                    crate::save_bmp(&path, &img);
                    done.send_viewport_cmd(egui::ViewportCommand::Close);
                });
            }
        }
    }
}

/// `--overlay <folder gry> [--window] [--demo <plik.bmp> [full]]`
pub fn run(args: &[String]) -> eframe::Result {
    let game_dir = PathBuf::from(args.first().map(String::as_str).unwrap_or_default());
    let demo = args.get(1).map(String::as_str) == Some("--demo");
    let always = args.iter().any(|a| a == "--always");
    let shot = demo.then(|| (PathBuf::from(args.get(2).map(String::as_str).unwrap_or("tracker.bmp")), 0));
    let window = args.iter().any(|a| a == "--window");
    let previous = win::foreground();
    let lock = if window { "Local\\LarpDS1TrackerObs" } else { "Local\\LarpDS1Tracker" };
    if !demo && !win::single_instance(lock) {
        return Ok(());
    }
    let watch = match tracker::watch(&game_dir) {
        Ok(w) => w,
        Err(e) => {
            eprintln!("tracker: {e:#}");
            return Ok(());
        }
    };
    let viewport = egui::ViewportBuilder::default().with_inner_size([250.0, 46.0]);
    let viewport = if window {
        viewport.with_resizable(false)
    } else {
        viewport.with_decorations(false).with_always_on_top().with_mouse_passthrough(!demo).with_taskbar(false).with_active(false)
    };
    let options = eframe::NativeOptions { viewport, ..Default::default() };
    eframe::run_native(
        if window { "DS1 Tracker (OBS)" } else { "DS1 Tracker" },
        options,
        Box::new(move |cc| {
            crate::style(&cc.egui_ctx);
            Ok(Box::new(Overlay {
                watch,
                game: None,
                pid: None,
                last_seen: Instant::now(),
                seen_game: false,
                last_attach: Instant::now() - Duration::from_secs(60),
                previous,
                frames: 0,
                at: None,
                sized: egui::Vec2::ZERO,
                state: None,
                view: if window || args_full() { View::Full } else { View::Small },
                corner: 0,
                keys_held: [false; 3],
                last_read: Instant::now() - Duration::from_secs(5),
                demo,
                always,
                window,
                shot,
            }))
        }),
    )
}

fn args_full() -> bool {
    std::env::args().any(|a| a == "full")
}
