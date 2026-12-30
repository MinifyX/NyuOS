// SPDX-License-Identifier: GPL-2.0-or-later
//! Versteht, was jemand in die Suche tippt: „Pizza 12 Minuten“, „weck mich um halb 8“, „timer 90s“, „wake me at 7 pm“. Deutsch und
//! Englisch, ohne Internet. Im Zweifel ist es keine Uhrzeit, denn gesucht wird viel öfter nach etwas anderem.
use super::{HOUR, LONGEST, MINUTE, PRESETS, SECOND};
use alloc::{string::String, vec::Vec};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Wish {
    /// Name, vielleicht leer, und Dauer
    Timer(String, u64),
    /// Name, vielleicht leer, und Minuten seit Mitternacht
    Alarm(String, u16),
}

const ALARM: [&str; 8] = ["weck", "wecke", "wecken", "wecker", "alarm", "wake", "aufwachen", "aufstehen"];
const TIMER: [&str; 3] = ["timer", "countdown", "kurzzeitwecker"];
/// Sagen nichts dazu. Als Name bleiben sie nicht übrig.
const FILLER: [&str; 24] = ["stell", "stelle", "starte", "start", "set", "einen", "eine", "ein", "a", "an", "für", "for", "in", "auf", "um", "at", "von", "of", "bitte", "mich", "me", "den", "up", "uhr"];

fn unit(word: &str) -> Option<u64> {
    Some(match word.trim_end_matches('.') {
        "s" | "sek" | "sekunde" | "sekunden" | "sec" | "secs" | "second" | "seconds" => SECOND,
        "m" | "min" | "mins" | "minute" | "minuten" | "minutes" => MINUTE,
        "h" | "std" | "stunde" | "stunden" | "hr" | "hrs" | "hour" | "hours" => HOUR,
        _ => return None,
    })
}
/// In Tausendsteln, auch „1,5“
fn number(word: &str) -> Option<u64> {
    let (whole, part) = word.split_once([',', '.']).unwrap_or((word, "0"));
    let digits = |text: &str| !text.is_empty() && text.len() <= 5 && text.bytes().all(|c| c.is_ascii_digit());
    if !digits(whole) || !digits(part) || part.len() > 3 {
        return None;
    }
    Some(whole.parse::<u64>().ok()? * 1000 + part.parse::<u64>().ok()? * 10u64.pow(3 - part.len() as u32))
}
/// „7“, „7:30“, „07.30“. `half`: „halb 8“ ist 7:30.
fn time(word: &str) -> Option<(u32, Option<u32>)> {
    let (hour, minute) = match word.split_once([':', '.']) {
        Some((hour, minute)) if minute.len() == 2 => (hour, Some(minute.parse().ok().filter(|&minute: &u32| minute < 60)?)),
        Some(_) => return None,
        None => (word, None),
    };
    let hour = hour.parse().ok().filter(|&found: &u32| found <= 24 && hour.len() <= 2)?;
    Some((hour, minute))
}
/// „12min“ sind zwei Wörter, „7pm“ auch.
fn split(text: &str) -> Vec<&str> {
    let mut words = Vec::new();
    for word in text.split_whitespace() {
        let word = word.trim_end_matches([',', '!', '?', ';']);
        let end = word.find(|c: char| !c.is_ascii_digit() && !matches!(c, ',' | '.' | ':')).unwrap_or(word.len());
        let (first, rest) = word.split_at(end);
        words.extend([first, rest].into_iter().filter(|part| !part.is_empty()));
    }
    words
}

