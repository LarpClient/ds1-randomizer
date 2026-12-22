//! Dostęp do plików gry: parametry i nazwy przedmiotów.

use crate::formats::*;
use anyhow::{Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

pub const PARAM_PATH: &str = "param/GameParam/GameParam.parambnd.dcx";
pub const PARAMDEF_PATH: &str = "paramdef/paramdef.paramdefbnd.dcx";

pub struct Params {
    pub dcx: Vec<u8>,
    pub data: Vec<u8>,
    pub tables: HashMap<String, Param>,
}

impl Params {
    /// `source` to plik GameParam (oryginał), `game` to katalog gry.
    pub fn load(source: &Path, game: &Path) -> Result<Params> {
        let def_raw = std::fs::read(game.join(PARAMDEF_PATH)).context("nie mogę odczytać paramdef")?;
        let def_bnd = dcx_decompress(&def_raw)?;
        let mut defs = HashMap::new();
        for f in bnd3_files(&def_bnd)? {
            let (ptype, def) = parse_paramdef(&def_bnd[f.offset..f.offset + f.size])?;
            defs.insert(ptype, def);
        }
        let dcx = std::fs::read(source).with_context(|| format!("nie mogę odczytać {}", source.display()))?;
        let data = dcx_decompress(&dcx)?;
        let mut tables = HashMap::new();
        for f in bnd3_files(&data)? {
            let ptype = cstr(&data[f.offset..f.offset + f.size], 0x0C);
            // Kilka parametrów dzieli jedną definicję, więc oddajemy ją po użyciu.
            if let Some(p) = Param::parse(&data, &f, &mut defs)? {
                let name = f.stem().to_string();
                defs.insert(ptype, Paramdef { fields: p.def.fields.clone(), order: p.def.order.clone(), row_size: p.def.row_size });
                tables.insert(name, p);
            }
        }
        Ok(Params { dcx, data, tables })
    }

    pub fn table(&self, name: &str) -> Result<&Param> {
        self.tables.get(name).with_context(|| format!("brak parametru {name}"))
    }

    pub fn get(&self, table: &str, row: i32, field: &str) -> Result<i32> {
        self.table(table)?.int(&self.data, row, field)
    }

    pub fn getf(&self, table: &str, row: i32, field: &str) -> Result<f64> {
        self.table(table)?.get(&self.data, row, field)
    }

    pub fn set(&mut self, table: &str, row: i32, field: &str, v: f64) -> Result<()> {
        let t = self.tables.get(table).with_context(|| format!("brak parametru {table}"))?;
        t.set(&mut self.data, row, field, v)
    }

    pub fn rows(&self, table: &str) -> Result<Vec<i32>> {
        Ok(self.table(table)?.rows.keys().copied().collect())
    }

    pub fn pack(&self) -> Result<Vec<u8>> {
        dcx_compress(&self.dcx, &self.data)
    }
}

#[derive(Default)]
pub struct Names {
    pub weapon: BTreeMap<i32, String>,
    pub protector: BTreeMap<i32, String>,
    pub accessory: BTreeMap<i32, String>,
    pub goods: BTreeMap<i32, String>,
    pub magic: BTreeMap<i32, String>,
}

impl Names {
    pub fn load(game: &Path) -> Result<Names> {
        let raw = std::fs::read(game.join("msg/ENGLISH/item.msgbnd.dcx"))?;
        let bnd = dcx_decompress(&raw)?;
        let mut names = Names::default();
        for f in bnd3_files(&bnd)? {
            // Identyfikatory FMG: nazwy przedmiotów, broni, zbroi, pierścieni i czarów
            // (z łatkami z dodatku).
            let target = match f.id {
                10 | 111 => &mut names.goods,
                11 | 115 => &mut names.weapon,
                12 | 117 => &mut names.protector,
                13 | 113 => &mut names.accessory,
                14 | 118 => &mut names.magic,
                _ => continue,
            };
            target.extend(parse_fmg(&bnd[f.offset..f.offset + f.size]));
        }
        Ok(names)
    }
}

