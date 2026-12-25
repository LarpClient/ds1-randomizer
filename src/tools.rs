//! Narzędzia obok losowania: uruchamianie gry, kopie save'a i kod do udostępniania.

use crate::lang::tr;
use crate::randomizer::{BACKUP_DIR, Settings};
use anyhow::{Context, Result, bail, ensure};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

const STEAM_APP: &str = "steam://rungameid/570940";
const KEEP_SAVES: usize = 15;

fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(Path::to_path_buf)).unwrap_or_default()
}

/// Kiedy powstało to exe (żeby wykryć randomizację ze starszej wersji).
fn build_stamp() -> u64 {
    std::env::current_exe()
        .and_then(std::fs::metadata)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_secs())
}

pub fn game_running() -> bool {
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/FI", "IMAGENAME eq DarkSoulsRemastered.exe", "/NH"]);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000); // bez okna konsoli
    cmd.output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).contains("DarkSoulsRemastered"))
}

#[derive(serde::Serialize, serde::Deserialize)]
struct Applied {
    build: u64,
    settings: Settings,
}

/// Zapamiętuje, z jakimi opcjami zrandomizowano grę.
pub fn remember_applied(game: &Path, s: &Settings) -> Result<()> {
    let applied = Applied { build: build_stamp(), settings: s.clone() };
    std::fs::write(game.join(BACKUP_DIR).join("applied.json"), serde_json::to_string(&applied)?)?;
    Ok(())
}

/// Opcje, z którymi zrandomizowano grę.
pub fn applied_settings(game: &Path) -> Option<Settings> {
    let text = std::fs::read_to_string(game.join(BACKUP_DIR).join("applied.json")).ok()?;
    serde_json::from_str::<Applied>(&text).ok().map(|a| a.settings)
}

/// `None`, gdy w grze jest dokładnie to, co ustawione w apce; inaczej powód.
pub fn not_current(game: &Path, s: &Settings) -> Option<&'static str> {
    if !game.join(BACKUP_DIR).is_dir() {
        return Some("Gra nie jest zrandomizowana.");
    }
    let applied = std::fs::read_to_string(game.join(BACKUP_DIR).join("applied.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Applied>(&t).ok());
    match applied {
        Some(a) if a.build != build_stamp() => Some("Grę zrandomizowała inna wersja apki."),
        Some(a) if a.settings != *s => Some("Opcje lub seed zmieniły się od ostatniej randomizacji."),
        Some(_) => None,
        None => Some("Grę zrandomizowała starsza wersja apki."),
    }
}

pub fn launch() -> Result<()> {
    std::process::Command::new("explorer").arg(STEAM_APP).spawn().context(tr("nie mogę uruchomić Steama"))?;
    Ok(())
}

// ---------------------------------------------------------------- save

/// Folder z zapisami gry (podfoldery z numerem konta Steam).
pub fn save_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("USERPROFILE")?);
    // Najpierw to, co Windows ma ustawione jako Dokumenty (mogą być przeniesione).
    let configured = crate::win::user_setting(r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders", "Personal");
    configured
        .map(PathBuf::from)
        .into_iter()
        .chain(["Documents", "OneDrive/Documents", "OneDrive/Dokumenty"].map(|d| home.join(d)))
        .map(|d| d.join("NBGI/DARK SOULS REMASTERED"))
        .find(|p| p.is_dir())
}

fn save_backups() -> PathBuf {
    exe_dir().join("kopie-save")
}

fn copy_tree(from: &Path, to: &Path) -> Result<usize> {
    std::fs::create_dir_all(to)?;
    let mut n = 0;
    for e in std::fs::read_dir(from)? {
        let p = e?.path();
        let target = to.join(p.file_name().context("zła ścieżka")?);
        if p.is_dir() {
            n += copy_tree(&p, &target)?;
        } else {
            std::fs::copy(&p, &target)?;
            n += 1;
        }
    }
    Ok(n)
}

/// Kopie od najnowszej. `prefix` rozdziela zwykłe od robionych przed przywróceniem.
fn backups(root: &Path, prefix: &str) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with(prefix)))
        .collect();
    v.sort();
    v.reverse();
    v
}

fn backup_from(save: &Path, root: &Path, prefix: &str) -> Result<bool> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let to = root.join(format!("{prefix}{now:015}"));
    // Bez plików nie ma czego chronić; pusta kopia tylko by myliła.
    if copy_tree(save, &to)? == 0 {
        std::fs::remove_dir_all(&to)?;
        return Ok(false);
    }
    for old in backups(root, prefix).into_iter().skip(KEEP_SAVES) {
        let _ = std::fs::remove_dir_all(old);
    }
    Ok(true)
}

