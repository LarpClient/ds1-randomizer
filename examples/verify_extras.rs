//! Czarna lista i efekty na kopii plików gry: verify_extras <gra> <pusty folder>
use ds1_randomizer::{bosses::BOSSES, enemies::ordinary, formats::*, game::*, msb, randomizer::*};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const DIRS: [&str; 7] = ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script", "sfx"];

fn snapshot(root: &Path) -> BTreeMap<String, Vec<u8>> {
    DIRS.iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && !p.to_string_lossy().contains("CommonEffects"))
        .map(|p| (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), std::fs::read(&p).unwrap()))
        .collect()
}

fn names_in(raw: &[u8]) -> anyhow::Result<Vec<String>> {
    let d = dcx_decompress(raw)?;
    Ok(bnd3_files(&d)?.iter().map(|f| f.name.rsplit('\\').next().unwrap().to_string()).collect())
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    // Oryginały: z kopii zapasowej, jeśli gra jest teraz zrandomizowana.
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
    let vanilla = Params::load(&work.join(PARAM_PATH), &work)?;
    let weapons = weapon_list(&Names::load(&work)?);
    let mut problems = Vec::new();

    for n in 0..8 {
        let mut s = Settings {
            seed: format!("ban-{n}"),
            game_dir: work.display().to_string(),
            enemies: true,
            bosses: true,
            drops: true,
            size_limit: n % 2 == 0,
            enemies_everywhere: n % 4 != 3,
            easy_bosses: n % 3 != 0,
            all_bosses: n % 5 != 4,
            fog: n % 2 == 0,
            random_start: n % 2 == 1 || n == 0,
            ..Default::default()
        };
        s.banned_bosses = ["Manus", "Black Dragon Kalameet", "Capra Demon", "Gravelord Nito"].map(String::from).into();
        if n == 5 {
            // Skrajność: żadnego łatwego bossa do wyboru na początek.
            s.banned_bosses.extend(["Asylum Demon", "Taurus Demon"].map(String::from));
        }
        s.banned_enemies = ["c2500", "c3300", "c3340", "c2900"].map(String::from).into();
        s.banned_weapons = weapons.iter().map(|w| w.0).filter(|w| (w / 1000 + n) % 3 == 0).collect();

        let out = generate(&s)?;
        anyhow::ensure!(out.files == generate(&s)?.files, "wynik niepowtarzalny");
        install(&work, &out)?;
        let now = snapshot(&work);
        let p = Params::load(&work.join(PARAM_PATH), &work)?;

        // Każdy nowy cel przeniesienia (2003:14) ma na mapie zdarzenie SpawnPoint (typ 8).
        let mut warps = 0;
        for (rel, d) in now.iter().filter(|(r, d)| r.ends_with(".emevd.dcx") && before[*r] != **d) {
            let targets = |raw: &[u8]| -> anyhow::Result<BTreeSet<(u8, u8, i32)>> {
                Ok(msb::event_instances(&dcx_decompress(raw)?)
                    .iter()
                    .flatten()
                    .filter(|x| (x.0, x.1) == (2003, 14) && x.2.len() >= 8)
                    .map(|x| (x.2[0], x.2[1], i32le(&x.2, 4)))
                    .collect())
            };
            let old = targets(&before[rel])?;
            for &(area, block, id) in targets(d)?.difference(&old) {
                warps += 1;
                let map = format!("map/MapStudio/m{area:02}_{block:02}_00_00.msb");
                if !now.get(&map).is_some_and(|m| msb::spawn_events(m).iter().any(|s| s.0 == id)) {
                    problems.push(format!("{n}: {rel}: brak punktu odrodzenia {id} w {map}"));
                }
            }
        }
        if (s.fog || s.random_start) && warps == 0 {
            problems.push(format!("{n}: brak przeniesień"));
        }
        // Zakazani bossowie nie stoją na żadnej arenie.
        for arena in &BOSSES {
            let rel = format!("map/MapStudio/{}.msb", arena.map);
            let model = msb::enemies(&now[&rel]).into_iter().find(|e| e.entity == arena.entity).unwrap().model;
            if BOSSES.iter().any(|b| b.model == model && s.banned_bosses.contains(b.name)) {
                problems.push(format!("{n}: zakazany {model} na arenie {}", arena.name));
            }
        }
        // Zakazani wrogowie nie zostali w żadnym zwykłym miejscu.
        let mut left = 0;
        for (rel, d) in now.iter().filter(|(r, _)| r.ends_with(".msb") && !r.contains("m99")) {
            for (old, new) in msb::enemies(&before[rel]).iter().zip(msb::enemies(d).iter()) {
                let map = rel.rsplit('/').next().unwrap().trim_end_matches(".msb");
                let keep = ds1_randomizer::enemies::scripted(&work, map)?;
                let was_ordinary = ordinary(&before[rel], &vanilla, &keep).iter().any(|e| e.name == old.name);
                if was_ordinary && s.banned_enemies.contains(&new.model) {
                    left += 1;
                }
            }
        }
        // Gdy gra się tylko w obrębie mapy, mapa z samym zakazanym rodzajem nie ma zamiennika.
        if left > 0 && s.enemies_everywhere {
            problems.push(format!("{n}: zostało {left} zakazanych wrogów"));
        }
        // Zakazanych broni nie ma w łupach, sklepach ani na klasach.
        // Pyromancy Flame jest jedyny w swoim rodzaju: nie ma czym go zastąpić.
        let banned = |id: i32| id > 0 && id / 10000 != 133 && s.banned_weapons.contains(&(id - id % 1000));
        for row in p.rows("ItemLotParam")? {
            if (1810100..=1810330).contains(&row) {
                continue;
            }
            for slot in 1..=8 {
                if p.get("ItemLotParam", row, &format!("lotItemCategory0{slot}"))? == 0
                    && banned(p.get("ItemLotParam", row, &format!("lotItemId0{slot}"))?)
                {
                    problems.push(format!("{n}: zakazana broń w locie {row}"));
                }
            }
        }
        for row in p.rows("ShopLineupParam")? {
            if p.get("ShopLineupParam", row, "equipType")? == 0 && banned(p.get("ShopLineupParam", row, "equipId")?) {
                problems.push(format!("{n}: zakazana broń w sklepie {row}"));
            }
        }
        for row in 3000..3010 {
            for f in ["equip_Wep_Right", "equip_Subwep_Right", "equip_Wep_Left"] {
                if banned(p.get("CharaInitParam", row, f)?) {
                    problems.push(format!("{n}: zakazana broń na klasie {row}"));
                }
            }
        }
        // Spoiler i szukajka nie mogą pokazywać zakazanych broni.
        let banned_names: BTreeSet<&str> =
            weapons.iter().filter(|w| s.banned_weapons.contains(&w.0)).map(|w| w.1.as_str()).collect();
        if let Some(h) = out.hints.iter().find(|h| banned_names.contains(h.item.as_str())) {
            problems.push(format!("{n}: szukajka pokazuje zakazaną broń {}", h.item));
        }
        for line in out.spoiler.lines().filter(|l| l.starts_with('[')) {
            if line.rsplit(" -> ").next().is_some_and(|item| banned_names.contains(item)) {
                problems.push(format!("{n}: spoiler pokazuje zakazaną broń: {line}"));
            }
        }
        // Efekty: paczka mapy z nowym bossem ma jego pliki i nie straciła swoich.
        let mut added = 0;
        for (rel, d) in now.iter().filter(|(r, d)| r.starts_with("sfx/") && before[*r] != **d) {
            let (old, new) = (names_in(&before[rel])?, names_in(d)?);
            let set: BTreeSet<&String> = new.iter().collect();
            if set.len() != new.len() {
                problems.push(format!("{n}: podwójne pliki w {rel}"));
            }
            if old.iter().any(|f| !set.contains(f)) {
                problems.push(format!("{n}: zginęły pliki z {rel}"));
            }
            added += new.len() - old.len();
        }
        if added == 0 || out.hints.is_empty() {
            problems.push(format!("{n}: efektów {added}, podpowiedzi {}", out.hints.len()));
        }
        let grown: usize = now.iter().filter(|(r, _)| r.starts_with("sfx/")).map(|(r, d)| d.len().saturating_sub(before[r].len())).sum();
        let biggest = now
            .iter()
            .filter(|(r, d)| r.starts_with("sfx/") && before[*r] != **d)
            .map(|(r, d)| Ok((dcx_decompress(d)?.len() - dcx_decompress(&before[r])?.len(), r.clone())))
            .collect::<anyhow::Result<Vec<_>>>()?
            .into_iter()
            .max()
            .unwrap_or_default();
        println!("seed {n}: efektów {added}, razem +{} KB, najwięcej na jednej mapie +{} KB ({})", grown / 1024, biggest.0 / 1024, biggest.1);
        restore(&work)?;
        if snapshot(&work) != before {
            problems.push(format!("{n}: przywracanie nie odtworzyło oryginału"));
        }
    }
    // Klasy bez filtra statystyk, wiele seedów: broń da się strzelać, czar mieści się w slocie.
    for n in 0..60 {
        let s = Settings {
            seed: format!("cls-{n}"),
            game_dir: work.display().to_string(),
            class_usable: false,
            ..Default::default()
        };
        install(&work, &generate(&s)?)?;
        let p = Params::load(&work.join(PARAM_PATH), &work)?;
        for row in 3000..3010 {
            if p.get("CharaInitParam", row, "equip_Subwep_Right")? == 1203000 {
                problems.push(format!("cls-{n}: klasa {row} z łukiem na wielkie strzały"));
            }
            let spell = p.get("CharaInitParam", row, "equip_Spell_01")?;
            if spell > 0 && p.get("Magic", spell, "slotLength")? > 1 {
                problems.push(format!("cls-{n}: klasa {row} z czarem {spell} na dwa sloty"));
            }
        }
        // Loty bez prawdziwego źródła zostają nietknięte.
        for row in [1210100, 1210150, 1210200, 1210410] {
            if p.get("ItemLotParam", row, "lotItemId01")? != vanilla.get("ItemLotParam", row, "lotItemId01")? {
                problems.push(format!("cls-{n}: zmieniony martwy lot {row}"));
            }
        }
        // Nagrody za bossów nadal biorą udział w losowaniu.
        if n == 0 {
            let moved = (2500..=2710)
                .filter(|&r| {
                    let a = vanilla.get("ItemLotParam", r, "lotItemId01");
                    let b = p.get("ItemLotParam", r, "lotItemId01");
                    matches!((a, b), (Ok(a), Ok(b)) if a != b)
                })
                .count();
            println!("nagrody za bossów podmienione: {moved}");
        }
        restore(&work)?;
    }
    println!("problemy: {}", problems.len());
    for p in problems.iter().take(30) {
        println!("  {p}");
    }
    Ok(())
}
