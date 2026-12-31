// SPDX-License-Identifier: GPL-2.0-or-later
//! Was die Aufgabenplanung für eine Automation startet
use crate::{flow::{days, Flow}, kind::{Kind, HOURLY, MONTHLY, QUARTER, WEEKLY}};
use alloc::{format, string::String};
use aufgaben::{edit::{change, fresh, Change, Plan}, time::DAY, words::read_clock};

/// Hier liegen alle Aufgaben der Automationen.
pub const FOLDER: &str = "\\Automationen";
/// Diese hält das Programm am Laufen, das auf neue Dateien, Laufwerke und Programme achtet.
pub const WATCHER: &str = "\\Automationen\\Aufpasser";
/// Steht als Quelle darin, daran erkennt der Aufgabenplaner sie.
pub const SOURCE: &str = "NyuOS Automationen";

pub fn path(file: &str) -> String {
    // So hieße sie wie der Aufpasser.
    format!("{FOLDER}\\{file}{}", if file.eq_ignore_ascii_case("aufpasser") { " (Automation)" } else { "" })
}
/// Beschreibung für die Aufgabenplanung. `None`, wenn nicht sie, sondern der Aufpasser startet. `now` gilt an der Wand.
pub fn task(flow: &Flow, file: &str, program: &str, now: i64) -> Option<String> {
    let start = flow.start()?;
    let clock = read_clock(start.get("Um")).unwrap_or(0);
    let today = now.div_euclid(DAY) * DAY;
    let (plan, repeat) = match (start.kind, start.get("Wann")) {
        (Kind::Logon, _) => (Plan::Logon, 0),
        (Kind::Idle, _) => (Plan::Idle, 0),
        (Kind::Clock, WEEKLY) => (Plan::Weekly(today + clock, days(start.get("Tage"))), 0),
        (Kind::Clock, MONTHLY) => (Plan::Monthly(today + clock, start.get("Am Tag").parse().ok().filter(|day| (1..=31).contains(day))?), 0),
        // Zur vollen Stunde und zur Viertelstunde
        (Kind::Clock, HOURLY) => (Plan::Once(today), 3600),
        (Kind::Clock, QUARTER) => (Plan::Once(today), 900),
        (Kind::Clock, _) => (Plan::Daily(today + clock), 0),
        _ => return None,
    };
    let repeats = (repeat > 0).then_some(Change::Repeat(repeat));
    let words = format!("/lauf \"{file}\"");
    let all: alloc::vec::Vec<Change> = [Change::Start(plan, None), Change::Command(program, &words, ""), Change::Source(SOURCE)].into_iter().chain(repeats).collect();
    change(&fresh(), &all).ok()
}
pub fn watcher(program: &str) -> Option<String> {
    change(&fresh(), &[Change::Start(Plan::Logon, None), Change::Command(program, "/wache", ""), Change::Source(SOURCE), Change::Setting("ExecutionTimeLimit", "PT0S")]).ok()
}
