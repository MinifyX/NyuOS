// SPDX-License-Identifier: GPL-2.0-or-later
//! Warnt den angemeldeten Benutzer, wenn auf einem Laufwerk der Platz knapp wird, je Stufe einmal. Was schon gemeldet ist und was er nicht
//! mehr hören will, steht in seiner Registry, siehe `nt::space`. Auf Wunsch startet es hier auch das Aufräumen.
use super::memory::{key, read, write};
use crate::{accounts::User, desktop::notice, fat, println, security::Token, time::{self, SystemTime, SECOND}};
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use nt::space::{room, step, Room, ALL, CLEANED, KEY, MUTED};
use ordner::clean::{Plan, When};

/// Je Zeile Buchstabe und gemeldete Stufe
const TOLD: &str = "Gemeldet";
/// Wann zuletzt von selbst aufgeräumt wurde
const LAST: &str = "Zuletzt aufgeräumt";
const PROGRAM: &str = r"C:\Programme\Speicherplatz.exe";
/// So oft wird nachgesehen.
const EVERY: u64 = 60 * SECOND;

/// Was zu melden ist, und was danach als gemeldet gilt. Bei Stummen steigt die Stufe mit, sonst käme beim Einschalten Altes.
fn news(told: &[String], muted: &[String], drives: &[(u8, u64, u64)]) -> (Vec<(u8, Room)>, Vec<String>) {
    let (mut all, mut new) = (Vec::new(), Vec::new());
    for &(letter, free, size) in drives {
        let name = String::from(char::from(letter));
        let old = match told.iter().find_map(|line| line.strip_prefix(&name[..])) {
            Some("1") => Room::Tight,
            Some("2") => Room::Full,
            _ => Room::Enough,
        };
        let (now, tell) = step(old, free, size);
        if tell && !muted.iter().any(|line| line == ALL || *line == name) {
            all.push((letter, now));
        }
        if now != Room::Enough {
            new.push(format!("{name}{}", now as u8));
        }
    }
    (all, new)
}
pub fn look(user: &User, who: &Token) {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let now = time::now();
    if now < NEXT.load(Relaxed) {
        return;
    }
    NEXT.store(now + EVERY, Relaxed);
    let (key, drives) = (key(user, KEY), fat::rooms());
    tell_cleaned(&key, &drives, who);
    if clean(&key, &drives, who) {
        return; // Vielleicht ist danach genug frei.
    }
    let told = read(&key, TOLD, who).unwrap_or_default();
    let (all, new) = news(&told, &read(&key, MUTED, who).unwrap_or_default(), &drives);
    // Lässt es sich nicht merken, käme dieselbe Warnung jede Minute.
    if new != told && write(&key, TOLD, &new, who).is_err() {
        return;
    }
    for (letter, room) in all {
        if let Some(&(_, free, size)) = drives.iter().find(|drive| drive.0 == letter) {
            notice::space(letter, &fat::label(letter), room, free, size);
        }
    }
}
/// Räumt von selbst auf, wenn der Benutzer das will und es so weit ist. `true`: Es läuft jetzt.
fn clean(key: &str, drives: &[(u8, u64, u64)], who: &Token) -> bool {
    let plan = Plan::read(&read(key, Plan::NAME, who).unwrap_or_default());
    let last = read(key, LAST, who).unwrap_or_default().first().and_then(|line| line.parse().ok()).unwrap_or(0);
    let now = SystemTime::now().0;
    if !plan.is_due(last, now, drives.iter().any(|&(_, free, all)| room(free, all) != Room::Enough)) {
        return false;
    }
    // Erst merken: Scheitert das, liefe es sonst jede Minute.
    write(key, LAST, &[format!("{now}")], who).is_ok() && super::launch(PROGRAM, "/von-selbst").is_ok()
}
/// Was das Programm beim Aufräumen von selbst gelöscht hat. Es wird einmal gemeldet.
fn tell_cleaned(key: &str, drives: &[(u8, u64, u64)], who: &Token) {
    let lines = read(key, CLEANED, who).unwrap_or_default();
    if lines.is_empty() || write(key, CLEANED, &[], who).is_err() {
        return;
    }
    let (size, files) = cleaned(&lines);
    let free = drives.iter().find(|drive| drive.0 == b'C').map_or(0, |drive| drive.1);
    if files != [0; 3] {
        notice::cleaned(size, files, free);
    }
}
fn cleaned(lines: &[String]) -> (u64, [u32; 3]) {
    let (mut size, mut files) = (0u64, [0; 3]);
    for (line, files) in lines.iter().zip(&mut files) {
        if let Some((Ok(bytes), Ok(count))) = line.split_once(' ').map(|(bytes, count)| (bytes.parse::<u64>(), count.parse())) {
            (size, *files) = (size.saturating_add(bytes), count);
        }
    }
    (size, files)
}
/// Was der Benutzer in einer Mitteilung gewählt hat
pub fn obey(order: notice::Space, user: &User, who: &Token) {
    let key = key(user, KEY);
    let kept = match order {
        notice::Space::Clean(letter) => {
            if let Err(message) = super::launch(PROGRAM, &format!("/aufraeumen {}:", char::from(letter))) {
                println!("{message}");
                notice::show("Programm startet nicht".into(), message, "Klicken zeigt das Protokoll.".into());
            }
            return;
        }
        notice::Space::Mute(letter) => {
            let (name, mut muted) = (String::from(char::from(letter)), read(&key, MUTED, who).unwrap_or_default());
            if !muted.contains(&name) {
                muted.push(name);
            }
            write(&key, MUTED, &muted, who)
        }
        notice::Space::Stop => {
            let plan = Plan { when: When::Never, ..Plan::read(&read(&key, Plan::NAME, who).unwrap_or_default()) };
            write(&key, Plan::NAME, &plan.lines(), who)
        }
    };
    if kept.is_err() {
        notice::show("Das ließ sich nicht merken".into(), "Ändern lässt es sich auch in den Einstellungen unter „Speicher“.".into(), String::new());
    }
}
#[cfg(feature = "selftest")]
pub fn test() {
    let (gigabyte, none): (u64, [String; 0]) = (1 << 30, []);
    let drives = [(b'C', 9 * gigabyte, 640 * gigabyte), (b'D', 45 * gigabyte, 640 * gigabyte), (b'E', 400 * gigabyte, 640 * gigabyte)];
    let (all, told) = news(&none, &none, &drives);
    assert!(all == [(b'C', Room::Full), (b'D', Room::Tight)] && told == ["C2", "D1"]);
    assert!(news(&told, &none, &drives) == (Vec::new(), told.clone()));
    // Stumm heißt auch: Es kommt später nicht nach.
    assert!(news(&none, &["C".into()], &drives) == ([(b'D', Room::Tight)].into(), told.clone()) && news(&none, &[ALL.into()], &drives) == (Vec::new(), told));
    assert!(news(&["E2".into(), "Unsinn".into()], &none, &drives[2..]) == (Vec::new(), Vec::new()));
    assert!(cleaned(&["5 2".into(), "Unsinn".into(), "7 1".into(), "9 9".into()]) == (12, [2, 0, 1]) && cleaned(&none) == (0, [0; 3]));
}
