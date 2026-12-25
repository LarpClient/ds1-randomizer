//! Aktualizacje z wydań na GitHubie. Pobiera curl.exe, który jest częścią Windowsa.

use crate::t;
use anyhow::{Context, Result, ensure};
use std::path::{Path, PathBuf};
use std::process::Command;

const API: &str = "https://api.github.com/repos/LarpClient/ds1-randomizer/releases/latest";
const DOWNLOADS: &str = "https://github.com/LarpClient/ds1-randomizer/releases/download/";
const ASSET: &str = "DS1-Randomizer.exe";

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    url: String,
    size: u64,
    sha256: Option<String>,
}

fn hidden(program: &str) -> Command {
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, 0x0800_0000);
    cmd
}

fn number(version: &str) -> Option<(u32, u32, u32)> {
    let mut p = version.trim().trim_start_matches('v').split('.').map(|x| x.parse().ok());
    Some((p.next()??, p.next()??, p.next()??))
}

/// Nowsze wydanie niż `current` albo `None`.
pub fn newer(json: &str, current: &str) -> Option<Release> {
    let v: serde_json::Value = serde_json::from_str(json).ok()?;
    let tag = v["tag_name"].as_str()?;
    if number(tag)? <= number(current)? {
        return None;
    }
    let asset = v["assets"].as_array()?.iter().find(|a| a["name"] == ASSET)?;
    let url = asset["browser_download_url"].as_str()?;
    url.starts_with(DOWNLOADS).then(|| Release {
        version: tag.trim_start_matches('v').to_string(),
        url: url.to_string(),
        size: asset["size"].as_u64().unwrap_or(0),
        sha256: asset["digest"].as_str().and_then(|d| d.strip_prefix("sha256:")).map(str::to_lowercase),
    })
}

/// Pyta GitHuba o najnowsze wydanie. Brak sieci to po prostu brak aktualizacji.
pub fn check() -> Option<Release> {
    let out = hidden("curl.exe").args(["-s", "-f", "-L", "--max-time", "15", "-A", "DS1-Randomizer", API]).output().ok()?;
    out.status.success().then(|| newer(&String::from_utf8_lossy(&out.stdout), env!("CARGO_PKG_VERSION")))?
}

fn sha256(file: &Path) -> Option<String> {
    let out = hidden("certutil.exe").arg("-hashfile").arg(file).arg("SHA256").output().ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .map(|l| l.replace(' ', "").to_lowercase())
        .find(|l| l.len() == 64 && l.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Pobiera nowe exe i stawia je w miejsce obecnego. Zwraca, co uruchomić.
pub fn install(release: &Release) -> Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let new = exe.with_extension("nowy.exe");
    let status = hidden("curl.exe")
        .args(["-s", "-f", "-L", "--max-time", "600", "-A", "DS1-Randomizer", "-o"])
        .arg(&new)
        .arg(&release.url)
        .status()
        .context("curl.exe")?;
    let checked = (|| {
        ensure!(status.success(), t!("Nie udało się pobrać aktualizacji.", "The update download failed."));
        let size = std::fs::metadata(&new)?.len();
        ensure!(size == release.size, t!("Pobrany plik ma zły rozmiar.", "The downloaded file has the wrong size."));
        if let Some(want) = &release.sha256 {
            ensure!(sha256(&new).as_ref() == Some(want), t!("Suma kontrolna się nie zgadza.", "The checksum does not match."));
        }
        Ok(())
    })();
    if let Err(e) = checked {
        let _ = std::fs::remove_file(&new);
        return Err(e);
    }
    // Działającego exe nie można nadpisać, ale można mu zmienić nazwę.
    let old = exe.with_extension("stary.exe");
    let _ = std::fs::remove_file(&old);
    std::fs::rename(&exe, &old).context(t!("Nie mogę podmienić pliku apki.", "Cannot replace the app file."))?;
    if let Err(e) = std::fs::rename(&new, &exe) {
        let _ = std::fs::rename(&old, &exe);
        return Err(e.into());
    }
    Ok(exe)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_releases_from_our_repo() {
        let json = |tag: &str, url: &str| {
            format!(r#"{{"tag_name":"{tag}","assets":[{{"name":"{ASSET}","size":5,"digest":"sha256:AB","browser_download_url":"{url}"}}]}}"#)
        };
        let ok = format!("{DOWNLOADS}v1.10.0/{ASSET}");
        let r = newer(&json("v1.10.0", &ok), "1.9.3").unwrap();
        assert_eq!((r.version.as_str(), r.size, r.sha256.as_deref()), ("1.10.0", 5, Some("ab")));
        assert!(newer(&json("v1.1.0", &ok), "1.1.0").is_none());
        assert!(newer(&json("v1.0.1", &ok), "1.1.0").is_none());
        assert!(newer(&json("v9.0.0", "https://example.com/x.exe"), "1.0.0").is_none());
        assert!(newer("{}", "1.0.0").is_none());
    }

    /// Cała podmiana na lokalnym pliku (curl czyta też file://). Na koniec
    /// przywraca plik testu.
    #[test]
    fn downloads_checks_and_swaps_the_exe() {
        let payload = std::env::temp_dir().join(format!("larp-ds1-nowa-{}.bin", std::process::id()));
        std::fs::write(&payload, b"nowa wersja").unwrap();
        let exe = std::env::current_exe().unwrap();
        let before = std::fs::read(&exe).unwrap();
        let mut release = Release {
            version: "9.9.9".into(),
            url: format!("file:///{}", payload.display().to_string().replace('\\', "/")),
            size: 11,
            sha256: Some("0".repeat(64)),
        };
        assert!(install(&release).is_err(), "zła suma musi zatrzymać podmianę");
        assert_eq!(std::fs::read(&exe).unwrap(), before);
        release.sha256 = sha256(&payload);
        assert!(release.sha256.is_some());
        assert_eq!(install(&release).unwrap(), exe);
        assert_eq!(std::fs::read(&exe).unwrap(), b"nowa wersja");
        std::fs::remove_file(&exe).unwrap();
        std::fs::rename(exe.with_extension("stary.exe"), &exe).unwrap();
        std::fs::remove_file(payload).unwrap();
    }
}
