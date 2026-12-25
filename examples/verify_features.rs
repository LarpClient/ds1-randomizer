//! Losowy start, zamiana NPC i zgłoszenie błędu na kopii gry: verify_features <gra> <pusty folder>
use ds1_randomizer::{extras, formats::*, game::*, msb, npcs::NPCS, path::STEPS, randomizer::*, start};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const DIRS: [&str; 8] = ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script", "script/talk", "sfx"];

fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    DIRS.iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap()))
        .collect()
}

/// (bank, id, argumenty jako liczby) wszystkich instrukcji zdarzenia.
fn event(d: &[u8], wanted: i32) -> Vec<(i32, i32, Vec<i32>)> {
    let u = |i: usize| u32le(d, i * 4) as usize;
    let e = (0..u(4)).map(|i| u(5) + i * 0x1C).find(|&e| i32le(d, e) == wanted).expect("zdarzenie");
    (0..u32le(d, e + 4) as usize)
        .map(|k| {
            let x = u(7) + u32le(d, e + 8) as usize + k * 0x18;
            let len = u32le(d, x + 8) as usize;
            let args = (0..len / 4).map(|j| i32le(d, u(17) + u32le(d, x + 12) as usize + j * 4)).collect();
            (i32le(d, x), i32le(d, x + 4), args)
        })
        .collect()
}

/// Wywołania zdarzeń „wrogi” i „martwy” dla postaci: (rodzaj, numer i flagi).
fn npc_calls(files: &BTreeMap<String, Vec<u8>>, map: &str, entity: i32) -> BTreeSet<(i32, Vec<i32>)> {
    let d = dcx_decompress(&files[&format!("event/{map}.emevd.dcx")]).unwrap();
    let u = |i: usize| u32le(&d, i * 4) as usize;
    (0..u(6))
        .filter_map(|k| {
            let x = u(7) + k * 0x18;
            let len = u32le(&d, x + 8) as usize;
            if (i32le(&d, x), i32le(&d, x + 4)) != (2000, 0) || len <= 8 {
                return None;
            }
            let args: Vec<i32> = (0..len / 4).map(|j| i32le(&d, u(17) + u32le(&d, x + 12) as usize + j * 4)).collect();
            (args[2] == entity && [510, 520].contains(&(args[1] % 1000))).then(|| (args[1] % 1000, args[2..].to_vec()))
        })
        .collect()
}

