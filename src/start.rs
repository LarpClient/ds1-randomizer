//! Losowe miejsce startu: z Azylu kruk niesie gracza do innego ogniska.

use crate::bosses::{current, put};
use crate::randomizer::{Output, Rng, Settings};
use crate::{formats::*, msb, t};
use anyhow::{Context, Result};
use std::fmt::Write as _;
use std::path::Path;

pub struct Place {
    pub name: &'static str,
    /// Warianty mapy, na których trzeba postawić punkt startu.
    pub maps: &'static [&'static str],
    /// Punkt odrodzenia przy ognisku (SpawnPoint w pliku mapy).
    pub bonfire: i32,
}

/// Ogniska, z których bez żadnego klucza da się dojść do Firelink.
pub const PLACES: [Place; 3] = [
    Place { name: "Undead Burg", maps: &["m10_01_00_00"], bonfire: 1012962 },
    Place { name: "Undead Parish (Andre)", maps: &["m10_01_00_00"], bonfire: 1012964 },
    Place { name: "Darkroot Garden", maps: &["m12_00_00_00", "m12_00_00_01"], bonfire: 1202961 },
];

const ASYLUM: &str = "event/m18_01_00_00.emevd.dcx";
/// Zdarzenie odlotu z Azylu.
const DEPARTURE: i32 = 11810000;
const FIRELINK: i32 = 522;
const EVENT_SPAWN: i32 = 8;

/// Pozycja i obrót punktu odrodzenia.
pub fn spawn_point(d: &[u8], entity: i32) -> Option<([f32; 3], f32)> {
    let sections = msb::sections(d);
    sections[1].iter().find_map(|&e| {
        let base = e + u32le(d, e + 0x10) as usize;
        if i32le(d, e + 8) != EVENT_SPAWN || i32le(d, base + 8) != entity {
            return None;
        }
        let region = *sections[2].get(u32le(d, e + u32le(d, e + 0x14) as usize) as usize)?;
        let f = |o: usize| f32::from_bits(u32le(d, region + o));
        Some(([f(0x10), f(0x14), f(0x18)], f(0x20)))
    })
}

/// Zamienia lot do Firelink na przeniesienie do punktu `spawn` w mapie `area`
/// i ustawia tam odradzanie.
fn reroute(mut d: Vec<u8>, area: (u8, u8), spawn: i32, bonfire: i32) -> Result<Vec<u8>> {
    let u = |d: &[u8], i: usize| u32le(d, i * 4) as usize;
    let event = (0..u(&d, 4))
        .map(|i| u(&d, 5) + i * 0x1C)
        .find(|&e| i32le(&d, e) == DEPARTURE)
        .context("brak zdarzenia odlotu z Azylu")?;
    let count = u32le(&d, event + 4) as usize;
    let first = u(&d, 7) + u32le(&d, event + 8) as usize;
    let args = |d: &[u8], x: usize| u(d, 17) + u32le(d, x + 12) as usize;
    let find = |d: &[u8], bank: i32, id: i32| {
        (0..count).map(|k| first + k * 0x18).find(|&x| i32le(d, x) == bank && i32le(d, x + 4) == id)
    };

    let flight = find(&d, 2002, 4).context("brak lotu z Azylu")?;
    let at = args(&d, flight);
    anyhow::ensure!(u32le(&d, flight + 8) == 20 && i32le(&d, at + 12) == FIRELINK, "skrypt Azylu jest zmieniony przez inny mod");
    let respawn = find(&d, 2003, 23).context("brak ustawienia odrodzenia w Azylu")?;
    let respawn_at = args(&d, respawn);
    d[respawn_at..respawn_at + 4].copy_from_slice(&bonfire.to_le_bytes());

    // 2003:14 (obszar, blok, punkt) w miejsce scenki, i na sam koniec, żeby
    // wczytanie nowej mapy nie ucięło zapisania flag.
    d[at..at + 8].copy_from_slice(&[area.0, area.1, 0, 0, 0, 0, 0, 0]);
    d[at + 4..at + 8].copy_from_slice(&spawn.to_le_bytes());
    let mut warp = d[flight..flight + 0x18].to_vec();
    warp[..4].copy_from_slice(&2003i32.to_le_bytes());
    warp[4..8].copy_from_slice(&14i32.to_le_bytes());
    warp[8..12].copy_from_slice(&8u32.to_le_bytes());
    d.copy_within(flight + 0x18..first + count * 0x18, flight);
    d[first + (count - 1) * 0x18..first + count * 0x18].copy_from_slice(&warp);
    Ok(d)
}

pub fn randomize(s: &Settings, game: &Path, out: &mut Output) -> Result<()> {
    let place = &PLACES[Rng::new(&s.seed, "start").below(PLACES.len())];
    let map = place.maps[0];
    let area: (u8, u8) = (map[1..3].parse()?, map[4..6].parse()?);
    let spawn = area.0 as i32 * 100_000 + area.1 as i32 * 10_000 + 9700;
    for map in place.maps {
        let rel = format!("map/MapStudio/{map}.msb");
        if !game.join(&rel).exists() {
            continue;
        }
        let data = current(game, out, &rel)?;
        let (at, yaw) = spawn_point(&data, place.bonfire).context("nie znalazłem ogniska na mapie")?;
        let data = crate::fog::add_spawn(&data, spawn, at, yaw)?;
        put(out, &rel, data);
    }
    let raw = current(game, out, ASYLUM)?;
    let d = reroute(dcx_decompress(&raw)?, area, spawn, place.bonfire)?;
    put(out, ASYLUM, dcx_compress(&raw, &d)?);

    let line = t!("Po Azylu lądujesz w: {p}", "After the Asylum you arrive at: {p}", p = place.name);
    let _ = writeln!(out.spoiler, "\n== Start ==\n{line}");
    out.summary.push(line);
    Ok(())
}