pub fn read(text: &str) -> Option<Wish> {
    if text.len() > 200 {
        return None;
    }
    let words = split(text);
    let lower: Vec<String> = words.iter().map(|word| word.to_lowercase()).collect();
    let has = |all: &[&str]| lower.iter().any(|word| all.contains(&word.as_str()));
    let mut used: Vec<bool> = lower.iter().map(|word| ALARM.contains(&word.as_str()) || TIMER.contains(&word.as_str())).collect();
    let (wakes, counts) = (has(&ALARM), has(&TIMER));
    let mut total = 0u64;
    let mut at = 0;
    while at < words.len() {
        let next = lower.get(at + 1).map_or("", |word| word.as_str());
        let (length, long) = match lower[at].as_str() {
            "viertelstunde" => (1, 15 * MINUTE),
            "dreiviertelstunde" => (1, 45 * MINUTE),
            "halbe" if unit(next) == Some(HOUR) => (2, 30 * MINUTE),
            "half" if next == "an" && lower.get(at + 2).is_some_and(|word| word == "hour") => (3, 30 * MINUTE),
            "eine" | "einer" | "one" | "an" | "a" if unit(next).is_some_and(|_| next.len() > 2) => (2, unit(next)?),
            word => match number(word).zip(unit(next)) {
                Some((count, unit)) => (2, count * unit / 1000),
                None => (0, 0),
            },
        };
        total += long;
        used[at..at + length].fill(true);
        at += length.max(1);
    }
    let rest = |used: &[bool]| {
        let name: Vec<&str> = words.iter().zip(&lower).zip(used).filter(|((_, lower), used)| !**used && !FILLER.contains(&lower.as_str())).map(|((word, _), _)| *word).collect();
        let name = name.join(" ");
        let mut letters = name.chars();
        letters.next().map_or(String::new(), |first| first.to_uppercase().chain(letters).collect())
    };
    let timer = |used: &[bool], total: u64| {
        let name = rest(used);
        // Eine Zahl, die übrig bleibt, passt nicht dazu: „Kapitel 3 5 min“ meint niemand als Namen „Kapitel 3“, aber gesucht wird es.
        (SECOND..=LONGEST).contains(&total).then_some(Wish::Timer(name, total))
    };
    if total > 0 {
        return timer(&used, total);
    }
    if wakes {
        for at in 0..words.len() {
            let Some((hour, minute)) = time(&lower[at]) else { continue };
            used[at] = true;
            let mut whole = hour * 60 + minute.unwrap_or(0);
            let word = |at: usize| lower.get(at).map_or("", |word| word.as_str());
            let mut next = at + 1;
            if word(next) == "uhr" {
                next += 1;
                if let Some(late) = word(next).parse::<u32>().ok().filter(|&late| late < 60 && minute.is_none()) {
                    whole += late;
                    used[next] = true;
                    next += 1;
                }
            }
            if at > 0 && lower[at - 1] == "halb" && minute.is_none() {
                used[at - 1] = true;
                whole = (whole + 1440 - 30) % 1440;
            }
            match word(next) {
                "pm" | "abends" | "nachmittags" if whole < 720 => (whole, used[next]) = (whole + 720, true),
                "am" | "morgens" | "früh" | "pm" | "abends" => (whole, used[next]) = (if word(next) == "am" && hour == 12 { whole - 720 } else { whole }, true),
                _ => {}
            }
            return (whole <= 1440).then(|| Wish::Alarm(rest(&used), (whole % 1440) as u16));
        }
        return None;
    }
    // „timer 5“ und „Pizza 12“ sind Minuten. Bei allem anderen könnte die Zahl zum Namen gehören.
    let known = lower.iter().position(|word| PRESETS.iter().any(|preset| preset.0.to_lowercase() == *word));
    let numbers: Vec<usize> = (0..words.len()).filter(|&at| number(&lower[at]).is_some()).collect();
    if let ([at], true) = (&numbers[..], counts || known.is_some() && words.len() == 2) {
        used[*at] = true;
        return timer(&used, number(&lower[*at])? * MINUTE / 1000);
    }
    // „Pizza Timer“ nimmt die Dauer der Vorlage.
    let known = known.filter(|_| counts && numbers.is_empty())?;
    timer(&used, PRESETS.iter().find(|preset| preset.0.to_lowercase() == lower[known])?.1)
}
