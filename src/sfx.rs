//! Efekty (ogień, czary) przeniesionych postaci.
//!
//! Każda mapa ma własną paczkę efektów. Efekty postaci mają numery od jej
//! modelu (c2232 -> 12230..12239), więc dokładamy tylko te i to, z czego korzystają.

use crate::bosses::{Bundle, current, open_bundle, put};
use crate::randomizer::{Output, original};
use crate::formats::*;
use anyhow::Result;
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// (mapa docelowa, mapa pochodzenia, model)
pub type Move = (String, String, String);

fn bundle_path(name: &str) -> String {
    format!("sfx/FRPG_SfxBnd_{name}.ffxbnd.dcx")
}

/// Numer pliku z nazwy, np. `...\f0012232.ffx` -> 12232, `s13511.flver` -> 13511.
fn number(name: &[u8]) -> Option<i32> {
    let text = String::from_utf8_lossy(name);
    let file = text.rsplit('\\').next()?;
    let digits: String = file.chars().skip(1).take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn file_name(name: &[u8]) -> String {
    String::from_utf8_lossy(name).rsplit('\\').next().unwrap_or("").to_ascii_lowercase()
}

fn is_effect(name: &[u8]) -> bool {
    name.ends_with(b".ffx")
}

/// Które pliki źródłowej paczki są potrzebne postaci o numerze `chr`.
fn needed(source: &Bundle, chr: i32) -> Vec<usize> {
    let first = 10_000 + chr / 10 * 10;
    let mut by_number: BTreeMap<i32, Vec<usize>> = BTreeMap::new();
    for (i, f) in source.files.iter().enumerate() {
        if let Some(n) = number(&f.2) {
            by_number.entry(n).or_default().push(i);
        }
    }
    let mut chosen = BTreeSet::new();
    let mut queue: Vec<usize> = source
        .files
        .iter()
        .enumerate()
        .filter(|(_, f)| is_effect(&f.2) && number(&f.2).is_some_and(|n| (first..first + 10).contains(&n)))
        .map(|(i, _)| i)
        .collect();
    while let Some(i) = queue.pop() {
        if !chosen.insert(i) || !is_effect(&source.files[i].2) {
            continue;
        }
        // Efekt odwołuje się do tekstur, modeli i innych efektów po numerze.
        let data = &source.files[i].3;
        for at in (0..data.len().saturating_sub(3)).step_by(4) {
            // Małe liczby to zwykłe parametry efektu, nie odwołania.
            let value = i32le(data, at);
            if value >= 1000
                && let Some(found) = by_number.get(&value)
            {
                queue.extend(found);
            }
        }
    }
    chosen.into_iter().collect()
}

/// Rodzaj pliku wynika z zakresu identyfikatorów w paczce.
fn id_range(id: i32) -> i32 {
    id / 100_000
}

fn add(target: &mut Bundle, source: &Bundle, chr: i32, have: &mut BTreeSet<String>) -> usize {
    let mut added = 0;
    for i in needed(source, chr) {
        let (flags, id, name, data) = &source.files[i];
        if !have.insert(file_name(name)) {
            continue;
        }
        let range = id_range(*id);
        let next = target.files.iter().filter(|f| id_range(f.1) == range).map(|f| f.1 + 1).max();
        let new_id = next.unwrap_or(range * 100_000);
        let at = target.files.partition_point(|f| f.1 < new_id);
        target.files.insert(at, (*flags, new_id, name.clone(), data.clone()));
        added += 1;
    }
    added
}

pub fn transfer(game: &Path, moves: &BTreeSet<Move>, out: &mut Output) -> Result<usize> {
    let mut targets: BTreeMap<&str, Vec<(&str, &str)>> = BTreeMap::new();
    for (to, from, model) in moves {
        if to[..6] != from[..6] {
            targets.entry(&to[..6]).or_default().push((&from[..6], model));
        }
    }
    let mut cache: BTreeMap<String, Option<Bundle>> = BTreeMap::new();
    let mut total = 0;
    for (to, list) in targets {
        let rel = bundle_path(to);
        if !game.join(&rel).exists() {
            continue;
        }
        let mut target = open_bundle(current(game, out, &rel)?)?;
        let mut have: BTreeSet<String> = target.files.iter().map(|f| file_name(&f.2)).collect();
        let mut added = 0;
        for (from, model) in list {
            let Ok(chr) = model[1..].parse::<i32>() else { continue };
            // Paczka mapy, paczka całego obszaru i (dla bossów z DLC) paczka postaci.
            for name in [from, &from[..3], model] {
                if !cache.contains_key(name) {
                    let path = bundle_path(name);
                    let bundle = if game.join(&path).exists() {
                        Some(open_bundle(std::fs::read(original(game, &path))?)?)
                    } else {
                        None
                    };
                    cache.insert(name.to_string(), bundle);
                }
                if let Some(source) = &cache[name] {
                    added += add(&mut target, source, chr, &mut have);
                }
            }
        }
        if added > 0 {
            let data = bnd3_write(&target.header, &target.files);
            put(out, &rel, dcx_compress(&target.raw, &data)?);
            total += added;
        }
    }
    Ok(total)
}
