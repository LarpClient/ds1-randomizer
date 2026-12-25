//! Boss Randomizer: bossowie zamieniają się arenami.
//!
//! Na arenie zostaje ten sam identyfikator zdarzeń, więc śmierć bossa nadal
//! otwiera mgłę i daje nagrodę. Zmienia się model, parametry, AI i imię.

use crate::game::{PARAM_PATH, Params};
use crate::randomizer::{Output, Rng, Settings, original};
use crate::{formats::*, msb};
use anyhow::{Context, Result, bail, ensure};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

pub struct Boss {
    pub name: &'static str,
    pub map: &'static str,
    pub entity: i32,
    pub model: &'static str,
    /// Wielkość: 1 człowiek, 2 duży, 3 ogromny.
    pub size: u8,
    /// Największa wielkość, jaka mieści się na jego arenie.
    arena: u8,
    /// Etap gry w skali 1-15.
    pub tier: i32,
    /// Łagodny na tyle, by stanąć na początku gry.
    pub easy: bool,
    /// Jedna z dwóch pierwszych walk w grze.
    pub early: bool,
    /// Walka mocno związana z areną: tylko z opcją "wszyscy bossowie".
    pub risky: bool,
}

impl Boss {
    pub fn dlc(&self) -> bool {
        self.map.starts_with("m12_01")
    }
    /// Imię w grze ma numer modelu; duży Ornstein dzieli je ze zwykłym.
    pub fn name_id(&self) -> u16 {
        if self.model == "c5271" { 5270 } else { self.model[1..].parse().unwrap_or(0) }
    }
}

const fn boss(name: &'static str, map: &'static str, entity: i32, model: &'static str, size: u8, arena: u8, tier: i32) -> Boss {
    Boss { name, map, entity, model, size, arena, tier, easy: false, early: false, risky: false }
}
const fn easy(mut b: Boss, early: bool) -> Boss {
    b.easy = true;
    b.early = early;
    b
}
const fn risky(mut b: Boss) -> Boss {
    b.risky = true;
    b
}

/// Bed of Chaos, Four Kings i Ceaseless Discharge nie są losowani: ich walka
/// to kilka obiektów albo sama arena.
pub const BOSSES: [Boss; 25] = [
    easy(boss("Asylum Demon", "m18_01_00_00", 1810800, "c2232", 2, 2, 1), true),
    easy(boss("Taurus Demon", "m10_01_00_00", 1010700, "c2250", 2, 2, 2), true),
    easy(boss("Capra Demon", "m10_01_00_00", 1010750, "c2240", 1, 1, 3), false),
    boss("Chaos Witch Quelaag", "m14_00_00_00", 1400800, "c5280", 3, 3, 5),
    boss("Great Grey Wolf Sif", "m12_00_00_00", 1200800, "c5210", 2, 3, 5),
    boss("Demon Firesage", "m14_01_00_00", 1410400, "c2231", 2, 3, 9),
    boss("Stray Demon", "m18_01_00_00", 1810810, "c2230", 2, 3, 13),
    boss("Sanctuary Guardian", "m12_01_00_00", 1210800, "c3471", 2, 3, 12),
    boss("Knight Artorias", "m12_01_00_00", 1210820, "c4100", 1, 3, 13),
    boss("Manus", "m12_01_00_00", 1210840, "c4500", 3, 3, 14),
    boss("Gwyn", "m18_00_00_00", 1800800, "c5370", 1, 3, 15),
    risky(boss("Bell Gargoyle", "m10_01_00_00", 1010800, "c5350", 2, 3, 3)),
    risky(boss("Gaping Dragon", "m10_00_00_00", 1000800, "c5260", 3, 3, 4)),
    risky(boss("Moonlight Butterfly", "m12_00_00_00", 1200801, "c3230", 2, 2, 4)),
    risky(boss("Iron Golem", "m15_00_00_00", 1500800, "c2320", 3, 3, 7)),
    risky(boss("Ornstein", "m15_01_00_00", 1510800, "c5270", 1, 3, 8)),
    risky(boss("Smough", "m15_01_00_00", 1510810, "c2360", 2, 3, 8)),
    risky(boss("Gwyndolin", "m15_01_00_00", 1510650, "c5320", 1, 3, 9)),
    risky(boss("Crossbreed Priscilla", "m11_00_00_00", 1100160, "c2730", 2, 3, 8)),
    risky(boss("Pinwheel", "m13_00_00_00", 1300800, "c3320", 1, 3, 4)),
    risky(boss("Gravelord Nito", "m13_01_00_00", 1310800, "c5220", 3, 3, 11)),
    risky(boss("Centipede Demon", "m14_01_00_00", 1410700, "c5200", 3, 3, 10)),
    risky(boss("Seath the Scaleless", "m17_00_00_00", 1700800, "c5290", 3, 3, 12)),
    risky(boss("Black Dragon Kalameet", "m12_01_00_00", 1210401, "c4510", 3, 3, 14)),
    risky(boss("Super Ornstein", "m15_01_00_00", 1510801, "c5271", 2, 3, 9)),
];

