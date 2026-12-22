//! Podgląd plików gry: dump <katalog gry> [param [wiersze...]] | msg
use ds1_randomizer::{formats::*, game::*};
use std::path::PathBuf;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let game = PathBuf::from(&a[0]);
    if a.get(1).map(String::as_str) == Some("msg") {
        let bnd = dcx_decompress(&std::fs::read(game.join("msg/ENGLISH/item.msgbnd.dcx"))?)?;
        for f in bnd3_files(&bnd)? {
            let m = parse_fmg(&bnd[f.offset..f.offset + f.size]);
            println!("{} {} {} {:?}", f.id, f.name, m.len(), m.values().take(3).collect::<Vec<_>>());
        }
        return Ok(());
    }
    let p = Params::load(&game.join(PARAM_PATH), &game)?;
    let Some(name) = a.get(1) else {
        let mut n: Vec<_> = p.tables.iter().map(|(k, v)| format!("{k}({})", v.rows.len())).collect();
        n.sort();
        println!("{}", n.join(" "));
        return Ok(());
    };
    let t = p.table(name)?;
    if a.len() == 2 {
        println!("{}", t.def.order.join(" "));
        println!("{:?}", t.rows.keys().collect::<Vec<_>>());
        return Ok(());
    }
    for r in &a[2..] {
        let r: i32 = r.parse()?;
        let vals: Vec<String> = t
            .def
            .order
            .iter()
            .filter_map(|f| t.get(&p.data, r, f).ok().map(|v| format!("{f}={v}")))
            .collect();
        println!("{r}: {}", vals.join(" "));
    }
    Ok(())
}
