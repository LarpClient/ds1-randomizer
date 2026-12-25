//! Kupcy i kowale zamieniają się miejscami.
//!
//! Tylko ci, którzy w skryptach swojej mapy mają wyłącznie zdarzenia „wrogi”
//! i „martwy” (identyczne na każdej mapie), więc da się ich przenieść razem
//! z flagami i plikiem rozmowy.

use crate::bosses::{current, put};
use crate::randomizer::{Output, Rng, Settings, original};
use crate::{formats::*, msb, t};
use anyhow::{Context, Result, ensure};
use std::fmt::Write as _;
use std::path::Path;

pub struct Npc {
    pub name: &'static str,
    pub map: &'static str,
    pub entity: i32,
    /// Gdzie stoi w oryginale.
    pub place: &'static str,
}

pub const NPCS: [Npc; 4] = [
    Npc { name: "Andre", map: "m10_01_00_00", entity: 6190, place: "Undead Parish" },
    Npc { name: "Undead Merchant (female)", map: "m10_01_00_00", entity: 6230, place: "Lower Undead Burg" },
    Npc { name: "Vamos", map: "m13_00_00_00", entity: 6200, place: "Catacombs" },
    Npc { name: "Ingward", map: "m16_00_00_00", entity: 6220, place: "New Londo" },
];

/// Przesunięcie początkowej animacji w danych wroga.
const ANIMATION: usize = 0x38;

/// To, co wędruje razem z postacią.
struct Person {
    model: String,
    think: i32,
    npc: i32,
    talk: i32,
    chara: i32,
    animation: i32,
    /// Argumenty (numer postaci i flagi) zdarzeń „wrogi” i „martwy”.
    events: [Vec<u8>; 2],
}

fn msb_rel(map: &str) -> String {
    format!("map/MapStudio/{map}.msb")
}

fn event_rel(map: &str) -> String {
    format!("event/{map}.emevd.dcx")
}

fn talk_rel(map: &str) -> String {
    format!("script/talk/{map}.talkesdbnd.dcx")
}

/// (instrukcja, początek argumentów, ich długość) dla całego pliku zdarzeń.
fn instructions(d: &[u8]) -> Vec<((i32, i32), usize, usize)> {
    let u = |i: usize| u32le(d, i * 4) as usize;
    (0..u(6))
        .map(|k| {
            let x = u(7) + k * 0x18;
            let len = u32le(d, x + 8) as usize;
            let at = if len == 0 { 0 } else { u(17) + u32le(d, x + 12) as usize };
            ((i32le(d, x), i32le(d, x + 4)), at, len)
        })
        .collect()
}

/// Który z dwóch zwykłych rodzajów zdarzeń (numery kończą się na 510 i 520).
fn kind(event: i32) -> Option<usize> {
    match event % 1000 {
        510 => Some(0),
        520 => Some(1),
        _ => None,
    }
}

fn read_person(game: &Path, n: &Npc) -> Result<Person> {
    let map = std::fs::read(original(game, &msb_rel(n.map)))?;
    let e = msb::enemies(&map).into_iter().find(|e| e.entity == n.entity).with_context(|| format!("brak postaci {}", n.name))?;
    let d = dcx_decompress(&std::fs::read(original(game, &event_rel(n.map)))?)?;
    let mut events: [Vec<u8>; 2] = Default::default();
    for (id, at, len) in instructions(&d) {
        if id == (2000, 0) && len > 8 && i32le(&d, at + 8) == n.entity
            && let Some(k) = kind(i32le(&d, at + 4))
        {
            events[k] = d[at + 8..at + len].to_vec();
        }
    }
    ensure!(events.iter().all(|e| !e.is_empty()), "skrypt postaci {} jest zmieniony przez inny mod", n.name);
    Ok(Person {
        model: e.model.clone(),
        think: e.think,
        npc: e.npc,
        talk: i32le(&map, e.data + 16),
        chara: i32le(&map, e.data + 24),
        animation: i32le(&map, e.data + ANIMATION),
        events,
    })
}

/// (flagi wpisu, identyfikator, nazwa, dane)
type File = (u8, i32, Vec<u8>, Vec<u8>);

fn bnd_files(d: &[u8]) -> Result<Vec<File>> {
    Ok(bnd3_files(d)?
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let entry = 0x20 + i * 0x18;
            let name = zbytes(d, u32le(d, entry + 16) as usize);
            (d[entry], f.id, name, d[f.offset..f.offset + f.size].to_vec())
        })
        .collect())
}