/// Mapy, które mają drugi wariant z tymi samymi postaciami.
fn variants(map: &str) -> Vec<String> {
    let mut v = vec![map.to_string()];
    if map == "m12_00_00_00" {
        v.push("m12_00_00_01".into());
    }
    v
}

/// Pary (arena, kto na niej stanie) jako indeksy w `BOSSES`.
pub fn assign(s: &Settings) -> Result<Vec<(usize, usize)>> {
    let mut rng = Rng::new(&s.seed, "bosses");
    let banned = |i: usize| s.banned_bosses.contains(BOSSES[i].name);
    let in_pool = |i: usize| (s.all_bosses || !BOSSES[i].risky) && (s.dlc_bosses || !BOSSES[i].dlc());
    // Arena zakazanego bossa musi dostać kogoś innego, nawet spoza puli.
    let arenas_in: Vec<usize> = (0..BOSSES.len()).filter(|&i| in_pool(i) || banned(i)).collect();
    let donors: Vec<usize> = (0..BOSSES.len()).filter(|&i| in_pool(i) && !banned(i)).collect();
    ensure!(!donors.is_empty(), crate::lang::tr("czarna lista wyklucza wszystkich bossów"));
    let strict = !arenas_in.iter().any(|&i| banned(i));
    let allowed = |arena: usize, donor: usize| {
        let (a, d) = (&BOSSES[arena], &BOSSES[donor]);
        arena != donor && (!s.size_limit || d.size <= a.arena) && (!s.easy_bosses || !a.early || d.easy)
    };
    'attempt: for _ in 0..1000 {
        let mut arenas = arenas_in.clone();
        rng.shuffle(&mut arenas);
        // Najpierw areny z najmniejszym wyborem.
        arenas.sort_by_key(|&a| donors.iter().filter(|&&d| allowed(a, d)).count());
        let mut free = donors.clone();
        let mut pairs = Vec::new();
        for a in arenas {
            let mut options: Vec<usize> = free.iter().copied().filter(|&d| allowed(a, d)).collect();
            if options.is_empty() {
                if strict {
                    continue 'attempt;
                }
                // Przy czarnej liście ktoś może stanąć na dwóch arenach.
                options = donors.iter().copied().filter(|&d| allowed(a, d)).collect();
            }
            if options.is_empty() {
                options = donors.iter().copied().filter(|&d| d != a).collect();
            }
            // Został tylko gospodarz areny: walka zostaje, jak była.
            let Some(d) = rng.pick(&options) else { continue };
            free.retain(|&x| x != d);
            pairs.push((a, d));
        }
        pairs.sort();
        return Ok(pairs);
    }
    bail!("nie udało się rozlosować bossów dla tego seeda")
}

/// Plik w tej wersji, która już czeka na zapis, albo oryginalny.
pub(crate) fn current(game: &Path, out: &Output, rel: &str) -> Result<Vec<u8>> {
    match out.files.iter().find(|f| f.0 == Path::new(rel)) {
        Some(f) => Ok(f.1.clone()),
        None => std::fs::read(original(game, rel)).with_context(|| format!("nie mogę odczytać {rel}")),
    }
}

pub(crate) fn put(out: &mut Output, rel: &str, data: Vec<u8>) {
    match out.files.iter_mut().find(|f| f.0 == Path::new(rel)) {
        Some(f) => f.1 = data,
        None => out.files.push((rel.into(), data)),
    }
}

struct Look {
    npc: i32,
    think: i32,
}

type Pairs = [(usize, usize)];

