//! Fogwall Randomizer: białe mgły połączone w pary teleportami.
//!
//! Przejście przez mgłę A od przodu wyrzuca przy tylnej stronie mgły B,
//! a przejście przez B z powrotem wraca tam, skąd się przyszło.

use crate::bosses::{current, put};
use crate::randomizer::{Output, Rng, Settings};
use crate::{formats::*, msb};
use anyhow::{Context, Result, ensure};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

/// Mapy z białymi mgłami. Azylu nie ma: nie da się tam wrócić.
const MAPS: [(&str, &str); 12] = [
    ("m10_00_00_00", "Depths"),
    ("m10_01_00_00", "Undead Burg / Parish"),
    ("m11_00_00_00", "Painted World"),
    ("m12_00_00_00", "Darkroot"),
    ("m13_00_00_00", "Catacombs"),
    ("m13_01_00_00", "Tomb of the Giants"),
    ("m13_02_00_00", "Ash Lake"),
    ("m14_00_00_00", "Blighttown"),
    ("m15_00_00_00", "Sen's Fortress"),
    ("m15_01_00_00", "Anor Londo"),
    ("m16_00_00_00", "New Londo"),
    ("m17_00_00_00", "Duke's Archives"),
];

#[derive(Clone)]
struct Fog {
    map: usize,
    /// Numer mgły na swojej mapie.
    nth: usize,
    /// Punkty startu przejścia po obu stronach.
    sides: [[f32; 3]; 2],
    /// Początek instrukcji wywołującej zdarzenie mgły i jej argumenty.
    init_args: usize,
    event: i32,
    params: Vec<u8>,
}

impl Fog {
    /// Wspólna baza numerów mapy: m10_01 -> (10, 1).
    fn area_block(&self) -> (u8, u8) {
        let m = MAPS[self.map].0;
        (m[1..3].parse().unwrap_or(0), m[4..6].parse().unwrap_or(0))
    }
    /// Trwała flaga zdarzeń bezpiecznika.
    fn flag(&self) -> i32 {
        let (a, b) = self.area_block();
        10_000_000 + a as i32 * 100_000 + b as i32 * 10_000 + 950 + self.nth as i32
    }
    /// Identyfikator nowego zdarzenia.
    fn new_event(&self) -> i32 {
        self.flag() - 950 + 5960
    }
    /// Identyfikator punktu, w którym ląduje gracz po stronie `side`.
    fn spawn(&self, side: usize) -> i32 {
        let (a, b) = self.area_block();
        a as i32 * 100_000 + b as i32 * 10_000 + 9800 + (self.nth * 2 + side) as i32
    }
    fn label(&self) -> String {
        format!("{} #{}", MAPS[self.map].1, self.nth + 1)
    }
}

/// Pozycja regionu o danym identyfikatorze.
fn region(d: &[u8], entity: i32) -> Option<[f32; 3]> {
    msb::sections(d)[2].iter().find_map(|&e| {
        let data = e + u32le(d, e + 0x34) as usize;
        (i32le(d, data) == entity).then(|| [0x10, 0x14, 0x18].map(|o| f32::from_bits(u32le(d, e + o))))
    })
}

struct Header {
    events: (usize, usize),
    instructions: (usize, usize),
    params: usize,
    args: (usize, usize),
}

fn header(d: &[u8]) -> Header {
    let u = |i: usize| u32le(d, i * 4) as usize;
    Header { events: (u(4), u(5)), instructions: (u(6), u(7)), params: u(13), args: (u(16), u(17)) }
}

type Instruction = (i32, i32, Vec<u8>);

/// Instrukcje zdarzenia z podstawionymi już parametrami wywołania.
fn event_body(d: &[u8], id: i32, params: &[u8]) -> Option<Vec<Instruction>> {
    let h = header(d);
    let e = (0..h.events.0).map(|i| h.events.1 + i * 0x1C).find(|&o| i32le(d, o) == id)?;
    let (count, first) = (u32le(d, e + 4) as usize, u32le(d, e + 8) as usize);
    let mut body: Vec<Instruction> = (0..count)
        .map(|i| {
            let x = h.instructions.1 + first + i * 0x18;
            let len = u32le(d, x + 8) as usize;
            let args = if len == 0 { Vec::new() } else { d[h.args.1 + u32le(d, x + 12) as usize..][..len].to_vec() };
            (i32le(d, x), i32le(d, x + 4), args)
        })
        .collect();
    let (np, at) = (u32le(d, e + 12) as usize, i32le(d, e + 16));
    for k in 0..np {
        let p = h.params + at as usize + k * 0x14;
        let [instruction, to, from, len] = [0, 4, 8, 12].map(|o| u32le(d, p + o) as usize);
        body.get_mut(instruction)?.2.get_mut(to..to + len)?.copy_from_slice(params.get(from..from + len)?);
    }
    Some(body)
}

