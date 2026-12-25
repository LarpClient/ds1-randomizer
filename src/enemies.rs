//! Enemy Randomizer: zwykli wrogowie, z tej samej mapy albo z całej gry.

use crate::bosses::{BOSSES, Bundle, current, merge, open_bundle, put};
use crate::game::{PARAM_PATH, Params};
use crate::randomizer::{Output, Rng, Settings, body, fits, original};
use crate::{formats::*, msb};
use anyhow::{Context, Result};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::Path;

/// Ile nowych rodzajów wrogów dostaje jedna mapa. Więcej grozi brakiem pamięci w grze.
pub const NEW_MODELS: usize = 6;

/// Zwykli wrogowie, których można wykluczyć: model i nazwa.
pub const NAMES: [(&str, &str); 81] = [
    ("c1200", "Szczur"),
    ("c1201", "Mały szczur"),
    ("c1202", "Wielki szczur"),
    ("c1203", "Śnieżny szczur"),
    ("c2060", "Ghul z włócznią (Blighttown)"),
    ("c2260", "Strażnik Anor Londo (c2260)"),
    ("c2270", "Grzyb-gigant"),
    ("c2280", "Mały grzyb"),
    ("c2300", "Wędrowny demon (Titanite Demon)"),
    ("c2310", "Olbrzym z Painted World"),
    ("c2330", "Bestia z Darkroot"),
    ("c2370", "Rycerz z archiwów (c2370)"),
    ("c2380", "Gliniana figura"),
    ("c2390", "Darkwraith"),
    ("c2400", "Zabójca"),
    ("c2410", "Biały rycerz"),
    ("c2430", "Ruchomy posąg"),
    ("c2500", "Hollow"),
    ("c2520", "Hollow złodziej"),
    ("c2530", "Hollow strzelec (Blighttown)"),
    ("c2540", "Hollow z bombami"),
    ("c2550", "Hollow w ciężkiej zbroi"),
    ("c2560", "Rycerz z rapierem"),
    ("c2570", "Ciężki rycerz z maczugą"),
    ("c2650", "Hollow z katakumb"),
    ("c2660", "Rzeźnik"),
    ("c2670", "Duch (New Londo)"),
    ("c2680", "Duch bez nóg (New Londo)"),
    ("c2690", "Człowiek-wąż"),
    ("c2700", "Człowiek-wąż mag"),
    ("c2710", "Kryształowy golem"),
    ("c2711", "Złoty kryształowy golem"),
    ("c2790", "Czarny rycerz (Kiln)"),
    ("c2792", "Czarny rycerz z mieczem"),
    ("c2793", "Czarny rycerz z wielkim mieczem"),
    ("c2794", "Czarny rycerz z toporem"),
    ("c2795", "Czarny rycerz z halabardą"),
    ("c2800", "Kryształowy hollow"),
    ("c2810", "Infested (Blighttown)"),
    ("c2811", "Infested z głazem"),
    ("c2830", "Falanga"),
    ("c2840", "Tłum hollowów z pochodnią"),
    ("c2860", "Gigant z Sen's Fortress"),
    ("c2870", "Gigant-rycerz (Anor Londo)"),
    ("c2900", "Szkielet"),
    ("c2910", "Wielki szkielet"),
    ("c2930", "Koło-szkielet (Bonewheel)"),
    ("c2940", "Mały szkielet"),
    ("c2950", "Szkielet bestii"),
    ("c2960", "Totem (Tomb of the Giants)"),
    ("c3090", "Ogr z Blighttown"),
    ("c3200", "Stwór z Depths (c3200)"),
    ("c3220", "Pasożyt (Chaos)"),
    ("c3240", "Pomnik z Izalith"),
    ("c3250", "Królowa Izalith (c3250)"),
    ("c3270", "Bazyliszek"),
    ("c3300", "Kryształowa jaszczurka"),
    ("c3330", "Pisaca"),
    ("c3340", "Pies"),
    ("c3341", "Ognisty pies"),
    ("c3350", "Chodzące drzewo"),
    ("c3370", "Żaba drzewna (c3370)"),
    ("c3380", "Pijawka"),
    ("c3390", "Kret z Demon Ruins"),
    ("c3400", "Mały pająk"),
    ("c3410", "Żabokoty (Darkroot)"),
    ("c3460", "Opancerzony dzik"),
    ("c3461", "Opancerzony dzik (archiwa)"),
    ("c3480", "Robak z lawy (Taurus Worm)"),
    ("c3500", "Meduza"),
    ("c3520", "Wiwerna"),
    ("c4090", "Snajper z Oolacile"),
    ("c4120", "Rycerz z DLC"),
    ("c4130", "Bestia z DLC"),
    ("c4150", "Sługa otchłani"),
    ("c4160", "Czarownik otchłani"),
    ("c4170", "Zjawa człowieczeństwa (mała)"),
    ("c4171", "Zjawa człowieczeństwa (średnia)"),
    ("c4172", "Zjawa człowieczeństwa (duża)"),
    ("c4180", "Więzień z łańcuchem"),
    ("c4190", "Pies Czarnego Smoka (DLC)"),
];