pub fn randomize(s: &Settings, game: &Path, mut params: Option<&mut Params>, out: &mut Output) -> Result<()> {
    let pairs = assign(s)?;

    // Stan wyjściowy każdego bossa.
    let mut maps = Vec::new();
    let mut looks = Vec::new();
    for b in &BOSSES {
        let d = std::fs::read(original(game, &format!("map/MapStudio/{}.msb", b.map)))?;
        let e = msb::enemies(&d)
            .into_iter()
            .find(|e| e.entity == b.entity)
            .with_context(|| format!("na mapie {} nie ma bossa {}", b.map, b.name))?;
        anyhow::ensure!(e.model == b.model, "{}: mapa jest już zmieniona przez inny mod", b.name);
        looks.push(Look { npc: e.npc, think: e.think });
        maps.push(d);
    }

    let _ = writeln!(out.spoiler, "\n== {} ==", crate::lang::tr("Bossowie"));
    for &(arena, donor) in &pairs {
        let (a, d) = (&BOSSES[arena], &BOSSES[donor]);
        for map in variants(a.map) {
            let rel = format!("map/MapStudio/{map}.msb");
            let (mut data, model) = msb::add_model(&current(game, out, &rel)?, &maps[donor], d.model)
                .with_context(|| format!("brak modelu {}", d.model))?;
            let e = msb::enemies(&data).into_iter().find(|e| e.entity == a.entity).context("zgubiony boss")?;
            data[e.entry + 12..e.entry + 16].copy_from_slice(&(model as u32).to_le_bytes());
            data[e.data + 8..e.data + 12].copy_from_slice(&looks[donor].think.to_le_bytes());
            data[e.data + 12..e.data + 16].copy_from_slice(&looks[donor].npc.to_le_bytes());
            if let Some(at) = floor(&data, a.name) {
                for (i, v) in at.into_iter().enumerate() {
                    data[e.entry + 0x14 + i * 4..e.entry + 0x18 + i * 4].copy_from_slice(&v.to_le_bytes());
                }
            }
            put(out, &rel, data);
        }
        out.moves.insert((a.map.to_string(), d.map.to_string(), d.model.to_string()));
        let line = format!("{} -> {}", a.name, d.name);
        let _ = writeln!(out.spoiler, "{line}");
        out.bosses.push(line);
    }

    // Oryginalne parametry: host areny mógł już zostać nadpisany jako czyjś dawca.
    let source = Params::load(&original(game, PARAM_PATH), game)?;
    if let Some(p) = params.as_deref_mut() {
        // Gwyndolina wrogim robi dopiero skrypt jego areny. Gdzie indziej
        // stałby bezczynnie, więc dostaje drużynę bossa w parametrach.
        for &(_, donor) in &pairs {
            if BOSSES[donor].name == "Gwyndolin" {
                p.set("NpcParam", looks[donor].npc, "teamType", 1.0)?;
                p.set("NpcParam", looks[donor].npc, "npcType", 1.0)?;
            }
        }
    }
    if let Some(p) = params.as_deref_mut().filter(|_| s.scaling) {
        // Kto stoi na dwóch arenach, dostaje siłę tej wcześniejszej.
        let mut by_tier = pairs.clone();
        by_tier.sort_by_key(|&(arena, _)| BOSSES[arena].tier);
        let mut done = BTreeSet::new();
        for &(arena, donor) in by_tier.iter().filter(|&&(_, donor)| done.insert(donor)) {
            scale(p, &source, looks[donor].npc, looks[arena].npc)?;
        }
    }
    patch_events(game, &pairs, out)?;
    // Numer skryptu walki bierzemy z parametrów AI, nie z numeru modelu.
    let goals = looks.iter().map(|l| source.get("NpcThinkParam", l.think, "battleGoalID")).collect::<Result<Vec<_>>>()?;
    ai_scripts(game, &pairs, &goals, out)?;
    out.summary.push(crate::t!("Bossowie zamienieni: {n}", "Bosses swapped: {n}", n = pairs.len()));
    Ok(())
}

/// Mnożniki etapu gry (HP, obrażenia, obrona) to efekty 7001-7015 w parametrach postaci.
pub const AREA_SCALING: std::ops::RangeInclusive<i32> = 7000..=7200;

