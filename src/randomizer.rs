//! Silnik losowania. Czyta zawsze oryginalne pliki (z kopii zapasowej, jeśli istnieje).

use crate::game::*;
use crate::lang::tr;
use crate::t;
use crate::{formats::*, msb};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

pub const BACKUP_DIR: &str = "larp-randomizer-backup";
const LOT: &str = "ItemLotParam";
const CHARA: &str = "CharaInitParam";
const WEP: &str = "EquipParamWeapon";
const ARMOR: &str = "EquipParamProtector";

const CAT_WEAPON: i32 = 0;
const CAT_ARMOR: i32 = 0x10000000;
const CAT_RING: i32 = 0x20000000;
const CAT_GOODS: i32 = 0x40000000;

pub const CLASS_NAMES: [&str; 10] = [
    "Warrior", "Knight", "Wanderer", "Thief", "Bandit", "Hunter", "Sorcerer", "Pyromancer", "Cleric", "Deprived",
];

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum KeyMode {
    Off,
    AmongKeys,
    Anywhere,
}

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub seed: String,
    pub game_dir: String,

    pub items: bool,
    pub loot: bool,
    pub drops: bool,
    pub shops: bool,
    /// Sklepy dostają losowy towar w losowych cenach.
    pub shop_random: bool,
    /// Dusze bossów dają inne bronie.
    pub soul_trade: bool,
    pub keys: KeyMode,
    pub upgraded: bool,
    pub upgrade_chance: u32,
    pub upgrade_max: u32,
    pub classes: bool,
    pub class_armor: bool,
    pub class_spells: bool,
    pub class_usable: bool,
    pub gifts: bool,

    pub enemies: bool,
    /// Wrogowie z całej gry zamiast tylko z tej samej mapy.
    pub enemies_everywhere: bool,
    /// Duzi przeciwnicy nie trafiają w ciasne miejsca.
    pub size_limit: bool,
    pub bosses: bool,
    pub scaling: bool,
    pub easy_bosses: bool,
    pub all_bosses: bool,
    pub dlc_items: bool,
    pub dlc_enemies: bool,
    pub dlc_bosses: bool,
    pub fog: bool,
    /// Co drugie przejście przez mgłę działa normalnie.
    pub fog_safety: bool,

    pub no_requirements: bool,
    pub weightless: bool,
    pub unbreakable: bool,
    pub cheap_upgrades: bool,
    pub souls_mult: u32,

    pub fix_effects: bool,
    /// Po Azylu lądujesz przy innym ognisku.
    pub random_start: bool,
    /// Kupcy i kowale zamieniają się miejscami.
    pub random_npcs: bool,
    /// Czarna lista: nazwy bossów, modele wrogów i numery broni.
    pub banned_bosses: BTreeSet<String>,
    pub banned_enemies: BTreeSet<String>,
    pub banned_weapons: BTreeSet<i32>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            seed: String::new(),
            game_dir: String::new(),
            items: true,
            loot: true,
            drops: false,
            shops: true,
            shop_random: false,
            soul_trade: false,
            keys: KeyMode::Off,
            upgraded: false,
            upgrade_chance: 30,
            upgrade_max: 5,
            classes: true,
            class_armor: true,
            class_spells: true,
            class_usable: true,
            gifts: true,
            enemies: false,
            enemies_everywhere: true,
            size_limit: true,
            bosses: false,
            scaling: true,
            easy_bosses: true,
            all_bosses: true,
            dlc_items: true,
            dlc_enemies: true,
            dlc_bosses: true,
            fog: false,
            fog_safety: true,
            no_requirements: false,
            weightless: false,
            unbreakable: false,
            cheap_upgrades: false,
            souls_mult: 1,
            fix_effects: true,
            random_start: false,
            random_npcs: false,
            banned_bosses: BTreeSet::new(),
            banned_enemies: BTreeSet::new(),
            banned_weapons: BTreeSet::new(),
        }
    }
}

/// SplitMix64: ten sam seed daje ten sam wynik na każdym komputerze.
pub struct Rng(u64);