/// Etap gry danej mapy w skali 1-15.
fn tier(map: &str) -> i32 {
    match &map[..6] {
        "m18_01" => 1,
        "m10_01" | "m10_02" => 2,
        "m10_00" => 4,
        "m12_00" | "m13_00" => 5,
        "m14_00" => 6,
        "m15_00" => 7,
        "m16_00" => 8,
        "m11_00" | "m14_01" | "m15_01" => 9,
        "m13_01" => 10,
        "m13_02" | "m17_00" => 11,
        _ => 13,
    }
}

/// Modele bossów, których nie ma w tabeli Boss Randomizera.
const OTHER_BOSSES: [&str; 4] = ["c5250", "c5390", "c5400", "c5401"];

fn boss_model(model: &str) -> bool {
    OTHER_BOSSES.contains(&model) || BOSSES.iter().any(|b| b.model == model)
}

/// Mimik i wędrujące duchy to elementy skryptów, nie zwykli przeciwnicy.
const GIMMICKS: [&str; 3] = ["c2780", "c3490", "c3491"];

/// Czy wróg upuszcza coś, co da się zdobyć tylko raz (np. klucz do celi).
fn unique_drop(p: &Params, npc: i32) -> bool {
    (1..=6).any(|i| {
        let lot = p.get("NpcParam", npc, &format!("itemLotId_{i}")).unwrap_or(-1);
        lot > 0 && p.get("ItemLotParam", lot, "getItemFlagId").is_ok_and(|flag| flag >= 0)
    })
}

/// Zwykli wrogowie: wrodzy, dający dusze, bez unikalnego łupu i nie bossowie.
/// Wielu z nich ma identyfikator zdarzeń (w Azylu wszyscy), więc sam
/// identyfikator nie wyklucza. Bossowie chodzący po grze jako zwykli
/// (np. Taurus w Demon Ruins) odpadają, żeby nie mieszali się ze zwykłymi.
pub fn ordinary(d: &[u8], p: &Params, scripted_ids: &BTreeSet<i32>) -> Vec<msb::Enemy> {
    let field = |npc: i32, f: &str| p.get("NpcParam", npc, f).unwrap_or(-1);
    msb::enemies(d)
        .into_iter()
        .filter(|e| {
            let model = e.model.as_str();
            // Modele c5xxx z identyfikatorem to postacie ze skryptów walk.
            let scripted = e.entity != -1 && model.starts_with("c5");
            !["c0000", "c1000"].contains(&model)
                && !GIMMICKS.contains(&model)
                && !boss_model(model)
                && !scripted
                && !(e.entity > 0 && scripted_ids.contains(&e.entity))
                && e.npc > 0
                && e.think > 0
                && field(e.npc, "teamType") == 0
                && field(e.npc, "npcType") == 0
                && field(e.npc, "getSoul") > 0
                && !unique_drop(p, e.npc)
        })
        .collect()
}

/// Postacie z mapy, których zachowanie zależy od ich własnych animacji.
pub fn scripted(game: &Path, map: &str) -> Result<BTreeSet<i32>> {
    // Wariant z dodatkiem korzysta ze skryptu podstawowej mapy.
    let map = if map == "m12_00_00_01" { "m12_00_00_00" } else { map };
    let rel = format!("event/{map}.emevd.dcx");
    if !game.join(&rel).exists() {
        return Ok(BTreeSet::new());
    }
    Ok(msb::scripted_entities(&dcx_decompress(&std::fs::read(original(game, &rel))?)?))
}

#[derive(Clone)]
struct Kind {
    map: String,
    model: String,
    npc: i32,
    think: i32,
    size: (f64, f64),
    /// Ducha da się uderzyć tylko pod klątwą, więc nie wolno go przenosić.
    ghost: bool,
}