/// Boss dostaje siłę gospodarza areny: jego HP, obronę i mnożnik etapu.
fn scale(p: &mut Params, source: &Params, npc: i32, host: i32) -> Result<()> {
    p.set("NpcParam", npc, "hp", source.get("NpcParam", host, "hp")? as f64)?;
    for f in ["def_phys", "def_slash", "def_blow", "def_thrust", "def_mag", "def_fire", "def_thunder"] {
        let v = source.get("NpcParam", host, f)?;
        // 9999 to pełna odporność gospodarza (np. na ogień), jej nie dziedziczymy.
        if v < 9999 {
            p.set("NpcParam", npc, f, v as f64)?;
        }
    }
    // Obrażenia i obrona bossa z końcówki siedzą w jego mnożniku, więc go podmieniamy.
    let scaling = |x: &Params, row: i32| -> Result<Vec<(String, i32)>> {
        let mut found = Vec::new();
        for i in 0..8 {
            let field = format!("spEffectID{i}");
            let id = x.get("NpcParam", row, &field)?;
            if AREA_SCALING.contains(&id) {
                found.push((field, id));
            }
        }
        Ok(found)
    };
    let theirs = scaling(source, host)?.first().map(|x| x.1).unwrap_or(-1);
    let mut mine: Vec<String> = scaling(source, npc)?.into_iter().map(|x| x.0).collect();
    if mine.is_empty() && theirs > 0 {
        for i in 0..8 {
            let field = format!("spEffectID{i}");
            if source.get("NpcParam", npc, &field)? <= 0 {
                mine.push(field);
                break;
            }
        }
    }
    for (i, field) in mine.iter().enumerate() {
        p.set("NpcParam", npc, field, if i == 0 { theirs as f64 } else { -1.0 })?;
    }
    let new_game_plus = source.get("NpcParam", host, "GameClearSpEffectID")?;
    p.set("NpcParam", npc, "GameClearSpEffectID", new_game_plus as f64)
}

/// Niektórzy bossowie startują na wieży, dachu albo w powietrzu i zeskakują
/// własną animacją. Zastępca jej nie ma, więc od razu stawiamy go na podłodze.
pub fn floor(d: &[u8], arena: &str) -> Option<[f32; 3]> {
    let region = |id: i32| {
        msb::sections(d)[2].iter().find_map(|&e| {
            (i32le(d, e + u32le(d, e + 0x34) as usize) == id)
                .then(|| [0x10, 0x14, 0x18].map(|o| f32::from_bits(u32le(d, e + o))))
        })
    };
    match arena {
        "Taurus Demon" => region(1012700),
        "Moonlight Butterfly" => region(1202243),
        "Gaping Dragon" => Some([-168.0, -100.0, 5.0]),
        _ => None,
    }
}

/// Kryształ Seatha robi stojącego na arenie nieśmiertelnym i daje mu
/// regenerację, a zdejmuje to dopiero po sygnale z animacji samego Seatha.
pub const SEATH_CRYSTAL_EVENT: i32 = 11705396;

/// Zamienia pierwszą instrukcję zdarzenia na „zakończ”, więc reszta się nie wykona.
fn end_event_at_start(d: &mut [u8], event: i32) -> Result<()> {
    let u = |d: &[u8], i: usize| u32le(d, i * 4) as usize;
    let (events, table, instructions, args) = (u(d, 4), u(d, 5), u(d, 7), u(d, 17));
    let e = (0..events)
        .map(|i| table + i * 0x1C)
        .find(|&e| i32le(d, e) == event)
        .context("brak zdarzenia kryształu Seatha")?;
    let first = instructions + u32le(d, e + 8) as usize;
    let at = args + u32le(d, first + 12) as usize;
    d[first..first + 4].copy_from_slice(&1000i32.to_le_bytes());
    d[first + 4..first + 8].copy_from_slice(&4i32.to_le_bytes());
    d[first + 8..first + 12].copy_from_slice(&4u32.to_le_bytes());
    d[at..at + 4].fill(0);
    Ok(())
}

