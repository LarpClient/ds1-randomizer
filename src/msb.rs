//! Mapy (MSB) i skrypty zdarzeń (EMEVD) z DS1: tylko to, czego potrzebuje randomizer.

use crate::formats::{cstr, i32le, u32le};

pub const PART_ENEMY: i32 = 2;
pub const EVENT_TREASURE: i32 = 4;
pub const PART_PLAYER: i32 = 4;
pub const EVENT_SPAWN: i32 = 8;
const REGION_BOX: i32 = 5;

/// Początki wpisów czterech sekcji: modele, zdarzenia, punkty, części.
pub fn sections(d: &[u8]) -> [Vec<usize>; 4] {
    let mut out: [Vec<usize>; 4] = Default::default();
    let mut at = 0usize;
    for section in &mut out {
        let count = u32le(d, at + 8) as usize;
        *section = (0..count - 1).map(|i| u32le(d, at + 12 + i * 4) as usize).collect();
        at = u32le(d, at + 8 + count * 4) as usize;
    }
    out
}

pub fn entry_name(d: &[u8], entry: usize) -> String {
    cstr(d, entry + u32le(d, entry) as usize)
}

fn words(out: &mut Vec<u8>, v: &[u32]) {
    for x in v {
        out.extend(x.to_le_bytes());
    }
}

/// Nazwa zakończona zerem i dopełniona do 4 bajtów.
fn padded(n: &str) -> Vec<u8> {
    let mut v = n.as_bytes().to_vec();
    v.resize((v.len() + 1).next_multiple_of(4), 0);
    v
}

/// Dopisuje region (punkt albo pudełko o podanych wymiarach); zwraca jego indeks.
pub fn add_region(d: &[u8], name: &str, entity: i32, at: [f32; 3], yaw: f32, size: Option<[f32; 3]>) -> (Vec<u8>, usize) {
    let index = sections(d)[2].len();
    let label = padded(name);
    let a = 0x3C + label.len();
    let (shape, data) = (a + 8, a + 8 + if size.is_some() { 12 } else { 0 });
    let mut e = Vec::new();
    words(&mut e, &[0x3C, 0, index as u32, if size.is_some() { REGION_BOX as u32 } else { 0 }]);
    words(&mut e, &[at[0], at[1], at[2], 0.0, yaw, 0.0].map(f32::to_bits));
    words(&mut e, &[a as u32, a as u32 + 4, if size.is_some() { shape as u32 } else { 0 }, data as u32, 0]);
    e.extend(label);
    words(&mut e, &[0, 0]);
    if let Some(s) = size {
        words(&mut e, &s.map(f32::to_bits));
    }
    words(&mut e, &[entity as u32]);
    (add_entry(d, 2, &e), index)
}

/// Punkt, na który przenosi instrukcja 2003:14: zdarzenie SpawnPoint z własnym
/// regionem. Sam punkt startu gracza w częściach daje po przeniesieniu szarą pustkę.
pub fn add_spawn(d: &[u8], entity: i32, at: [f32; 3], yaw: f32) -> Vec<u8> {
    let (d, region) = add_region(d, &format!("larp_region_{entity}"), -1, at, yaw, None);
    let events = &sections(&d)[1];
    let same = events.iter().filter(|&&e| i32le(&d, e + 8) == EVENT_SPAWN).count();
    let label = padded(&format!("larp_spawn_{entity}"));
    let base = 0x1C + label.len();
    let mut e = Vec::new();
    words(&mut e, &[0x1C, events.len() as u32, EVENT_SPAWN as u32, same as u32, base as u32, base as u32 + 16, 0]);
    e.extend(label);
    words(&mut e, &[u32::MAX, u32::MAX, entity as u32, 0]);
    words(&mut e, &[region as u32, 0, 0, 0]);
    add_entry(&d, 1, &e)
}

/// Identyfikatory punktów odrodzenia na mapie i indeksy ich regionów.
pub fn spawn_events(d: &[u8]) -> Vec<(i32, usize)> {
    sections(d)[1]
        .iter()
        .filter(|&&e| i32le(d, e + 8) == EVENT_SPAWN)
        .map(|&e| {
            let base = e + u32le(d, e + 0x10) as usize;
            let data = e + u32le(d, e + 0x14) as usize;
            (i32le(d, base + 8), u32le(d, data) as usize)
        })
        .collect()
}