/// Dokłada do paczki rozmów mapy plik `t<talk>.esd` z mapy pochodzenia.
fn add_talk(game: &Path, out: &mut Output, to: &str, from: &str, talk: i32) -> Result<()> {
    let wanted = format!("t{talk}.esd");
    let is_wanted = |f: &File| f.2.rsplit(|&b| b == b'\\').next().is_some_and(|n| n.eq_ignore_ascii_case(wanted.as_bytes()));
    let rel = talk_rel(to);
    let raw = current(game, out, &rel)?;
    let d = dcx_decompress(&raw)?;
    let mut files = bnd_files(&d)?;
    if files.iter().any(is_wanted) {
        return Ok(());
    }
    let source = dcx_decompress(&std::fs::read(original(game, &talk_rel(from)))?)?;
    let mut file = bnd_files(&source)?.into_iter().find(is_wanted).with_context(|| format!("brak rozmowy {wanted}"))?;
    file.1 = files.iter().map(|f| f.1).max().unwrap_or(0) + 1;
    files.push(file);
    put(out, &rel, dcx_compress(&raw, &bnd3_write(&d[..0x20], &files))?);
    Ok(())
}

pub fn randomize(s: &Settings, game: &Path, out: &mut Output) -> Result<()> {
    let people = NPCS.iter().map(|n| read_person(game, n)).collect::<Result<Vec<_>>>()?;
    // Jeden cykl (Sattolo): nikt nie zostaje u siebie.
    let mut who: Vec<usize> = (0..NPCS.len()).collect();
    let mut rng = Rng::new(&s.seed, "npcs");
    for i in (1..who.len()).rev() {
        who.swap(i, rng.below(i));
    }

    let mut maps: Vec<&str> = NPCS.iter().map(|n| n.map).collect();
    maps.dedup();
    for map in maps {
        let seats: Vec<usize> = (0..NPCS.len()).filter(|&i| NPCS[i].map == map).collect();
        let rel = msb_rel(map);
        let mut data = current(game, out, &rel)?;
        for &seat in &seats {
            let from = NPCS[who[seat]].map;
            let donor = std::fs::read(original(game, &msb_rel(from)))?;
            data = msb::add_model(&data, &donor, &people[who[seat]].model).context("nie mogę dodać modelu postaci")?.0;
            if people[who[seat]].model != "c0000" && from != map {
                out.moves.insert((map.to_string(), from.to_string(), people[who[seat]].model.clone()));
            }
        }
        // Miejsca znajdujemy przed zmianami: potem numery postaci się mieszają.
        let found = msb::enemies(&data);
        let targets = seats
            .iter()
            .map(|&i| {
                let e = found.iter().find(|e| e.entity == NPCS[i].entity).context("brak postaci na mapie")?;
                Ok((i, e.entry, e.data))
            })
            .collect::<Result<Vec<_>>>()?;
        for (seat, entry, at) in targets {
            let p = &people[who[seat]];
            let model = msb::model_index(&data, &p.model).context("brak modelu")? as i32;
            let entity = NPCS[who[seat]].entity;
            let base = entry + u32le(&data, entry + 0x58) as usize;
            for (offset, value) in [
                (entry + 12, model),
                (at + 8, p.think),
                (at + 12, p.npc),
                (at + 16, p.talk),
                (at + 24, p.chara),
                (at + ANIMATION, p.animation),
                (base, entity),
            ] {
                data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
            }
        }
        put(out, &rel, data);

        let rel = event_rel(map);
        let raw = current(game, out, &rel)?;
        let mut d = dcx_decompress(&raw)?;
        for (id, at, len) in instructions(&d) {
            // Gdzie w argumentach siedzi numer postaci.
            let entity_at = match id {
                (2000, 0) if len > 8 => at + 8,
                (2004, 41 | 9) if len >= 4 => at,
                _ => continue,
            };
            let Some(&seat) = seats.iter().find(|&&i| NPCS[i].entity == i32le(&d, entity_at)) else { continue };
            let new = who[seat];
            if id == (2000, 0)
                && let Some(k) = kind(i32le(&d, at + 4))
            {
                let args = &people[new].events[k];
                ensure!(args.len() == len - 8, "zdarzenia postaci różnią się układem");
                d[at + 8..at + len].copy_from_slice(args);
                continue;
            }
            d[entity_at..entity_at + 4].copy_from_slice(&NPCS[new].entity.to_le_bytes());
            if id == (2004, 9) && len >= 8 {
                d[at + 4..at + 8].copy_from_slice(&people[new].animation.to_le_bytes());
            }
        }
        put(out, &rel, dcx_compress(&raw, &d)?);

        for &seat in &seats {
            add_talk(game, out, map, NPCS[who[seat]].map, people[who[seat]].talk)?;
        }
    }

    let _ = writeln!(out.spoiler, "\n== NPC ==");
    for (seat, n) in NPCS.iter().enumerate() {
        let line = t!("{who} stoi teraz w: {place}", "{who} is now at: {place}", who = NPCS[who[seat]].name, place = n.place);
        let _ = writeln!(out.spoiler, "{line}");
    }
    out.summary.push(t!("Kupcy i kowale zamienieni miejscami: {n} (kto gdzie: spoiler log)", "Merchants and smiths swapped: {n} (who is where: spoiler log)", n = NPCS.len()));
    Ok(())
}
