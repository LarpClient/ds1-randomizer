//! Licznik śmierci i czasów walk z bossami. Sama logika: dostaje odczyty z gry,
//! a zapisuje je nakładka.

use crate::lang::tr;
use crate::t;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Jeden odczyt z pamięci gry, z wczytaną postacią.
#[derive(Clone, Default)]
pub struct Reading {
    pub deaths: u32,
    /// Czas gry postaci w milisekundach (0, gdy nieznany).
    pub play_ms: u64,
    /// Czy walka z bossem się zaczęła (pasek życia był pokazany).
    pub started: Vec<bool>,
    pub killed: Vec<bool>,
}

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
pub struct Boss {
    pub deaths: u32,
    /// Łączny czas wszystkich prób.
    pub total_ms: u64,
    /// Czas zwycięskiej próby.
    pub kill_ms: Option<u64>,
}

#[derive(Clone, Default, PartialEq, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Run {
    pub seed: String,
    pub deaths: u32,
    pub play_ms: u64,
    pub bosses: BTreeMap<String, Boss>,
    /// Gwyn pokonany: run skończony.
    pub finished: bool,
}

/// Co się właśnie stało (żeby nakładka wiedziała, kiedy zapisać).
#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Event {
    Nothing,
    Changed,
    Finished,
}

pub const FINAL_BOSS: &str = "Gwyn";
/// Tyle musi trwać obraz "to inna postać", zanim licznik się wyzeruje.
const NEW_CHARACTER_MS: u64 = 3000;

#[derive(Default)]
pub struct Counter {
    pub run: Run,
    /// (która walka, ile trwa)
    pub fight: Option<(usize, u64)>,
    /// Walki zakończone śmiercią: flaga gaśnie dopiero po przeładowaniu.
    spent: BTreeSet<usize>,
    last_deaths: Option<u32>,
    strange_ms: u64,
}

impl Counter {
    pub fn new(run: Run) -> Counter {
        Counter { run, ..Default::default() }
    }

    /// `passed` to czas od poprzedniego odczytu; `None` to menu albo brak gry.
    pub fn tick(&mut self, passed: u64, reading: Option<&Reading>, names: &[&str]) -> Event {
        let Some(r) = reading else {
            // Wyjście do menu w środku walki: czas się liczy, śmierci nie ma.
            self.spent.clear();
            self.last_deaths = None;
            return match self.fight.take() {
                Some((i, ms)) => {
                    self.run.bosses.entry(names[i].to_string()).or_default().total_ms += ms;
                    Event::Changed
                }
                None => Event::Nothing,
            };
        };
        let other = r.deaths < self.run.deaths
            || self.run.bosses.iter().any(|(n, b)| b.kill_ms.is_some() && names.iter().position(|x| x == n).is_some_and(|i| !r.killed[i]));
        if other {
            self.strange_ms += passed;
            if self.strange_ms < NEW_CHARACTER_MS {
                return Event::Nothing;
            }
            *self = Counter::new(Run { seed: std::mem::take(&mut self.run.seed), ..Default::default() });
        }
        self.strange_ms = 0;

        let died = self.last_deaths.is_some_and(|d| r.deaths > d);
        let mut event = if self.run.deaths != r.deaths { Event::Changed } else { Event::Nothing };
        self.last_deaths = Some(r.deaths);
        self.run.deaths = r.deaths;
        if r.play_ms > 0 {
            self.run.play_ms = r.play_ms;
        }
        self.spent.retain(|&i| r.started[i]);

        if let Some((i, ms)) = self.fight {
            let ms = ms + passed;
            let boss = self.run.bosses.entry(names[i].to_string()).or_default();
            if r.killed[i] {
                boss.total_ms += ms;
                boss.kill_ms = Some(ms);
                self.fight = None;
                event = Event::Changed;
                if names[i] == FINAL_BOSS && !self.run.finished {
                    self.run.finished = true;
                    event = Event::Finished;
                }
            } else if died || !r.started[i] {
                boss.total_ms += ms;
                boss.deaths += died as u32;
                if died {
                    self.spent.insert(i);
                }
                self.fight = None;
                event = Event::Changed;
            } else {
                self.fight = Some((i, ms));
            }
        }
        if self.fight.is_none() && !died {
            self.fight = (0..names.len()).find(|&i| r.started[i] && !r.killed[i] && !self.spent.contains(&i)).map(|i| (i, 0));
        }
        event
    }
}

