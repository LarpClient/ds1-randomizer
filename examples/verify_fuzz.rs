//! Losowe kombinacje wszystkich opcji na kopii gry:
//! verify_fuzz <gra> <pusty folder> <ile pełnych prób> [od której]

use ds1_randomizer::{bosses::*, enemies, formats::*, game::*, msb, randomizer::*};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

const DIRS: [&str; 7] = ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script", "sfx"];

fn snapshot(root: &Path) -> BTreeMap<String, u64> {
    use std::hash::{DefaultHasher, Hash, Hasher};
    DIRS.iter()
        .flat_map(|d| std::fs::read_dir(root.join(d)).unwrap())
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_file() && !p.to_string_lossy().contains("CommonEffects"))
        .map(|p| {
            let mut h = DefaultHasher::new();
            std::fs::read(&p).unwrap().hash(&mut h);
            (p.strip_prefix(root).unwrap().to_string_lossy().replace('\\', "/"), h.finish())
        })
        .collect()
}

/// Losowe ustawienia; co któraś próba ma też długą czarną listę.
fn random_settings(n: usize, weapons: &[(i32, String)], game: &str) -> Settings {
    let mut r = Rng::new(&n.to_string(), "fuzz");
    let mut coin = || r.below(2) == 0;
    let mut s = Settings {
        seed: format!("fuzz-{n}"),
        game_dir: game.to_string(),
        items: coin(),
        loot: coin(),
        drops: coin(),
        shops: coin(),
        upgraded: coin(),
        classes: coin(),
        class_armor: coin(),
        class_spells: coin(),
        class_usable: coin(),
        gifts: coin(),
        enemies: coin(),
        enemies_everywhere: coin(),
        size_limit: coin(),
        bosses: coin(),
        scaling: coin(),
        easy_bosses: coin(),
        all_bosses: coin(),
        dlc_items: coin(),
        dlc_enemies: coin(),
        dlc_bosses: coin(),
        fog: coin(),
        fog_safety: coin(),
        no_requirements: coin(),
        weightless: coin(),
        unbreakable: coin(),
        cheap_upgrades: coin(),
        fix_effects: coin(),
        ..Default::default()
    };
    let mut r = Rng::new(&n.to_string(), "fuzz2");
    s.keys = [KeyMode::Off, KeyMode::AmongKeys, KeyMode::Anywhere][r.below(3)];
    s.upgrade_chance = 5 + r.below(96) as u32;
    s.upgrade_max = 1 + r.below(15) as u32;
    s.souls_mult = [1, 2, 3, 5, 10][r.below(5)];
    if n % 3 == 0 {
        s.banned_bosses = BOSSES.iter().filter(|_| r.below(3) == 0).map(|b| b.name.to_string()).collect();
        s.banned_enemies = enemies::NAMES.iter().filter(|_| r.below(3) == 0).map(|e| e.0.to_string()).collect();
        s.banned_weapons = weapons.iter().filter(|_| r.below(3) == 0).map(|w| w.0).collect();
    }
    // Coś musi być włączone.
    if !(s.items || s.enemies || s.bosses || s.fog) {
        s.items = true;
    }
    s
}

