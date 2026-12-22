//! Formaty plików Dark Souls Remastered: DCX, BND3, PARAM, PARAMDEF, FMG.

use anyhow::{Context, Result, bail, ensure};
use std::collections::{BTreeMap, HashMap};
use std::io::{Read, Write};

pub fn u16le(d: &[u8], o: usize) -> u16 {
    u16::from_le_bytes(d[o..o + 2].try_into().unwrap())
}
pub fn u32le(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes(d[o..o + 4].try_into().unwrap())
}
pub fn i32le(d: &[u8], o: usize) -> i32 {
    u32le(d, o) as i32
}
fn u32be(d: &[u8], o: usize) -> u32 {
    u32::from_be_bytes(d[o..o + 4].try_into().unwrap())
}

/// Napis ASCII / Shift-JIS zakończony zerem (bajty spoza ASCII są pomijane).
pub fn cstr(d: &[u8], o: usize) -> String {
    d[o..]
        .iter()
        .take_while(|&&b| b != 0)
        .filter(|b| b.is_ascii())
        .map(|&b| b as char)
        .collect()
}

pub fn dcx_decompress(d: &[u8]) -> Result<Vec<u8>> {
    ensure!(d.len() > 0x4C && &d[0..4] == b"DCX\0", "to nie jest plik DCX");
    ensure!(&d[0x28..0x2C] == b"DFLT", "nieobsługiwana kompresja DCX");
    let size = u32be(d, 0x1C) as usize;
    let comp = u32be(d, 0x20) as usize;
    let mut out = Vec::with_capacity(size);
    flate2::read::ZlibDecoder::new(&d[0x4C..0x4C + comp]).read_to_end(&mut out)?;
    ensure!(out.len() == size, "zły rozmiar po rozpakowaniu DCX");
    Ok(out)
}

/// Pakuje dane z nagłówkiem skopiowanym z oryginalnego pliku.
pub fn dcx_compress(original: &[u8], data: &[u8]) -> Result<Vec<u8>> {
    let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(data)?;
    let comp = z.finish()?;
    let mut out = original[..0x4C].to_vec();
    out[0x1C..0x20].copy_from_slice(&(data.len() as u32).to_be_bytes());
    out[0x20..0x24].copy_from_slice(&(comp.len() as u32).to_be_bytes());
    out.extend_from_slice(&comp);
    Ok(out)
}

#[derive(Clone, Debug)]
pub struct BndFile {
    pub id: i32,
    pub name: String,
    pub offset: usize,
    pub size: usize,
}

impl BndFile {
    /// Nazwa pliku bez katalogów i rozszerzenia.
    pub fn stem(&self) -> &str {
        let base = self.name.rsplit(['\\', '/']).next().unwrap_or("");
        base.split('.').next().unwrap_or("")
    }
}