fn find_fogs(game: &Path, out: &Output) -> Result<Vec<Fog>> {
    let mut fogs = Vec::new();
    for (map, (name, _)) in MAPS.iter().enumerate() {
        let d = dcx_decompress(&current(game, out, &format!("event/{name}.emevd.dcx"))?)?;
        let m = current(game, out, &format!("map/MapStudio/{name}.msb"))?;
        let h = header(&d);
        let mut nth = 0;
        for i in 0..h.instructions.0 {
            let x = h.instructions.1 + i * 0x18;
            if i32le(&d, x) != 2000 || i32le(&d, x + 4) != 0 || u32le(&d, x + 8) != 24 {
                continue;
            }
            let at = h.args.1 + u32le(&d, x + 12) as usize;
            let event = i32le(&d, at + 4);
            let params = d[at + 8..at + 24].to_vec();
            let (Some(a), Some(b)) = (region(&m, i32le(&params, 8)), region(&m, i32le(&params, 12))) else { continue };
            // Zdarzenie mgły: przycisk "przejdź" z obu stron i animacja przejścia.
            let Some(body) = event_body(&d, event, &params) else { continue };
            let buttons = body.iter().filter(|x| (x.0, x.1) == (3, 18)).count();
            if buttons != 2 || !body.iter().any(|x| (x.0, x.1) == (2003, 18)) {
                continue;
            }
            fogs.push(Fog { map, nth, sides: [a, b], init_args: at, event, params });
            nth += 1;
        }
    }
    Ok(fogs)
}

/// Nowe zdarzenie: przejście przez mgłę zakończone teleportem.
fn fog_event(d: &[u8], fog: &Fog, partner: &Fog, safety: bool) -> Result<Vec<Instruction>> {
    let mut body = event_body(d, fog.event, &fog.params).context("brak zdarzenia mgły")?;
    let walk = body.iter().position(|x| (x.0, x.1) == (2003, 18)).context("brak animacji przejścia")?;
    // Dalej w oryginale mgła znika na zawsze, a ma zostać.
    body.truncate(walk + 1);

    let flag = |f: i32, on: u8| {
        let mut a = f.to_le_bytes().to_vec();
        a.extend([on, 0, 0, 0]);
        (2003, 2, a)
    };
    let warp = |side: usize| {
        let (area, block) = partner.area_block();
        let mut a = vec![area, block, 0, 0];
        a.extend(partner.spawn(side).to_le_bytes());
        (2003, 14, a)
    };
    let restart = (1000, 4, vec![1, 0, 0, 0]);

    body.push((1001, 0, 2.5f32.to_le_bytes().to_vec()));
    let teleport = [
        flag(partner.flag(), 0),
        // Jeśli przejście zaczęło się po drugiej stronie, skacz do drugiego celu.
        (1000, 7, vec![2, 1, 2, 0]),
        // Z przodu jednej mgły na tył drugiej i odwrotnie.
        warp(1),
        (1000, 3, vec![1, 0, 0, 0]),
        warp(0),
        restart.clone(),
    ];
    if safety {
        // Co drugie przejście przez tę samą mgłę działa normalnie.
        let skip = teleport.len() as u8 + 1;
        let mut test = vec![skip, 1, 0, 0];
        test.extend(fog.flag().to_le_bytes());
        body.push((1003, 1, test));
        body.push(flag(fog.flag(), 1));
        body.extend(teleport);
        body.push(flag(fog.flag(), 0));
        body.push(restart);
    } else {
        body.extend(teleport);
    }
    Ok(body)
}

/// Dokłada zdarzenia na końcu pliku i przestawia na nie wywołania.
fn rewrite(mut d: Vec<u8>, changes: &[(&Fog, Vec<Instruction>)]) -> Vec<u8> {
    let h = header(&d);
    for (fog, _) in changes {
        d[fog.init_args..fog.init_args + 4].copy_from_slice(&0u32.to_le_bytes());
        d[fog.init_args + 4..fog.init_args + 8].copy_from_slice(&fog.new_event().to_le_bytes());
    }
    let mut events = d[h.events.1..h.events.1 + h.events.0 * 0x1C].to_vec();
    let mut table = d[h.instructions.1..h.instructions.1 + h.instructions.0 * 0x18].to_vec();
    let mut args = d[h.args.1..h.args.1 + h.args.0].to_vec();
    for (fog, body) in changes {
        for v in [fog.new_event(), body.len() as i32, table.len() as i32, 0, -1, 0, 0] {
            events.extend(v.to_le_bytes());
        }
        for (bank, id, a) in body {
            let offset = if a.is_empty() { -1 } else { args.len() as i32 };
            for v in [*bank, *id, a.len() as i32, offset, -1, 0] {
                table.extend(v.to_le_bytes());
            }
            args.extend(a);
        }
    }
    let set = |d: &mut Vec<u8>, i: usize, v: usize| d[i * 4..i * 4 + 4].copy_from_slice(&(v as u32).to_le_bytes());
    let counts = (events.len() / 0x1C, table.len() / 0x18, args.len());
    for (count_at, offset_at, count, block) in [(4, 5, counts.0, events), (6, 7, counts.1, table), (16, 17, counts.2, args)] {
        d.resize(d.len().next_multiple_of(16), 0);
        let at = d.len();
        d.extend(block);
        set(&mut d, count_at, count);
        set(&mut d, offset_at, at);
    }
    let size = d.len();
    set(&mut d, 3, size);
    d
}

