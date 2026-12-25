#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod overlay;

use ds1_randomizer::{bosses::BOSSES, enemies, game::Names, randomizer::*, tools};
use eframe::egui::{self, Align2, Color32, CornerRadius, FontFamily, FontId, Rect, RichText, Sense, Stroke, Ui, pos2, vec2};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Instant;

const BG: Color32 = Color32::from_rgb(9, 8, 7);
const PANEL: Color32 = Color32::from_rgb(19, 17, 14);
const GOLD: Color32 = Color32::from_rgb(201, 170, 113);
const GOLD_DIM: Color32 = Color32::from_rgb(104, 87, 56);
const TEXT: Color32 = Color32::from_rgb(214, 205, 189);
const MUTED: Color32 = Color32::from_rgb(136, 126, 110);
const EMBER: Color32 = Color32::from_rgb(214, 104, 40);

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Items,
    Enemies,
    Fog,
    Dlc,
    Ban,
}

enum Job {
    Preview,
    Install,
    Restore,
}

type JobResult = Result<(String, Option<Output>), String>;

/// Czy na dysku leży nowsze exe niż to, które właśnie działa.
fn outdated(started: std::time::SystemTime) -> bool {
    std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).is_ok_and(|built| built > started)
}

struct App {
    started: std::time::SystemTime,
    /// Szukajka w wynikach i miejsca, dla których pokazano dokładną podpowiedź.
    search: String,
    revealed: BTreeSet<usize>,
    code: String,
    ban_filter: String,
    weapons: Option<Vec<(i32, String)>>,
    /// Drugie kliknięcie potwierdza uruchomienie albo przywrócenie save'a.
    /// Opcje, przy których ostrzegliśmy; drugi klik GRAJ liczy się tylko dla nich.
    play_warned: Option<Settings>,
    restore_save_armed: Option<Instant>,
    /// Ostatnio zapisane ustawienia.
    saved: Settings,
    /// Proces nakładki z trackerem.
    tracker: Option<std::process::Child>,
    s: Settings,
    /// Presety użytkownika: nazwa -> ustawienia.
    presets: BTreeMap<String, Settings>,
    preset_name: String,
    tab: Tab,
    status: (String, bool),
    preview: Option<Output>,
    running: Option<Receiver<JobResult>>,
    patched: bool,
    shot: Option<(PathBuf, u32)>,
    /// Udawana pozycja myszy przy zrzucie okna i koniec przeciągnięcia.
    hover: Option<egui::Pos2>,
    drag: Option<egui::Pos2>,
}

fn settings_path() -> PathBuf {
    std::env::current_exe().map(|p| p.with_file_name("ustawienia.json")).unwrap_or_else(|_| "ustawienia.json".into())
}

fn presets_path() -> PathBuf {
    settings_path().with_file_name("presety.json")
}