pub fn bnd3_files(d: &[u8]) -> Result<Vec<BndFile>> {
    ensure!(d.len() > 0x20 && &d[0..4] == b"BND3", "to nie jest paczka BND3");
    let format = d[0x0C];
    let count = u32le(d, 0x10) as usize;
    let header = match format {
        0x74 | 0x54 => 0x18,
        _ => bail!("nieznany format BND3: {format:#x}"),
    };
    Ok((0..count)
        .map(|i| {
            let o = 0x20 + i * header;
            BndFile {
                size: u32le(d, o + 4) as usize,
                offset: u32le(d, o + 8) as usize,
                id: i32le(d, o + 12),
                name: cstr(d, u32le(d, o + 16) as usize),
            }
        })
        .collect())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    S8,
    U8,
    S16,
    U16,
    S32,
    U32,
    F32,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub struct Field {
    pub kind: Kind,
    pub offset: usize,
    pub bit: u32,
    pub bits: u32,
}

#[derive(Default)]
pub struct Paramdef {
    pub fields: HashMap<String, Field>,
    pub order: Vec<String>,
    pub row_size: usize,
}

pub fn parse_paramdef(d: &[u8]) -> Result<(String, Paramdef)> {
    let count = u16le(d, 0x08) as usize;
    let field_size = u16le(d, 0x0A) as usize;
    let ptype = cstr(d, 0x0C);
    ensure!(field_size == 0xB0, "nieznany rozmiar pola paramdef: {field_size:#x}");
    let mut def = Paramdef::default();
    let mut offset = 0usize;
    // (rozmiar jednostki, użyte bity) dla trwającego pola bitowego
    let mut bitrun: Option<(usize, u32)> = None;
    for i in 0..count {
        let f = 0x30 + i * field_size;
        let dtype = cstr(d, f + 0x40);
        let bytes = u32le(d, f + 0x64) as usize;
        let mut name = cstr(d, f + 0x8C);
        let kind = match dtype.as_str() {
            "s8" => Kind::S8,
            "u8" => Kind::U8,
            "s16" => Kind::S16,
            "u16" => Kind::U16,
            "s32" => Kind::S32,
            "u32" => Kind::U32,
            "f32" => Kind::F32,
            _ => Kind::Other,
        };
        let mut bits = 0;
        if let Some((n, b)) = name.split_once(':') {
            bits = b.trim().chars().take_while(char::is_ascii_digit).collect::<String>().parse().with_context(|| format!("{ptype}: dziwne pole {n:?}:{b:?}"))?;
            name = n.trim().to_string();
        }
        if let Some((n, _)) = name.split_once('[') {
            name = n.trim().to_string();
        }
        let field;
        if bits > 0 {
            let unit = match kind {
                Kind::S16 | Kind::U16 => 2,
                Kind::S32 | Kind::U32 => 4,
                _ => 1,
            };
            let used = match bitrun {
                Some((u, used)) if u == unit && used + bits <= unit as u32 * 8 => used,
                _ => {
                    offset += unit;
                    0
                }
            };
            field = Field { kind, offset: offset - unit, bit: used, bits };
            bitrun = Some((unit, used + bits));
        } else {
            bitrun = None;
            field = Field { kind, offset, bit: 0, bits: 0 };
            offset += bytes;
        }
        def.order.push(name.clone());
        def.fields.insert(name, field);
    }
    def.row_size = offset;
    Ok((ptype, def))
}

/// Parametr edytowany w miejscu, wewnątrz bufora całej paczki.
pub struct Param {
    pub def: Paramdef,
    pub rows: BTreeMap<i32, usize>,
}

impl Param {
    pub fn parse(bnd: &[u8], file: &BndFile, defs: &mut HashMap<String, Paramdef>) -> Result<Option<Param>> {
        let d = &bnd[file.offset..file.offset + file.size];
        let count = u16le(d, 0x0A) as usize;
        let ptype = cstr(d, 0x0C);
        let Some(def) = defs.remove(&ptype) else {
            return Ok(None);
        };
        let mut rows = BTreeMap::new();
        let mut starts = Vec::with_capacity(count);
        for i in 0..count {
            let o = 0x30 + i * 12;
            let data = u32le(d, o + 4) as usize;
            starts.push(data);
            rows.insert(i32le(d, o), file.offset + data);
        }
        if starts.len() > 1 {
            let size = starts[1] - starts[0];
            ensure!(
                size >= def.row_size,
                "paramdef {ptype}: wiersz {size} B, definicja {} B",
                def.row_size
            );
        }
        Ok(Some(Param { def, rows }))
    }

    fn field(&self, row: i32, name: &str) -> Result<(usize, Field)> {
        let f = *self.def.fields.get(name).with_context(|| format!("brak pola {name}"))?;
        let base = *self.rows.get(&row).with_context(|| format!("brak wiersza {row}"))?;
        Ok((base + f.offset, f))
    }

    pub fn get(&self, d: &[u8], row: i32, name: &str) -> Result<f64> {
        let (o, f) = self.field(row, name)?;
        if f.bits > 0 {
            return Ok(((d[o + (f.bit / 8) as usize] >> (f.bit % 8)) & ((1u16 << f.bits) - 1) as u8) as f64);
        }
        Ok(match f.kind {
            Kind::S8 => d[o] as i8 as f64,
            Kind::U8 => d[o] as f64,
            Kind::S16 => u16le(d, o) as i16 as f64,
            Kind::U16 => u16le(d, o) as f64,
            Kind::S32 => i32le(d, o) as f64,
            Kind::U32 => u32le(d, o) as f64,
            Kind::F32 => f32::from_bits(u32le(d, o)) as f64,
            Kind::Other => bail!("pole {name} nie jest liczbą"),
        })
    }

    pub fn int(&self, d: &[u8], row: i32, name: &str) -> Result<i32> {
        Ok(self.get(d, row, name)? as i32)
    }

    pub fn set(&self, d: &mut [u8], row: i32, name: &str, v: f64) -> Result<()> {
        let (o, f) = self.field(row, name)?;
        if f.bits > 0 {
            let at = o + (f.bit / 8) as usize;
            let mask = (((1u16 << f.bits) - 1) as u8) << (f.bit % 8);
            d[at] = (d[at] & !mask) | (((v as u8) << (f.bit % 8)) & mask);
            return Ok(());
        }
        match f.kind {
            Kind::S8 => d[o] = v.clamp(-128.0, 127.0) as i8 as u8,
            Kind::U8 => d[o] = v.clamp(0.0, 255.0) as u8,
            Kind::S16 => d[o..o + 2].copy_from_slice(&(v.clamp(-32768.0, 32767.0) as i16).to_le_bytes()),
            Kind::U16 => d[o..o + 2].copy_from_slice(&(v.clamp(0.0, 65535.0) as u16).to_le_bytes()),
            Kind::S32 => d[o..o + 4].copy_from_slice(&(v as i32).to_le_bytes()),
            Kind::U32 => d[o..o + 4].copy_from_slice(&(v as u32).to_le_bytes()),
            Kind::F32 => d[o..o + 4].copy_from_slice(&(v as f32).to_le_bytes()),
            Kind::Other => bail!("pole {name} nie jest liczbą"),
        }
        Ok(())
    }
}

/// Nazwy z pliku FMG: ID -> tekst.
pub fn parse_fmg(d: &[u8]) -> BTreeMap<i32, String> {
    let mut out = BTreeMap::new();
    let groups = u32le(d, 0x0C) as usize;
    let table = u32le(d, 0x14) as usize;
    for g in 0..groups {
        let o = 0x1C + g * 12;
        let index = u32le(d, o) as usize;
        let (first, last) = (i32le(d, o + 4), i32le(d, o + 8));
        for (n, id) in (first..=last).enumerate() {
            let mut at = u32le(d, table + (index + n) * 4) as usize;
            if at == 0 {
                continue;
            }
            let mut s = Vec::new();
            while at + 1 < d.len() && u16le(d, at) != 0 {
                s.push(u16le(d, at));
                at += 2;
            }
            let s = String::from_utf16_lossy(&s);
            if !s.trim().is_empty() {
                out.insert(id, s);
            }
        }
    }
    out
}



/// Składa paczkę BND3 od nowa. `header` to początek oryginału (32 bajty),
/// a każdy plik to (flagi, id, nazwa, dane).
pub fn bnd3_write(header: &[u8], files: &[(u8, i32, Vec<u8>, Vec<u8>)]) -> Vec<u8> {
    let names_at = 0x20 + files.len() * 0x18;
    let names_len: usize = files.iter().map(|f| f.2.len() + 1).sum();
    let mut out = header[..0x20].to_vec();
    out[0x10..0x14].copy_from_slice(&(files.len() as u32).to_le_bytes());
    out[0x14..0x18].copy_from_slice(&((names_at + names_len) as u32).to_le_bytes());
    let mut name_at = names_at;
    let mut data_at = (names_at + names_len).next_multiple_of(16);
    for (flags, id, name, data) in files {
        out.extend([*flags, 0, 0, 0]);
        for v in [data.len(), data_at, *id as u32 as usize, name_at, data.len()] {
            out.extend((v as u32).to_le_bytes());
        }
        name_at += name.len() + 1;
        data_at = (data_at + data.len()).next_multiple_of(16);
    }
    for f in files {
        out.extend(&f.2);
        out.push(0);
    }
    for f in files {
        out.resize(out.len().next_multiple_of(16), 0);
        out.extend(&f.3);
    }
    out
}

/// Surowe bajty nazwy (Shift-JIS) zakończonej zerem.
pub fn zbytes(d: &[u8], at: usize) -> Vec<u8> {
    d[at..].iter().copied().take_while(|&b| b != 0).collect()
}