/// Robi kopię zapisów. Bez zapisów (nowa gra) nic nie robi.
pub fn backup_save() -> Result<bool> {
    let Some(save) = save_dir() else { return Ok(false) };
    backup_from(&save, &save_backups(), "save-")
}

/// Przywraca najnowszą kopię, a obecny stan najpierw odkłada na bok.
pub fn restore_save() -> Result<()> {
    ensure!(!game_running(), tr("najpierw zamknij grę"));
    let save = save_dir().context(tr("nie znalazłem folderu z zapisami"))?;
    restore_from(&save, &save_backups())
}

fn restore_from(save: &Path, root: &Path) -> Result<()> {
    let Some(latest) = backups(root, "save-").into_iter().next() else { bail!(tr("nie ma jeszcze żadnej kopii")) };
    backup_from(save, root, "przed-przywroceniem-")?;
    copy_tree(&latest, save)?;
    Ok(())
}

// ---------------------------------------------------------------- kod

const PREFIX: &str = "LDS1-";
const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// Seed i wszystkie opcje w jednym napisie (bez folderu gry).
pub fn share_code(s: &Settings) -> Result<String> {
    let mut s = s.clone();
    s.game_dir.clear();
    let mut z = flate2::write::DeflateEncoder::new(Vec::new(), flate2::Compression::best());
    z.write_all(&serde_json::to_vec(&s)?)?;
    let data = z.finish()?;
    let mut out = PREFIX.to_string();
    for chunk in data.chunks(3) {
        let n = (0..3).fold(0u32, |n, i| n << 8 | *chunk.get(i).unwrap_or(&0) as u32);
        for i in 0..chunk.len() + 1 {
            out.push(ABC[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    Ok(out)
}

pub fn read_code(code: &str, game_dir: &str) -> Result<Settings> {
    let body = code.trim().strip_prefix(PREFIX).context(tr("to nie jest kod z tej apki"))?;
    let values = body
        .bytes()
        .map(|c| ABC.iter().position(|&x| x == c).map(|p| p as u32))
        .collect::<Option<Vec<_>>>()
        .context(tr("kod jest uszkodzony"))?;
    let mut data = Vec::new();
    for chunk in values.chunks(4) {
        let n = (0..4).fold(0u32, |n, i| n << 6 | *chunk.get(i).unwrap_or(&0));
        data.extend((0..chunk.len().saturating_sub(1)).map(|i| (n >> (16 - 8 * i)) as u8));
    }
    let mut json = Vec::new();
    // Limit, żeby cudzy kod nie mógł rozpakować się do gigantycznych danych.
    flate2::read::DeflateDecoder::new(&data[..]).take(100_000).read_to_end(&mut json).context(tr("kod jest uszkodzony"))?;
    let mut s: Settings = serde_json::from_slice(&json).context(tr("kod jest uszkodzony albo z innej wersji"))?;
    s.game_dir = game_dir.to_string();
    Ok(s)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_round_trip() {
        let mut s = Settings { seed: "zażółć 123".into(), game_dir: "D:\\gra".into(), ..Default::default() };
        s.banned_bosses.insert("Manus".into());
        s.banned_weapons.insert(201000);
        let code = share_code(&s).unwrap();
        assert_eq!(read_code(&format!("  {code}\n"), "D:\\gra").unwrap(), s);
        assert!(read_code("LDS1-!!!", "").is_err());
        assert!(read_code("cokolwiek", "").is_err());
    }

    #[test]
    fn save_backup_and_restore() {
        let root = std::env::temp_dir().join(format!("larp-ds1-test-{}", std::process::id()));
        let (save, copies) = (root.join("save"), root.join("kopie"));
        std::fs::create_dir_all(save.join("123")).unwrap();
        std::fs::write(save.join("123/a.sl2"), "stary").unwrap();
        backup_from(&save, &copies, "save-").unwrap();
        std::fs::write(save.join("123/a.sl2"), "nowy").unwrap();
        restore_from(&save, &copies).unwrap();
        assert_eq!(std::fs::read_to_string(save.join("123/a.sl2")).unwrap(), "stary");
        let aside = backups(&copies, "przed-przywroceniem-");
        assert_eq!(std::fs::read_to_string(aside[0].join("123/a.sl2")).unwrap(), "nowy");
        // Pusty folder zapisów (świeża gra) nie jest błędem i nie tworzy kopii.
        let empty = root.join("pusty");
        std::fs::create_dir_all(empty.join("123")).unwrap();
        assert!(!backup_from(&empty, &root.join("kopie-pustego"), "save-").unwrap());
        assert!(backups(&root.join("kopie-pustego"), "save-").is_empty());
        std::fs::remove_dir_all(root).unwrap();
    }
}
