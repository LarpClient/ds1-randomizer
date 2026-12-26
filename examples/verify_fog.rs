//! Test fogwalli na kopii plików gry: verify_fog <gra> <pusty folder>
use ds1_randomizer::{formats::*, msb, randomizer::*};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const DIRS: [&str; 6] = ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script"];

fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    DIRS.iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap()))
        .collect()
}

type Ins = (i32, i32, Vec<u8>);

/// Zdarzenia z pliku: id -> instrukcje. Sprawdza też granice wszystkich bloków.
fn events(d: &[u8]) -> BTreeMap<i32, Vec<Ins>> {
    let u = |i: usize| u32le(d, i * 4) as usize;
    assert_eq!(u(3), d.len(), "zły rozmiar w nagłówku");
    (0..u(4))
        .map(|i| {
            let e = u(5) + i * 0x1C;
            let body = (0..u32le(d, e + 4) as usize)
                .map(|k| {
                    let x = u(7) + u32le(d, e + 8) as usize + k * 0x18;
                    let len = u32le(d, x + 8) as usize;
                    let a = if len == 0 { vec![] } else { d[u(17) + u32le(d, x + 12) as usize..][..len].to_vec() };
                    (i32le(d, x), i32le(d, x + 4), a)
                })
                .collect();
            (i32le(d, e), body)
        })
        .collect()
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    for d in DIRS {
        std::fs::create_dir_all(work.join(d))?;
        for e in std::fs::read_dir(game.join(d))? {
            let p = e?.path();
            if p.is_file() {
                std::fs::copy(&p, work.join(d).join(p.file_name().unwrap()))?;
            }
        }
    }
    // Gra może być teraz zrandomizowana: nakładamy oryginały z kopii zapasowej.
    let backup = game.join(ds1_randomizer::randomizer::BACKUP_DIR);
    for d in ["param/GameParam", "map/MapStudio", "event", "script"] {
        for e in std::fs::read_dir(backup.join(d)).into_iter().flatten() {
            let p = e?.path();
            std::fs::copy(&p, work.join(d).join(p.file_name().unwrap()))?;
        }
    }
    let before = snapshot(&work);
    let mut problems = Vec::new();

    // Wszystkie liczby, których gra już używa w skryptach i na mapach.
    let mut used = BTreeSet::new();
    for (rel, d) in &before {
        if rel.ends_with(".emevd.dcx") {
            let d = dcx_decompress(d)?;
            used.extend(msb::emevd_ints(&d));
            used.extend(events(&d).keys().copied());
        } else if rel.ends_with(".msb") {
            for &e in &msb::sections(d)[3] {
                used.insert(i32le(d, e + u32le(d, e + 0x58) as usize));
            }
            for &e in &msb::sections(d)[2] {
                used.insert(i32le(d, e + u32le(d, e + 0x34) as usize));
            }
            used.extend(msb::spawn_events(d).iter().map(|s| s.0));
        }
    }

    for n in 0..20 {
        let all = n % 3 == 0;
        let s = Settings {
            seed: format!("fog-{n}"),
            game_dir: work.display().to_string(),
            items: all,
            enemies: all,
            bosses: all,
            fog: true,
            fog_safety: n % 4 != 3,
            ..Default::default()
        };
        let out = generate(&s)?;
        anyhow::ensure!(out.files == generate(&s)?.files, "wynik niepowtarzalny");
        install(&work, &out)?;
        let now = snapshot(&work);

        // Punkty lądowania: id -> mapa.
        let mut spawns = BTreeMap::new();
        for (rel, d) in now.iter().filter(|(r, d)| r.ends_with(".msb") && before[*r] != **d) {
            // Tylko zdarzenia SpawnPoint (typ 8): na nie przenosi 2003:14.
            let [_, _, regions, _] = msb::sections(d);
            let old = msb::spawn_events(&before[rel]).len();
            let mut names = BTreeSet::new();
            for &e in &regions {
                let name = msb::entry_name(d, e);
                if name.starts_with("larp_") && !names.insert(name.clone()) {
                    problems.push(format!("{n}: podwójna nazwa {name} w {rel}"));
                }
            }
            let mut here = BTreeSet::new();
            for &(id, region) in &msb::spawn_events(d)[old..] {
                if used.contains(&id) {
                    problems.push(format!("{n}: numer punktu {id} już zajęty"));
                }
                if !regions.get(region).is_some_and(|&e| msb::entry_name(d, e) == format!("larp_region_{id}")) {
                    problems.push(format!("{n}: punkt {id} wskazuje zły region w {rel}"));
                }
                if !here.insert(id) {
                    problems.push(format!("{n}: powtórzony punkt {id} w {rel}"));
                }
                spawns.insert((id, rel[15..17].to_string(), rel[18..20].to_string()), rel.clone());
            }
            // Oba warianty Darkroot muszą mieć te same punkty.
            if rel.ends_with("m12_00_00_00.msb") {
                let other = &now["map/MapStudio/m12_00_00_01.msb"];
                let there: BTreeSet<i32> = msb::spawn_events(other).iter().map(|s| s.0).collect();
                if !here.iter().all(|id| there.contains(id)) {
                    problems.push(format!("{n}: brak punktów w m12_00_00_01"));
                }
            }
        }

        let mut teleports = 0;
        for (rel, d) in now.iter().filter(|(r, d)| r.ends_with(".emevd.dcx") && before[*r] != **d) {
            let d = dcx_decompress(d)?;
            let old = events(&dcx_decompress(&before[rel])?);
            let new = events(&d);
            for (id, body) in &old {
                // Stare zdarzenia zmienia tylko pasek HP i nowe wywołania mgieł.
                let changed = body.iter().zip(&new[id]).filter(|(x, y)| x != y).all(|(x, _)| [(2000, 0), (2003, 11), (2003, 18), (2004, 9), (2004, 41)].contains(&(x.0, x.1)));
                // Kryształ Seatha wyłącza Boss Randomizer (sprawdza to verify_bosses).
                if body.len() != new[id].len() || (!changed && *id != ds1_randomizer::bosses::SEATH_CRYSTAL_EVENT) {
                    problems.push(format!("{n}: naruszone zdarzenie {id} w {rel}"));
                }
            }
            let called: BTreeSet<i32> = new[&0].iter().filter(|x| (x.0, x.1) == (2000, 0)).map(|x| i32le(&x.2, 4)).collect();
            for (id, body) in new.iter().filter(|(id, _)| !old.contains_key(id)) {
                if used.contains(id) {
                    problems.push(format!("{n}: numer zdarzenia {id} już zajęty"));
                }
                if !called.contains(id) {
                    problems.push(format!("{n}: zdarzenie {id} nigdy nie startuje"));
                }
                for x in body {
                    if (x.0, x.1) == (2003, 14) {
                        teleports += 1;
                        let key = (i32le(&x.2, 4), format!("{:02}", x.2[0]), format!("{:02}", x.2[1]));
                        if !spawns.contains_key(&key) {
                            problems.push(format!("{n}: teleport w pustkę {key:?}"));
                        }
                    }
                    if (x.0, x.1) == (2003, 2) && used.contains(&i32le(&x.2, 0)) {
                        problems.push(format!("{n}: flaga {} już zajęta", i32le(&x.2, 0)));
                    }
                }
                // Skok bezpiecznika musi trafić dokładnie w gałąź "normalne przejście".
                if let Some(at) = body.iter().position(|x| (x.0, x.1) == (1003, 1) && x.2[1] == 1) {
                    let to = at + 1 + body[at].2[0] as usize;
                    if (body[to].0, body[to].1) != (2003, 2) || body[to].2[4] != 0 || (body[to - 1].0, body[to - 1].1) != (1000, 4) {
                        problems.push(format!("{n}: zły skok bezpiecznika w {id}"));
                    }
                } else if s.fog_safety {
                    problems.push(format!("{n}: brak bezpiecznika w {id}"));
                }
            }
        }
        if teleports != out.fogs.len() * 4 || spawns.len() != out.fogs.len() * 4 {
            problems.push(format!("{n}: teleportów {teleports}, punktów {}, par {}", spawns.len(), out.fogs.len()));
        }
        if n == 0 {
            println!("{}", out.fogs.join("\n"));
        }
        restore(&work)?;
        if snapshot(&work) != before {
            problems.push(format!("{n}: przywracanie nie odtworzyło oryginału"));
        }
    }
    println!("problemy: {}", problems.len());
    for p in problems.iter().take(30) {
        println!("  {p}");
    }
    Ok(())
}