/// Identyfikatory lotów przypisanych do skarbów na mapie.
pub fn treasure_lots(d: &[u8]) -> Vec<i32> {
    let mut out = Vec::new();
    for &e in &sections(d)[1] {
        if i32le(d, e + 8) != EVENT_TREASURE {
            continue;
        }
        let t = e + u32le(d, e + 0x14) as usize;
        out.extend((0..5).map(|i| i32le(d, t + 8 + i * 8)).filter(|&l| l > 0));
    }
    out
}

pub struct Enemy {
    /// Początek wpisu w sekcji części.
    pub entry: usize,
    /// Początek danych właściwych dla wroga.
    pub data: usize,
    pub name: String,
    pub model: String,
    pub npc: i32,
    pub think: i32,
    pub entity: i32,
}

pub fn enemies(d: &[u8]) -> Vec<Enemy> {
    let [models, _, _, parts] = sections(d);
    parts
        .iter()
        .filter(|&&e| i32le(d, e + 4) == PART_ENEMY)
        .map(|&e| {
            let base = e + u32le(d, e + 0x58) as usize;
            let data = e + u32le(d, e + 0x5C) as usize;
            Enemy {
                entry: e,
                data,
                name: entry_name(d, e),
                model: entry_name(d, models[u32le(d, e + 12) as usize]),
                think: i32le(d, data + 8),
                npc: i32le(d, data + 12),
                entity: i32le(d, base),
            }
        })
        .collect()
}

/// Wszystkie argumenty instrukcji ze skryptu zdarzeń jako liczby 32-bitowe.
pub fn emevd_ints(d: &[u8]) -> Vec<i32> {
    let len = u32le(d, 0x40) as usize;
    let at = u32le(d, 0x44) as usize;
    (0..len / 4).map(|i| i32le(d, at + i * 4)).collect()
}

pub type Instruction = (i32, i32, Vec<u8>);

/// Instrukcje wszystkich zdarzeń: tak jak zapisane, a potem jeszcze raz dla
/// każdego wywołania z parametrami (2000:00), już z podstawionymi wartościami.
pub fn event_instances(d: &[u8]) -> Vec<Vec<Instruction>> {
    let u = |i: usize| u32le(d, i * 4) as usize;
    let body = |e: usize| -> Vec<Instruction> {
        (0..u32le(d, e + 4) as usize)
            .map(|k| {
                let x = u(7) + u32le(d, e + 8) as usize + k * 0x18;
                let len = u32le(d, x + 8) as usize;
                let args = if len == 0 { Vec::new() } else { d[u(17) + u32le(d, x + 12) as usize..][..len].to_vec() };
                (i32le(d, x), i32le(d, x + 4), args)
            })
            .collect()
    };
    let events: std::collections::BTreeMap<i32, usize> =
        (0..u(4)).map(|i| u(5) + i * 0x1C).map(|e| (i32le(d, e), e)).collect();
    let mut all: Vec<Vec<Instruction>> = events.values().map(|&e| body(e)).collect();
    let mut called = Vec::new();
    for call in all.iter().flatten() {
        if (call.0, call.1) != (2000, 0) || call.2.len() < 8 {
            continue;
        }
        let Some(&target) = events.get(&i32le(&call.2, 4)) else { continue };
        let (count, at) = (u32le(d, target + 12) as usize, i32le(d, target + 16));
        if count == 0 {
            continue;
        }
        let mut inner = body(target);
        let params = &call.2[8..];
        for k in 0..count {
            let q = u(13) + at as usize + k * 0x14;
            let [instruction, to, from, len] = [0, 4, 8, 12].map(|o| u32le(d, q + o) as usize);
            let into = inner.get_mut(instruction).and_then(|x| x.2.get_mut(to..to + len));
            if let (Some(into), Some(value)) = (into, params.get(from..from + len)) {
                into.copy_from_slice(value);
            }
        }
        called.push(inner);
    }
    all.extend(called);
    all
}

/// Numery lotów, które skrypt naprawdę przyznaje graczowi (instrukcje 2003:04
/// i 2003:36), także przez zdarzenia z parametrami.
pub fn awarded_lots(d: &[u8]) -> Vec<i32> {
    event_instances(d)
        .iter()
        .flatten()
        .filter(|x| x.0 == 2003 && (x.1 == 4 || x.1 == 36) && x.2.len() >= 4)
        .map(|x| i32le(&x.2, 0))
        .collect()
}

