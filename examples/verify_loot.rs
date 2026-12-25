//! Losowe sklepy, dusze bossów i dropy na wielu seedach: verify_loot <gra>
use ds1_randomizer::{game::*, randomizer::*};
use std::collections::BTreeMap;
use std::path::PathBuf;

type Shop = BTreeMap<i32, (i32, i32, i32)>;

fn shop(p: &Params) -> Shop {
    const S: &str = "ShopLineupParam";
    let g = |r, f| p.get(S, r, f).unwrap();
    p.rows(S).unwrap().into_iter().map(|r| (r, (g(r, "equipType"), g(r, "equipId"), g(r, "value")))).collect()
}

fn souls(p: &Params) -> BTreeMap<i32, i32> {
    p.rows("EquipMtrlSetParam")
        .unwrap()
        .into_iter()
        .map(|r| (r, p.get("EquipMtrlSetParam", r, "materialId01").unwrap()))
        .filter(|x| (700..=711).contains(&x.1))
        .collect()
}

fn main() -> anyhow::Result<()> {
    let game = PathBuf::from(std::env::args().nth(1).expect("folder gry"));
    let backup = game.join(BACKUP_DIR).join(PARAM_PATH);
    let before = Params::load(&if backup.exists() { backup } else { game.join(PARAM_PATH) }, &game)?;

    let mut problems = 0;
    let mut check = |ok: bool, what: String| {
        if !ok {
            problems += 1;
            println!("BŁĄD: {what}");
        }
    };
    for seed in 0..25 {
        let s = Settings {
            seed: seed.to_string(),
            game_dir: game.display().to_string(),
            drops: true,
            shop_random: true,
            soul_trade: true,
            dlc_items: seed % 5 != 0,
            ..Settings::default()
        };
        let out = generate(&s)?;
        let data = &out.files.iter().find(|f| f.0 == std::path::Path::new(PARAM_PATH)).expect("parametry").1;
        let tmp = std::env::temp_dir().join(format!("verify-loot-{seed}.dcx"));
        std::fs::write(&tmp, data)?;
        let after = Params::load(&tmp, &game)?;
        std::fs::remove_file(&tmp)?;

        let (old, new) = (shop(&before), shop(&after));
        for (r, &(kind, id, price)) in &new {
            let o = old[r];
            let keep = (o.0 == 0 && o.1 >= 2_000_000) || o.0 > 3 || (o.0 == 3 && ([280, 330, 1000, 1010, 1020, 1130].contains(&o.1) || (2000..6000).contains(&o.1)));
            check(!keep || (kind, id, price) == o, format!("seed {seed}: wiersz {r} miał zostać ({o:?} -> {kind} {id} {price})"));
            if (kind, id, price) == o {
                continue;
            }
            let table = match kind {
                0 => "EquipParamWeapon",
                1 => "EquipParamProtector",
                2 => "EquipParamAccessory",
                _ => "EquipParamGoods",
            };
            check(after.tables[table].rows.contains_key(&id), format!("seed {seed}: sklep {r} sprzedaje nieistniejące {kind}/{id}"));
            check(price > 0, format!("seed {seed}: sklep {r} cena {price}"));
        }
        let arrows = new.values().filter(|x| x.0 == 0 && x.1 >= 2_000_000).count();
        check(arrows > 0 && new.values().any(|x| x.0 == 3 && x.1 == 280), format!("seed {seed}: brak strzał albo naprawy"));

        let (a, b) = (souls(&before), souls(&after));
        let sorted = |m: &BTreeMap<i32, i32>| {
            let mut v: Vec<i32> = m.values().copied().collect();
            v.sort();
            v
        };
        check(a.keys().eq(b.keys()) && sorted(&a) == sorted(&b), format!("seed {seed}: dusze się zgubiły"));
        let moved = a.iter().filter(|(r, v)| b[r] != **v).count();
        check(moved >= 9, format!("seed {seed}: przeniesione tylko {moved} dusz"));
        check(!s.dlc_items == a.iter().filter(|x| *x.1 >= 709).all(|(r, v)| b[r] == *v), format!("seed {seed}: DLC w duszach"));
        check(out.drop_table.len() > 20, format!("seed {seed}: tabelka ma {} wrogów", out.drop_table.len()));
        check(!out.souls.is_empty(), format!("seed {seed}: pusta lista dusz"));

        if seed == 1 {
            println!("{}\n", out.souls.join("\n"));
            for (e, items) in out.drop_table.iter().take(8) {
                println!("{e}: {}", items.join(", "));
            }
            println!("{} rodzajów wrogów, {}", out.drop_table.len(), out.summary.join("; "));
            let again = generate(&s)?;
            check(again.spoiler == out.spoiler, "ten sam seed daje inny wynik".into());

        }
    }

    println!("problemy: {problems}");
    Ok(())
}