/// Sprawdza, że gra po instalacji ma spójne pliki. Zwraca listę problemów.
fn validate(work: &Path, changed: &[&String], vanilla: &Params) -> anyhow::Result<Vec<String>> {
    let mut bad = Vec::new();
    let p = Params::load(&work.join(PARAM_PATH), work)?;
    for rel in changed {
        let raw = std::fs::read(work.join(rel))?;
        if rel.ends_with(".msb") {
            let [models, _, _, parts] = msb::sections(&raw);
            let mut names = BTreeSet::new();
            for &e in &parts {
                if i32le(&raw, e + 4) == msb::PART_ENEMY {
                    if u32le(&raw, e + 12) as usize >= models.len() {
                        bad.push(format!("{rel}: model poza listą"));
                        continue;
                    }
                    if !names.insert(msb::entry_name(&raw, e)) {
                        bad.push(format!("{rel}: podwójna nazwa części"));
                    }
                }
            }
            for e in msb::enemies(&raw) {
                if e.npc > 0 && !p.table("NpcParam")?.rows.contains_key(&e.npc) && vanilla.table("NpcParam")?.rows.contains_key(&e.npc) {
                    bad.push(format!("{rel}: brak NpcParam {}", e.npc));
                }
            }
        } else if rel.ends_with(".emevd.dcx") {
            let d = dcx_decompress(&raw)?;
            let u = |i: usize| u32le(&d, i * 4) as usize;
            if u(3) != d.len() {
                bad.push(format!("{rel}: zły rozmiar w nagłówku"));
            }
            let mut ids = BTreeSet::new();
            for i in 0..u(4) {
                let e = u(5) + i * 0x1C;
                if !ids.insert(i32le(&d, e)) {
                    bad.push(format!("{rel}: dwa zdarzenia {}", i32le(&d, e)));
                }
                for k in 0..u32le(&d, e + 4) as usize {
                    let x = u(7) + u32le(&d, e + 8) as usize + k * 0x18;
                    let len = u32le(&d, x + 8) as usize;
                    if x + 0x18 > d.len() || (len > 0 && u(17) + u32le(&d, x + 12) as usize + len > d.len()) {
                        bad.push(format!("{rel}: instrukcja poza plikiem"));
                    }
                }
            }
        } else if rel.ends_with("bnd.dcx") && !rel.starts_with("param") {
            let d = dcx_decompress(&raw)?;
            let files = bnd3_files(&d)?;
            let ids: BTreeSet<i32> = files.iter().map(|f| f.id).collect();
            if ids.len() != files.len() {
                bad.push(format!("{rel}: powtórzone numery plików"));
            }
            if files.iter().any(|f| f.offset + f.size > d.len()) {
                bad.push(format!("{rel}: plik poza paczką"));
            }
        }
    }
    Ok(bad)
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    let runs: usize = a[2].parse()?;
    let from: usize = a.get(3).map_or(Ok(0), |x| x.parse())?;
    let backup = game.join(BACKUP_DIR);
    for d in DIRS {
        std::fs::create_dir_all(work.join(d))?;
        for source in [game.join(d), backup.join(d)] {
            for e in std::fs::read_dir(source).into_iter().flatten() {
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
    let dir = work.display().to_string();
    let mut problems: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    let mut note = |what: String, n: usize| problems.entry(what).or_default().push(n);

    // Samo losowanie bossów, tysiące kombinacji (bez plików).
    let mut assigned = 0;
    for n in 0..20_000 {
        let s = random_settings(n, &weapons, &dir);
        match assign(&s) {
            Ok(pairs) => {
                assigned += 1;
                if pairs.iter().any(|&(x, d)| x == d || s.banned_bosses.contains(BOSSES[d].name)) {
                    note("zakazany albo niezmieniony boss".into(), n);
                }
            }
            Err(e) => note(format!("assign: {e}"), n),
        }
    }
    println!("losowania bossów: {assigned}/20000");
    let mut kept = 0;

    for n in from..from + runs {
        let s = random_settings(n, &weapons, &dir);
        let out = match std::panic::catch_unwind(|| generate(&s)) {
            Ok(Ok(out)) => out,
            Ok(Err(e)) => {
                note(format!("błąd: {e:#}"), n);
                continue;
            }
            Err(_) => {
                note("panika".into(), n);
                continue;
            }
        };
        install(&work, &out)?;
        let now = snapshot(&work);
        let changed: Vec<&String> = now.keys().filter(|k| before[*k] != now[*k]).collect();
        for bad in validate(&work, &changed, &vanilla)? {
            note(bad, n);
        }
        // Broken Pendant (wejście do DLC) zostaje u golema.
        let p = Params::load(&work.join(PARAM_PATH), &work)?;
        if p.get("ItemLotParam", 27100200, "lotItemId01")? != 2520 {
            note("Broken Pendant przeniesiony".into(), n);
        }
        // Wrogowie, których skrypt budzi ich własną animacją, zostają sobą.
        for rel in changed.iter().filter(|r| r.ends_with(".msb") && !r.contains("m99")) {
            let map = rel.rsplit('/').next().unwrap().trim_end_matches(".msb");
            let keep = enemies::scripted(&work, map)?;
            let now_parts = msb::enemies(&std::fs::read(work.join(rel))?);
            // Oryginał leży w kopii zapasowej.
            let old_parts = msb::enemies(&std::fs::read(work.join(BACKUP_DIR).join(rel))?);
            for old in old_parts.iter().filter(|e| keep.contains(&e.entity) && BOSSES.iter().all(|b| b.entity != e.entity)) {
                if now_parts.iter().any(|x| x.name == old.name && (x.npc != old.npc || x.model != old.model)) {
                    note(format!("{map}: podmieniony wróg ze skryptem {} ({})", old.name, old.model), n);
                }
            }
            kept += old_parts.iter().filter(|e| keep.contains(&e.entity)).count();
        }
        // Losowanie na tej samej, już zrandomizowanej grze daje to samo.
        if n % 10 == 0 && generate(&s)?.files != out.files {
            note("inny wynik przy powtórce".into(), n);
        }
        restore(&work)?;
        if snapshot(&work) != before {
            note("przywracanie nie odtworzyło oryginału".into(), n);
        }
    }
    println!("sprawdzonych wrogów ze skryptami: {kept}");
    println!("pełne próby {from}..{}: rodzajów problemów {}", from + runs, problems.len());
    for (what, who) in problems.iter().take(20) {
        println!("  {what} (×{}, np. {:?})", who.len(), &who[..who.len().min(4)]);
    }
    Ok(())
}
