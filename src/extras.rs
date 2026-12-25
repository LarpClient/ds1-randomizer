//! Dodatki wokół randomizacji: historia seedów, paczka ze zgłoszeniem błędu
//! i wykrywanie cudzych modów w folderze gry.

use crate::randomizer::{BACKUP_DIR, Settings};
use crate::{t, tools, win};
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

pub const HISTORY_MAX: usize = 20;

#[derive(Clone, Serialize, Deserialize, PartialEq, Debug)]
pub struct Entry {
    pub when: String,
    pub settings: Settings,
}

pub fn load_history(file: &Path) -> Vec<Entry> {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

/// Najnowsze na początku. Ta sama randomizacja nie pojawia się dwa razy.
pub fn remember(file: &Path, when: String, s: &Settings) -> Result<()> {
    let mut list = load_history(file);
    let mut s = s.clone();
    s.game_dir.clear();
    list.retain(|e| e.settings != s);
    list.insert(0, Entry { when, settings: s });
    list.truncate(HISTORY_MAX);
    std::fs::write(file, serde_json::to_string_pretty(&list)?).context("historia")?;
    Ok(())
}

/// Krótki opis włączonych rzeczy.
pub fn summary(s: &Settings) -> String {
    let on = [
        (s.items, t!("itemy", "items")),
        (s.enemies, t!("wrogowie", "enemies")),
        (s.bosses, t!("bossowie", "bosses")),
        (s.fog, t!("mgły", "fog gates")),
        (s.random_start, t!("start", "start")),
        (s.random_npcs, t!("NPC", "NPCs")),
    ];
    on.into_iter().filter(|x| x.0).map(|x| x.1).collect::<Vec<_>>().join(", ")
}

// ---------------------------------------------------------------- ustawienia apki

/// Rzeczy, które nie należą do randomizacji (nie trafiają do kodu ani presetów).
#[derive(Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Prefs {
    /// Licznik śmierci i czasów bossów na nakładce.
    pub counter: bool,
    pub english: bool,
    pub no_update_check: bool,
    /// Ślady modów, o których gracz już wie.
    pub mods_seen: Vec<String>,
}

impl Prefs {
    pub fn load(file: &Path) -> Prefs {
        std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) {
        let _ = std::fs::write(file, serde_json::to_string_pretty(self).unwrap_or_default());
    }
}

// ---------------------------------------------------------------- cudze mody

/// Pliki danych, które randomizer rusza i które w czystej grze mają datę instalacji.
const DATA_DIRS: [&str; 4] = ["param/GameParam", "map/MapStudio", "event", "script"];

/// Ślady innych modów. Puste, gdy folder wygląda na czysty.
pub fn foreign_mods(game: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for dll in ["d3d9.dll", "d3d11.dll", "dinput8.dll", "dsound.dll", "dxgi.dll", "winmm.dll", "version.dll"] {
        if game.join(dll).exists() {
            found.push(t!("Dodatkowa biblioteka {dll} (moder albo ReShade).", "Extra library {dll} (mod loader or ReShade)."));
        }
    }
    for folder in ["DS1EnemyRandomizer", "enemyrandomizer", "randomizer", "DSfix"] {
        if game.join(folder).is_dir() {
            found.push(t!("Folder innego moda: {folder}.", "Another mod's folder: {folder}."));
        }
    }
    // Steam instaluje wszystko naraz, więc plik dużo nowszy niż gra ktoś podmienił.
    let installed = std::fs::metadata(game.join("DarkSoulsRemastered.exe")).and_then(|m| m.modified()).ok();
    let limit = installed.map(|t| t + Duration::from_secs(36 * 3600));
    let (mut newer, mut backups, mut sample) = (0, 0, String::new());
    for dir in DATA_DIRS {
        for e in std::fs::read_dir(game.join(dir)).into_iter().flatten().flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.ends_with(".bak") {
                backups += 1;
                continue;
            }
            // Po naszej randomizacji oryginał siedzi w kopii i to on się liczy.
            let kept = game.join(BACKUP_DIR).join(dir).join(&name);
            let file = if kept.exists() { kept } else { e.path() };
            let changed = std::fs::metadata(&file).and_then(|m| m.modified()).ok();
            if limit.zip(changed).is_some_and(|(l, c): (SystemTime, SystemTime)| c > l) {
                newer += 1;
                sample = format!("{dir}/{name}");
            }
        }
    }
    if newer > 0 {
        found.push(t!(
            "Zmienione pliki gry: {newer} (np. {sample}). Mógł to zrobić inny mod albo aktualizacja gry.",
            "Changed game files: {newer} (e.g. {sample}). Another mod or a game update may have done it."
        ));
    }
    if backups > 0 {
        found.push(t!("Pliki .bak po innym narzędziu: {backups}.", ".bak files left by another tool: {backups}."));
    }
    found
}

// ---------------------------------------------------------------- zgłoszenie