fn load_presets() -> BTreeMap<String, Settings> {
    std::fs::read_to_string(presets_path()).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

fn find_game() -> String {
    // Steam może stać gdziekolwiek; rejestr wie gdzie.
    let steam = ds1_randomizer::win::user_setting(r"Software\Valve\Steam", "SteamPath")
        .unwrap_or_else(|| r"C:\Program Files (x86)\Steam".into());
    let mut libs = vec![PathBuf::from(steam.replace('/', r"\"))];
    if let Ok(vdf) = std::fs::read_to_string(libs[0].join("steamapps/libraryfolders.vdf")) {
        for line in vdf.lines() {
            let parts: Vec<&str> = line.split('"').collect();
            if parts.len() > 3 && parts[1] == "path" {
                libs.push(PathBuf::from(parts[3].replace(r"\\", r"\")));
            }
        }
    }
    libs.iter()
        .map(|l| l.join(r"steamapps\common\DARK SOULS REMASTERED"))
        .find(|p| check_game(p).is_ok())
        .map(|p| p.display().to_string())
        .unwrap_or_default()
}

fn random_seed() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    format!("{:010}", Rng::new(&t.to_string(), "seed").next() % 10_000_000_000)
}

fn preset(s: &mut Settings, name: &str) {
    *s = Settings {
        seed: std::mem::take(&mut s.seed),
        game_dir: std::mem::take(&mut s.game_dir),
        banned_bosses: std::mem::take(&mut s.banned_bosses),
        banned_enemies: std::mem::take(&mut s.banned_enemies),
        banned_weapons: std::mem::take(&mut s.banned_weapons),
        ..Settings::default()
    };
    match name {
        "Chill" => {
            s.upgraded = true;
            s.upgrade_chance = 50;
            s.cheap_upgrades = true;
            s.weightless = true;
            s.unbreakable = true;
            s.souls_mult = 3;
        }
        "Chaos" => {
            s.drops = true;
            s.keys = KeyMode::Anywhere;
            s.upgraded = true;
            s.upgrade_max = 10;
            s.class_usable = false;
            s.no_requirements = true;
            s.enemies = true;
            s.bosses = true;
            s.easy_bosses = false;
            s.fog = true;
        }
        _ => {
            s.keys = KeyMode::AmongKeys;
            s.enemies = true;
            s.bosses = true;
        }
    }
}

fn run_job(job: Job, s: Settings) -> JobResult {
    let game = PathBuf::from(&s.game_dir);
    let err = |e: anyhow::Error| format!("{e:#}");
    match job {
        Job::Restore => {
            check_game(&game).map_err(err)?;
            if tools::game_running() {
                return Err("Najpierw zamknij grę.".into());
            }
            let n = restore(&game).map_err(err)?;
            Ok((format!("Przywrócono oryginalne pliki: {n}"), None))
        }
        Job::Preview => {
            let out = generate(&s).map_err(err)?;
            Ok(("Podgląd gotowy. W grze nic się jeszcze nie zmieniło.".into(), Some(out)))
        }
        Job::Install => {
            if tools::game_running() {
                return Err("Najpierw zamknij grę.".into());
            }
            let out = generate(&s).map_err(err)?;
            let saved = tools::backup_save().map_err(|e| format!("Nie mogę zrobić kopii save'a, więc nic nie zmieniam: {e:#}"))?;
            install(&game, &out).map_err(err)?;
            tools::remember_applied(&game, &s).map_err(err)?;
            let note = if saved { " Kopia save'a zrobiona." } else { " Uwaga: nie znalazłem save'a, więc nie ma kopii." };
            Ok((format!("Ognisko rozpalone. Gra jest zrandomizowana, zacznij nową postać.{note}"), Some(out)))
        }
    }
}

fn area_name(map: &str) -> &'static str {
    match &map[..6] {
        "m10_00" => "Depths",
        "m10_01" => "Undead Burg / Parish",
        "m10_02" => "Firelink Shrine",
        "m11_00" => "Painted World",
        "m12_00" => "Darkroot",
        "m12_01" => "Oolacile (DLC)",
        "m13_00" => "Catacombs",
        "m13_01" => "Tomb of the Giants",
        "m13_02" => "Ash Lake / Great Hollow",
        "m14_00" => "Blighttown",
        "m14_01" => "Demon Ruins / Izalith",
        "m15_00" => "Sen's Fortress",
        "m15_01" => "Anor Londo",
        "m16_00" => "New Londo",
        "m17_00" => "Duke's Archives / Crystal Cave",
        "m18_00" => "Kiln of the First Flame",
        "m18_01" => "Undead Asylum",
        _ => "nieznany obszar",
    }
}

/// Rozwijana lista z checkboxami; zaznaczone trafiają na czarną listę.
fn ban_list<T: Ord + Clone>(
    ui: &mut Ui,
    title: &str,
    open: Option<bool>,
    items: &[(T, String)],
    banned: &mut BTreeSet<T>,
    matches: &dyn Fn(&str) -> bool,
) {
    let header = format!("{title}  ({} zablokowanych)", items.iter().filter(|i| banned.contains(&i.0)).count());
    egui::CollapsingHeader::new(RichText::new(header).color(GOLD)).id_salt(title).open(open).show(ui, |ui| {
        ui.columns(2, |col| {
            for (n, (id, name)) in items.iter().filter(|i| matches(&i.1)).enumerate() {
                let mut on = banned.contains(id);
                if col[n % 2].checkbox(&mut on, name).changed() {
                    if on {
                        banned.insert(id.clone());
                    } else {
                        banned.remove(id);
                    }
                }
            }
        });
    });
}

/// Krótkie wyjaśnienie pod znakiem zapytania.
fn help_text(title: &str) -> &'static str {
    match title {
        "Item Randomizer" => "Włącza całą zakładkę. Wyłączony: przedmioty, klasy i gifty zostają oryginalne (ułatwienia nadal działają).",
        "Znajdźki i nagrody" => "Tasuje to, co leży w świecie i wypada z bossów. Nic nie ginie, zmienia się tylko miejsce.",
        "Dropy ze zwykłych wrogów" => "Zmienia, co wypada z wrogów, których można zabijać w kółko.",
        "Sklepy" => "Towary kupców mieszają się między sobą razem z cenami. Strzały i klucze zostają.",
        "Ulepszone bronie" => "Przeniesiona broń może mieć już +1, +2 i więcej. Szansę i maksimum ustawiasz suwakami.",
        "Na swoim miejscu" => "Klucze nie są losowane.",
        "Tylko między sobą" => "Klucz może trafić tylko tam, gdzie w oryginale leżał jakiś klucz.",
        "Gdziekolwiek" => "Klucz może być prawie wszędzie. Te potrzebne do przejścia gry trafiają tylko w dostępne obszary.",
        "Losowy ekwipunek klas" => "Każda klasa dostaje inną broń i tarczę. Broń znajdziesz w Azylu, jak zwykle.",
        "Losowe zbroje" => "Klasy zaczynają w losowych częściach zbroi.",
        "Losowe czary startowe" => "Sorcerer, Pyromancer i Cleric dostają inny czar ze swojej szkoły.",
        "Tylko to, czego klasa może użyć" => "Losuje broń i czary pasujące do statystyk klasy.",
        "Losowe starting gifty" => "Zmienia zawartość prezentów. Menu pokazuje stare nazwy, prawdziwe zobaczysz w podglądzie.",
        "Brak wymagań" => "Każdej broni i każdego czaru użyjesz bez wymaganych statystyk.",
        "Zawsze light roll" => "Broń, tarcze i zbroje nic nie ważą.",
        "Niezniszczalne bronie" => "Wytrzymałość jest tak duża, że jej nie zużyjesz. Działa na nowej postaci.",
        "Tanie ulepszenia" => "Ulepszenie kosztuje najwyżej jedną sztukę każdego materiału.",
        "Mnożnik dusz" => "Tyle razy więcej dusz za wrogów i bossów.",
        "Pilnuj rozmiarów" => "Duży przeciwnik nie trafi tam, gdzie stał mały, a olbrzymy nie wejdą do ciasnych aren.",
        "Enemy Randomizer" => "Zmienia, kto stoi w miejscu zwykłych wrogów. Bossów i NPC nie rusza.",
        "Wrogowie z całej gry" => "Na każdą mapę trafia do 6 nowych rodzajów wrogów z innych obszarów.",
        "Boss Randomizer" => "Bossowie zamieniają się arenami, z atakami i nazwą. Nagroda zostaje przy arenie.",
        "Skalowanie" => "Boss dostaje siłę areny. Wrogowie z całej gry przychodzą tylko z obszarów o podobnej trudności.",
        "Łatwi bossowie na początku" => "Dwie pierwsze walki to zawsze Asylum, Taurus albo Capra.",
        "Wszyscy bossowie (eksperymentalne)" => "Dodaje walki mocno związane z areną, np. Ornstein i Smough, Nito, Seath. Większe ryzyko błędów.",
        "DLC: przedmioty" => "Wyłączone: przedmioty z DLC zostają na swoich miejscach.",
        "DLC: wrogowie" => "Wyłączone: mapa DLC ma oryginalnych wrogów.",
        "DLC: bossowie" => "Wyłączone: czterej bossowie DLC nie biorą udziału w zamianie.",
        "Fogwall Randomizer" => "Zwykłe białe mgły łączą się w pary. Przejście teleportuje do drugiej mgły z pary.",
        "Bezpiecznik" => "Pierwsze przejście teleportuje, następne przez tę samą mgłę idzie normalnie, i tak na zmianę. Bez tego gra może się zablokować.",
        "Efekty na obcych mapach" => "Dokłada mapom efekty przeniesionych bossów i wrogów. Wyłącz, jeśli gra wywala się przy ładowaniu.",
        "Czego szukasz?" => "Wpisz co najmniej 3 litery. Najpierw zobaczysz sam obszar, a po „Dokładniej” konkretne miejsce.",
        "Tracker" => "Nakładka w grze z pokonanymi bossami i znalezionymi kluczami. Sama się odhacza, niczego w grze nie zmienia. Jeśli jej nie widać, ustaw grę w trybie okienkowym.",
        "Przywróć save" => "Przed każdą randomizacją apka kopiuje save. To przywraca ostatnią kopię, obecny save odkłada do folderu kopie-save.",
        "Kopiuj kod" => "Jeden napis z seedem i opcjami. Kto ma tę samą wersję apki i czystą grę, dostanie identyczną randomizację.",
        "Presety" => "Gotowe zestawy. Chill: ułatwienia. Normalny: wszystko po trochu. Chaos: ostro i losowo.",
        "Seed" => "Ten sam seed i te same opcje dają zawsze ten sam wynik. Możesz go komuś wysłać.",
        "Twoje presety" => "Zapisz obecne opcje pod własną nazwą. Ta sama nazwa nadpisuje stary preset, × usuwa. Seed nie jest zapisywany.",
        _ => "",
    }
}

/// Znak zapytania w kółku z opisem po najechaniu.
fn help_mark(ui: &mut Ui, rect: Rect, title: &str) {
    let resp = ui.interact(rect, ui.scope_id().with(("help", title)), Sense::click());
    let color = if resp.hovered() { GOLD } else { GOLD_DIM };
    ui.painter().circle_stroke(rect.center(), 8.0, Stroke::new(1.2, color));
    ui.painter().text(rect.center(), Align2::CENTER_CENTER, "?", FontId::proportional(13.0), color);
    let text = help_text(title);
    let tip = |ui: &mut Ui| {
        ui.set_max_width(300.0);
        ui.label(text);
    };
    // Bez opóźnienia i bez czekania, aż mysz się zatrzyma. Klik też pokazuje.
    if resp.contains_pointer() || resp.is_pointer_button_down_on() {
        resp.show_tooltip_ui(tip);
    }
}

fn help(ui: &mut Ui, title: &str) {
    let (rect, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
    help_mark(ui, rect, title);
}

/// Romb zamiast zwykłego checkboxa.
fn toggle(ui: &mut Ui, on: &mut bool, title: &str, desc: &str) {
    let width = ui.available_width();
    let height = if desc.is_empty() { 24.0 } else { 40.0 };
    let (full, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    // Pasek po prawej należy do znaku zapytania, reszta przełącza opcję.
    let rect = Rect::from_min_max(full.min, pos2(full.right() - 26.0, full.bottom()));
    let resp = ui.interact(rect, ui.scope_id().with(title), Sense::click());
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, CornerRadius::same(2), Color32::from_rgb(34, 29, 21));
    }
    let c = pos2(rect.left() + 13.0, rect.top() + 12.0);
    let diamond = |r: f32| vec![c + vec2(0.0, -r), c + vec2(r, 0.0), c + vec2(0.0, r), c + vec2(-r, 0.0)];
    let enabled = ui.is_enabled();
    p.add(egui::Shape::closed_line(diamond(7.5), Stroke::new(1.2, if *on { GOLD } else { GOLD_DIM })));
    if *on {
        p.add(egui::Shape::convex_polygon(diamond(4.0), if enabled { EMBER } else { GOLD_DIM }, Stroke::NONE));
    }
    p.text(pos2(rect.left() + 30.0, c.y), Align2::LEFT_CENTER, title, FontId::proportional(16.0), if *on { TEXT } else { MUTED });
    if !desc.is_empty() {
        p.text(pos2(rect.left() + 30.0, c.y + 18.0), Align2::LEFT_CENTER, desc, FontId::proportional(12.5), MUTED);
    }
    help_mark(ui, Rect::from_center_size(pos2(full.right() - 13.0, c.y), vec2(20.0, 20.0)), title);
}

fn heading(ui: &mut Ui, text: &str) {
    ui.add_space(8.0);
    ui.label(RichText::new(text).size(18.0).color(GOLD));
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0, GOLD_DIM));
}

fn button(ui: &mut Ui, text: &str, strong: bool) -> bool {
    let size = if strong { 19.0 } else { 15.0 };
    let b = egui::Button::new(RichText::new(text).size(size).color(if strong { GOLD } else { TEXT }))
        .fill(if strong { Color32::from_rgb(52, 28, 14) } else { PANEL })
        .stroke(Stroke::new(1.0, if strong { EMBER } else { GOLD_DIM }))
        .corner_radius(CornerRadius::same(2));
    ui.add(b).clicked()
}

impl App {
    fn save_presets(&mut self) {
        let json = serde_json::to_string_pretty(&self.presets).unwrap_or_default();
        if let Err(e) = std::fs::write(presets_path(), json) {
            self.status = (format!("Nie mogę zapisać presetów: {e}"), true);
        }
    }

    /// Wiersz z własnymi presetami: wczytanie, usunięcie i zapis nowego.
    fn own_presets(&mut self, ui: &mut Ui) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Twoje:").color(MUTED));
            help(ui, "Twoje presety");
            let (mut load, mut delete) = (None, None);
            for name in self.presets.keys() {
                if button(ui, name, false) {
                    load = Some(name.clone());
                }
                if ui.small_button("×").on_hover_text(format!("Usuń preset „{name}”")).clicked() {
                    delete = Some(name.clone());
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.preset_name).desired_width(130.0).hint_text("nazwa presetu"));
            let name = self.preset_name.trim().to_string();
            ui.add_enabled_ui(!name.is_empty(), |ui| {
                if button(ui, "Zapisz obecne", false) {
                    // Seed i folder gry nie należą do presetu.
                    let mut s = self.s.clone();
                    s.seed.clear();
                    s.game_dir.clear();
                    self.presets.insert(name.clone(), s);
                    self.preset_name.clear();
                    self.save_presets();
                    self.status = (format!("Zapisano preset „{name}”."), false);
                }
            });
            if let Some(s) = load.and_then(|n| self.presets.get(&n)) {
                let (seed, game_dir) = (self.s.seed.clone(), self.s.game_dir.clone());
                self.s = Settings { seed, game_dir, ..s.clone() };
                self.preview = None;
            }
            if let Some(n) = delete {
                self.presets.remove(&n);
                self.save_presets();
            }
        });
    }

    /// Opcje i czarna lista mają przetrwać zamknięcie apki.
    fn save_settings(&mut self) {
        if std::fs::write(settings_path(), serde_json::to_string_pretty(&self.s).unwrap_or_default()).is_ok() {
            self.saved = self.s.clone();
        }
    }

    fn start(&mut self, job: Job, ctx: &egui::Context) {
        if self.s.seed.trim().is_empty() {
            self.s.seed = random_seed();
        }
        self.save_settings();
        let (tx, rx) = channel();
        let s = self.s.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            // Błąd programu (np. uszkodzony plik) nie może zostawić apki na „Pracuję…”.
            let result = std::panic::catch_unwind(|| run_job(job, s))
                .unwrap_or_else(|_| Err("Nieoczekiwany błąd. Sprawdź pliki gry w Steamie (spójność plików).".into()));
            let _ = tx.send(result);
            ctx.request_repaint();
        });
        self.running = Some(rx);
        self.status = ("Pracuję…".into(), false);
    }

    fn poll(&mut self) {
        let Some(rx) = &self.running else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(TryRecvError::Empty) => return,
            Err(TryRecvError::Disconnected) => Err("Praca przerwana nieoczekiwanym błędem.".into()),
        };
        self.running = None;
        self.patched = is_patched(Path::new(&self.s.game_dir));
        match result {
            Ok((msg, out)) => {
                self.status = (msg, false);
                self.preview = out;
                self.revealed.clear();
            }
            Err(e) => self.status = (e, true),
        }
    }

    fn tabs(&mut self, ui: &mut Ui) {
        let width = ui.available_width() / 5.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (tab, name) in [(Tab::Items, "ITEMY"), (Tab::Enemies, "WROGOWIE"), (Tab::Fog, "FOGWALLE"), (Tab::Dlc, "DLC"), (Tab::Ban, "CZARNA LISTA")] {
                let (rect, resp) = ui.allocate_exact_size(vec2(width, 34.0), Sense::click());
                if resp.clicked() {
                    self.tab = tab;
                }
                let active = self.tab == tab;
                let color = if active || resp.hovered() { GOLD } else { MUTED };
                ui.painter().text(rect.center(), Align2::CENTER_CENTER, name, FontId::proportional(17.0), color);
                ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(if active { 2.0 } else { 1.0 }, if active { EMBER } else { GOLD_DIM }));
            }
        });
    }

    fn items_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.s;
        toggle(ui, &mut s.items, "Item Randomizer", "Główny włącznik całej zakładki");
        ui.add_enabled_ui(s.items, |ui| {
            ui.columns(2, |col| {
                let ui = &mut col[0];
                heading(ui, "Świat");
                toggle(ui, &mut s.loot, "Znajdźki i nagrody", "Skrzynie, zwłoki i łupy z bossów");
                toggle(ui, &mut s.drops, "Dropy ze zwykłych wrogów", "To, co wypada wielokrotnie");
                toggle(ui, &mut s.shops, "Sklepy", "Towary zamieniają się między kupcami");
                toggle(ui, &mut s.upgraded, "Ulepszone bronie", "Broń może wypaść już z plusem");
                ui.add_enabled_ui(s.upgraded, |ui| {
                    ui.add(egui::Slider::new(&mut s.upgrade_chance, 5..=100).text("szansa %"));
                    ui.add(egui::Slider::new(&mut s.upgrade_max, 1..=15).text("najwyższy plus"));
                });
                heading(ui, "Klucze");
                for (mode, title, desc) in [
                    (KeyMode::Off, "Na swoim miejscu", "Klucze leżą jak w oryginale"),
                    (KeyMode::AmongKeys, "Tylko między sobą", "Zamieniają się miejscami kluczy"),
                    (KeyMode::Anywhere, "Gdziekolwiek", "Mogą wypaść prawie wszędzie"),
                ] {
                    let mut on = s.keys == mode;
                    toggle(ui, &mut on, title, desc);
                    if on {
                        s.keys = mode;
                    }
                }
                ui.label(RichText::new("Klucze fabularne (Lordvessel, Lord Souls, cele i archiwum) zawsze zostają.").size(12.5).color(MUTED));

                let ui = &mut col[1];
                heading(ui, "Postać na start");
                toggle(ui, &mut s.classes, "Losowy ekwipunek klas", "Broń i tarcza każdej klasy");
                ui.add_enabled_ui(s.classes, |ui| {
                    toggle(ui, &mut s.class_armor, "Losowe zbroje", "");
                    toggle(ui, &mut s.class_spells, "Losowe czary startowe", "");
                    toggle(ui, &mut s.class_usable, "Tylko to, czego klasa może użyć", "");
                });
                toggle(ui, &mut s.gifts, "Losowe starting gifty", "Nazwy w menu gry zostają stare");
            });
        });
        heading(ui, "Ułatwienia (działają też bez item randomizera)");
        ui.columns(2, |col| {
            toggle(&mut col[0], &mut s.no_requirements, "Brak wymagań", "Bronie i czary bez STR, DEX, INT, FTH");
            toggle(&mut col[0], &mut s.weightless, "Zawsze light roll", "Broń, tarcze i zbroje ważą 0");
            toggle(&mut col[1], &mut s.unbreakable, "Niezniszczalne bronie", "Ogromne durability (nowa postać)");
            toggle(&mut col[1], &mut s.cheap_upgrades, "Tanie ulepszenia", "Jeden materiał na poziom");
        });
        ui.horizontal(|ui| {
            ui.label("Mnożnik dusz:");
            help(ui, "Mnożnik dusz");
            for m in [1, 2, 3, 5, 10] {
                ui.selectable_value(&mut s.souls_mult, m, format!("×{m}"));
            }
        });
    }

    fn enemies_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.s;
        toggle(ui, &mut s.size_limit, "Pilnuj rozmiarów", "Duzi przeciwnicy i bossowie nie trafiają w ciasne miejsca");
        toggle(ui, &mut s.scaling, "Skalowanie", "Siła przeciwników dopasowana do miejsca");
        toggle(ui, &mut s.fix_effects, "Efekty na obcych mapach", "Ogień i czary przeniesionych postaci są widoczne");
        heading(ui, "Zwykli wrogowie");
        toggle(ui, &mut s.enemies, "Enemy Randomizer", "Losuje zwykłych przeciwników");
        ui.add_enabled_ui(s.enemies, |ui| {
            toggle(ui, &mut s.enemies_everywhere, "Wrogowie z całej gry", "Wyłączone: tylko tasowanie w obrębie mapy");
        });
        heading(ui, "Bossowie");
        toggle(ui, &mut s.bosses, "Boss Randomizer", "Bossowie zamieniają się arenami");
        ui.add_enabled_ui(s.bosses, |ui| {
            toggle(ui, &mut s.all_bosses, "Wszyscy bossowie (eksperymentalne)", "25 walk zamiast 11 bezpieczniejszych");
            toggle(ui, &mut s.easy_bosses, "Łatwi bossowie na początku", "W Azylu i na moście Taurusa tylko Asylum, Taurus albo Capra");
        });
        ui.add_space(6.0);
        ui.label(RichText::new("Bed of Chaos, Four Kings i Ceaseless Discharge zawsze zostają: ich walka to sama arena albo kilka postaci naraz.").size(13.0).color(MUTED));
    }
    fn dlc_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.s;
        heading(ui, "Artorias of the Abyss");
        toggle(ui, &mut s.dlc_items, "DLC: przedmioty", "Znajdźki i nagrody z Oolacile biorą udział w losowaniu");
        toggle(ui, &mut s.dlc_enemies, "DLC: wrogowie", "Zwykli wrogowie w DLC też się zamieniają");
        toggle(ui, &mut s.dlc_bosses, "DLC: bossowie", "Sanctuary Guardian, Artorias, Manus i Kalameet");
        ui.add_space(6.0);
        ui.label(RichText::new("Działa razem z włącznikami z pozostałych zakładek. Przy bossach z DLC wyłączonych nie pojawią się też na arenach z podstawki.").size(13.0).color(MUTED));
    }

    fn fog_tab(&mut self, ui: &mut Ui) {
        let s = &mut self.s;
        heading(ui, "Mgły");
        toggle(ui, &mut s.fog, "Fogwall Randomizer", "Białe mgły połączone w pary teleportami");
        ui.add_enabled_ui(s.fog, |ui| {
            toggle(ui, &mut s.fog_safety, "Bezpiecznik", "Co drugie przejście przez tę samą mgłę działa normalnie");
        });
        ui.add_space(6.0);
        ui.label("Wchodzisz w mgłę i po ekranie ładowania wychodzisz przy innej. Wracając przez tamtą, lądujesz z powrotem przy pierwszej.");
        ui.label(RichText::new("Mgły bossów i mgła w Azylu zostają bez zmian. Zacznij nową postać: mgły już raz przekroczone na starym zapisie mogą się zachowywać różnie.").size(13.0).color(MUTED));
    }

    fn ban_tab(&mut self, ui: &mut Ui) {
        ui.label("Zaznaczone nie pojawią się w zrandomizowanej grze.");
        ui.label(RichText::new("Działa razem z włącznikami: bossowie z Boss Randomizerem, wrogowie z Enemy Randomizerem, bronie z Item Randomizerem.").size(13.0).color(MUTED));
        let total = self.s.banned_bosses.len() + self.s.banned_enemies.len() + self.s.banned_weapons.len();
        ui.horizontal(|ui| {
            ui.label(RichText::new("Szukaj").color(GOLD));
            ui.add(egui::TextEdit::singleline(&mut self.ban_filter).desired_width(220.0));
            if total > 0 && button(ui, &format!("Wyczyść listę ({total})"), false) {
                self.s.banned_bosses.clear();
                self.s.banned_enemies.clear();
                self.s.banned_weapons.clear();
            }
        });
        if self.weapons.is_none() && !self.s.game_dir.is_empty() {
            self.weapons = Names::load(Path::new(&self.s.game_dir)).ok().map(|n| {
                let mut list = weapon_list(&n);
                list.sort_by(|a, b| a.1.cmp(&b.1));
                // Bliźniacze wpisy blokują się razem, więc wystarczy jeden.
                list.dedup_by(|a, b| a.1 == b.1);
                list
            });
        }
        let filter = self.ban_filter.trim().to_lowercase();
        let matches = |name: &str| filter.is_empty() || name.to_lowercase().contains(&filter);
        // Przy wyszukiwaniu listy same się rozwijają.
        let open = (!filter.is_empty()).then_some(true);

        let bosses: Vec<(String, String)> = BOSSES.iter().map(|b| (b.name.to_string(), b.name.to_string())).collect();
        let foes: Vec<(String, String)> = enemies::NAMES.iter().map(|e| (e.0.to_string(), e.1.to_string())).collect();
        ui.label(RichText::new("Pyromancy Flame zostaje nawet zablokowany: to jedyny płomień w grze.").size(12.5).color(MUTED));
        ban_list(ui, "Bossowie", open, &bosses, &mut self.s.banned_bosses, &matches);
        ban_list(ui, "Zwykli wrogowie", open, &foes, &mut self.s.banned_enemies, &matches);
        match &self.weapons {
            Some(w) => ban_list(ui, "Bronie i tarcze", open, w, &mut self.s.banned_weapons, &matches),
            None => {
                ui.label("Lista broni pojawi się po wskazaniu folderu gry.");
            }
        }
    }

    /// Szukajka: najpierw sam obszar, dokładne miejsce dopiero po drugim kliknięciu.
    fn search_box(&mut self, ui: &mut Ui) {
        let Some(out) = &self.preview else { return };
        if out.hints.is_empty() {
            return;
        }
        ui.horizontal(|ui| {
            ui.label(RichText::new("Czego szukasz?").color(GOLD));
            help(ui, "Czego szukasz?");
            if ui.add(egui::TextEdit::singleline(&mut self.search).desired_width(240.0).hint_text("np. Blighttown Key")).changed() {
                self.revealed.clear();
            }
        });
        let wanted = self.search.trim().to_lowercase();
        if wanted.chars().count() < 3 {
            return;
        }
        let found: Vec<usize> = (0..out.hints.len()).filter(|&i| out.hints[i].item.to_lowercase().contains(&wanted)).collect();
        if found.is_empty() {
            ui.label("Nie ma tego w znajdźkach i nagrodach (może być w sklepie, w gifcie albo na klasie).");
        }
        for &i in found.iter().take(15) {
            let hint = &out.hints[i];
            let area = hint.map.as_deref().map_or("nagroda od postaci albo za wydarzenie", area_name);
            ui.horizontal_wrapped(|ui| {
                ui.label(format!("{}: {area}", hint.item));
                if self.revealed.contains(&i) {
                    ui.label(RichText::new(format!("tam, gdzie w oryginale leży {}", hint.instead)).color(EMBER));
                } else if ui.small_button("Dokładniej").clicked() {
                    self.revealed.insert(i);
                }
            });
        }
        if found.len() > 15 {
            ui.label(format!("…i jeszcze {}. Doprecyzuj nazwę.", found.len() - 15));
        }
    }

    /// Dolny pasek: gra, save i kod do udostępniania.
    fn tools_bar(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            if button(ui, "GRAJ", true) {
                self.play();
            }
            // Potwierdzenie wygasa, żeby przypadkowy klik po czasie nic nie nadpisał.
            let armed = self.restore_save_armed.is_some_and(|at| at.elapsed().as_secs() < 8);
            let label = if armed { "Na pewno? Przywróć save" } else { "Przywróć save" };
            if button(ui, label, false) {
                if armed {
                    self.status = match tools::restore_save() {
                        Ok(()) => ("Save przywrócony z ostatniej kopii.".into(), false),
                        Err(e) => (format!("{e:#}"), true),
                    };
                } else {
                    self.status = ("Obecny save zastąpi ostatnia kopia sprzed randomizacji. Kliknij jeszcze raz.".into(), false);
                }
                self.restore_save_armed = (!armed).then(Instant::now);
            }
            help(ui, "Przywróć save");
            ui.separator();
            if button(ui, "Kopiuj kod", false) {
                if self.s.seed.trim().is_empty() {
                    self.s.seed = random_seed();
                }
                match tools::share_code(&self.s) {
                    Ok(code) => {
                        ui.ctx().copy_text(code);
                        self.status = ("Kod skopiowany. Kumpel wkleja go u siebie i klika RANDOMIZUJ.".into(), false);
                    }
                    Err(e) => self.status = (format!("{e:#}"), true),
                }
            }
            help(ui, "Kopiuj kod");
            ui.add(egui::TextEdit::singleline(&mut self.code).desired_width(150.0).hint_text("wklej kod"));
            let running = self.tracker_running();
            if button(ui, if running { "Zamknij tracker" } else { "Tracker" }, false) {
                if running {
                    self.stop_tracker();
                } else {
                    self.status = match self.start_tracker() {
                        Ok(()) => ("Tracker pokaże się w rogu okna gry. F8 lista, F9 róg, F10 zamyka.".into(), false),
                        Err(e) => (e, true),
                    };
                }
            }
            help(ui, "Tracker");
            if !self.code.trim().is_empty() && button(ui, "Wczytaj", false) {
                match tools::read_code(&self.code, &self.s.game_dir) {
                    Ok(s) => {
                        self.s = s;
                        self.code.clear();
                        self.preview = None;
                        self.status = ("Wczytano kod. Teraz RANDOMIZUJ.".into(), false);
                    }
                    Err(e) => self.status = (format!("{e:#}"), true),
                }
            }
        });
    }

    fn tracker_running(&mut self) -> bool {
        self.tracker.as_mut().is_some_and(|c| matches!(c.try_wait(), Ok(None)))
    }

    /// Nakładka to to samo exe uruchomione drugi raz.
    fn start_tracker(&mut self) -> Result<(), String> {
        if self.tracker_running() {
            return Ok(());
        }
        check_game(Path::new(&self.s.game_dir)).map_err(|e| format!("{e:#}"))?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let child = std::process::Command::new(exe)
            .args(["--overlay", &self.s.game_dir])
            .spawn()
            .map_err(|e| format!("Nie mogę uruchomić trackera: {e}"))?;
        self.tracker = Some(child);
        Ok(())
    }

    fn stop_tracker(&mut self) {
        if let Some(mut child) = self.tracker.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    fn play(&mut self) {
        let game = PathBuf::from(&self.s.game_dir);
        let problem = if outdated(self.started) {
            Some("Masz otwartą starą wersję apki.")
        } else {
            tools::not_current(&game, &self.s)
        };
        self.status = if tools::game_running() {
            ("Gra już działa.".into(), true)
        } else if let Some(problem) = problem.filter(|_| self.play_warned.as_ref() != Some(&self.s)) {
            self.play_warned = Some(self.s.clone());
            (format!("{problem} Kliknij GRAJ jeszcze raz, żeby odpalić mimo to."), true)
        } else {
            self.play_warned = None;
            // Tracker czyta randomizację w chwili startu, więc zawsze od nowa.
            self.stop_tracker();
            let tracker = self.start_tracker();
            match tools::launch() {
                Ok(()) if tracker.is_err() => ("Odpalam grę, ale tracker nie wystartował.".into(), true),
                Ok(()) => ("Odpalam grę przez Steam, tracker w prawym górnym rogu (F8, F9, F10). Pamiętaj o trybie offline.".into(), false),
                Err(e) => (format!("{e:#}"), true),
            }
        };
    }

    fn preview_box(&mut self, ui: &mut Ui) {
        if self.preview.is_none() {
            return;
        }
        heading(ui, "Co wypadło");
        self.search_box(ui);
        let Some(out) = &self.preview else { return };
        ui.horizontal(|ui| {
            if button(ui, "Kopiuj klasy i gifty", false) {
                let mut text = String::new();
                for (class, lines) in &out.classes {
                    text += &format!("{class}: {}\n", lines.join(", "));
                }
                for (i, gift) in out.gifts.iter().enumerate() {
                    text += &format!("Gift {}: {gift}\n", i + 1);
                }
                ui.ctx().copy_text(text);
            }
            if button(ui, "Kopiuj wszystko", false) {
                ui.ctx().copy_text(out.spoiler.clone());
            }
            ui.label(RichText::new("Tekst można też zaznaczyć myszką i wcisnąć Ctrl+C.").size(12.5).color(MUTED));
        });
        for line in &out.summary {
            ui.label(line);
        }
        if !out.classes.is_empty() {
            egui::CollapsingHeader::new("Klasy").default_open(true).show(ui, |ui| {
                for (class, lines) in &out.classes {
                    ui.label(RichText::new(class).color(GOLD));
                    ui.label(RichText::new(lines.join(" · ")).size(13.0));
                }
            });
        }
        if !out.bosses.is_empty() {
            egui::CollapsingHeader::new("Bossowie (arena -> kto na niej stoi)").show(ui, |ui| {
                for line in &out.bosses {
                    ui.label(line);
                }
            });
        }
        if !out.fogs.is_empty() {
            egui::CollapsingHeader::new("Fogwalle (która z którą)").show(ui, |ui| {
                for line in &out.fogs {
                    ui.label(line);
                }
            });
        }
        if !out.gifts.is_empty() {
            egui::CollapsingHeader::new("Starting gifty (w kolejności z menu)").show(ui, |ui| {
                for (i, g) in out.gifts.iter().enumerate() {
                    ui.label(format!("{}. {g}", i + 1));
                }
            });
        }
        egui::CollapsingHeader::new("Spoiler log (nie zaglądaj, jeśli chcesz niespodzianki)").show(ui, |ui| {
            if ui.button("Kopiuj cały log").clicked() {
                ui.ctx().copy_text(out.spoiler.clone());
            }
            egui::ScrollArea::vertical().scroll_source(egui::scroll_area::ScrollSource::SCROLL_BAR | egui::scroll_area::ScrollSource::MOUSE_WHEEL).id_salt("spoiler").max_height(260.0).show(ui, |ui| {
                ui.label(RichText::new(&out.spoiler).size(12.5));
            });
        });
    }

    fn screenshot(&mut self, ctx: &egui::Context) {
        let Some((path, frames)) = &mut self.shot else { return };
        *frames += 1;
        ctx.request_repaint();
        if *frames == 90 {
            let (path, done) = (path.clone(), ctx.clone());
            ctx.request_screenshot(move |img| {
                save_bmp(&path, &img);
                done.send_viewport_cmd(egui::ViewportCommand::Close);
            });
        }
    }
}

