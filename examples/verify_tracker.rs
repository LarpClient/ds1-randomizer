//! Tracker od początku do końca na udawanej grze: verify_tracker <folder gry>
//! Najpierw: cargo build --release --example DarkSoulsRemastered

use ds1_randomizer::tracker::{self, flag_offset};
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Command, Stdio};

fn main() -> anyhow::Result<()> {
    anyhow::ensure!(tracker::Game::attach().is_none(), "gra albo udawana gra już działa");
    let game_dir = PathBuf::from(std::env::args().nth(1).unwrap());
    let watch = tracker::watch(&game_dir)?;
    let fake = std::env::current_exe()?.with_file_name("DarkSoulsRemastered.exe");
    let mut child = Command::new(fake).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn()?;
    let mut input = child.stdin.take().unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut problems = Vec::new();

    let result = (|| -> anyhow::Result<()> {
        output.next().transpose()?;
        let mut send = |line: String| -> anyhow::Result<()> {
            writeln!(input, "{line}")?;
            input.flush()?;
            output.next().transpose()?;
            Ok(())
        };
        let game = tracker::Game::attach().ok_or_else(|| anyhow::anyhow!("nie podłączył się"))?;
        let count = |v: &[bool]| v.iter().filter(|&&x| x).count();

        let (fights, keys) = game.progress(&watch).ok_or_else(|| anyhow::anyhow!("brak odczytu"))?;
        if count(&fights) + count(&keys) != 0 {
            problems.push("na starcie coś jest odhaczone".to_string());
        }
        // Po jednym: każda walka i każdy klucz zapala dokładnie swoją pozycję.
        let mut want_fights = vec![false; watch.fights.len()];
        let mut want_keys = vec![false; watch.keys.len()];
        for (i, f) in watch.fights.iter().enumerate() {
            let (offset, mask) = flag_offset(f.flag).unwrap();
            send(format!("bit {offset} {mask}"))?;
            want_fights[i] = true;
            if game.progress(&watch) != Some((want_fights.clone(), want_keys.clone())) {
                problems.push(format!("zły stan po walce {}", f.name));
            }
        }
        for (i, k) in watch.keys.iter().enumerate() {
            // Ostatnia flaga klucza: przy dwóch miejscach wystarczy którekolwiek.
            let (offset, mask) = flag_offset(*k.flags.last().unwrap()).unwrap();
            send(format!("bit {offset} {mask}"))?;
            want_keys[i] = true;
            if game.progress(&watch) != Some((want_fights.clone(), want_keys.clone())) {
                problems.push(format!("zły stan po kluczu {}", k.name));
            }
        }
        send("menu".into())?;
        if game.progress(&watch).is_some() {
            problems.push("w menu nadal coś czyta".into());
        }
        send("load".into())?;
        if game.progress(&watch).is_none() {
            problems.push("po wczytaniu nie czyta".into());
        }
        println!("walki {} klucze {}", count(&want_fights), count(&want_keys));
        let _ = send("quit".into());
        std::thread::sleep(std::time::Duration::from_millis(500));
        if game.running() {
            problems.push("nie zauważył zamknięcia gry".into());
        }
        Ok(())
    })();
    let _ = child.kill();
    let _ = child.wait();
    result?;
    if tracker::Game::attach().is_some() {
        problems.push("podłącza się do nieistniejącej gry".into());
    }
    println!("problemy: {}", problems.len());
    for p in &problems {
        println!("  {p}");
    }
    Ok(())
}