/// Dodaje na mapie punkt startu gracza, kopiując istniejący.
pub(crate) fn add_spawn(d: &[u8], id: i32, at: [f32; 3], yaw: f32) -> Result<Vec<u8>> {
    let parts = msb::sections(d)[3].clone();
    let players: Vec<usize> = parts.iter().copied().filter(|&e| i32le(d, e + 4) == msb::PART_PLAYER).collect();
    let &template = players.first().context("mapa bez punktu startu gracza")?;
    let end = parts.iter().copied().filter(|&e| e > template).min().unwrap_or(d.len());
    let mut entry = d[template..end].to_vec();
    entry[8..12].copy_from_slice(&(players.len() as u32).to_le_bytes());
    for (i, v) in [at[0], at[1] + 0.1, at[2], 0.0, yaw, 0.0].into_iter().enumerate() {
        entry[0x14 + i * 4..0x18 + i * 4].copy_from_slice(&v.to_le_bytes());
    }
    let base = u32le(&entry, 0x58) as usize;
    entry[base..base + 4].copy_from_slice(&id.to_le_bytes());
    // Nazwy części muszą być różne: podmieniamy cztery ostatnie cyfry.
    let name = u32le(&entry, 0) as usize;
    let len = entry[name..].iter().position(|&b| b == 0).context("zła nazwa")?;
    ensure!(len >= 4, "za krótka nazwa punktu startu");
    let digits = format!("{:04}", 9000 + id % 1000 - 800);
    entry[name + len - 4..name + len].copy_from_slice(digits.as_bytes());
    Ok(msb::add_entry(d, 3, &entry))
}

pub fn randomize(s: &Settings, game: &Path, out: &mut Output) -> Result<()> {
    let fogs = find_fogs(game, out)?;
    ensure!(fogs.len() >= 2, "nie znalazłem mgieł (pliki zmienione przez inny mod?)");
    let mut order: Vec<usize> = (0..fogs.len()).collect();
    Rng::new(&s.seed, "fog").shuffle(&mut order);
    let mut partner = BTreeMap::new();
    for pair in order.chunks_exact(2) {
        partner.insert(pair[0], pair[1]);
        partner.insert(pair[1], pair[0]);
    }

    for (map, (name, _)) in MAPS.iter().enumerate() {
        let here: Vec<(usize, &Fog)> =
            fogs.iter().enumerate().filter(|(i, f)| f.map == map && partner.contains_key(i)).collect();
        if here.is_empty() {
            continue;
        }
        // Punkty lądowania po obu stronach każdej mgły na tej mapie.
        let mut variants = vec![name.to_string()];
        if *name == "m12_00_00_00" {
            variants.push("m12_00_00_01".into());
        }
        for variant in variants {
            let rel = format!("map/MapStudio/{variant}.msb");
            if !game.join(&rel).exists() {
                continue;
            }
            let mut data = current(game, out, &rel)?;
            for (_, fog) in &here {
                for side in 0..2 {
                    let (to, from) = (fog.sides[side], fog.sides[1 - side]);
                    // Po wyjściu patrzymy w stronę od mgły.
                    let yaw = (to[0] - from[0]).atan2(to[2] - from[2]).to_degrees();
                    data = add_spawn(&data, fog.spawn(side), to, yaw)?;
                }
            }
            put(out, &rel, data);
        }

        let rel = format!("event/{name}.emevd.dcx");
        let raw = current(game, out, &rel)?;
        let d = dcx_decompress(&raw)?;
        let changes = here
            .iter()
            .map(|&(i, fog)| Ok((fog, fog_event(&d, fog, &fogs[partner[&i]], s.fog_safety)?)))
            .collect::<Result<Vec<_>>>()?;
        put(out, &rel, dcx_compress(&raw, &rewrite(d, &changes))?);
    }

    let _ = writeln!(out.spoiler, "\n== {} ==", crate::lang::tr("Fogwalle (pary)"));
    for pair in order.chunks_exact(2) {
        let line = format!("{}  <->  {}", fogs[pair[0]].label(), fogs[pair[1]].label());
        let _ = writeln!(out.spoiler, "{line}");
        out.fogs.push(line);
    }
    out.summary.push(crate::t!("Pary fogwalli: {n}", "Fog gate pairs: {n}", n = out.fogs.len()));
    Ok(())
}
