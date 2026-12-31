// SPDX-License-Identifier: GPL-2.0-or-later
//! Tage als Zahl seit dem 1. Januar 1970
use alloc::{format, string::String};

pub type Day = i32;
const NAMES: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

pub fn day(year: i32, month: i32, day: i32) -> Day {
    // Das Jahr fängt hier im März an, dann steht der Schalttag am Ende.
    let year = if month <= 2 { year - 1 } else { year };
    let (era, month) = (year.div_euclid(400), (month + 9) % 12);
    let of_era = year.rem_euclid(400);
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + (153 * month + 2) / 5 + day - 1 - 719_468
}
pub fn parts(day: Day) -> (i32, i32, i32) {
    let day = day + 719_468;
    let (era, of_era) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let real = if month < 10 { month + 3 } else { month - 9 };
    (year + era * 400 + i32::from(real <= 2), real, of_year - (153 * month + 2) / 5 + 1)
}
/// 0 ist Montag.
pub fn weekday(day: Day) -> i32 {
    (day + 3).rem_euclid(7)
}
/// So heißt der Tag von heute aus gesehen.
pub fn name(day: Day, today: Day) -> String {
    match day - today {
        -1 => "Gestern".into(),
        0 => "Heute".into(),
        1 => "Morgen".into(),
        2..=6 => NAMES[weekday(day) as usize].into(),
        _ => {
            let ((year, month, of_month), this) = (parts(day), parts(today).0);
            if year == this { format!("{of_month}.{month}.") } else { format!("{of_month}.{month}.{year}") }
        }
    }
}
pub fn write(day: Day) -> String {
    let (year, month, day) = parts(day);
    format!("{year:04}-{month:02}-{day:02}")
}
pub fn read(text: &str) -> Option<Day> {
    let mut parts = text.split('-').map(|part| part.parse::<i32>().ok());
    let (year, month, of_month) = (parts.next()??, parts.next()??, parts.next()??);
    (parts.next().is_none() && (1970..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&of_month)).then(|| day(year, month, of_month))
}
/// Was jemand hinter ein @ schreibt: „heute“, „morgen“, einen Wochentag oder „24.12.“
pub fn said(text: &str, today: Day) -> Option<Day> {
    let text = text.to_lowercase();
    match text.as_str() {
        "heute" => return Some(today),
        "morgen" => return Some(today + 1),
        "übermorgen" => return Some(today + 2),
        _ => {}
    }
    if text.chars().count() >= 2 {
        let named = NAMES.iter().position(|name| if text.chars().count() == 2 { name.to_lowercase().starts_with(&text) } else { name.to_lowercase() == text });
        if let Some(at) = named {
            let away = (at as i32 - weekday(today)).rem_euclid(7);
            return Some(today + if away == 0 { 7 } else { away });
        }
    }
    let mut parts = text.split('.').map(|part| part.parse::<i32>());
    let (of_month, month) = (parts.next()?.ok()?, parts.next()?.ok()?);
    if !(1..=31).contains(&of_month) || !(1..=12).contains(&month) {
        return None;
    }
    let this = self::parts(today).0;
    match parts.next().and_then(Result::ok) {
        Some(year) => Some(day(if year < 100 { 2000 + year } else { year.clamp(1970, 9999) }, month, of_month)),
        // Ohne Jahr das nächste Mal, das kommt
        None => Some(day(this, month, of_month)).map(|found| if found < today { day(this + 1, month, of_month) } else { found }),
    }
}