pub fn clock(ms: u64) -> String {
    let s = ms / 1000;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// Podsumowanie runa jako zwykły tekst.
pub fn report(run: &Run) -> String {
    let mut out = t!("Seed: {seed}\nŚmierci: {d}\n", "Seed: {seed}\nDeaths: {d}\n", seed = run.seed, d = run.deaths);
    if run.play_ms > 0 {
        out += &t!("Czas gry: {t}\n", "Play time: {t}\n", t = clock(run.play_ms));
    }
    let fights: u64 = run.bosses.values().map(|b| b.total_ms).sum();
    out += &t!("Czas w walkach z bossami: {t}\n\n", "Time fighting bosses: {t}\n\n", t = clock(fights));
    for (name, b) in &run.bosses {
        let end = b.kill_ms.map_or_else(|| tr("jeszcze żyje").to_string(), |ms| t!("pokonany w {t}", "beaten in {t}", t = clock(ms)));
        out += &t!("{name}: śmierci {d}, razem {all}, {end}\n", "{name}: deaths {d}, total {all}, {end}\n", name = tr(name), d = b.deaths, all = clock(b.total_ms));
    }
    out
}

pub fn load(file: &Path) -> Run {
    std::fs::read_to_string(file).ok().and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default()
}

pub fn save(file: &Path, run: &Run) {
    let _ = std::fs::write(file, serde_json::to_string_pretty(run).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reading(deaths: u32, started: [bool; 2], killed: [bool; 2]) -> Reading {
        Reading { deaths, play_ms: 1, started: started.into(), killed: killed.into() }
    }

    #[test]
    fn death_retry_and_kill() {
        let names = ["Sif", "Gwyn"];
        let mut c = Counter::default();
        c.tick(500, Some(&reading(2, [false; 2], [false; 2])), &names);
        assert_eq!(c.fight, None);
        c.tick(500, Some(&reading(2, [true, false], [false; 2])), &names);
        c.tick(1000, Some(&reading(2, [true, false], [false; 2])), &names);
        // Śmierć: flaga jeszcze świeci, ale nowa walka nie rusza.
        c.tick(1000, Some(&reading(3, [true, false], [false; 2])), &names);
        c.tick(1000, Some(&reading(3, [true, false], [false; 2])), &names);
        assert_eq!(c.fight, None);
        assert_eq!(c.run.bosses["Sif"], Boss { deaths: 1, total_ms: 2000, kill_ms: None });
        c.tick(500, Some(&reading(3, [false; 2], [false; 2])), &names);
        c.tick(500, Some(&reading(3, [true, false], [false; 2])), &names);
        c.tick(4000, Some(&reading(3, [true, false], [true, false])), &names);
        assert_eq!(c.run.bosses["Sif"], Boss { deaths: 1, total_ms: 6000, kill_ms: Some(4000) });
        // Gwyn kończy run.
        c.tick(500, Some(&reading(3, [true, true], [true, false])), &names);
        assert_eq!(c.tick(1000, Some(&reading(3, [true, true], [true, true])), &names), Event::Finished);
        assert!(report(&c.run).contains("Sif"));
    }

    #[test]
    fn menu_is_not_a_death_and_new_character_resets() {
        let names = ["Sif", "Gwyn"];
        let mut c = Counter::new(Run { seed: "1".into(), ..Default::default() });
        c.tick(500, Some(&reading(5, [true, false], [false; 2])), &names);
        c.tick(2000, Some(&reading(5, [true, false], [false; 2])), &names);
        c.tick(500, None, &names);
        assert_eq!(c.run.bosses["Sif"], Boss { deaths: 0, total_ms: 2000, kill_ms: None });
        // Chwilowe zero przy ładowaniu nie kasuje licznika.
        c.tick(500, Some(&reading(0, [false; 2], [false; 2])), &names);
        assert_eq!(c.run.deaths, 5);
        for _ in 0..8 {
            c.tick(500, Some(&reading(0, [false; 2], [false; 2])), &names);
        }
        assert_eq!((c.run.deaths, c.run.bosses.len(), c.run.seed.as_str()), (0, 0, "1"));
    }
}