/// Poprawki w skryptach zdarzeń aren, na których stoi ktoś inny.
fn patch_events(game: &Path, pairs: &Pairs, out: &mut Output) -> Result<()> {
    let names: BTreeSet<&str> = pairs.iter().map(|&(a, _)| BOSSES[a].map).collect();
    for map in names {
        let rel = format!("event/{map}.emevd.dcx");
        let raw = current(game, out, &rel)?;
        let mut d = dcx_decompress(&raw)?;
        let (count, at, args) = (u32le(&d, 0x18) as usize, u32le(&d, 0x1C) as usize, u32le(&d, 0x44) as usize);
        let mut changed = false;
        for i in 0..count {
            let o = at + i * 0x18;
            let (bank, id, len) = (i32le(&d, o), i32le(&d, o + 4), u32le(&d, o + 8) as usize);
            if len < 8 {
                continue;
            }
            let a = args + i32le(&d, o + 12) as usize;
            // Zwykle postać jest pierwszym argumentem, przy pasku HP drugim.
            let entity = i32le(&d, if (bank, id) == (2003, 11) { a + 4 } else { a });
            let Some(&(_, donor)) = pairs.iter().find(|&&(x, _)| BOSSES[x].map == map && BOSSES[x].entity == entity) else {
                continue;
            };
            match (bank, id) {
                // Imię na pasku zdrowia.
                (2003, 11) if len >= 12 => d[a + 10..a + 12].copy_from_slice(&BOSSES[donor].name_id().to_le_bytes()),
                // Nie czekaj na koniec animacji, której zastępca może nie mieć.
                (2003, 18) if len >= 12 => d[a + 9] = 0,
                // Bez pozy oczekiwania właściwej dla oryginału.
                (2004, 9) => d[a + 4..a + len].fill(0xFF),
                // Azyl: zamiast na balkon boss trafia od razu na dół.
                (2004, 41) if len >= 12 && i32le(&d, a + 8) == 1812305 => {
                    d[a + 8..a + 12].copy_from_slice(&1812300i32.to_le_bytes())
                }
                _ => continue,
            }
            changed = true;
        }
        if pairs.iter().any(|&(a, _)| BOSSES[a].map == map && BOSSES[a].name == "Seath the Scaleless") {
            end_event_at_start(&mut d, SEATH_CRYSTAL_EVENT)?;
            changed = true;
        }
        if changed {
            put(out, &rel, dcx_compress(&raw, &d)?);
        }
    }
    Ok(())
}

// ---------------------------------------------------------------- AI

type BndEntry = (u8, i32, Vec<u8>, Vec<u8>);

pub(crate) struct Bundle {
    pub(crate) raw: Vec<u8>,
    pub(crate) header: Vec<u8>,
    pub(crate) files: Vec<BndEntry>,
}

impl Bundle {
    pub(crate) fn has(&self, file: &str) -> bool {
        self.files.iter().any(|f| has_suffix(&f.2, file))
    }
}

pub(crate) fn open_bundle(raw: Vec<u8>) -> Result<Bundle> {
    let d = dcx_decompress(&raw)?;
    let files = bnd3_files(&d)?
        .iter()
        .enumerate()
        .map(|(i, f)| {
            let name_at = u32le(&d, 0x20 + i * 0x18 + 16) as usize;
            (d[0x20 + i * 0x18], f.id, zbytes(&d, name_at), d[f.offset..f.offset + f.size].to_vec())
        })
        .collect();
    Ok(Bundle { raw, header: d[..0x20].to_vec(), files })
}

fn has_suffix(name: &[u8], suffix: &str) -> bool {
    name.ends_with(suffix.as_bytes())
}

/// Lista nazw globalnych: tablica wskaźników zakończona zerem i napisy.
fn read_gnl(d: &[u8]) -> Vec<Vec<u8>> {
    let mut out = Vec::new();
    let mut i = 0;
    while u32le(d, i) != 0 {
        out.push(zbytes(d, u32le(d, i) as usize));
        i += 4;
    }
    out
}

fn write_gnl(names: &[Vec<u8>]) -> Vec<u8> {
    let mut at = (names.len() + 1) * 4;
    let mut out = Vec::new();
    for n in names {
        out.extend((at as u32).to_le_bytes());
        at += n.len() + 1;
    }
    out.extend([0; 4]);
    for n in names {
        out.extend(n);
        out.push(0);
    }
    out
}

struct Goal {
    id: i32,
    name: Vec<u8>,
    logic_name: Option<Vec<u8>>,
    flags: [u8; 4],
}