fn save_bmp(path: &Path, img: &egui::ColorImage) {
            let (w, h) = (img.width() as u32, img.height() as u32);
            let mut bmp = b"BM".to_vec();
            for v in [54 + w * h * 4, 0, 54, 40, w, (h as i32).wrapping_neg() as u32, 0x0020_0001, 0, w * h * 4, 0, 0, 0, 0] {
                bmp.extend(v.to_le_bytes());
            }
            for p in img.pixels() {
                bmp.extend([p.b(), p.g(), p.r(), 255]);
            }
            let _ = std::fs::write(path, bmp);
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, input: &mut egui::RawInput) {
        if let (Some(pos), Some((_, frames))) = (self.hover, &self.shot)
            && *frames >= 3
        {
            let button = |pos, pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            match self.drag {
                None => {
                    let jitter = vec2((*frames % 3) as f32, (*frames % 2) as f32);
                    input.events.push(egui::Event::PointerMoved(pos + jitter));
                }
                Some(to) => match *frames {
                    3 => input.events.push(egui::Event::PointerMoved(pos)),
                    6 => input.events.push(button(pos, true)),
                    10 => input.events.push(egui::Event::PointerMoved(to)),
                    14 => input.events.push(button(to, false)),
                    _ => {}
                },
            }
        }
    }

    fn ui(&mut self, root: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = root.ctx().clone();
        self.poll();
        ctx.request_repaint_after(std::time::Duration::from_secs(3));
        self.screenshot(&ctx);

        let full = root.max_rect();
        let painter = root.painter().clone();
        painter.rect_filled(full, CornerRadius::ZERO, BG);
        // Poświata ogniska u dołu i podwójna ramka.
        for i in 0..28 {
            let h = 150.0 - i as f32 * 5.0;
            let r = Rect::from_min_max(pos2(full.left(), full.bottom() - h), full.max);
            painter.rect_filled(r, CornerRadius::ZERO, Color32::from_rgba_unmultiplied(120, 45, 10, 2));
        }
        for (inset, color) in [(8.0, GOLD_DIM), (12.0, Color32::from_rgb(52, 44, 30))] {
            painter.rect_stroke(full.shrink(inset), CornerRadius::ZERO, Stroke::new(1.0, color), egui::StrokeKind::Inside);
        }

        let inner = full.shrink2(vec2(30.0, 18.0));
        root.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 62.0), Sense::hover());
            ui.painter().text(r.center_top() + vec2(0.0, 22.0), Align2::CENTER_CENTER, "DARK SOULS  RANDOMIZER", FontId::new(34.0, FontFamily::Proportional), GOLD);
            ui.painter().text(r.center_top() + vec2(0.0, 50.0), Align2::CENTER_CENTER, "— Larp edition · Remastered —", FontId::proportional(14.0), MUTED);

            if outdated(self.started) {
                let warn = "Masz otwartą STARĄ wersję. Zamknij apkę i uruchom ją jeszcze raz.";
                ui.vertical_centered(|ui| ui.label(RichText::new(warn).size(17.0).color(Color32::from_rgb(228, 90, 70))));
            }
            self.tabs(ui);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Presety:").color(MUTED));
                help(ui, "Presety");
                for name in ["Chill", "Normalny", "Chaos"] {
                    if button(ui, name, false) {
                        preset(&mut self.s, name);
                        self.preview = None;
                    }
                }
            });

            self.own_presets(ui);

            let footer = 160.0;
            let body = (ui.available_height() - footer).max(100.0);
            // Przeciąganie myszą ma zaznaczać tekst, a nie przewijać.
            let wheel = egui::scroll_area::ScrollSource::SCROLL_BAR | egui::scroll_area::ScrollSource::MOUSE_WHEEL;
            egui::ScrollArea::vertical().scroll_source(wheel).id_salt("body").max_height(body).auto_shrink([false, false]).show(ui, |ui| {
                match self.tab {
                    Tab::Items => self.items_tab(ui),
                    Tab::Enemies => self.enemies_tab(ui),
                    Tab::Fog => self.fog_tab(ui),
                    Tab::Dlc => self.dlc_tab(ui),
                    Tab::Ban => self.ban_tab(ui),
                }
                self.preview_box(ui);
            });

            ui.separator();
            ui.horizontal(|ui| {
                ui.label(RichText::new("Folder gry").color(MUTED));
                if ui.add(egui::TextEdit::singleline(&mut self.s.game_dir).desired_width(f32::INFINITY)).changed() {
                    self.patched = is_patched(Path::new(&self.s.game_dir));
                }
            });
            ui.horizontal(|ui| {
                ui.label(RichText::new("Seed").color(GOLD));
                help(ui, "Seed");
                ui.add(egui::TextEdit::singleline(&mut self.s.seed).desired_width(180.0).hint_text("puste = losowy"));
                if button(ui, "Losuj seed", false) {
                    self.s.seed = random_seed();
                }
                if button(ui, "Kopiuj", false) {
                    ui.ctx().copy_text(self.s.seed.clone());
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_enabled_ui(self.running.is_none(), |ui| {
                        if button(ui, "RANDOMIZUJ", true) {
                            self.start(Job::Install, &ctx);
                        }
                        if button(ui, "Podgląd", false) {
                            self.start(Job::Preview, &ctx);
                        }
                        ui.add_enabled_ui(self.patched, |ui| {
                            if button(ui, "Przywróć oryginał", false) {
                                self.start(Job::Restore, &ctx);
                            }
                        });
                    });
                });
            });
            self.tools_bar(ui);
            let (msg, bad) = &self.status;
            ui.label(RichText::new(msg).color(if *bad { Color32::from_rgb(228, 90, 70) } else { TEXT }));
            ui.label(RichText::new("Po randomizacji graj tylko OFFLINE (ryzyko bana).").size(12.5).color(EMBER));
        });
        // Zapis po zmianie, ale nie w trakcie przeciągania suwaka ani przy zrzutach okna.
        if self.shot.is_none() && self.s != self.saved && !ctx.input(|i| i.pointer.any_down()) {
            self.save_settings();
        }
    }
}

