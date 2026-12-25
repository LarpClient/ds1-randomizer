//! Tracker postępu: czyta flagi zdarzeń z pamięci działającej gry (tylko odczyt).
//!
//! Sposób na znalezienie flag i ich układ pochodzą z projektu DSR-Gadget
//! (JKAnderson).

use crate::bosses::BOSSES;
use crate::counter::Reading;
use crate::game::{PARAM_PATH, Params};
use crate::randomizer::original;
use crate::{msb, win};
use anyhow::{Context, Result};
use std::path::Path;

pub const GAME_EXE: &str = "DarkSoulsRemastered.exe";

/// (nazwa walki, flaga pokonania, flaga początku walki, areny z Boss Randomizera)
///
/// Flaga początku to numer zdarzenia, które pokazuje pasek życia bossa (dla
/// Asylum Demona zdarzenie z muzyką). Gra gasi ją przy przeładowaniu mapy.
const FIGHTS: [(&str, i32, i32, &[&str]); 26] = [
    ("Asylum Demon", 16, 11815393, &["Asylum Demon"]),
    ("Taurus Demon", 11010901, 11015384, &["Taurus Demon"]),
    ("Bell Gargoyles", 3, 11015392, &["Bell Gargoyle"]),
    ("Capra Demon", 11010902, 11015372, &["Capra Demon"]),
    ("Gaping Dragon", 2, 11005392, &["Gaping Dragon"]),
    ("Chaos Witch Quelaag", 9, 11405392, &["Chaos Witch Quelaag"]),
    ("Iron Golem", 11, 11505392, &["Iron Golem"]),
    ("Ornstein i Smough", 12, 11515392, &["Ornstein", "Smough"]),
    ("Moonlight Butterfly", 11200900, 11205382, &["Moonlight Butterfly"]),
    ("Sif", 5, 11205392, &["Great Grey Wolf Sif"]),
    ("Stray Demon", 11810900, 11815382, &["Stray Demon"]),
    ("Crossbreed Priscilla", 4, 11105392, &["Crossbreed Priscilla"]),
    ("Gwyndolin", 11510900, 11515382, &["Gwyndolin"]),
    ("Pinwheel", 6, 11305392, &["Pinwheel"]),
    ("Gravelord Nito", 7, 11315392, &["Gravelord Nito"]),
    ("Seath the Scaleless", 14, 11705392, &["Seath the Scaleless"]),
    ("Four Kings", 13, 11605392, &[]),
    ("Ceaseless Discharge", 11410900, 11415372, &[]),
    ("Demon Firesage", 11410410, 11415342, &["Demon Firesage"]),
    ("Centipede Demon", 11410901, 11415382, &["Centipede Demon"]),
    ("Bed of Chaos", 10, 11415392, &[]),
    ("Sanctuary Guardian", 11210000, 11215003, &["Sanctuary Guardian"]),
    ("Artorias", 11210001, 11215013, &["Knight Artorias"]),
    ("Manus", 11210002, 11215023, &["Manus"]),
    ("Kalameet", 11210004, 11215063, &["Black Dragon Kalameet"]),
    ("Gwyn", 15, 11805392, &["Gwyn"]),
];

const GOODS: i32 = 0x40000000;
const RING: i32 = 0x20000000;

/// (nazwa, kategoria, przedmiot)
const KEYS: [(&str, i32, i32); 18] = [
    ("Klucz z celi w Azylu", GOODS, 2012),
    ("Basement Key", GOODS, 2001),
    ("Residence Key", GOODS, 2021),
    ("Key to Depths", GOODS, 2014),
    ("Blighttown Key", GOODS, 2007),
    ("Master Key", GOODS, 2100),
    ("Crest of Artorias", GOODS, 2002),
    ("Peculiar Doll", GOODS, 384),
    ("Big Pilgrim's Key", GOODS, 2011),
    ("Lordvessel", GOODS, 2510),
    ("Lord Soul (Nito)", GOODS, 2500),
    ("Lord Soul (Bed of Chaos)", GOODS, 2501),
    ("Shard (Four Kings)", GOODS, 2502),
    ("Shard (Seath)", GOODS, 2503),
    ("Key to the Seal", GOODS, 2013),
    ("Covenant of Artorias", RING, 138),
    ("Orange Charred Ring", RING, 139),
    ("Cage Key", GOODS, 2003),
];

/// Położenie flagi w tablicy flag gry: (przesunięcie, maska bitu).
pub fn flag_offset(id: i32) -> Option<(usize, u32)> {
    if !(0..100_000_000).contains(&id) {
        return None;
    }
    let group = match id / 10_000_000 {
        0 => 0x00000,
        1 => 0x00500,
        5 => 0x05F00,
        6 => 0x0B900,
        7 => 0x11300,
        _ => return None,
    };
    const AREAS: [i32; 18] = [0, 100, 101, 102, 110, 120, 121, 130, 131, 132, 140, 141, 150, 151, 160, 170, 180, 181];
    let area = AREAS.iter().position(|&a| a == id / 10_000 % 1000)?;
    let section = (id / 1000 % 10) as usize;
    let number = (id % 1000) as usize;
    Some((group + area * 0x500 + section * 128 + (number - number % 32) / 8, 0x8000_0000u32 >> (number % 32)))
}

