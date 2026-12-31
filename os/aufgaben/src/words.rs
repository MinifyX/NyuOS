// SPDX-License-Identifier: GPL-2.0-or-later
//! Wann eine Aufgabe läuft und wie es ausging, in Worten
use crate::{time::{date, days as day_number, month_length, DAY}, Task, Trigger, When};
use alloc::{format, string::{String, ToString}, vec::Vec};

const LONG: [&str; 7] = ["Sonntags", "Montags", "Dienstags", "Mittwochs", "Donnerstags", "Freitags", "Samstags"];
const SHORT: [&str; 7] = ["So", "Mo", "Di", "Mi", "Do", "Fr", "Sa"];
const WEEKDAYS: [&str; 7] = ["Sonntag", "Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag"];

pub fn clock(time: i64) -> String {
    let second = time.rem_euclid(DAY);
    format!("{:02}:{:02}", second / 3600, second / 60 % 60)
}
pub fn day(time: i64) -> String {
    let (year, month, day) = date(time.div_euclid(DAY));
    format!("{day}.{month}.{year}")
}
/// Zeitpunkt, wie man ihn sagt. Beides an der Wand
pub fn moment(time: i64, now: i64) -> String {
    let clock = clock(time);
    match time.div_euclid(DAY) - now.div_euclid(DAY) {
        _ if time == 0 => "Noch nie".into(),
        _ if (0..60).contains(&(now - time)) => "Gerade eben".into(),
        0 => format!("Heute, {clock}"),
        -1 => format!("Gestern, {clock}"),
        1 => format!("Morgen, {clock}"),
        _ => {
            let ((year, month, day), this) = (date(time.div_euclid(DAY)), date(now.div_euclid(DAY)).0);
            if year == this { format!("{day}.{month}., {clock}") } else { format!("{day}.{month}.{year}") }
        }
    }
}
/// `20:00`, `8:30` oder nur `8`
pub fn read_clock(text: &str) -> Option<i64> {
    let (hour, minute) = text.trim().split_once([':', '.']).unwrap_or((text.trim(), "0"));
    let number = |text: &str, most: i64| text.parse::<u8>().ok().map(i64::from).filter(|number| *number <= most);
    Some(number(hour, 23)? * 3600 + number(minute, 59)? * 60)
}
/// `31.12.2026`, ohne Jahr das nächste Mal, dass dieser Tag kommt. Heraus kommt der Anfang des Tages.
pub fn read_day(text: &str, now: i64) -> Option<i64> {
    let parts: Vec<&str> = text.trim().trim_end_matches('.').split('.').collect();
    let today = now.div_euclid(DAY);
    let at = |year: i64| {
        let (day, month) = (parts[0].parse::<u8>().ok()?.into(), parts.get(1)?.parse::<u8>().ok()?.into());
        ((1..=12).contains(&month) && day >= 1 && day <= month_length(year, month)).then(|| day_number(year, month, day))
    };
    let year = date(today).0;
    Some(DAY * match parts[..] {
        [_, _] => at(year).filter(|day| *day >= today).or_else(|| at(year + 1))?,
        [_, _, year] => at(year.parse().ok().filter(|year| (2000..=9999).contains(year))?)?,
        _ => return None,
    })
}
fn length(seconds: i64) -> String {
    let (count, one, more) = match seconds {
        _ if seconds >= DAY && seconds % DAY == 0 => (seconds / DAY, "Tag", "Tage"),
        _ if seconds >= 3600 && seconds % 3600 == 0 => (seconds / 3600, "Stunde", "Stunden"),
        _ if seconds >= 60 => (seconds / 60, "Minute", "Minuten"),
        _ => (seconds, "Sekunde", "Sekunden"),
    };
    format!("{count} {}", if count == 1 { one } else { more })
}
fn short(seconds: i64) -> String {
    if seconds >= DAY && seconds % DAY == 0 { length(seconds) } else if seconds >= 3600 && seconds % 3600 == 0 { format!("{} Std.", seconds / 3600) } else { format!("{} Min.", (seconds + 59) / 60) }
}
fn days(bits: u8) -> String {
    match bits {
        0x7f => "Täglich".into(),
        0b011_1110 => "Montag bis Freitag".into(),
        0b100_0001 => "Am Wochenende".into(),
        _ if bits.count_ones() == 1 => LONG[bits.trailing_zeros() as usize].into(),
        // Die Woche beginnt am Montag.
        _ => [1, 2, 3, 4, 5, 6, 0].into_iter().filter(|at| bits >> at & 1 == 1).map(|at| SHORT[at]).collect::<Vec<_>>().join(", "),
    }
}
fn every(count: i64, one: String, unit: &str) -> String {
    if count == 1 { one } else { format!("Alle {count} {unit}") }
}
pub fn trigger(trigger: &Trigger, here: i64) -> String {
    let start = trigger.start.map(|start| start.local(here));
    let mut text = match &trigger.when {
        When::Once => start.map_or("Einmal".into(), |start| format!("Am {}", day(start))),
        When::Daily { every: count } => every(*count, "Täglich".into(), "Tage"),
        When::Weekly { every: 1, days: bits } => days(*bits),
        When::Weekly { every: count, days: bits } => format!("Alle {count} Wochen, {}", days(*bits)),
        When::Monthly { days: 1, .. } => "Am letzten Tag des Monats".into(),
        When::Monthly { days, months: 0x1ffe } if days.count_ones() == 1 => format!("Am {}. jedes Monats", days.trailing_zeros()),
        When::Weekdays { weeks, days, months: 0x1ffe } if weeks.count_ones() == 1 && days.count_ones() == 1 => {
            let week = match weeks.trailing_zeros() {
                0 => "letzten".into(),
                week => format!("{week}."),
            };
            format!("Am {week} {} im Monat", WEEKDAYS[days.trailing_zeros() as usize])
        }
        When::Monthly { .. } | When::Weekdays { .. } => "An einigen Tagen im Jahr".into(),
        When::Logon(_) => "Beim Anmelden".into(),
        When::Boot => "Beim Einschalten".into(),
        When::Registration => "Beim Anlegen".into(),
        When::Idle => "Wenn nichts los ist".into(),
        When::Never => "Bei einem Ereignis".into(),
    };
    let timed = !matches!(trigger.when, When::Logon(_) | When::Boot | When::Registration | When::Idle | When::Never);
    match (start, trigger.repeat) {
        // Wer sich den ganzen Tag wiederholt, hat keine Uhrzeit.
        (_, Some((interval, length_of))) if length_of.is_none_or(|length| length >= DAY) => text = match interval {
            3600 => "Jede Stunde".into(),
            60 => "Jede Minute".into(),
            _ => format!("Alle {}", length(interval)),
        },
        (Some(start), _) if timed => text += &format!(" um {}", clock(start)),
        _ => {}
    }
    if trigger.random > 0 {
        text += &format!(", bis {} später", short(trigger.random));
    } else if trigger.delay > 0 {
        text += &format!(", {} später", short(trigger.delay));
    }
    text
}
pub fn when(task: &Task, here: i64) -> String {
    let mut all = task.triggers.iter().filter(|trigger| trigger.enabled);
    let Some(first) = all.next() else { return "Nur von Hand".into() };
    let more = all.count();
    let text = trigger(first, here);
    if more == 0 { text } else { format!("{text} und {more} weitere") }
}
/// Wie es ausging
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum End {
    Never,
    Good,
    Bad,
    Stopped,
}
pub fn end(result: u32) -> End {
    match result {
        0 => End::Good,
        0x4_1303 => End::Never,
        0x4_1306 => End::Stopped,
        _ => End::Bad,
    }
}
/// Eine Fehlernummer, wie Windows sie auch zeigt
pub fn code(result: u32) -> String {
    if result < 0x1_0000 { result.to_string() } else { format!("0x{result:08X}") }
}