pub fn randomize(s: &Settings, game: &Path, out: &mut Output) -> Result<()> {
    let params = Params::load(&original(game, PARAM_PATH), game)?;
    let mut names: Vec<String> = std::fs::read_dir(game.join("map/MapStudio"))?
        .map(|f| Ok(f?.file_name().to_string_lossy().to_string()))
        .collect::<Result<Vec<_>>>()?;
    names.retain(|n| n.ends_with(".msb") && !n.starts_with("m99"));
    names.retain(|n| s.dlc_enemies || !n.starts_with("m12_01"));
    names.sort();

    let mut maps = BTreeMap::new();
    let mut scripts = BTreeMap::new();
    let mut kinds: BTreeMap<(String, i32), Kind> = BTreeMap::new();
    for file in names {
        let name = file.trim_end_matches(".msb").to_string();
        let d = std::fs::read(original(game, &format!("map/MapStudio/{file}")))?;
        let keep = scripted(game, &name)?;
        for e in ordinary(&d, &params, &keep) {
            let size = body(&params, e.npc)?;
            let ghost = params.get("NpcParam", e.npc, "isGhost").unwrap_or(0) != 0;
            kinds.entry((e.model.clone(), e.npc)).or_insert(Kind { map: name.clone(), model: e.model, npc: e.npc, think: e.think, size, ghost });
        }
        scripts.insert(name.clone(), keep);
        maps.insert(name, d);
    }
    let kinds: Vec<Kind> = kinds.into_values().filter(|k| !s.banned_enemies.contains(&k.model)).collect();

    let mut total = 0;
    // mapa -> nowe rodzaje, którym trzeba dołożyć AI
    let mut moved: BTreeMap<String, Vec<Kind>> = BTreeMap::new();
    let _ = writeln!(out.spoiler, "\n== {} ==", crate::lang::tr("Wrogowie"));
    for (name, vanilla) in &maps {
        let pool = ordinary(vanilla, &params, &scripts[name]);
        if pool.len() < 2 {
            continue;
        }
        // Warianty tej samej mapy losują identycznie.
        let mut rng = Rng::new(&s.seed, &name[..6]);
        let sizes = pool.iter().map(|e| body(&params, e.npc)).collect::<Result<Vec<_>>>()?;
        let mut data = vanilla.clone();
        let picks: Vec<Option<Kind>> = if s.enemies_everywhere {
            let palette = palette(s, name, &pool, &kinds, &mut rng);
            sizes
                .iter()
                .map(|&spot| {
                    let fitting: Vec<&Kind> = palette.iter().filter(|k| !s.size_limit || fits(k.size, spot)).collect();
                    rng.pick(&fitting).cloned()
                })
                .collect()
        } else {
            vec![None; pool.len()]
        };

        // Kto nie dostał nikogo z zewnątrz, miesza się z resztą swojej mapy.
        let local: Vec<usize> = (0..pool.len()).filter(|&i| picks[i].is_none()).collect();
        let mut from = local.clone();
        if s.size_limit {
            let local_sizes: Vec<_> = local.iter().map(|&i| sizes[i]).collect();
            let mut order: Vec<usize> = (0..local.len()).collect();
            crate::randomizer::fitted_shuffle(&mut order, &local_sizes, &mut rng);
            from = order.iter().map(|&j| local[j]).collect();
        } else {
            rng.shuffle(&mut from);
        }

        // Kto ostatecznie stanie w każdym miejscu.
        let own = |i: usize| Kind {
            map: name.clone(),
            model: pool[i].model.clone(),
            npc: pool[i].npc,
            think: pool[i].think,
            size: sizes[i],
            ghost: false,
        };
        let mut result: Vec<Kind> = (0..pool.len()).map(own).collect();
        for (&i, &j) in local.iter().zip(&from) {
            result[i] = own(j);
        }
        for (i, pick) in picks.into_iter().enumerate() {
            if let Some(k) = pick {
                result[i] = k;
            }
        }
        if !s.banned_enemies.is_empty() {
            let mut ban = Rng::new(&s.seed, &format!("ban-{}", &name[..6]));
            let mut spare: Vec<Kind> = (0..pool.len()).map(own).collect();
            if s.enemies_everywhere {
                spare.extend(result.iter().filter(|k| k.map != *name).cloned());
                if spare.iter().all(|k| s.banned_enemies.contains(&k.model)) {
                    spare.extend(palette(s, name, &pool, &kinds, &mut ban));
                }
            }
            spare.retain(|k| !s.banned_enemies.contains(&k.model));
            for (i, slot) in result.iter_mut().enumerate() {
                if !s.banned_enemies.contains(&slot.model) {
                    continue;
                }
                let fitting: Vec<&Kind> = spare.iter().filter(|k| !s.size_limit || fits(k.size, sizes[i])).collect();
                // Lepiej ktoś większy niż zakazany wróg.
                let any: Vec<&Kind> = if fitting.is_empty() { spare.iter().collect() } else { fitting };
                if let Some(k) = rng.pick(&any) {
                    *slot = k.clone();
                }
            }
        }

        for (i, k) in result.into_iter().enumerate() {
            let (grown, model) = msb::add_model(&data, &maps[&k.map], &k.model)
                .with_context(|| format!("brak modelu {}", k.model))?;
            data = grown;
            // Dopisanie modelu przesuwa dane, więc szukamy części od nowa.
            let Some(e) = ordinary_at(&data, &pool[i].name) else { continue };
            data[e.entry + 12..e.entry + 16].copy_from_slice(&(model as i32).to_le_bytes());
            data[e.data + 8..e.data + 12].copy_from_slice(&k.think.to_le_bytes());
            data[e.data + 12..e.data + 16].copy_from_slice(&k.npc.to_le_bytes());
            if k.model != pool[i].model {
                let _ = writeln!(out.spoiler, "[{}] {} {} -> {}", &name[..6], pool[i].name, pool[i].model, k.model);
                total += 1;
            }
            if k.map != *name {
                out.moves.insert((name.clone(), k.map.clone(), k.model.clone()));
                let list = moved.entry(name.clone()).or_default();
                if !list.iter().any(|x| x.think == k.think) {
                    list.push(k);
                }
            }
        }
        put(out, &format!("map/MapStudio/{name}.msb"), data);
    }
    ai(game, &params, &moved, out)?;
    out.summary.push(crate::t!("Wrogowie podmienieni: {total}", "Enemies replaced: {total}"));
    Ok(())
}