/// Zip bez zewnętrznych bibliotek: wpisy skompresowane deflate.
fn zip(files: &[(String, Vec<u8>)]) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    let mut central = Vec::new();
    for (name, data) in files {
        let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::default());
        z.write_all(data)?;
        let packed = z.finish()?;
        let mut crc = flate2::Crc::new();
        crc.update(data);
        let at = out.len() as u32;
        // wersja, flagi (nazwy w UTF-8), metoda deflate, czas i data (1.01.1980)
        let mut common = Vec::new();
        for v in [20u16, 0x0800, 8, 0, 0x21] {
            common.extend(v.to_le_bytes());
        }
        for v in [crc.sum(), packed.len() as u32, data.len() as u32] {
            common.extend(v.to_le_bytes());
        }
        common.extend((name.len() as u16).to_le_bytes());
        common.extend(0u16.to_le_bytes());
        out.extend(0x0403_4B50u32.to_le_bytes());
        out.extend(&common);
        out.extend(name.as_bytes());
        out.extend(&packed);
        central.extend(0x0201_4B50u32.to_le_bytes());
        central.extend(20u16.to_le_bytes());
        central.extend(&common);
        // komentarz, dysk, atrybuty
        central.extend([0; 10]);
        central.extend(at.to_le_bytes());
        central.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&central);
    out.extend(0x0605_4B50u32.to_le_bytes());
    for v in [0u16, 0, files.len() as u16, files.len() as u16] {
        out.extend(v.to_le_bytes());
    }
    out.extend((central.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend(0u16.to_le_bytes());
    Ok(out)
}

fn newest_dump(game: &Path) -> Option<PathBuf> {
    std::fs::read_dir(game.join("crashdumps/reports"))
        .ok()?
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "dmp"))
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}

/// Pakuje to, czego trzeba do odtworzenia błędu. Nic nigdzie nie wysyła.
/// Zwraca ścieżkę zipa i informację, czy jest w nim raport z wywałki.
pub fn bug_report(game: &Path, s: &Settings, folder: &Path) -> Result<(PathBuf, bool)> {
    let mut clean = s.clone();
    clean.game_dir.clear();
    let mods = foreign_mods(game);
    let mut text = format!(
        "Larp DS1 Randomizer {}\n{}\nseed: {}\nkod: {}\n\n",
        env!("CARGO_PKG_VERSION"),
        win::local_time(),
        clean.seed,
        tools::share_code(&clean)?
    );
    text += &format!("ślady innych modów: {}\n\nopcje:\n{}\n", if mods.is_empty() { "brak".into() } else { mods.join(" ") }, serde_json::to_string_pretty(&clean)?);
    text += "\nCo się stało? (dopisz tutaj)\n";
    let mut files = vec![("raport.txt".to_string(), text.into_bytes())];
    if let Ok(spoiler) = std::fs::read(game.join(BACKUP_DIR).join("spoiler.txt")) {
        files.push(("spoiler.txt".into(), spoiler));
    }
    // Stary raport z wywałki nic nie mówi o obecnej randomizacji.
    let applied = std::fs::metadata(game.join(BACKUP_DIR).join("applied.json")).and_then(|m| m.modified()).ok();
    let dump = newest_dump(game).filter(|d| {
        let at = std::fs::metadata(d).and_then(|m| m.modified()).ok();
        applied.zip(at).is_none_or(|(a, d)| d >= a)
    });
    let has_dump = dump.is_some();
    if let Some(d) = dump {
        files.push(("wywalka.dmp".into(), std::fs::read(d)?));
    }
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("zgloszenie-{}.zip", win::local_time().replace([':', ' '], "-")));
    std::fs::write(&path, zip(&files)?)?;
    Ok((path, has_dump))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_keeps_newest_without_repeats() {
        let file = std::env::temp_dir().join(format!("larp-ds1-historia-{}.json", std::process::id()));
        for i in 0..HISTORY_MAX + 3 {
            let s = Settings { seed: i.to_string(), game_dir: "D:\\gra".into(), ..Default::default() };
            remember(&file, "teraz".into(), &s).unwrap();
        }
        remember(&file, "znowu".into(), &Settings { seed: "5".into(), ..Default::default() }).unwrap();
        let list = load_history(&file);
        assert_eq!(list.len(), HISTORY_MAX);
        assert_eq!((list[0].settings.seed.as_str(), list[0].when.as_str()), ("5", "znowu"));
        assert_eq!(list.iter().filter(|e| e.settings.seed == "5").count(), 1);
        assert!(list.iter().all(|e| e.settings.game_dir.is_empty()));
        std::fs::remove_file(file).unwrap();
    }

    #[test]
    fn zip_has_valid_directory() {
        let z = zip(&[("a.txt".into(), b"ala ma kota".repeat(20)), ("żółć.txt".into(), Vec::new())]).unwrap();
        assert_eq!(&z[..4], b"PK\x03\x04");
        let end = &z[z.len() - 22..];
        assert_eq!(&end[..4], b"PK\x05\x06");
        let (size, start) = (u32::from_le_bytes(end[12..16].try_into().unwrap()), u32::from_le_bytes(end[16..20].try_into().unwrap()));
        assert_eq!((start + size) as usize, z.len() - 22);
        assert_eq!(&z[start as usize..start as usize + 4], b"PK\x01\x02");
    }
}
