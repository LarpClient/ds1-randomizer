//! Test na kopii plików gry: losuje, instaluje, sprawdza i przywraca.
//! verify <gra> <pusty folder roboczy>
use ds1_randomizer::{formats::*, game::*, msb, randomizer::*};
use std::path::{Path, PathBuf};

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

fn snapshot(root: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for d in ["param/GameParam", "map/MapStudio"] {
        for e in std::fs::read_dir(root.join(d)).unwrap() {
            let p = e.unwrap().path();
            out.push((p.display().to_string(), std::fs::read(&p).unwrap()));
        }
    }
    out.sort();
    out
}

fn count_items(p: &Params) -> anyhow::Result<std::collections::BTreeMap<(i32, i32), i32>> {
    let mut m = std::collections::BTreeMap::new();
    for r in p.rows("ItemLotParam")? {
        if (1810100..=1810330).contains(&r) {
            continue;
        }
        for i in 1..=8 {
            let id = p.get("ItemLotParam", r, &format!("lotItemId0{i}"))?;
            let cat = p.get("ItemLotParam", r, &format!("lotItemCategory0{i}"))?;
            if id > 0 {
                *m.entry((cat, id)).or_default() += 1;
            }
        }
    }
    Ok(m)
}

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let (game, work) = (PathBuf::from(&a[0]), PathBuf::from(&a[1]));
    for d in ["param/GameParam", "paramdef", "msg/ENGLISH", "map/MapStudio", "event", "script"] {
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
    let vanilla = Params::load(&work.join(PARAM_PATH), &work)?;

    let mut s = Settings { seed: "test-1".into(), game_dir: work.display().to_string(), ..Default::default() };
    s.keys = KeyMode::Anywhere;
    s.drops = true;
    s.enemies = true;
    s.no_requirements = true;
    s.weightless = true;
    s.unbreakable = true;
    s.cheap_upgrades = true;
    s.souls_mult = 3;

    let out = generate(&s)?;
    let again = generate(&s)?;
    println!("deterministyczne: {}", out.files == again.files);
    println!("{}", out.summary.join("\n"));
    install(&work, &out)?;
    println!("po instalacji z kopii daje to samo: {}", generate(&s)?.files == out.files);

    let p = Params::load(&work.join(PARAM_PATH), &work)?;
    println!("wiersze parametrów: {}", p.tables.len());
    println!("waga Longswordu: {}", p.getf("EquipParamWeapon", 201000, "weight")?);
    println!("durability: {}", p.get("EquipParamWeapon", 201000, "durability")?);
    for r in 3000..3010 {
        print!("{r}: {} | ", p.get("CharaInitParam", r, "equip_Wep_Right")?);
    }
    println!();
    // Bez ulepszeń liczba sztuk każdego przedmiotu poza klasami musi się zgadzać.
    s.upgraded = false;
    let plain = generate(&s)?;
    install(&work, &plain)?;
    let p = Params::load(&work.join(PARAM_PATH), &work)?;
    let (x, y) = (count_items(&vanilla)?, count_items(&p)?);
    let diff: Vec<_> = x.keys().chain(y.keys()).filter(|k| x.get(k) != y.get(k)).collect();
    println!("różnice w liczbie przedmiotów: {}", diff.len());
    let n = Names::load(&work)?;
    for k in diff.iter().collect::<std::collections::BTreeSet<_>>() {
        let m = match k.0 { 0 => &n.weapon, 0x10000000 => &n.protector, 0x20000000 => &n.accessory, _ => &n.goods };
        let mut flags = Vec::new();
        for r in vanilla.rows("ItemLotParam")? {
            if vanilla.get("ItemLotParam", r, "lotItemId01")? == k.1 && vanilla.get("ItemLotParam", r, "lotItemCategory01")? == k.0 {
                flags.push((r, vanilla.get("ItemLotParam", r, "getItemFlagId")?));
            }
        }
        println!("  {:?}: {:?} -> {:?} {:?}", m.get(&k.1), x.get(k), y.get(k), flags.iter().take(6).collect::<Vec<_>>());
    }
    for f in std::fs::read_dir(work.join("map/MapStudio"))? {
        let d = std::fs::read(f?.path())?;
        let _ = msb::enemies(&d);
    }
    let dcx = std::fs::read(work.join(PARAM_PATH))?;
    println!("rozmiar paramów po rozpakowaniu: {}", dcx_decompress(&dcx)?.len() == vanilla.data.len());
    print!("{}", out.spoiler.lines().filter(|l| l.contains("Key") || l.contains("Covenant of Artorias") || l.contains("Orange Charred")).collect::<Vec<_>>().join("\n"));
    println!();
    restore(&work)?;
    // Broń każdej klasy musi leżeć w Azylu; kilka seedów i oba tryby kluczy.
    let mut missing = 0;
    for i in 0..25 {
        let s = Settings { seed: format!("k{i}"), game_dir: s.game_dir.clone(), keys: KeyMode::AmongKeys, ..Default::default() };
        let o = generate(&s)?;
        install(&work, &o)?;
        let p = Params::load(&work.join(PARAM_PATH), &work)?;
        let lots: Vec<i32> = (1810100..=1810330).filter_map(|r| p.get("ItemLotParam", r, "lotItemId01").ok()).collect();
        for r in 3000..3010 {
            missing += !lots.contains(&p.get("CharaInitParam", r, "equip_Wep_Right")?) as i32;
        }
        if i == 0 {
            println!("{}", o.summary.join(" | "));
            for (c, l) in &o.classes { println!("{c}: {}", l.join(", ")); }
            println!("gifty: {}", o.gifts.join(", "));
        }
        restore(&work)?;
    }
    println!("brakujące bronie klas w Azylu: {missing}");
    println!("przywrócone pliki: {}", restore(&work)?);
    println!("identyczne z oryginałem: {}", snapshot(&work) == before);
    Ok(())
}