fn read_info(d: &[u8]) -> Vec<Goal> {
    (0..u32le(d, 8) as usize)
        .map(|i| {
            let o = 16 + i * 16;
            let logic = u32le(d, o + 8) as usize;
            Goal {
                id: i32le(d, o),
                name: zbytes(d, u32le(d, o + 4) as usize),
                logic_name: (logic != 0).then(|| zbytes(d, logic)),
                flags: d[o + 12..o + 16].try_into().unwrap(),
            }
        })
        .collect()
}

fn write_info(original: &[u8], goals: &[Goal]) -> Vec<u8> {
    let mut at = 16 + goals.len() * 16;
    let mut table = original[..8].to_vec();
    table.extend((goals.len() as u32).to_le_bytes());
    table.extend(&original[12..16]);
    let mut strings = Vec::new();
    for g in goals {
        let mut string = |s: &Vec<u8>| {
            let here = at as u32;
            strings.extend(s);
            strings.push(0);
            at += s.len() + 1;
            here
        };
        let name = string(&g.name);
        let logic = g.logic_name.as_ref().map(&mut string).unwrap_or(0);
        table.extend(g.id.to_le_bytes());
        table.extend(name.to_le_bytes());
        table.extend(logic.to_le_bytes());
        table.extend(g.flags);
    }
    table.extend(strings);
    table
}

fn script_path(map: &str) -> String {
    format!("script/{map}.luabnd.dcx")
}

/// Dokłada do paczki AI areny skrypt walki nowego bossa.
fn ai_scripts(game: &Path, pairs: &Pairs, goals: &[i32], out: &mut Output) -> Result<()> {
    let common = open_bundle(std::fs::read(original(game, "script/aiCommon.luabnd.dcx"))?)?;
    let targets: BTreeSet<&str> = pairs.iter().map(|&(a, _)| BOSSES[a].map).collect();
    for map in targets {
        for variant in variants(map) {
            let rel = script_path(&variant);
            // m12_00_00_01 nie ma własnej paczki skryptów.
            if !game.join(&rel).exists() {
                continue;
            }
            let mut bundle = open_bundle(current(game, out, &rel)?)?;
            let mut changed = false;
            for &(arena, donor) in pairs {
                if BOSSES[arena].map != map {
                    continue;
                }
                let goal = goals[donor];
                let file = format!("{goal}_battle.lua");
                if common.files.iter().chain(&bundle.files).any(|f| has_suffix(&f.2, &file)) {
                    continue;
                }
                let source = open_bundle(std::fs::read(original(game, &script_path(BOSSES[donor].map)))?)?;
                merge(&mut bundle, &source, goal, &file)
                    .with_context(|| format!("nie mogę przenieść AI: {}", BOSSES[donor].name))?;
                changed = true;
            }
            if changed {
                let data = bnd3_write(&bundle.header, &bundle.files);
                put(out, &rel, dcx_compress(&bundle.raw, &data)?);
            }
        }
    }
    Ok(())
}

pub(crate) fn merge(target: &mut Bundle, source: &Bundle, goal: i32, file: &str) -> Result<()> {
    let script = source.files.iter().find(|f| has_suffix(&f.2, file)).context("brak skryptu")?.clone();
    // Skrypty stoją przed listami (identyfikatory od 1000000).
    let at = target.files.iter().position(|f| f.1 >= 1_000_000).unwrap_or(target.files.len());
    let id = target.files[..at].iter().map(|f| f.1).max().unwrap_or(1000) + 1;
    target.files.insert(at, (script.0, id, script.2, script.3));

    let find = |files: &[BndEntry], ext: &str| files.iter().position(|f| has_suffix(&f.2, ext));
    let (Some(tg), Some(sg)) = (find(&target.files, ".luagnl"), find(&source.files, ".luagnl")) else {
        bail!("brak listy nazw")
    };
    let mut names = read_gnl(&target.files[tg].3);
    for n in read_gnl(&source.files[sg].3) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    target.files[tg].3 = write_gnl(&names);

    let (Some(ti), Some(si)) = (find(&target.files, ".luainfo"), find(&source.files, ".luainfo")) else {
        bail!("brak listy celów AI")
    };
    let mut goals = read_info(&target.files[ti].3);
    for g in read_info(&source.files[si].3) {
        if (goal..goal + 100).contains(&g.id) && !goals.iter().any(|x| x.id == g.id) {
            goals.push(g);
        }
    }
    goals.sort_by_key(|g| g.id);
    target.files[ti].3 = write_info(&target.files[ti].3, &goals);
    Ok(())
}