impl Rng {
    /// Każda funkcja ma własny strumień, więc jej włączenie nie zmienia innych.
    pub fn new(seed: &str, stream: &str) -> Rng {
        let mut h = 0xcbf29ce484222325u64;
        for b in seed.bytes().chain([0]).chain(stream.bytes()) {
            h = (h ^ b as u64).wrapping_mul(0x100000001b3);
        }
        Rng(h)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
    pub fn pick<T: Copy>(&mut self, v: &[T]) -> Option<T> {
        (!v.is_empty()).then(|| v[self.below(v.len())])
    }
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

pub struct Hint {
    pub item: String,
    /// Mapa, o ile miejsce jest znane.
    pub map: Option<String>,
    /// Co leżało tam w oryginale.
    pub instead: String,
}

#[derive(Default)]
pub struct Output {
    pub files: Vec<(PathBuf, Vec<u8>)>,
    /// (nazwa klasy, opis ekwipunku)
    pub classes: Vec<(String, Vec<String>)>,
    pub gifts: Vec<String>,
    pub spoiler: String,
    pub summary: Vec<String>,
    /// Gdzie co leży: do szukajki i podpowiedzi.
    pub hints: Vec<Hint>,
    /// Postacie przeniesione między mapami (dla efektów).
    pub moves: BTreeSet<crate::sfx::Move>,
    pub bosses: Vec<String>,
    pub fogs: Vec<String>,
    /// Która dusza bossa daje którą broń.
    pub souls: Vec<String>,
    /// (rodzaj wroga, co z niego wypada)
    pub drop_table: Vec<(String, Vec<String>)>,
    /// (model, parametry) wrogów, gdy dropy są losowane.
    droppers: BTreeSet<(String, i32)>,
}

/// Plik w wersji oryginalnej.
pub(crate) fn original(game: &Path, rel: &str) -> PathBuf {
    let backup = game.join(BACKUP_DIR).join(rel);
    if backup.exists() { backup } else { game.join(rel) }
}

pub fn check_game(game: &Path) -> Result<()> {
    ensure!(
        game.join(PARAM_PATH).exists() && game.join(PARAMDEF_PATH).exists() && game.join("map/MapStudio").is_dir(),
        crate::lang::tr("w tym folderze nie ma Dark Souls Remastered")
    );
    Ok(())
}

pub fn is_patched(game: &Path) -> bool {
    game.join(BACKUP_DIR).is_dir()
}

fn files_under(dir: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    for e in std::fs::read_dir(dir)? {
        let p = e?.path();
        if p.is_dir() {
            files_under(&p, out)?;
        } else {
            out.push(p);
        }
    }
    Ok(())
}

/// Przywraca oryginalne pliki i usuwa kopię zapasową. Zwraca liczbę plików.
pub fn restore(game: &Path) -> Result<usize> {
    let backup = game.join(BACKUP_DIR);
    if !backup.is_dir() {
        return Ok(0);
    }
    let mut files = Vec::new();
    files_under(&backup, &mut files)?;
    let mut n = 0;
    for f in &files {
        let rel = f.strip_prefix(&backup)?;
        if ["spoiler.txt", "applied.json", "kopiowanie.tmp"].iter().any(|x| rel == Path::new(x)) {
            continue;
        }
        std::fs::copy(f, game.join(rel))
            .with_context(|| format!("nie mogę przywrócić {} (czy gra jest zamknięta?)", rel.display()))?;
        n += 1;
    }
    std::fs::remove_dir_all(&backup)?;
    Ok(n)
}

/// Zapisuje wynik do folderu gry, najpierw kopiując oryginały.
pub fn install(game: &Path, out: &Output) -> Result<()> {
    restore(game)?;
    let backup = game.join(BACKUP_DIR);
    std::fs::create_dir_all(&backup)?;
    // Najpierw komplet kopii, dopiero potem jakakolwiek zmiana w grze.
    for (rel, _) in &out.files {
        let to = backup.join(rel);
        std::fs::create_dir_all(to.parent().context("zła ścieżka")?)?;
        // Przez plik tymczasowy: ucięta kopia (np. po zamknięciu apki) nie może
        // udawać oryginału, bo przywracanie nadpisałoby nią grę.
        let partial = backup.join("kopiowanie.tmp");
        std::fs::copy(game.join(rel), &partial)
            .and_then(|_| std::fs::rename(&partial, &to))
            .with_context(|| format!("nie mogę skopiować {}", rel.display()))?;
    }
    std::fs::write(backup.join("spoiler.txt"), &out.spoiler)?;
    for (rel, data) in &out.files {
        std::fs::write(game.join(rel), data)
            .with_context(|| format!("nie mogę zapisać {} (czy gra jest zamknięta?)", rel.display()))?;
    }
    Ok(())
}

pub fn generate(s: &Settings) -> Result<Output> {
    let game = PathBuf::from(&s.game_dir);
    check_game(&game)?;
    ensure!(!s.seed.trim().is_empty(), tr("seed jest pusty"));
    let mut out = Output::default();
    let _ = writeln!(out.spoiler, "Larp DS1 Randomizer, seed: {}", s.seed);

    let qol = s.no_requirements || s.weightless || s.unbreakable || s.cheap_upgrades || s.souls_mult > 1;
    // Wrogowie najpierw: bossowie dopisują się do tych samych map.
    if s.enemies {
        crate::enemies::randomize(s, &game, &mut out)?;
    }
    if s.items || qol || s.bosses {
        let mut p = Params::load(&original(&game, PARAM_PATH), &game)?;
        let names = Names::load(&game)?;
        if s.items {
            if s.classes {
                classes(s, &mut p, &names, &mut out)?;
            }
            if s.gifts {
                gifts(s, &mut p, &names, &mut out)?;
            }
            items(s, &game, &mut p, &names, &mut out)?;
            if s.shops && s.shop_random {
                random_shops(s, &mut p, &names, &mut out)?;
            } else if s.shops {
                shops(s, &mut p, &mut out)?;
            }
            if s.soul_trade {
                souls(s, &mut p, &names, &mut out)?;
            }
            if !s.banned_weapons.is_empty() {
                ban_weapons(s, &mut p, &names, &mut out)?;
            }
            // Na końcu, żeby tabelka pokazywała to, co naprawdę trafi do gry.
            if s.drops {
                drop_table(&p, &names, &mut out)?;
            }
        }
        if s.bosses {
            crate::bosses::randomize(s, &game, Some(&mut p), &mut out)?;
        }
        extras(s, &mut p, &mut out)?;
        out.files.push((PARAM_PATH.into(), p.pack()?));
    }
    if s.random_npcs {
        crate::npcs::randomize(s, &game, &mut out)?;
    }
    if s.random_start {
        crate::start::randomize(s, &game, &mut out)?;
    }
    if s.fog {
        crate::fog::randomize(s, &game, &mut out)?;
    }
    if s.fix_effects {
        let moves = std::mem::take(&mut out.moves);
        let added = crate::sfx::transfer(&game, &moves, &mut out)?;
        if added > 0 {
            out.summary.push(t!("Dołożone pliki efektów: {added}", "Effect files added: {added}"));
        }
    }
    ensure!(!out.files.is_empty(), tr("wszystko jest wyłączone, nie ma czego zmieniać"));
    Ok(out)
}

fn item_name(names: &Names, cat: i32, id: i32) -> String {
    let m = match cat {
        CAT_WEAPON => &names.weapon,
        CAT_ARMOR => &names.protector,
        CAT_RING => &names.accessory,
        _ => &names.goods,
    };
    m.get(&id).cloned().unwrap_or_else(|| format!("#{id}"))
}

// ---------------------------------------------------------------- przedmioty

const SLOT_FIELDS: [&str; 7] = [
    "lotItemId0",
    "lotItemCategory0",
    "lotItemNum0",
    "lotItemBasePoint0",
    "cumulateLotPoint0",
    "cumulateReset0",
    "enableLuck0",
];

type Content = Vec<i32>;

fn read_content(p: &Params, row: i32) -> Result<Content> {
    let mut c = Vec::with_capacity(57);
    for slot in 1..=8 {
        for f in SLOT_FIELDS {
            c.push(p.get(LOT, row, &format!("{f}{slot}"))?);
        }
    }
    c.push(p.get(LOT, row, "lotItem_Rarity")?);
    Ok(c)
}

fn write_content(p: &mut Params, row: i32, c: &Content) -> Result<()> {
    let mut it = c.iter();
    for slot in 1..=8 {
        for f in SLOT_FIELDS {
            p.set(LOT, row, &format!("{f}{slot}"), *it.next().context("za krótka treść lotu")? as f64)?;
        }
    }
    p.set(LOT, row, "lotItem_Rarity", *it.next().context("za krótka treść lotu")? as f64)
}

/// (kategoria, id) pierwszego niepustego slotu.
fn main_item(c: &Content) -> Option<(i32, i32)> {
    (0..8).map(|i| (c[i * 7 + 1], c[i * 7])).find(|&(_, id)| id > 0)
}

/// Klucze, które da się przenosić. Kolejność: najpierw te blokujące postęp.
const MOVABLE_KEYS: [(i32, i32); 26] = [
    (CAT_GOODS, 2001), // Basement Key
    (CAT_GOODS, 2014), // Key to Depths
    (CAT_GOODS, 2007), // Blighttown Key
    (CAT_RING, 138),   // Covenant of Artorias
    (CAT_RING, 139),   // Orange Charred Ring
    (CAT_GOODS, 2002),
    (CAT_GOODS, 2008),
    (CAT_GOODS, 2009),
    (CAT_GOODS, 2010),
    (CAT_GOODS, 2017),
    (CAT_GOODS, 2018),
    (CAT_GOODS, 2019),
    (CAT_GOODS, 2021),
    (CAT_GOODS, 2022),
    (CAT_GOODS, 2100),
    (CAT_GOODS, 384),
    (CAT_GOODS, 800),
    (CAT_GOODS, 801),
    (CAT_GOODS, 802),
    (CAT_GOODS, 806),
    (CAT_GOODS, 807),
    (CAT_GOODS, 808),
    (CAT_GOODS, 809),
    (CAT_GOODS, 810),
    (CAT_GOODS, 812),
    (CAT_GOODS, 813),
];

/// Przedmioty, które zawsze zostają na swoim miejscu.
fn is_fixed(names: &Names, cat: i32, id: i32) -> bool {
    match cat {
        CAT_GOODS => {
            (100..=117).contains(&id)
                || (200..=215).contains(&id)
                || [2003, 2004, 2005, 2006, 2011, 2012, 2013, 2015, 2016, 2020].contains(&id)
                || (2500..=2511).contains(&id)
                // Broken Pendant otwiera DLC, więc nie może się w nim znaleźć.
                || id == 2520
        }
        CAT_RING => names.accessory.get(&id).is_some_and(|n| n.contains("Covenant Ring")),
        _ => false,
    }
}

fn boss_map(lot: i32) -> Option<&'static str> {
    Some(match lot {
        2500 => "m10_00",
        2510 => "m10_01",
        2520 => "m11_00",
        2530 | 2540 => "m12_00",
        2550 => "m13_00",
        2560 => "m13_01",
        2570 => "m14_00",
        2580 => "m14_01",
        2590 => "m15_00",
        2600..=2620 => "m15_01",
        2630 => "m17_00",
        2640 => "m16_00",
        _ => return None,
    })
}

/// Czy klucz może trafić w dane miejsce bez ryzyka zablokowania gry.
/// Obszary "wczesne" są dostępne bez żadnego z przenoszonych kluczy.
fn key_allowed(key: (i32, i32), map: &str) -> bool {
    let early = ["m10_02", "m12_00", "m13_00"].contains(&map);
    let never = ["m11_00", "m12_01", "m18_00", "m18_01"].contains(&map);
    match key {
        (CAT_GOODS, 2001) => early,
        (CAT_GOODS, 2014) => early || map == "m10_01",
        (CAT_GOODS, 2007) => early || map == "m10_01" || map == "m10_00",
        (CAT_RING, 138) => !never && map != "m16_00",
        (CAT_RING, 139) => !never && map != "m14_01",
        // Lalka otwiera Painted World, więc nie może w nim leżeć.
        (CAT_GOODS, 384) => map != "m11_00",
        _ => true,
    }
}

struct Loc {
    rows: Vec<i32>,
    /// Mapa, tylko dla miejsc pewnych do zdobycia (skarby i bossowie).
    map: Option<String>,
    content: Content,
}

struct Sources {
    /// lot -> mapa skarbu (puste dla nagród ze skryptów)
    lots: BTreeMap<i32, Option<String>>,
    /// (model, parametry) wrogów stojących na mapach.
    npcs: BTreeSet<(String, i32)>,
}

/// Loty startowe klas w Azylu.
const CLASS_LOTS: std::ops::RangeInclusive<i32> = 1810100..=1810330;

fn excluded_lot(l: i32) -> bool {
    // 1000-1999: nagrody przymierzy i NPC (część tylko online), 4000: loty testowe.
    (1000..2000).contains(&l) || (4000..5000).contains(&l) || (10000..11000).contains(&l) || CLASS_LOTS.contains(&l)
}

fn sources(game: &Path, p: &Params, dlc: bool) -> Result<Sources> {
    let lot_rows = &p.table(LOT)?.rows;
    let mut lots: BTreeMap<i32, Option<String>> = BTreeMap::new();
    let mut npcs = BTreeSet::new();
    let mut treasure = BTreeMap::new();
    for f in std::fs::read_dir(game.join("map/MapStudio"))? {
        let name = f?.file_name().to_string_lossy().to_string();
        if !name.ends_with(".msb") || name.starts_with("m99") || (!dlc && name.starts_with("m12_01")) {
            continue;
        }
        let d = std::fs::read(original(game, &format!("map/MapStudio/{name}")))?;
        for l in msb::treasure_lots(&d) {
            treasure.insert(l, name[..6].to_string());
        }
        npcs.extend(msb::enemies(&d).into_iter().map(|e| (e.model, e.npc)));
    }
    for (&l, map) in &treasure {
        // Gra przyznaje też kolejne wiersze zaraz po tym ze skarbu.
        let mut r = l;
        while lot_rows.contains_key(&r) && (r == l || !treasure.contains_key(&r)) {
            lots.insert(r, Some(map.clone()));
            r += 1;
        }
    }
    for f in std::fs::read_dir(game.join("event"))? {
        let name = f?.file_name().to_string_lossy().to_string();
        if !name.ends_with(".emevd.dcx") || (!dlc && name.starts_with("m12_01")) {
            continue;
        }
        let d = dcx_decompress(&std::fs::read(original(game, &format!("event/{name}")))?)?;
        for v in msb::awarded_lots(&d) {
            let mut r = v;
            while r > 0 && lot_rows.contains_key(&r) && p.get(LOT, r, "getItemFlagId")? >= 0 {
                lots.entry(r).or_insert(None);
                r += 1;
                if r - v > 7 {
                    break;
                }
            }
        }
    }
    Ok(Sources { lots, npcs })
}

fn items(s: &Settings, game: &Path, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    if !s.loot && !s.drops && s.keys == KeyMode::Off {
        return Ok(());
    }
    let src = sources(game, p, s.dlc_items)?;

    // Przedmioty z pojedynczymi flagami (znajdźki, nagrody, unikalne dropy).
    let mut lots = src.lots.clone();
    let mut repeat = BTreeSet::new();
    for &(_, npc) in &src.npcs {
        for i in 1..=6 {
            let Ok(l) = p.get("NpcParam", npc, &format!("itemLotId_{i}")) else { continue };
            if l <= 0 || !p.table(LOT)?.rows.contains_key(&l) {
                continue;
            }
            if p.get(LOT, l, "getItemFlagId")? >= 0 {
                lots.entry(l).or_insert(None);
            } else {
                repeat.insert(l);
            }
        }
    }

    // Ten sam przedmiot z tą samą flagą z dwóch źródeł to jedno miejsce.
    let mut locs: Vec<Loc> = Vec::new();
    let mut seen: HashMap<(i32, Content), usize> = HashMap::new();
    for (&l, map) in &lots {
        if excluded_lot(l) {
            continue;
        }
        let flag = p.get(LOT, l, "getItemFlagId")?;
        let content = read_content(p, l)?;
        let Some((cat, id)) = main_item(&content) else { continue };
        if flag < 0 || is_fixed(names, cat, id) {
            continue;
        }
        let map = map.clone().or_else(|| boss_map(l).map(str::to_string));
        match seen.entry((flag, content.clone())) {
            std::collections::hash_map::Entry::Occupied(e) => {
                let loc = &mut locs[*e.get()];
                loc.rows.push(l);
                loc.map = loc.map.take().or(map);
            }
            std::collections::hash_map::Entry::Vacant(e) => {
                e.insert(locs.len());
                locs.push(Loc { rows: vec![l], map, content });
            }
        }
    }

    // now[miejsce] = z którego miejsca pochodzi treść
    let mut now: Vec<usize> = (0..locs.len()).collect();
    let key_of = |c: &Content| main_item(c).filter(|k| MOVABLE_KEYS.contains(k));
    let key_spots: Vec<usize> = (0..locs.len()).filter(|&i| key_of(&locs[i].content).is_some()).collect();

    if s.keys != KeyMode::Off {
        let mut rng = Rng::new(&s.seed, "keys");
        let mut taken = BTreeSet::new();
        let mut moved = 0;
        for key in MOVABLE_KEYS {
            for from in key_spots.iter().copied().filter(|&i| key_of(&locs[i].content) == Some(key)) {
                let at = now.iter().position(|&c| c == from).context("zgubiony klucz")?;
                let candidates: Vec<usize> = (0..locs.len())
                    .filter(|&t| !taken.contains(&t))
                    .filter(|&t| s.keys == KeyMode::Anywhere || key_spots.contains(&t))
                    .filter(|&t| {
                        // Miejsce oryginalne jest zawsze bezpieczne.
                        t == from || locs[t].map.as_deref().is_some_and(|m| key_allowed(key, m))
                    })
                    // Zamiana nie może przesunąć innego klucza w złe miejsce.
                    .filter(|&t| {
                        t == at
                            || match key_of(&locs[now[t]].content) {
                                Some(other) => now[t] == at || locs[at].map.as_deref().is_some_and(|m| key_allowed(other, m)),
                                None => true,
                            }
                    })
                    .collect();
                let to = rng.pick(&candidates).unwrap_or(at);
                now.swap(at, to);
                taken.insert(to);
                moved += (to != from) as usize;
            }
        }
        out.summary.push(t!("Klucze przeniesione: {moved} z {all}", "Keys moved: {moved} of {all}", all = key_spots.len()));
    }

    if s.loot {
        let mut rng = Rng::new(&s.seed, "loot");
        let free: Vec<usize> = (0..locs.len()).filter(|&i| key_of(&locs[now[i]].content).is_none()).collect();
        let mut contents: Vec<usize> = free.iter().map(|&i| now[i]).collect();
        rng.shuffle(&mut contents);
        for (&i, c) in free.iter().zip(contents) {
            now[i] = c;
        }
        out.summary.push(t!("Znajdźki i nagrody potasowane: {n}", "Pickups and rewards shuffled: {n}", n = free.len()));
    }

    let mut up = Rng::new(&s.seed, "upgrade");
    let mut ban = WeaponBan::new(s, p, names, "ban-weapons");
    let _ = writeln!(out.spoiler, "\n== {} ==", tr("Przedmioty: co leży zamiast czego"));
    for (i, loc) in locs.iter().enumerate() {
        let mut content = locs[now[i]].content.clone();
        ban.apply(&mut content);
        if now[i] != i && s.upgraded {
            upgrade(s, p, names, &mut content, &mut up);
        }
        if let (Some(a), Some(b)) = (main_item(&loc.content), main_item(&content)) {
            let _ = writeln!(
                out.spoiler,
                "[{}] {} -> {}",
                loc.map.as_deref().unwrap_or(tr("nagroda/NPC")),
                item_name(names, a.0, a.1),
                item_name(names, b.0, b.1)
            );
        }
        if let (Some(a), Some(b)) = (main_item(&loc.content), main_item(&content)) {
            out.hints.push(Hint {
                item: item_name(names, b.0, b.1),
                map: loc.map.clone(),
                instead: item_name(names, a.0, a.1),
            });
        }
        for &row in &loc.rows {
            write_content(p, row, &content)?;
        }
    }

    if s.drops {
        let mut rng = Rng::new(&s.seed, "drops");
        let rows: Vec<i32> = repeat.into_iter().collect();
        let before = rows.iter().map(|&r| read_content(p, r)).collect::<Result<Vec<_>>>()?;
        let mut contents = before.clone();
        rng.shuffle(&mut contents);
        // Gdzie po tasowaniu wypada to samo, zamieniamy z kimś, komu to nie szkodzi.
        for i in 0..rows.len() {
            if main_item(&contents[i]) != main_item(&before[i]) {
                continue;
            }
            let other = (0..rows.len()).find(|&j| {
                main_item(&contents[j]) != main_item(&before[i]) && main_item(&contents[i]) != main_item(&before[j])
            });
            if let Some(j) = other {
                contents.swap(i, j);
            }
        }
        for (&r, c) in rows.iter().zip(&contents) {
            write_content(p, r, c)?;
        }
        out.summary.push(t!("Dropy wrogów potasowane: {n}", "Enemy drops shuffled: {n}", n = rows.len()));
        out.droppers = src.npcs;
    }
    Ok(())
}

/// Czasem zamienia broń na jej ulepszoną wersję.
fn upgrade(s: &Settings, p: &Params, names: &Names, c: &mut Content, rng: &mut Rng) {
    for slot in 0..8 {
        let (id, cat) = (c[slot * 7], c[slot * 7 + 1]);
        if cat != CAT_WEAPON || id <= 0 || id % 100 != 0 || id >= 2_000_000 || rng.below(100) >= s.upgrade_chance as usize {
            continue;
        }
        let max = (1..=s.upgrade_max as i32)
            .take_while(|l| names.weapon.contains_key(&(id + l)) && p.tables[WEP].rows.contains_key(&(id + l)))
            .count();
        if max > 0 {
            c[slot * 7] = id + 1 + rng.below(max) as i32;
        }
    }
}

/// Co wypada z którego rodzaju zwykłych wrogów, z szansami.
fn drop_table(p: &Params, names: &Names, out: &mut Output) -> Result<()> {
    let mut table: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    for (model, npc) in &out.droppers {
        let Some(&(_, enemy)) = crate::enemies::NAMES.iter().find(|e| e.0 == model) else { continue };
        for i in 1..=6 {
            let Ok(lot) = p.get("NpcParam", *npc, &format!("itemLotId_{i}")) else { continue };
            if lot <= 0 || !p.table(LOT)?.rows.contains_key(&lot) || p.get(LOT, lot, "getItemFlagId")? >= 0 {
                continue;
            }
            let c = read_content(p, lot)?;
            let total: i32 = (0..8).map(|s| c[s * 7 + 3].max(0)).sum();
            for s in 0..8 {
                let (id, cat, points) = (c[s * 7], c[s * 7 + 1], c[s * 7 + 3]);
                if id > 0 && points > 0 && total > 0 {
                    let chance = points as f64 * 100.0 / total as f64;
                    let chance = if chance < 1.0 { "<1".to_string() } else { format!("{chance:.0}") };
                    table.entry(tr(enemy)).or_default().insert(format!("{} ({chance}%)", item_name(names, cat, id)));
                }
            }
        }
    }
    out.drop_table = table.into_iter().map(|(e, items)| (e.to_string(), items.into_iter().collect())).collect();
    let _ = writeln!(out.spoiler, "\n== {} ==", tr("Kto co daje"));
    for (enemy, items) in &out.drop_table {
        let _ = writeln!(out.spoiler, "{enemy}: {}", items.join(", "));
    }
    Ok(())
}

// ---------------------------------------------------------------- dusze bossów

/// Przepisy u Giant Blacksmitha: zestaw materiałów -> dusza. Tasujemy dusze,
/// więc ta sama dusza daje inną broń.
fn souls(s: &Settings, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    const SETS: &str = "EquipMtrlSetParam";
    const SOULS: std::ops::RangeInclusive<i32> = 700..=711;
    let mut sets = Vec::new();
    let mut before = Vec::new();
    for row in p.rows(SETS)? {
        let soul = p.get(SETS, row, "materialId01")?;
        // 709-711 to dusze z DLC.
        if SOULS.contains(&soul) && (s.dlc_items || soul < 709) {
            sets.push(row);
            before.push(soul);
        }
    }
    let mut rng = Rng::new(&s.seed, "souls");
    let mut after = before.clone();
    for _ in 0..200 {
        rng.shuffle(&mut after);
        if after.iter().zip(&before).all(|(a, b)| a != b) {
            break;
        }
    }
    let _ = writeln!(out.spoiler, "\n== {} ==", tr("Dusze bossów: co z której zrobisz"));
    for (&row, &soul) in sets.iter().zip(&after) {
        p.set(SETS, row, "materialId01", soul as f64)?;
        let mut made = BTreeSet::new();
        for w in p.rows(WEP)? {
            if p.get(WEP, w, "materialSetId")? == row
                && let Some(n) = names.weapon.get(&(w - w % 1000)).or_else(|| names.weapon.get(&w))
            {
                made.insert(n.as_str());
            }
        }
        if made.is_empty() {
            continue;
        }
        let line = format!("{} -> {}", item_name(names, CAT_GOODS, soul), made.into_iter().collect::<Vec<_>>().join(", "));
        let _ = writeln!(out.spoiler, "{line}");
        out.souls.push(line);
    }
    out.souls.sort();
    out.summary.push(t!("Wymiany dusz bossów: {n}", "Boss soul trades: {n}", n = out.souls.len()));
    Ok(())
}

// ---------------------------------------------------------------- sklepy

/// Rzeczy, bez których trudno grać: naprawa, powrót do ogniska i materiały.
const ESSENTIALS: [i32; 6] = [280, 330, 1000, 1010, 1020, 1130];
/// Zwykłe przedmioty, które mogą się trafić w losowym sklepie.
const WARES: [i32; 31] = [
    240, 260, 270, 271, 272, 274, 275, 290, 291, 292, 293, 294, 296, 297, 310, 311, 312, 313, 370,
    380, 401, 402, 403, 404, 405, 406, 407, 408, 409, 500, 501,
];

/// Losowy towar (kategoria sklepu, id) i cena w duszach.
fn random_shops(s: &Settings, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    const S: &str = "ShopLineupParam";
    let mut rng = Rng::new(&s.seed, "shop-random");
    let banned = banned_weapons(s, names);
    let mut weapons: Vec<i32> =
        weapon_list(names).into_iter().map(|w| w.0).filter(|w| !banned.contains(w) && p.tables[WEP].rows.contains_key(w)).collect();
    let mut armor: Vec<i32> =
        p.rows(ARMOR)?.into_iter().filter(|a| (10_000..900_000).contains(a) && a % 1000 == 0 && names.protector.contains_key(a)).collect();
    let mut rings: Vec<i32> = p
        .rows("EquipParamAccessory")?
        .into_iter()
        .filter(|&r| r != 138 && r != 139 && !is_fixed(names, CAT_RING, r) && names.accessory.contains_key(&r))
        .collect();
    let wares: Vec<i32> = WARES.into_iter().filter(|g| names.goods.contains_key(g)).collect();
    for list in [&mut weapons, &mut armor, &mut rings] {
        rng.shuffle(list);
    }
    let mut n = 0;
    for r in p.rows(S)? {
        let (kind, id) = (p.get(S, r, "equipType")?, p.get(S, r, "equipId")?);
        let ammo = kind == 0 && id >= 2_000_000;
        // Klucze, czary i przedmioty przymierzy zostają u swoich kupców.
        let goods = kind == 3 && (ESSENTIALS.contains(&id) || (2000..6000).contains(&id) || (100..120).contains(&id) || id == 385);
        if !(0..=3).contains(&kind) || ammo || goods {
            continue;
        }
        // Broń, zbroja i pierścień pojawiają się w sklepach tylko raz.
        let (kind, id, price) = match rng.below(10) {
            0..=1 => (0, weapons.pop(), 300 + rng.below(78) * 100),
            2..=3 => (1, armor.pop(), 300 + rng.below(58) * 100),
            4 => (2, rings.pop(), 1000 + rng.below(111) * 100),
            _ => (3, rng.pick(&wares), 50 + rng.below(60) * 50),
        };
        let (kind, id) = match id {
            Some(id) => (kind, id),
            None => (3, rng.pick(&wares).context("brak towarów do sklepu")?),
        };
        p.set(S, r, "equipType", kind as f64)?;
        p.set(S, r, "equipId", id as f64)?;
        p.set(S, r, "value", price as f64)?;
        n += 1;
    }
    out.summary.push(t!("Losowe towary w sklepach: {n}", "Random shop goods: {n}"));
    Ok(())
}

fn shops(s: &Settings, p: &mut Params, out: &mut Output) -> Result<()> {
    const S: &str = "ShopLineupParam";
    let mut rng = Rng::new(&s.seed, "shops");
    // Osobno towary nieskończone i limitowane, bo licznik sztuk należy do wiersza.
    let mut groups: [Vec<i32>; 2] = Default::default();
    for r in p.rows(S)? {
        let (kind, id) = (p.get(S, r, "equipType")?, p.get(S, r, "equipId")?);
        let ammo = kind == 0 && id >= 2_000_000;
        let key = kind == 3 && (id >= 2000 && id < 3000);
        if (0..=3).contains(&kind) && !ammo && !key {
            groups[(p.get(S, r, "sellQuantity")? > 0) as usize].push(r);
        }
    }
    let mut n = 0;
    for rows in groups {
        let mut goods = Vec::new();
        for &r in &rows {
            goods.push([p.get(S, r, "equipId")?, p.get(S, r, "equipType")?, p.get(S, r, "value")?]);
        }
        rng.shuffle(&mut goods);
        for (&r, g) in rows.iter().zip(&goods) {
            for (f, v) in ["equipId", "equipType", "value"].into_iter().zip(g) {
                p.set(S, r, f, *v as f64)?;
            }
        }
        n += rows.len();
    }
    out.summary.push(t!("Towary w sklepach potasowane: {n}", "Shop goods shuffled: {n}"));
    Ok(())
}

// ---------------------------------------------------------------- czarna lista broni

/// Bronie i tarcze, które można mieć: podstawowe wersje z nazwą.
pub fn weapon_list(names: &Names) -> Vec<(i32, String)> {
    const SKIP: [&str; 4] = ["Fists", "Dark Hand", "Broken Straight Sword", "Straight Sword Hilt"];
    names
        .weapon
        .iter()
        // Bez pięści, złamanych resztek i broni od razu z plusem.
        .filter(|(id, n)| *id % 1000 == 0 && tool_of(**id).is_some() && !n.contains('+') && !SKIP.contains(&n.as_str()))
        .map(|(&id, n)| (id, n.clone()))
        .collect()
}

/// Zakazane numery razem z bliźniakami: część broni występuje w grze dwa razy
/// pod tą samą nazwą.
fn banned_weapons(s: &Settings, names: &Names) -> BTreeSet<i32> {
    let list = weapon_list(names);
    let banned: BTreeSet<&str> = list.iter().filter(|w| s.banned_weapons.contains(&w.0)).map(|w| w.1.as_str()).collect();
    list.iter().filter(|w| banned.contains(w.1.as_str())).map(|w| w.0).chain(s.banned_weapons.iter().copied()).collect()
}

/// Zamiennik zakazanej broni: inna tego samego rodzaju.
struct WeaponBan {
    banned: BTreeSet<i32>,
    allowed: Vec<i32>,
    rng: Rng,
}

impl WeaponBan {
    fn new(s: &Settings, p: &Params, names: &Names, stream: &str) -> WeaponBan {
        let banned = banned_weapons(s, names);
        let allowed = weapon_list(names)
            .into_iter()
            .map(|w| w.0)
            .filter(|w| !banned.contains(w) && p.tables[WEP].rows.contains_key(w))
            .collect();
        WeaponBan { banned, allowed, rng: Rng::new(&s.seed, stream) }
    }