pub struct Fight {
    pub name: &'static str,
    pub flag: i32,
    /// Ustawiona od chwili, gdy walka ruszyła.
    pub start: i32,
    /// Kto stoi na tej arenie zamiast oryginału (pokazywane dopiero po walce).
    pub stands: Option<String>,
}

pub struct Key {
    pub name: &'static str,
    /// Wystarczy, że ustawiona jest którakolwiek.
    pub flags: Vec<i32>,
}

pub struct Watch {
    pub fights: Vec<Fight>,
    pub keys: Vec<Key>,
}

/// Co śledzić. Czyta to, co jest teraz w grze, więc pasuje i do oryginału,
/// i do każdej randomizacji.
pub fn watch(game: &Path) -> Result<Watch> {
    let p = Params::load(&game.join(PARAM_PATH), game)?;

    let mut keys: Vec<Key> = KEYS.iter().map(|k| Key { name: k.0, flags: Vec::new() }).collect();
    let mut add = |cat: i32, id: i32, flag: i32| {
        if flag > 0
            && let Some(i) = KEYS.iter().position(|k| k.1 == cat && k.2 == id)
            && !keys[i].flags.contains(&flag)
        {
            keys[i].flags.push(flag);
        }
    };
    for row in p.rows("ItemLotParam")? {
        // 4000-4999 i 10000+ to nieużywane loty testowe.
        if (4000..5000).contains(&row) || (10000..11000).contains(&row) {
            continue;
        }
        let flag = p.get("ItemLotParam", row, "getItemFlagId")?;
        for slot in 1..=8 {
            let id = p.get("ItemLotParam", row, &format!("lotItemId0{slot}"))?;
            add(p.get("ItemLotParam", row, &format!("lotItemCategory0{slot}"))?, id, flag);
        }
    }
    for row in p.rows("ShopLineupParam")? {
        let cat = match p.get("ShopLineupParam", row, "equipType")? {
            2 => RING,
            3 => GOODS,
            _ => continue,
        };
        add(cat, p.get("ShopLineupParam", row, "equipId")?, p.get("ShopLineupParam", row, "eventFlag")?);
    }
    keys.retain(|k| !k.flags.is_empty());

    let mut fights = Vec::new();
    let mut maps = std::collections::BTreeMap::new();
    for (name, flag, start, arenas) in FIGHTS {
        let mut stands = Vec::new();
        for arena in arenas {
            let b = BOSSES.iter().find(|b| b.name == *arena).context("nieznana arena")?;
            if !maps.contains_key(b.map) {
                let path = game.join(format!("map/MapStudio/{}.msb", b.map));
                let path = if path.exists() { path } else { original(game, &format!("map/MapStudio/{}.msb", b.map)) };
                maps.insert(b.map, msb::enemies(&std::fs::read(path)?));
            }
            let model = maps[b.map].iter().find(|e| e.entity == b.entity).map(|e| e.model.as_str());
            if let Some(other) = model.filter(|&m| m != b.model).and_then(|m| BOSSES.iter().find(|x| x.model == m)) {
                stands.push(other.name);
            }
        }
        fights.push(Fight { name, flag, start, stands: (!stands.is_empty()).then(|| stands.join(crate::lang::tr(" i "))) });
    }
    Ok(Watch { fights, keys })
}

/// `mov rax,[dane gry]`: tam siedzą licznik śmierci (+0x98) i czas gry (+0xA4).
const GAME_DATA: &str = "48 8B 05 ? ? ? ? 48 85 C0 ? ? F3 0F 58 80 AC 00 00 00";
/// `mov rax,[świat postaci]`: pod +0x68 stoi postać gracza, gdy jest wczytana.
const WORLD: &str = "48 8B 05 ? ? ? ? 48 8B 48 68 48 85 C9 0F 84 ? ? ? ? 48 39 5E 10 0F 84 ? ? ? ? 48";

/// Adres z instrukcji `mov rax,[rip+x]` na początku wzorca.
fn find_rax(image: &[u8], base: u64, pattern: &str) -> Option<u64> {
    let pattern: Vec<Option<u8>> = pattern.split(' ').map(|b| u8::from_str_radix(b, 16).ok()).collect();
    let at = image.windows(pattern.len()).position(|w| pattern.iter().zip(w).all(|(p, &b)| p.is_none_or(|p| p == b)))?;
    let disp = i32::from_le_bytes(image[at + 3..at + 7].try_into().ok()?);
    Some((base + at as u64 + 7).wrapping_add_signed(disp as i64))
}

const PATTERN: [Option<u8>; 17] = [
    Some(0x48), Some(0x8B), Some(0x0D), None, None, None, None, Some(0x99), Some(0x33),
    Some(0xC2), Some(0x45), Some(0x33), Some(0xC0), Some(0x2B), Some(0xC2), Some(0x8D), Some(0x50),
];