/// Postacie, którym skrypt każe odegrać konkretną animację i na nią czeka,
/// czeka na sygnał z ich animacji albo robi je nieśmiertelnymi. Zastępca tego
/// nie ma: stałby uśpiony, niewidoczny albo nie do zabicia.
pub fn scripted_entities(d: &[u8]) -> std::collections::BTreeSet<i32> {
    let word = |a: &[u8], i: usize| (a.len() >= i * 4 + 4).then(|| i32le(a, i * 4));
    event_instances(d)
        .iter()
        .flatten()
        .filter_map(|(bank, id, a)| match (bank, id) {
            (2003, 18) if a.len() >= 12 && a[9] != 0 => word(a, 0),
            (4, 8) => word(a, 1),
            (2004, 12 | 15) if word(a, 1).is_some_and(|v| v & 0xFF == 1) => word(a, 0),
            _ => None,
        })
        // 10000 to gracz.
        .filter(|&e| e > 10000)
        .collect()
}

/// Indeks modelu o podanej nazwie na mapie.
pub fn model_index(d: &[u8], name: &str) -> Option<usize> {
    sections(d)[0].iter().position(|&e| entry_name(d, e) == name)
}

/// Dopisuje na końcu listy modeli kopię wpisu `name` z mapy `donor`.
/// Zwraca nową mapę i indeks modelu.
pub fn add_model(d: &[u8], donor: &[u8], name: &str) -> Option<(Vec<u8>, usize)> {
    if let Some(i) = model_index(d, name) {
        return Some((d.to_vec(), i));
    }
    let donor_models = &sections(donor)[0];
    let at = model_index(donor, name)?;
    let start = donor_models[at];
    let end = donor_models.get(at + 1).copied().unwrap_or_else(|| {
        let count = u32le(donor, 8) as usize;
        u32le(donor, 8 + count * 4) as usize
    });
    let mut entry = donor[start..end].to_vec();
    entry.resize(entry.len().next_multiple_of(4), 0);

    let models = &sections(d)[0];
    let same_type = models.iter().filter(|&&e| i32le(d, e + 4) == i32le(&entry, 4)).count();
    entry[8..12].copy_from_slice(&(same_type as u32).to_le_bytes());
    Some((add_entry(d, 0, &entry), models.len()))
}

/// Dopisuje wpis na końcu sekcji (0 modele, 1 zdarzenia, 2 punkty, 3 części)
/// i przelicza wszystkie wskaźniki za nim.
pub fn add_entry(d: &[u8], section: usize, entry: &[u8]) -> Vec<u8> {
    let mut entry = entry.to_vec();
    entry.resize(entry.len().next_multiple_of(4), 0);
    let mut start = 0usize;
    for _ in 0..section {
        start = u32le(d, start + 8 + u32le(d, start + 8) as usize * 4) as usize;
    }
    let count = u32le(d, start + 8) as usize;
    let next_slot = start + 8 + count * 4; // wskaźnik na następną sekcję
    let next = u32le(d, next_slot) as usize;
    let end = if next == 0 { d.len() } else { next };
    let shift = 4 + entry.len();

    let mut out = d[..next_slot].to_vec();
    out.extend((end as u32 + 4).to_le_bytes()); // nowy wpis: tuż za starymi
    out.extend((if next == 0 { 0 } else { (next + shift) as u32 }).to_le_bytes());
    out.extend(&d[next_slot + 4..end]);
    out.extend(&entry);
    out.extend(&d[end..]);

    let put = |out: &mut Vec<u8>, at: usize, v: u32| out[at..at + 4].copy_from_slice(&v.to_le_bytes());
    put(&mut out, start + 8, count as u32 + 1);
    put(&mut out, start + 4, u32le(d, start + 4) + 4);
    for i in 0..count - 1 {
        put(&mut out, start + 12 + i * 4, u32le(d, start + 12 + i * 4) + 4);
    }
    // Kolejne sekcje przesunęły się o `shift` bajtów.
    let mut old = next;
    while old != 0 {
        let new = old + shift;
        let n = u32le(d, old + 8) as usize;
        put(&mut out, new + 4, u32le(d, old + 4) + shift as u32);
        for i in 0..n {
            let v = u32le(d, old + 12 + i * 4);
            if v != 0 {
                put(&mut out, new + 12 + i * 4, v + shift as u32);
            }
        }
        old = u32le(d, old + 8 + n * 4) as usize;
    }
    out
}