fn style(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(bytes) = std::fs::read(r"C:\Windows\Fonts\pala.ttf") {
        fonts.font_data.insert("palatino".into(), std::sync::Arc::new(egui::FontData::from_owned(bytes)));
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "palatino".into());
        ctx.set_fonts(fonts);
    }
    ctx.set_theme(egui::Theme::Dark);
    ctx.all_styles_mut(|st| {
        let v = &mut st.visuals;
        v.override_text_color = Some(TEXT);
        v.extreme_bg_color = Color32::from_rgb(13, 12, 10);
        v.selection.bg_fill = Color32::from_rgb(92, 46, 18);
        v.selection.stroke = Stroke::new(1.0, GOLD);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, GOLD_DIM);
        v.widgets.inactive.bg_fill = Color32::from_rgb(34, 29, 22);
        v.widgets.inactive.weak_bg_fill = PANEL;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, GOLD);
        v.widgets.hovered.weak_bg_fill = Color32::from_rgb(38, 31, 21);
        st.spacing.item_spacing = vec2(8.0, 5.0);
    });
}

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--overlay") {
        return overlay::run(&args[1..]);
    }
    let mut s: Settings = std::fs::read_to_string(settings_path())
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok())
        .unwrap_or_default();
    if check_game(Path::new(&s.game_dir)).is_err() {
        s.game_dir = find_game();
    }
    // --shot <plik.bmp> [items|enemies|fog]: zrzut okna do kontroli wyglądu.
    let shot = (args.first().map(String::as_str) == Some("--shot")).then(|| (PathBuf::from(&args[1]), 0));
    let tab = match args.get(2).map(String::as_str) {
        Some("enemies") => Tab::Enemies,
        Some("fog") => Tab::Fog,
        Some("dlc") => Tab::Dlc,
        Some("ban") => Tab::Ban,
        _ => Tab::Items,
    };
    let hover = match (args.get(3).and_then(|x| x.parse().ok()), args.get(4).and_then(|y| y.parse().ok())) {
        (Some(x), Some(y)) => Some(pos2(x, y)),
        _ => None,
    };
    let drag = match (args.get(5).and_then(|x| x.parse().ok()), args.get(6).and_then(|y| y.parse().ok())) {
        (Some(x), Some(y)) => Some(pos2(x, y)),
        _ => None,
    };
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([940.0, 900.0]).with_min_inner_size([760.0, 600.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Dark Souls Randomizer",
        options,
        Box::new(move |cc| {
            style(&cc.egui_ctx);
            let patched = is_patched(Path::new(&s.game_dir));
            let status = if s.game_dir.is_empty() {
                ("Nie znalazłem gry. Wklej ścieżkę do folderu DARK SOULS REMASTERED.".to_string(), true)
            } else {
                ("Ustaw opcje i kliknij RANDOMIZUJ.".to_string(), false)
            };
            Ok(Box::new(App { started: std::time::SystemTime::now(), search: String::new(), revealed: BTreeSet::new(), code: String::new(), ban_filter: String::new(), weapons: None, play_warned: None, restore_save_armed: None, saved: s.clone(), tracker: None, s, presets: load_presets(), preset_name: String::new(), tab, status, preview: None, running: None, patched, shot, hover, drag }))
        }),
    )
}