/// Adres statycznego wskaźnika, przez który gra sięga do flag.
fn find_static(image: &[u8], base: u64) -> Option<u64> {
    let at = image
        .windows(PATTERN.len() + 1)
        .position(|w| w[PATTERN.len()] == 0xF6 && PATTERN.iter().zip(w).all(|(p, &b)| p.is_none_or(|p| p == b)))?;
    let disp = i32::from_le_bytes(image[at + 3..at + 7].try_into().ok()?);
    Some((base + at as u64 + 7).wrapping_add_signed(disp as i64))
}

/// Podłączenie do działającej gry.
pub struct Game {
    process: win::Process,
    pointer: u64,
    /// (dane gry, postacie w świecie); bez nich nie ma licznika śmierci.
    stats: Option<(u64, u64)>,
}

impl Game {
    pub fn attach() -> Option<Game> {
        let process = win::Process::open(GAME_EXE)?;
        let (base, image) = process.image()?;
        let pointer = find_static(&image, base)?;
        let stats = find_rax(&image, base, GAME_DATA).zip(find_rax(&image, base, WORLD));
        Some(Game { process, pointer, stats })
    }

    pub fn pid(&self) -> u32 {
        self.process.pid
    }

    pub fn running(&self) -> bool {
        self.process.running()
    }

    /// Adres tablicy flag; `None` w menu głównym, przed wczytaniem postaci.
    fn flags(&self) -> Option<u64> {
        let first = self.process.read_u64(self.pointer).filter(|&p| p != 0)?;
        self.process.read_u64(first).filter(|&p| p != 0)
    }

    /// Odczyt dla licznika; `None` w menu i w czasie ładowania.
    pub fn reading(&self, watch: &Watch) -> Option<Reading> {
        let (data, world) = self.stats?;
        let pointer = |at: u64| self.process.read_u64(at).filter(|&p| p != 0);
        pointer(pointer(world)? + 0x68)?;
        let data = pointer(data)?;
        let starts: Vec<i32> = watch.fights.iter().map(|f| f.start).collect();
        let kills: Vec<i32> = watch.fights.iter().map(|f| f.flag).collect();
        Some(Reading {
            deaths: self.process.read_u32(data + 0x98)?,
            play_ms: self.process.read_u32(data + 0xA4)?.into(),
            started: self.read(&starts)?,
            killed: self.read(&kills)?,
        })
    }

    /// (pokonane walki, znalezione klucze) w kolejności z `watch`.
    pub fn progress(&self, watch: &Watch) -> Option<(Vec<bool>, Vec<bool>)> {
        let fights: Vec<i32> = watch.fights.iter().map(|f| f.flag).collect();
        let keys: Vec<i32> = watch.keys.iter().flat_map(|k| k.flags.iter().copied()).collect();
        let mut raw = self.read(&keys)?.into_iter();
        let keys = watch.keys.iter().map(|k| raw.by_ref().take(k.flags.len()).fold(false, |a, b| a | b)).collect();
        Some((self.read(&fights)?, keys))
    }

    /// Stany flag w kolejności podanej listy.
    pub fn read(&self, ids: &[i32]) -> Option<Vec<bool>> {
        let base = self.flags()?;
        ids.iter()
            .map(|&id| {
                let (offset, mask) = flag_offset(id)?;
                Some(self.process.read_u32(base + offset as u64)? & mask != 0)
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flag_positions() {
        assert_eq!(flag_offset(16), Some((0, 0x8000_0000 >> 16)));
        assert_eq!(flag_offset(11010901), Some((0x500 + 2 * 0x500 + 112, 0x8000_0000 >> 5)));
        assert_eq!(flag_offset(51810000), Some((0x5F00 + 17 * 0x500, 0x8000_0000)));
        assert_eq!(flag_offset(-1), None);
        assert_eq!(flag_offset(29990000), None);
    }

    #[test]
    fn every_fight_flag_is_readable() {
        assert!(FIGHTS.iter().all(|f| flag_offset(f.1).is_some() && flag_offset(f.2).is_some()));
    }

    #[test]
    fn counter_patterns_parse() {
        let mut image = vec![0u8; 8];
        image.extend([0x48, 0x8B, 0x05, 0x20, 0, 0, 0, 0x48, 0x85, 0xC0, 1, 2, 0xF3, 0x0F, 0x58, 0x80, 0xAC, 0, 0, 0]);
        assert_eq!(find_rax(&image, 0x1000, GAME_DATA), Some(0x1000 + 8 + 7 + 0x20));
        assert_eq!(find_rax(&image, 0x1000, WORLD), None);
    }

    #[test]
    fn pattern_gives_rip_relative_address() {
        let mut image = vec![0x90u8; 64];
        let code = [0x48, 0x8B, 0x0D, 0x10, 0, 0, 0, 0x99, 0x33, 0xC2, 0x45, 0x33, 0xC0, 0x2B, 0xC2, 0x8D, 0x50, 0xF6];
        image[20..38].copy_from_slice(&code);
        assert_eq!(find_static(&image, 0x1000), Some(0x1000 + 20 + 7 + 0x10));
        assert_eq!(find_static(&[0u8; 40], 0), None);
    }
}