    /// `None`, gdy broń nie jest zakazana (albo nie ma czym jej zastąpić).
    fn replace(&mut self, id: i32) -> Option<i32> {
        if id <= 0 || !self.banned.contains(&(id - id % 1000)) {
            return None;
        }
        let kind = tool_of(id - id % 1000);
        let same: Vec<i32> = self.allowed.iter().copied().filter(|&w| tool_of(w) == kind).collect();
        self.rng.pick(&same)
    }

    fn apply(&mut self, c: &mut Content) {
        for slot in 0..8 {
            if c[slot * 7 + 1] == CAT_WEAPON
                && let Some(new) = self.replace(c[slot * 7])
            {
                c[slot * 7] = new;
            }
        }
    }
}

/// Zamienia zakazane bronie w pozostałych łupach i sklepach.
fn ban_weapons(s: &Settings, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    let mut ban = WeaponBan::new(s, p, names, "ban-weapons-rest");
    for row in p.rows(LOT)? {
        if CLASS_LOTS.contains(&row) {
            continue;
        }
        for slot in 1..=8 {
            let id = p.get(LOT, row, &format!("lotItemId0{slot}"))?;
            if p.get(LOT, row, &format!("lotItemCategory0{slot}"))? == CAT_WEAPON
                && let Some(new) = ban.replace(id)
            {
                p.set(LOT, row, &format!("lotItemId0{slot}"), new as f64)?;
            }
        }
    }
    const SHOP: &str = "ShopLineupParam";
    for row in p.rows(SHOP)? {
        let id = p.get(SHOP, row, "equipId")?;
        if p.get(SHOP, row, "equipType")? == 0
            && let Some(new) = ban.replace(id)
        {
            p.set(SHOP, row, "equipId", new as f64)?;
        }
    }
    out.summary.push(tr("Czarna lista broni zastosowana").into());
    Ok(())
}

// ---------------------------------------------------------------- klasy i prezenty

#[derive(Clone, Copy, PartialEq)]
enum Tool {
    Melee,
    Shield,
    Bow,
    Catalyst,
    Flame,
    Talisman,
}

fn tool_of(id: i32) -> Option<Tool> {
    Some(match id {
        212000 | 900000..=904999 => return None,
        100_000..=1_199_999 | 1_600_000..=1_699_999 => Tool::Melee,
        1_200_000..=1_249_999 => Tool::Bow,
        1_300_000..=1_309_999 => Tool::Catalyst,
        1_330_000..=1_339_999 => Tool::Flame,
        1_360_000..=1_369_999 => Tool::Talisman,
        1_396_000..=1_397_999 => return None,
        1_400_000..=1_519_999 => Tool::Shield,
        _ => return None,
    })
}

/// Dragonslayer Greatbow strzela tylko wielkimi strzałami, których klasy nie mają.
const NEEDS_GREAT_ARROWS: [i32; 1] = [1203000];

struct Stats {
    values: [i32; 4],
    filter: bool,
}

impl Stats {
    fn can_use(&self, p: &Params, table: &str, row: i32, fields: &[(&str, usize)]) -> bool {
        !self.filter || fields.iter().all(|&(f, stat)| p.get(table, row, f).is_ok_and(|need| need <= self.values[stat]))
    }
}

const WEAPON_NEEDS: [(&str, usize); 4] = [("properStrength", 0), ("properAgility", 1), ("properMagic", 2), ("properFaith", 3)];
const SPELL_NEEDS: [(&str, usize); 2] = [("requirementIntellect", 2), ("requirementFaith", 3)];

fn classes(s: &Settings, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    let mut rng = Rng::new(&s.seed, "classes");
    let banned = banned_weapons(s, names);
    let weapons: Vec<i32> =
        weapon_list(names).into_iter().map(|w| w.0).filter(|w| !banned.contains(w) && p.tables[WEP].rows.contains_key(w)).collect();
    let mut armor: [Vec<i32>; 4] = Default::default();
    for a in p.rows(ARMOR)? {
        if !(10_000..900_000).contains(&a) || a % 1000 != 0 || !names.protector.contains_key(&a) {
            continue;
        }
        for (i, f) in ["headEquip", "bodyEquip", "armEquip", "legEquip"].iter().enumerate() {
            if p.get(ARMOR, a, f)? == 1 {
                armor[i].push(a);
            }
        }
    }
    let spells: Vec<i32> = p.rows("Magic")?.into_iter().filter(|m| names.magic.contains_key(m)).collect();
    let class_lots: Vec<(i32, i32, i32)> = p
        .rows(LOT)?
        .into_iter()
        .filter(|l| CLASS_LOTS.contains(l))
        .map(|l| Ok((l, p.get(LOT, l, "lotItemId01")?, p.get(LOT, l, "lotItemCategory01")?)))
        .collect::<Result<_>>()?;

    let mut swaps = Vec::new();
    for (c, class) in CLASS_NAMES.iter().enumerate() {
        let (real, preview) = (3000 + c as i32, 2000 + c as i32);
        let mut values = [0; 4];
        for (i, f) in ["baseStr", "baseDex", "baseMag", "baseFai"].iter().enumerate() {
            values[i] = p.get(CHARA, real, f)?;
        }
        let stats = Stats { values, filter: s.class_usable && !s.no_requirements };
        let mut lines = Vec::new();

        for slot in ["equip_Wep_Right", "equip_Subwep_Right", "equip_Wep_Left"] {
            let old = p.get(CHARA, real, slot)?;
            let Some(kind) = tool_of(old) else { continue };
            let pool: Vec<i32> = weapons
                .iter()
                .copied()
                .filter(|&w| tool_of(w) == Some(kind) && stats.can_use(p, WEP, w, &WEAPON_NEEDS))
                .filter(|w| !NEEDS_GREAT_ARROWS.contains(w))
                .collect();
            // Czarna lista potrafi wykluczyć wszystko, co klasa udźwignie:
            // wtedy bierzemy cokolwiek tego rodzaju, byle nie zakazane.
            let new = rng
                .pick(&pool)
                .or_else(|| {
                    let any: Vec<i32> =
                        weapons.iter().copied().filter(|w| tool_of(*w) == Some(kind) && !NEEDS_GREAT_ARROWS.contains(w)).collect();
                    banned.contains(&old).then(|| rng.pick(&any)).flatten()
                })
                .unwrap_or(old);
            p.set(CHARA, real, slot, new as f64)?;
            swaps.push((old, new));
            lines.push(item_name(names, CAT_WEAPON, new));
        }

        if s.class_spells {
            let old = p.get(CHARA, real, "equip_Spell_01")?;
            if old > 0 {
                let school = old / 1000;
                let pool: Vec<i32> = spells
                    .iter()
                    .copied()
                    .filter(|&m| m / 1000 == school && stats.can_use(p, "Magic", m, &SPELL_NEEDS))
                    // Na starcie jest jeden slot, więc większy czar by się nie zmieścił.
                    .filter(|&m| p.get("Magic", m, "slotLength").is_ok_and(|n| n <= 1))
                    .collect();
                let new = rng.pick(&pool).unwrap_or(old);
                p.set(CHARA, real, "equip_Spell_01", new as f64)?;
                p.set(CHARA, preview, "equip_Spell_01", new as f64)?;
                lines.push(format!("{}: {}", tr("czar"), names.magic.get(&new).cloned().unwrap_or_default()));
            }
        }

        if s.class_armor {
            for (i, slot) in ["equip_Helm", "equip_Armer", "equip_Gaunt", "equip_Leg"].iter().enumerate() {
                if let Some(a) = rng.pick(&armor[i]) {
                    p.set(CHARA, real, slot, a as f64)?;
                    p.set(CHARA, preview, slot, a as f64)?;
                    lines.push(item_name(names, CAT_ARMOR, a));
                }
            }
        }
        out.classes.push((class.to_string(), lines));
    }

    // Broń klasy leży w Azylu jako znajdźka, więc trzeba podmienić też ją.
    for (lot, id, cat) in class_lots {
        if cat == CAT_WEAPON
            && let Some(&(_, new)) = swaps.iter().find(|&&(old, _)| old == id)
        {
            p.set(LOT, lot, "lotItemId01", new as f64)?;
        }
    }
    let _ = writeln!(out.spoiler, "\n== {} ==", tr("Klasy"));
    for (class, lines) in &out.classes {
        let _ = writeln!(out.spoiler, "{class}: {}", lines.join(", "));
    }
    Ok(())
}

fn gifts(s: &Settings, p: &mut Params, names: &Names, out: &mut Output) -> Result<()> {
    let mut rng = Rng::new(&s.seed, "gifts");
    // (przedmiot, sztuk)
    let goods: [(i32, i32); 16] = [
        (240, 3), (270, 10), (280, 10), (290, 5), (292, 10), (297, 10), (310, 3), (311, 3),
        (330, 10), (374, 10), (380, 5), (401, 3), (404, 2), (406, 1), (500, 5), (501, 2),
    ];
    let goods: Vec<(i32, i32)> = goods.into_iter().filter(|g| names.goods.contains_key(&g.0)).collect();
    let rings: Vec<i32> = p
        .rows("EquipParamAccessory")?
        .into_iter()
        .filter(|&r| {
            r != 138 && r != 139 && !is_fixed(names, CAT_RING, r) && names.accessory.contains_key(&r)
        })
        .collect();
    for row in 2401..=2408 {
        let (text, item, num, ring) = if rng.below(3) == 0 {
            let r = rng.pick(&rings).context("brak pierścieni")?;
            (item_name(names, CAT_RING, r), 0, 0, r)
        } else {
            let (g, n) = rng.pick(&goods).context("brak przedmiotów na prezent")?;
            (format!("{} x{n}", item_name(names, CAT_GOODS, g)), g, n, 0)
        };
        p.set(CHARA, row, "item_01", item as f64)?;
        p.set(CHARA, row, "itemNum_01", num as f64)?;
        p.set(CHARA, row, "equip_Accessory01", ring as f64)?;
        out.gifts.push(text);
    }
    let _ = writeln!(out.spoiler, "\n== {} ==\n{}", tr("Prezenty (w kolejności z menu)"), out.gifts.join("\n"));
    Ok(())
}

// ---------------------------------------------------------------- dodatki

fn extras(s: &Settings, p: &mut Params, out: &mut Output) -> Result<()> {
    for w in p.rows(WEP)? {
        if s.no_requirements {
            for (f, _) in WEAPON_NEEDS {
                p.set(WEP, w, f, 0.0)?;
            }
        }
        if s.weightless {
            p.set(WEP, w, "weight", 0.0)?;
        }
        if s.unbreakable {
            p.set(WEP, w, "durability", 30000.0)?;
            p.set(WEP, w, "durabilityMax", 30000.0)?;
        }
    }
    if s.weightless {
        for a in p.rows(ARMOR)? {
            p.set(ARMOR, a, "weight", 0.0)?;
        }
    }
    if s.no_requirements {
        for m in p.rows("Magic")? {
            for (f, _) in SPELL_NEEDS {
                p.set("Magic", m, f, 0.0)?;
            }
        }
    }
    if s.cheap_upgrades {
        for r in p.rows("EquipMtrlSetParam")? {
            for i in 1..=5 {
                let f = format!("itemNum0{i}");
                if p.get("EquipMtrlSetParam", r, &f)? > 1 {
                    p.set("EquipMtrlSetParam", r, &f, 1.0)?;
                }
            }
        }
    }
    if s.souls_mult > 1 {
        for (table, fields) in [("NpcParam", &["getSoul"][..]), ("GameAreaParam", &["bonusSoul_single", "bonusSoul_multi"][..])] {
            for r in p.rows(table)? {
                for f in fields {
                    let v = p.getf(table, r, f)?;
                    p.set(table, r, f, v * s.souls_mult as f64)?;
                }
            }
        }
    }
    let on: Vec<&str> = [
        (s.no_requirements, tr("bez wymagań")),
        (s.weightless, tr("zerowa waga")),
        (s.unbreakable, tr("niezniszczalne bronie")),
        (s.cheap_upgrades, tr("tanie ulepszenia")),
        (s.souls_mult > 1, tr("więcej dusz")),
    ]
    .iter()
    .filter(|x| x.0)
    .map(|x| x.1)
    .collect();
    if !on.is_empty() {
        out.summary.push(t!("Dodatki: {list}", "Extras: {list}", list = on.join(", ")));
    }
    Ok(())
}

/// Wysokość i promień ciała przeciwnika.
pub fn body(p: &Params, npc: i32) -> Result<(f64, f64)> {
    Ok((p.getf("NpcParam", npc, "hitHeight")?, p.getf("NpcParam", npc, "hitRadius")?))
}

/// Czy przeciwnik mieści się tam, gdzie stał ktoś o rozmiarze `spot`.
pub fn fits(enemy: (f64, f64), spot: (f64, f64)) -> bool {
    const SLACK: f64 = 1.2;
    enemy.0 <= spot.0 * SLACK && enemy.1 <= spot.1 * SLACK
}

/// Tasowanie z ograniczeniem: zaczyna od układu oryginalnego i przyjmuje tylko
/// takie zamiany, po których obaj nadal się mieszczą.
pub(crate) fn fitted_shuffle(order: &mut [usize], sizes: &[(f64, f64)], rng: &mut Rng) {
    for _ in 0..order.len() * 40 {
        let (i, j) = (rng.below(order.len()), rng.below(order.len()));
        if fits(sizes[order[j]], sizes[i]) && fits(sizes[order[i]], sizes[j]) {
            order.swap(i, j);
        }
    }
}
