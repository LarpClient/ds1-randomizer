//! Test bossów na kopii plików gry: verify_bosses <gra> <pusty folder>
use ds1_randomizer::{bosses::*, enemies::ordinary, formats::*, game::*, msb, randomizer::*};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

const DIRS: [&str; 6] = ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script"];

fn copy_dir(from: &Path, to: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(to)?;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        if p.is_file() {
            std::fs::copy(&p, to.join(p.file_name().unwrap()))?;
        }
    }
    Ok(())
}

fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    DIRS.iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file())
        .map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap()))
        .collect()
}

fn parts(d: &[u8]) -> Vec<(String, String)> {
    let [models, _, _, parts] = msb::sections(d);
    parts
        .iter()
        .filter(|&&e| i32le(d, e + 4) == msb::PART_ENEMY)
        .map(|&e| (msb::entry_name(d, e), msb::entry_name(d, models[u32le(d, e + 12) as usize])))
        .collect()
}

fn ai_files(raw: &[u8]) -> anyhow::Result<std::collections::BTreeSet<String>> {
    let d = dcx_decompress(raw)?;
    Ok(bnd3_files(&d)?.iter().map(|f| f.name.rsplit('\\').next().unwrap().to_string()).collect())
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    for d in DIRS {
        copy_dir(&game.join(d), &work.join(d))?;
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
    let original = Params::load(&work.join(PARAM_PATH), &work)?;

    // Ograniczenia losowania dla wielu seedów i każdej kombinacji opcji.
    for i in 0..2000 {
        let s = Settings {
            seed: format!("s{i}"),
            easy_bosses: i % 2 == 0,
            size_limit: i % 3 != 0,
            all_bosses: i % 5 != 0,
            dlc_bosses: i % 7 != 0,
            ..Default::default()
        };
        let pairs = assign(&s)?;
        let arenas: std::collections::BTreeSet<_> = pairs.iter().map(|p| p.0).collect();
        let donors: std::collections::BTreeSet<_> = pairs.iter().map(|p| p.1).collect();
        let bad = arenas != donors
            || pairs.iter().any(|&(a, d)| {
                a == d
                    || (s.easy_bosses && BOSSES[a].early && !BOSSES[d].easy)
                    || (!s.dlc_bosses && (BOSSES[a].dlc() || BOSSES[d].dlc()))
                    || (!s.all_bosses && (BOSSES[a].risky || BOSSES[d].risky))
                    || (s.size_limit && BOSSES[a].name == "Capra Demon" && BOSSES[d].size > 1)
            });
        if bad {
            problems.push(format!("zły przydział dla s{i}"));
        }
    }

    for n in 0..24 {
        let s = Settings {
            seed: format!("boss-{n}"),
            game_dir: work.display().to_string(),
            items: n % 2 == 0,
            enemies: n % 3 == 0,
            enemies_everywhere: n % 9 != 6,
            bosses: true,
            scaling: n % 4 != 3,
            easy_bosses: n % 2 == 0,
            size_limit: n % 5 != 4,
            all_bosses: n % 6 != 5,
            dlc_bosses: n % 8 != 7,
            dlc_items: n % 8 != 6,
            dlc_enemies: n % 8 != 5,
            ..Default::default()
        };
        let out = generate(&s)?;
        anyhow::ensure!(out.files == generate(&s)?.files, "wynik niepowtarzalny");
        install(&work, &out)?;
        let now = snapshot(&work);

        let pairs = assign(&s)?;
        for &(arena, donor) in &pairs {
            let (entity, map, model) = (BOSSES[arena].entity, BOSSES[arena].map, BOSSES[donor].model);
            let rel = format!("map/MapStudio/{map}.msb");
            let d = &now[&rel];
            let boss = msb::enemies(d).into_iter().find(|e| e.entity == entity).unwrap();
            if boss.model != model {
                problems.push(format!("{n}: {map} ma {} zamiast {model}", boss.model));
            }
            let thinks = &original;
            if BOSSES[arena].name == "Seath the Scaleless" {
                let ev = dcx_decompress(&now["event/m17_00_00_00.emevd.dcx"])?;
                let u = |i: usize| u32le(&ev, i * 4) as usize;
                let e = (0..u(4)).map(|i| u(5) + i * 0x1C).find(|&e| i32le(&ev, e) == SEATH_CRYSTAL_EVENT).unwrap();
                let first = u(7) + u32le(&ev, e + 8) as usize;
                if (i32le(&ev, first), i32le(&ev, first + 4)) != (1000, 4) {
                    problems.push(format!("{n}: kryształ Seatha nadal robi zastępcę nieśmiertelnym"));
                }
            }
            if BOSSES[donor].name == "Gwyndolin" {
                let after = Params::load(&work.join(PARAM_PATH), &work)?;
                if after.get("NpcParam", boss.npc, "teamType")? != 1 {
                    problems.push(format!("{n}: Gwyndolin nadal przyjazny na {map}"));
                }
            }
            // Ze skalowaniem boss ma HP, obronę i mnożnik etapu gospodarza areny.
            if s.scaling {
                let host = msb::enemies(&before[&rel]).into_iter().find(|e| e.entity == entity).unwrap().npc;
                let mult = |p: &Params, row: i32| -> anyhow::Result<(Vec<i32>, f64, f64)> {
                    let fx: Vec<i32> = (0..8)
                        .filter_map(|i| p.get("NpcParam", row, &format!("spEffectID{i}")).ok())
                        .filter(|id| AREA_SCALING.contains(id))
                        .collect();
                    let hp = fx.iter().map(|&i| p.getf("SpEffectParam", i, "maxHpRate").unwrap_or(1.0)).product::<f64>();
                    let def = fx.iter().map(|&i| p.getf("SpEffectParam", i, "physicsDiffenceRate").unwrap_or(1.0)).product::<f64>();
                    Ok((fx, p.getf("NpcParam", row, "hp")? * hp, p.getf("NpcParam", row, "def_phys")? * def))
                };
                let after = Params::load(&work.join(PARAM_PATH), &work)?;
                let (want, got) = (mult(&original, host)?, mult(&after, boss.npc)?);
                if want != got {
                    problems.push(format!("{n}: {} na arenie {}: {got:?} zamiast {want:?}", BOSSES[donor].name, BOSSES[arena].name));
                }
                if n == 0 && (BOSSES[donor].name == "Black Dragon Kalameet" || arena == 0) {
                    println!("{} na {}: przed {:?}, po {got:?}", BOSSES[donor].name, BOSSES[arena].name, mult(&original, boss.npc)?);
                }
            }
            // Start na podłodze tam, gdzie oryginał zeskakiwał z góry.
            if let Some(at) = floor(d, BOSSES[arena].name) {
                let got = [0, 4, 8].map(|k| f32::from_bits(u32le(d, boss.entry + 0x14 + k)));
                if got != at {
                    problems.push(format!("{n}: {} nie stoi na podłodze: {got:?}", BOSSES[arena].name));
                }
            }
            if BOSSES[arena].name == "Asylum Demon" {
                let ev = dcx_decompress(&now["event/m18_01_00_00.emevd.dcx"])?;
                if msb::emevd_ints(&ev).contains(&1812305) {
                    problems.push(format!("{n}: Azyl nadal wysyła bossa na balkon"));
                }
            }
            // Imię na pasku HP (instrukcja 2003:11) musi być imieniem nowego bossa.
            let ev = dcx_decompress(&now[&format!("event/{map}.emevd.dcx")])?;
            let (count, at, args) = (u32le(&ev, 0x18) as usize, u32le(&ev, 0x1C) as usize, u32le(&ev, 0x44) as usize);
            let mut bars = 0;
            for i in 0..count {
                let o = at + i * 0x18;
                if i32le(&ev, o) != 2003 || i32le(&ev, o + 4) != 11 {
                    continue;
                }
                let x = args + i32le(&ev, o + 12) as usize;
                if i32le(&ev, x + 4) == entity {
                    bars += 1;
                    if u16le(&ev, x + 10) != BOSSES[donor].name_id() {
                        problems.push(format!("{n}: zła nazwa na pasku na {map}"));
                    }
                }
            }
            if bars == 0 {
                problems.push(format!("{n}: brak paska HP dla {entity} na {map}"));
            }
            let goal = thinks.get("NpcThinkParam", boss.think, "battleGoalID")?;
            let file = format!("{goal}_battle.lua");
            let has = |rel: &str| -> anyhow::Result<bool> {
                let d = dcx_decompress(&now[rel])?;
                Ok(bnd3_files(&d)?.iter().any(|f| f.name.ends_with(&file)))
            };
            if !has(&format!("script/{map}.luabnd.dcx"))? && !has("script/aiCommon.luabnd.dcx")? {
                problems.push(format!("{n}: brak AI {file} na {map}"));
            }
            // Cel AI musi być na liście luainfo mapy albo części wspólnej.
            let registered = |rel: &str| -> anyhow::Result<bool> {
                let d = dcx_decompress(&now[rel])?;
                Ok(bnd3_files(&d)?.iter().filter(|f| f.name.ends_with(".luainfo")).any(|f| {
                    let x = &d[f.offset..f.offset + f.size];
                    (0..u32le(x, 8) as usize).any(|i| i32le(x, 16 + i * 16) == goal)
                }))
            };
            if !registered(&format!("script/{map}.luabnd.dcx"))? && !registered("script/aiCommon.luabnd.dcx")? {
                problems.push(format!("{n}: cel {goal} niezarejestrowany na {map}"));
            }
        }
        // Przeniesieni wrogowie: model zgodny z parametrami i AI na miejscu.
        if s.enemies && s.enemies_everywhere {
            let common = ai_files(&now["script/aiCommon.luabnd.dcx"])?;
            let mut donors = std::collections::BTreeSet::new();
            let mut everywhere = std::collections::BTreeSet::new();
            for (rel, d) in before.iter().filter(|(r, _)| r.ends_with(".luabnd.dcx")) {
                let _ = rel;
                everywhere.extend(ai_files(d)?);
            }
            for (rel, d) in now.iter().filter(|(r, _)| r.ends_with(".msb") && !r.contains("m99")) {
                let map = rel.rsplit('/').next().unwrap().trim_end_matches(".msb");
                let Some(bundle) = now.get(&format!("script/{map}.luabnd.dcx")) else { continue };
                let here = ai_files(bundle)?;
                for e in ordinary(d, &original, &ds1_randomizer::enemies::scripted(&work, map)?) {
                    if original.get("NpcParam", e.npc, "isGhost")? != 0 && !map.starts_with("m16") {
                        problems.push(format!("{n}: duch {} poza New Londo ({map})", e.model));
                    }
                    donors.insert(e.model.clone());
                    for (field, suffix) in [("battleGoalID", "battle"), ("logicId", "logic")] {
                        let file = format!("{:06}_{suffix}.lua", original.get("NpcThinkParam", e.think, field)?);
                        if everywhere.contains(&file) && !here.contains(&file) && !common.contains(&file) {
                            problems.push(format!("{n}: {} na {map} bez AI {file}", e.model));
                        }
                    }
                }
            }
            println!("seed {n}: rodzajów wrogów w grze: {}", donors.len());
            // Początek gry: hollowy z Azylu muszą się zmieniać, a wróg z kluczem nie.
            let changed = |map: &str| {
                let rel = format!("map/MapStudio/{map}.msb");
                msb::enemies(&before[&rel]).iter().zip(msb::enemies(&now[&rel]).iter()).filter(|(a, b)| a.model == "c2500" && a.npc != b.npc).count()
            };
            let (asylum, firelink) = (changed("m18_01_00_00"), changed("m10_02_00_00"));
            println!("seed {n}: podmienieni hollowi w Azylu: {asylum}, w Firelink: {firelink}");
            if asylum == 0 {
                problems.push(format!("{n}: w Azylu nikt się nie zmienił"));
            }
            for (rel, d) in before.iter().filter(|(r, _)| r.ends_with(".msb") && !r.contains("m99")) {
                for (a, b) in msb::enemies(d).iter().zip(msb::enemies(&now[rel]).iter()) {
                    let unique = (1..=6).any(|i| {
                        let lot = original.get("NpcParam", a.npc, &format!("itemLotId_{i}")).unwrap_or(-1);
                        lot > 0 && original.get("ItemLotParam", lot, "getItemFlagId").is_ok_and(|f| f >= 0)
                    });
                    let boss = BOSSES.iter().any(|x| x.entity == a.entity);
                    if unique && !boss && a.npc != b.npc {
                        problems.push(format!("{n}: podmieniony wróg z unikalnym łupem {} na {rel}", a.name));
                    }
                }
            }
        }
        // Zwykli wrogowie: nikt większy niż ten, kto stał tu w oryginale.
        if s.enemies && s.size_limit {
            let vanilla = &original;
            let mut moved = 0;
            for (rel, d) in now.iter().filter(|(r, _)| r.ends_with(".msb") && !r.contains("m99")) {
                let old: BTreeMap<usize, (String, i32)> = msb::enemies(&before[rel]).into_iter().enumerate().map(|(i, e)| (i, (e.model, e.npc))).collect();
                for (i, e) in msb::enemies(d).into_iter().enumerate() {
                    if BOSSES.iter().any(|b| b.entity == e.entity) || e.npc == old[&i].1 {
                        continue;
                    }
                    moved += 1;
                    if !fits(body(vanilla, e.npc)?, body(vanilla, old[&i].1)?) {
                        problems.push(format!("{n}: za duży {} w miejscu {} na {rel}", e.model, old[&i].0));
                    }
                }
            }
            println!("seed {n}: przestawionych wrogów z limitem rozmiaru: {moved}");
        }
        // Na mapach bez wrogów w losowaniu zmieniają się tylko bossowie.
        if !s.enemies {
            for (rel, d) in now.iter().filter(|(r, _)| r.ends_with(".msb")) {
                let (x, y) = (parts(&before[rel]), parts(d));
                let changed = x.iter().zip(&y).filter(|(p, q)| p != q).count();
                if x.len() != y.len() || changed > 8 {
                    problems.push(format!("{n}: {rel} zmienionych części: {changed}"));
                }
                if msb::sections(&before[rel])[3].len() != msb::sections(d)[3].len() {
                    problems.push(format!("{n}: {rel} inna liczba części"));
                }
            }
        }
        if n == 0 {
            println!("{}", out.bosses.join("\n"));
            let changed: Vec<_> = now.iter().filter(|(r, d)| before[*r] != **d).map(|(r, _)| r.as_str()).collect();
            println!("zmienione pliki: {changed:?}");
            let p = Params::load(&work.join(PARAM_PATH), &work)?;
            for r in [225000, 537000, 522000] {
                println!("NPC {r}: hp={}", p.get("NpcParam", r, "hp")?);
            }
        }
        restore(&work)?;
        if snapshot(&work) != before {
            problems.push(format!("{n}: przywracanie nie odtworzyło oryginału"));
        }
    }
    // Kto jeszcze używa parametrów bossów.
    let ids = [223200, 225000, 224000, 528000, 521000, 223100, 223000, 347100, 410000, 450000, 537000];
    for (rel, d) in before.iter().filter(|(r, _)| r.ends_with(".msb") && !r.contains("m99")) {
        for e in msb::enemies(d) {
            if ids.contains(&e.npc) && !(1000000..2000000).contains(&e.entity) {
                println!("współdzielone: {} {} w {rel}", e.npc, e.name);
            }
        }
    }
    println!("problemy: {}", problems.len());
    for p in problems.iter().take(30) {
        println!("  {p}");
    }
    Ok(())
}