/// Część o podanej nazwie (nazwy są unikalne na mapie).
fn ordinary_at(d: &[u8], name: &str) -> Option<msb::Enemy> {
    msb::enemies(d).into_iter().find(|e| e.name == name)
}

/// Rodzaje wrogów, które na tej mapie będą się pojawiać z zewnątrz.
fn palette(s: &Settings, map: &str, pool: &[msb::Enemy], kinds: &[Kind], rng: &mut Rng) -> Vec<Kind> {
    let here: BTreeSet<&str> = pool.iter().map(|e| e.model.as_str()).collect();
    let mut candidates: Vec<&Kind> = kinds
        .iter()
        .filter(|k| !here.contains(k.model.as_str()) && !k.ghost)
        // Ze skalowaniem tylko z obszarów o podobnej trudności.
        .filter(|k| !s.scaling || (tier(&k.map) - tier(map)).abs() <= 3)
        .collect();
    rng.shuffle(&mut candidates);
    let mut seen = BTreeSet::new();
    candidates.into_iter().filter(|k| seen.insert(k.model.clone())).take(NEW_MODELS).cloned().collect()
}

/// Dokłada do paczek AI skrypty walki i logiki przeniesionych wrogów.
fn ai(game: &Path, params: &Params, moved: &BTreeMap<String, Vec<Kind>>, out: &mut Output) -> Result<()> {
    let script = |map: &str| format!("script/{map}.luabnd.dcx");
    let common = open_bundle(std::fs::read(original(game, "script/aiCommon.luabnd.dcx"))?)?;
    let mut sources: BTreeMap<String, Option<Bundle>> = BTreeMap::new();
    for (map, list) in moved {
        let rel = script(map);
        if !game.join(&rel).exists() {
            continue;
        }
        let mut bundle = open_bundle(current(game, out, &rel)?)?;
        let mut changed = false;
        for k in list {
            if !sources.contains_key(&k.map) {
                let path = game.join(script(&k.map));
                let b = if path.exists() { Some(open_bundle(std::fs::read(original(game, &script(&k.map)))?)?) } else { None };
                sources.insert(k.map.clone(), b);
            }
            let Some(source) = &sources[&k.map] else { continue };
            for (field, suffix) in [("battleGoalID", "battle"), ("logicId", "logic")] {
                let goal = params.get("NpcThinkParam", k.think, field)?;
                let file = format!("{goal:06}_{suffix}.lua");
                if common.has(&file) || bundle.has(&file) || !source.has(&file) {
                    continue;
                }
                merge(&mut bundle, source, goal, &file).with_context(|| format!("nie mogę przenieść AI {}", k.model))?;
                changed = true;
            }
        }
        if changed {
            let data = bnd3_write(&bundle.header, &bundle.files);
            put(out, &rel, dcx_compress(&bundle.raw, &data)?);
        }
    }
    Ok(())
}