fn talk(files: &BTreeMap<String, Vec<u8>>, map: &str, id: i32) -> Option<Vec<u8>> {
    let d = dcx_decompress(&files[&format!("script/talk/{map}.talkesdbnd.dcx")]).unwrap();
    let name = format!("t{id}.esd");
    bnd3_files(&d).unwrap().iter().find(|f| f.name.ends_with(&name)).map(|f| d[f.offset..f.offset + f.size].to_vec())
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    let backup = game.join(BACKUP_DIR);
    for d in DIRS {
        std::fs::create_dir_all(work.join(d))?;
        for from in [game.join(d), backup.join(d)] {
            for e in std::fs::read_dir(from).into_iter().flatten() {
                let p = e?.path();
                if p.is_file() {
                    std::fs::copy(&p, work.join(d).join(p.file_name().unwrap()))?;
                }
            }
        }
    }
    let before = snapshot(&work);
    let mut problems = Vec::new();

    let names = Names::load(&work)?;
    for key in STEPS.iter().filter_map(|s| s.2) {
        if !names.goods.values().chain(names.accessory.values()).any(|n| n == key) {
            problems.push(format!("ścieżka: nie ma przedmiotu „{key}”"));
        }
    }

    // Kto gdzie stał w oryginale.
    let person = |files: &BTreeMap<String, Vec<u8>>, map: &str, entity: i32| {
        let d = &files[&format!("map/MapStudio/{map}.msb")];
        msb::enemies(d).into_iter().find(|e| e.entity == entity).map(|e| {
            let extra = [16, 24, 0x38].map(|o| i32le(d, e.data + o));
            (e.model.clone(), e.npc, e.think, extra)
        })
    };
    let original: Vec<_> = NPCS.iter().map(|n| person(&before, n.map, n.entity).unwrap()).collect();

    let mut places = BTreeSet::new();
    for n in 0..24 {
        let s = Settings {
            seed: format!("nowe-{n}"),
            game_dir: work.display().to_string(),
            random_start: true,
            random_npcs: true,
            enemies: n % 2 == 0,
            bosses: n % 3 == 0,
            fog: n % 4 == 0,
            items: n % 5 != 0,
            ..Default::default()
        };
        let out = generate(&s)?;
        anyhow::ensure!(out.files == generate(&s)?.files, "wynik niepowtarzalny");
        install(&work, &out)?;
        let now = snapshot(&work);

        let mut seen = BTreeSet::new();
        for seat in &NPCS {
            let found: Vec<usize> = (0..NPCS.len()).filter(|&i| person(&now, seat.map, NPCS[i].entity).is_some()).collect();
            for &i in &found {
                let p = person(&now, seat.map, NPCS[i].entity).unwrap();
                if NPCS[i].map != seat.map || p != original[i] {
                    if p != original[i] {
                        problems.push(format!("{n}: {} ma inne dane: {p:?}", NPCS[i].name));
                    }
                }
                seen.insert(i);
                if npc_calls(&now, seat.map, NPCS[i].entity) != npc_calls(&before, NPCS[i].map, NPCS[i].entity) {
                    problems.push(format!("{n}: zdarzenia {} na {} się nie zgadzają", NPCS[i].name, seat.map));
                }
                let id = original[i].3[0];
                if talk(&now, seat.map, id) != talk(&before, NPCS[i].map, id) || talk(&now, seat.map, id).is_none() {
                    problems.push(format!("{n}: brak rozmowy {} na {}", NPCS[i].name, seat.map));
                }
            }
        }
        if seen.len() != NPCS.len() {
            problems.push(format!("{n}: zginęła postać, zostało {}", seen.len()));
        }
        // Nikt nie stoi na swoim starym miejscu.
        for (i, npc) in NPCS.iter().enumerate() {
            let pos = |files: &BTreeMap<String, Vec<u8>>| {
                let d = &files[&format!("map/MapStudio/{}.msb", npc.map)];
                msb::enemies(d).into_iter().find(|e| e.entity == npc.entity).map(|e| [0x14, 0x18, 0x1c].map(|o| u32le(d, e.entry + o)))
            };
            if pos(&now).is_some_and(|p| Some(p) == pos(&before)) {
                problems.push(format!("{n}: {} został u siebie", NPCS[i].name));
            }
        }

        let asylum = dcx_decompress(&now["event/m18_01_00_00.emevd.dcx"])?;
        let body = event(&asylum, 11810000);
        let (last, args) = (body.last().map(|x| (x.0, x.1)), body.last().unwrap().2.clone());
        if last != Some((2003, 14)) || body.iter().any(|x| (x.0, x.1) == (2002, 4)) || args.len() != 2 {
            problems.push(format!("{n}: skrypt Azylu: {body:?}"));
            continue;
        }
        let bonfire = body.iter().find(|x| (x.0, x.1) == (2003, 23)).unwrap().2[0];
        let place = start::PLACES.iter().find(|p| p.bonfire == bonfire).expect("znane ognisko");
        places.insert(place.name);
        let area = args[0].to_le_bytes();
        if format!("m{:02}_{:02}_00_00", area[0], area[1]) != place.maps[0] {
            problems.push(format!("{n}: zły obszar {area:?} dla {}", place.name));
        }
        for map in place.maps {
            let d = &now[&format!("map/MapStudio/{map}.msb")];
            let (at, _) = start::spawn_point(d, place.bonfire).expect("ognisko");
            let spawn = msb::sections(d)[3].iter().copied().find(|&e| {
                i32le(d, e + 4) == msb::PART_PLAYER && i32le(d, e + u32le(d, e + 0x58) as usize) == args[1]
            });
            let near = spawn.is_some_and(|e| {
                (0..3).all(|k| (f32::from_bits(u32le(d, e + 0x14 + k * 4)) - at[k]).abs() < 0.5)
            });
            if !near {
                problems.push(format!("{n}: brak punktu startu {} na {map}", args[1]));
            }
        }

        if n == 3 {
            std::fs::write(work.join(BACKUP_DIR).join("applied.json"), "{}")?;
            let (zip, _) = extras::bug_report(&work, &s, &work.join("zgloszenia"))?;
            println!("zgłoszenie: {}", zip.display());
        }
        restore(&work)?;
        if snapshot(&work) != before {
            problems.push(format!("{n}: przywrócenie nie daje oryginału"));
        }
    }

    let mods = extras::foreign_mods(&work);
    println!("ślady modów na kopii bez dat instalacji: {}", mods.len());
    println!("wylosowane starty: {places:?}");
    println!("problemy: {}", problems.len());
    for p in problems.iter().take(20) {
        println!("  {p}");
    }
    Ok(())
}
