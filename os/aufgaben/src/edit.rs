// SPDX-License-Identifier: GPL-2.0-or-later
//! Beschreibungen anlegen und einzelne Stellen darin ändern. Was hier niemand kennt, bleibt stehen.
use crate::{Problem, Trigger, When, SPACE};
use alloc::{format, string::{String, ToString}};
use xml::{Id, Kind, Tree, DOCUMENT};

/// Steht als Quelle in Aufgaben aus dem Admin Center.
pub const OWN: &str = "NyuOS Admin Center";
/// Quelle bei denen aus den Automationen
pub const AUTOMATIONS: &str = "NyuOS Automationen";
/// So lautet die Reihenfolge im Schema.
pub const PARTS: [&str; 6] = ["RegistrationInfo", "Triggers", "Principals", "Settings", "Data", "Actions"];
pub const INFO: [&str; 8] = ["Date", "Author", "Version", "Description", "URI", "SecurityDescriptor", "Source", "Documentation"];

/// Setzt das Element an seinen Platz im Schema.
pub fn put(tree: &mut Tree, of: Id, name: &str, order: &[&str]) -> Id {
    if let Some(id) = tree.child(of, name) {
        return id;
    }
    let prefix = xml::split(tree.name(of)).0;
    let full = if prefix.is_empty() { name.to_string() } else { format!("{prefix}:{name}") };
    let new = tree.element(&full);
    let rank = |name: &str| order.iter().position(|other| *other == name).unwrap_or(order.len());
    let before = tree.elements(of).find(|&id| rank(tree.local(id)) > rank(name));
    tree.insert(of, new, before);
    new
}
pub fn write(tree: &Tree) -> String {
    let mut text = String::from("<?xml version=\"1.0\" encoding=\"UTF-16\"?>\r\n");
    for &id in tree.children(DOCUMENT).iter().filter(|&&id| !matches!(tree.kind(id), Kind::Instruction { target, .. } if target == "xml")) {
        text += &tree.write(id, Some(("\r\n", "  ")));
    }
    text
}
/// Wann eine neue Aufgabe läuft. Zeiten gelten an der Wand, `start` ist das erste Mal.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Plan {
    Once(i64),
    Daily(i64),
    /// Bit 0 ist Sonntag.
    Weekly(i64, u8),
    /// Tag im Monat
    Monthly(i64, u8),
    Logon,
    Boot,
    Idle,
}
impl Plan {
    /// `None`, wenn der Auslöser mehr kann, als sich so sagen lässt
    pub fn of(trigger: &Trigger, here: i64) -> Option<Plan> {
        if !trigger.enabled || trigger.end.is_some() || trigger.delay != 0 || trigger.random != 0 || trigger.repeat.is_some() {
            return None;
        }
        let start = trigger.start.map(|start| start.local(here));
        Some(match trigger.when {
            When::Once => Plan::Once(start?),
            When::Daily { every: 1 } => Plan::Daily(start?),
            When::Weekly { every: 1, days } => Plan::Weekly(start?, days),
            When::Monthly { days, months: 0x1ffe } if days.count_ones() == 1 && days != 1 => Plan::Monthly(start?, days.trailing_zeros() as u8),
            When::Logon(_) => Plan::Logon,
            When::Boot => Plan::Boot,
            When::Idle => Plan::Idle,
            _ => return None,
        })
    }
    pub fn start(self) -> Option<i64> {
        match self {
            Plan::Once(start) | Plan::Daily(start) | Plan::Weekly(start, _) | Plan::Monthly(start, _) => Some(start),
            _ => None,
        }
    }
}
/// Eine Stelle, die sich ändert
#[derive(Clone, PartialEq, Debug)]
pub enum Change<'a> {
    /// Tauscht alle Auslöser gegen diesen einen. Beim Anmelden gilt er nur für dieses Konto.
    Start(Plan, Option<&'a str>),
    /// Ein Schalter in `Settings`
    Switch(&'static str, bool),
    /// Programm, was dahinter steht, Ordner
    Command(&'a str, &'a str, &'a str),
    Highest(bool),
    /// Kennung des Kontos, für das sie läuft
    User(&'a str),
    /// Der erste Auslöser wiederholt sich in diesem Abstand, für immer.
    Repeat(i64),
    /// Nur jeden so vielten Tag oder jede so vielte Woche
    Every(u32),
    /// Eine andere Einstellung in `Settings`, etwa wie lange sie höchstens läuft
    Setting(&'static str, &'a str),
    /// Quelle, siehe `OWN`
    Source(&'a str),
}
pub const POWER: &str = "DisallowStartIfOnBatteries";
pub const NETWORK: &str = "RunOnlyIfNetworkAvailable";
pub const IDLE: &str = "RunOnlyIfIdle";
pub const CATCH_UP: &str = "StartWhenAvailable";

/// Eine neue, noch ohne Auslöser und Programm
pub fn fresh() -> String {
    format!("<Task version=\"1.2\" xmlns=\"{SPACE}\"><RegistrationInfo><Source>{OWN}</Source></RegistrationInfo><Triggers/><Settings><StartWhenAvailable>true</StartWhenAvailable>\
        <DisallowStartIfOnBatteries>false</DisallowStartIfOnBatteries><StopIfGoingOnBatteries>false</StopIfGoingOnBatteries></Settings><Actions/></Task>")
}
pub fn change(text: &str, changes: &[Change]) -> Result<String, Problem> {
    let mut tree = xml::parse(text, false).map_err(|_| Problem::Malformed)?;
    let root = tree.root().ok_or(Problem::Malformed)?;
    for change in changes {
        apply(&mut tree, root, change);
    }
    Ok(write(&tree))
}
fn clear(tree: &mut Tree, id: Id) {
    while let Some(&child) = tree.children(id).last() {
        tree.detach(child);
    }
}
fn set(tree: &mut Tree, of: Id, name: &str, text: &str, order: &[&str]) {
    let id = put(tree, of, name, order);
    tree.set_text(id, text);
}
fn first(tree: &Tree, root: Id) -> Option<Id> {
    tree.child(root, "Triggers").and_then(|triggers| tree.elements(triggers).next())
}
fn apply(tree: &mut Tree, root: Id, change: &Change) {
    match change {
        Change::Switch(name, on) => {
            let settings = put(tree, root, "Settings", &PARTS);
            set(tree, settings, name, if *on { "true" } else { "false" }, &[]);
        }
        Change::Setting(name, value) => {
            let settings = put(tree, root, "Settings", &PARTS);
            set(tree, settings, name, value, &[]);
        }
        Change::Source(source) => {
            let info = put(tree, root, "RegistrationInfo", &PARTS);
            set(tree, info, "Source", source, &INFO);
        }
        Change::Highest(on) => {
            let principals = put(tree, root, "Principals", &PARTS);
            let principal = put(tree, principals, "Principal", &[]);
            set(tree, principal, "RunLevel", if *on { "HighestAvailable" } else { "LeastPrivilege" }, &["UserId", "LogonType", "GroupId", "DisplayName", "RunLevel"]);
        }
        Change::User(sid) => {
            let principals = put(tree, root, "Principals", &PARTS);
            let principal = put(tree, principals, "Principal", &[]);
            set(tree, principal, "UserId", sid, &["UserId", "LogonType", "GroupId", "DisplayName", "RunLevel"]);
        }
        Change::Repeat(seconds) => if let Some(trigger) = first(tree, root) {
            let repeat = put(tree, trigger, "Repetition", &["Repetition", "StartBoundary", "Enabled"]);
            set(tree, repeat, "Interval", &format!("PT{}M", seconds / 60), &[]);
        },
        Change::Every(count) => if let Some(trigger) = first(tree, root) {
            for (by, name) in [("ScheduleByDay", "DaysInterval"), ("ScheduleByWeek", "WeeksInterval")] {
                if let Some(by) = tree.child(trigger, by) {
                    set(tree, by, name, &count.to_string(), &[]);
                }
            }
        },
        Change::Command(path, arguments, folder) => {
            let actions = put(tree, root, "Actions", &PARTS);
            clear(tree, actions);
            let exec = put(tree, actions, "Exec", &[]);
            for (name, text) in [("Command", path), ("Arguments", arguments), ("WorkingDirectory", folder)] {
                if !text.is_empty() {
                    set(tree, exec, name, text, &[]);
                }
            }
        }
        Change::Start(plan, user) => {
            let triggers = put(tree, root, "Triggers", &PARTS);
            clear(tree, triggers);
            let (name, start) = match plan {
                Plan::Once(start) => ("TimeTrigger", Some(start)),
                Plan::Daily(start) | Plan::Weekly(start, _) | Plan::Monthly(start, _) => ("CalendarTrigger", Some(start)),
                Plan::Logon => ("LogonTrigger", None),
                Plan::Boot => ("BootTrigger", None),
                Plan::Idle => ("IdleTrigger", None),
            };
            let trigger = put(tree, triggers, name, &[]);
            if let Some(&start) = start {
                set(tree, trigger, "StartBoundary", &crate::time::write(start), &[]);
            }
            set(tree, trigger, "Enabled", "true", &[]);
            match plan {
                Plan::Daily(_) => {
                    let by = put(tree, trigger, "ScheduleByDay", &[]);
                    set(tree, by, "DaysInterval", "1", &[]);
                }
                Plan::Weekly(_, days) => {
                    let by = put(tree, trigger, "ScheduleByWeek", &[]);
                    set(tree, by, "WeeksInterval", "1", &[]);
                    let list = put(tree, by, "DaysOfWeek", &[]);
                    for (_, name) in crate::DAYS.iter().enumerate().filter(|(at, _)| days >> at & 1 == 1) {
                        put(tree, list, name, &[]);
                    }
                }
                Plan::Monthly(_, day) => {
                    let by = put(tree, trigger, "ScheduleByMonth", &[]);
                    let list = put(tree, by, "DaysOfMonth", &[]);
                    set(tree, list, "Day", &day.to_string(), &[]);
                    let list = put(tree, by, "Months", &[]);
                    for name in &crate::MONTHS[1..] {
                        put(tree, list, name, &[]);
                    }
                }
                Plan::Logon => if let Some(user) = user {
                    set(tree, trigger, "UserId", user, &[]);
                },
                Plan::Once(_) | Plan::Boot | Plan::Idle => {}
            }
        }
    }
}
