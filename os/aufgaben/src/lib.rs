// SPDX-License-Identifier: GPL-2.0-or-later
//! Geplante Aufgaben: aus der Beschreibung (Task Scheduler Schema, [MS-TSCH] 2.5) wird, was wann läuft.
//! Hier wird nur gelesen und gerechnet, gestartet wird in der Dienstverwaltung.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
use alloc::{string::String, vec::Vec};
use xml::{Id, Kind, Tree};

pub mod edit;
pub mod time;
pub mod words;
use time::{date, duration, moment, month_length, weekday, Moment, DAY};

pub const SPACE: &str = "http://schemas.microsoft.com/windows/2004/02/mit/task";
/// Mehr nimmt auch Windows nicht an.
const MOST_TRIGGERS: usize = 48;
const MOST_ACTIONS: usize = 32;

/// Fehlernummern des Aufgabenplaners
#[derive(Clone, Copy, PartialEq, Debug)]
#[repr(u32)]
pub enum Problem {
    UnexpectedNode = 0x8004_1316,
    Namespace = 0x8004_1317,
    InvalidValue = 0x8004_1318,
    MissingNode = 0x8004_1319,
    Malformed = 0x8004_131a,
    TooMany = 0x8004_131d,
}
type Found<T> = Result<T, Problem>;

#[derive(Clone, PartialEq, Debug)]
pub enum When {
    Once,
    Daily { every: i64 },
    /// Bit 0 ist Sonntag.
    Weekly { every: i64, days: u8 },
    /// Bit 1 ist der Erste, Bit 0 der letzte Tag des Monats. Bei den Monaten ist Bit 1 Januar.
    Monthly { days: u32, months: u16 },
    /// Bit 1 ist die erste Woche, Bit 0 die letzte.
    Weekdays { weeks: u8, days: u8, months: u16 },
    /// Beim Anmelden, ohne Namen bei jedem
    Logon(Option<String>),
    Boot,
    Registration,
    /// Wenn eine Weile niemand etwas getan hat
    Idle,
    /// Ereignisse und Sitzungswechsel löst NyuOS noch nicht aus.
    Never,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Trigger {
    pub when: When,
    pub enabled: bool,
    pub start: Option<Moment>,
    pub end: Option<Moment>,
    pub delay: i64,
    /// Bis zu so viele Sekunden später, jedes Mal anders
    pub random: i64,
    /// Abstand und wie lange, ohne Dauer für immer
    pub repeat: Option<(i64, Option<i64>)>,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Command {
    pub path: String,
    pub arguments: String,
    pub folder: String,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Several {
    Parallel,
    Queue,
    IgnoreNew,
    StopExisting,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Task {
    pub triggers: Vec<Trigger>,
    /// Nur Programme. Klassen, E-Mails und Meldungen werden abgelehnt.
    pub commands: Vec<Command>,
    pub user: Option<String>,
    pub group: Option<String>,
    pub highest: bool,
    pub enabled: bool,
    pub hidden: bool,
    pub on_demand: bool,
    pub catch_up: bool,
    pub several: Several,
    /// Nach so vielen Sekunden wird abgebrochen, 0 heißt nie.
    pub limit: i64,
    /// Nicht im Akkubetrieb
    pub power: bool,
    pub network: bool,
    /// Nur wenn gerade niemand etwas tut, und wie viele Sekunden sie höchstens darauf wartet
    pub idle: bool,
    pub patience: i64,
    /// Ließ sie sich nicht starten: so oft noch einmal, in diesem Abstand
    pub retry: Option<(i64, i64)>,
    pub description: String,
    /// Woher sie kommt, `OWN` bei denen aus dem Admin Center
    pub source: String,
}

pub(crate) const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
pub(crate) const MONTHS: [&str; 13] = ["", "January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
fn all(count: u32) -> u32 {
    (1 << count) - 1
}
struct Reader<'a>(&'a Tree);
impl Reader<'_> {
    fn text(&self, of: Id, name: &str) -> Option<String> {
        self.0.child(of, name).map(|id| self.0.text(id).trim().into())
    }
    fn truth(&self, of: Id, name: &str, usual: bool) -> Found<bool> {
        match self.text(of, name).as_deref() {
            None => Ok(usual),
            Some("true" | "1") => Ok(true),
            Some("false" | "0") => Ok(false),
            _ => Err(Problem::InvalidValue),
        }
    }
    fn number(&self, of: Id, name: &str, most: i64) -> Found<i64> {
        let Some(text) = self.text(of, name) else { return Ok(1) };
        text.parse().ok().filter(|number| (1..=most).contains(number)).ok_or(Problem::InvalidValue)
    }
    fn duration(&self, of: Id, name: &str) -> Found<Option<i64>> {
        self.text(of, name).map(|text| duration(&text).ok_or(Problem::InvalidValue)).transpose()
    }
    fn moment(&self, of: Id, name: &str) -> Found<Option<Moment>> {
        self.text(of, name).map(|text| moment(&text).ok_or(Problem::InvalidValue)).transpose()
    }
    /// Leere Elemente wie `<Monday/>` als Bits
    fn marks(&self, of: Id, name: &str, names: &[&str]) -> Found<Option<u32>> {
        let Some(of) = self.0.child(of, name) else { return Ok(None) };
        self.0.elements(of).try_fold(0, |bits, id| match names.iter().position(|name| *name == self.0.local(id)) {
            Some(at) => Ok(bits | 1 << at),
            None => Err(Problem::UnexpectedNode),
        }).map(Some)
    }
    /// Zahlen wie `<Day>5</Day>`, `Last` ist Bit 0.
    fn numbers(&self, of: Id, name: &str, inner: &str, most: u32) -> Found<Option<u32>> {
        let Some(of) = self.0.child(of, name) else { return Ok(None) };
        self.0.elements(of).try_fold(0, |bits, id| {
            if self.0.local(id) != inner {
                return Err(Problem::UnexpectedNode);
            }
            match self.0.text(id).trim() {
                "Last" => Ok(bits | 1),
                text => text.parse().ok().filter(|number| (1..=most).contains(number)).map(|number: u32| bits | 1 << number).ok_or(Problem::InvalidValue),
            }
        }).map(Some)
    }
    fn only(&self, of: Id, names: &[&str]) -> Found<()> {
        if self.0.elements(of).all(|id| names.contains(&self.0.local(id))) { Ok(()) } else { Err(Problem::UnexpectedNode) }
    }
    fn calendar(&self, id: Id) -> Found<When> {
        let months = |id| Ok(self.marks(id, "Months", &MONTHS)?.unwrap_or(all(12) << 1) as u16);
        let days = |id| Ok(self.marks(id, "DaysOfWeek", &DAYS)?.unwrap_or(all(7)) as u8);
        let tree = self.0;
        if let Some(id) = tree.child(id, "ScheduleByDay") {
            Ok(When::Daily { every: self.number(id, "DaysInterval", 365)? })
        } else if let Some(id) = tree.child(id, "ScheduleByWeek") {
            Ok(When::Weekly { every: self.number(id, "WeeksInterval", 52)?, days: days(id)? })
        } else if let Some(id) = tree.child(id, "ScheduleByMonth") {
            Ok(When::Monthly { days: self.numbers(id, "DaysOfMonth", "Day", 31)?.unwrap_or(0), months: months(id)? })
        } else if let Some(id) = tree.child(id, "ScheduleByMonthDayOfWeek") {
            Ok(When::Weekdays { weeks: self.numbers(id, "Weeks", "Week", 4)?.unwrap_or(all(4) << 1 | 1) as u8, days: days(id)?, months: months(id)? })
        } else {
            Err(Problem::MissingNode)
        }
    }
    fn trigger(&self, id: Id) -> Found<Trigger> {
        let when = match self.0.local(id) {
            "TimeTrigger" => When::Once,
            "CalendarTrigger" => self.calendar(id)?,
            "LogonTrigger" => When::Logon(self.text(id, "UserId").filter(|user| !user.is_empty())),
            "BootTrigger" => When::Boot,
            "RegistrationTrigger" => When::Registration,
            "IdleTrigger" => When::Idle,
            "EventTrigger" | "SessionStateChangeTrigger" | "WnfStateChangeTrigger" => When::Never,
            _ => return Err(Problem::UnexpectedNode),
        };
        let start = self.moment(id, "StartBoundary")?;
        if start.is_none() && matches!(when, When::Once | When::Daily { .. } | When::Weekly { .. } | When::Monthly { .. } | When::Weekdays { .. }) {
            return Err(Problem::MissingNode);
        }
        let repeat = match self.0.child(id, "Repetition") {
            Some(id) => {
                let (interval, length) = (self.duration(id, "Interval")?, self.duration(id, "Duration")?.filter(|&length| length > 0));
                match interval {
                    // Eine Minute bis 31 Tage
                    Some(interval) if !(60..=31 * DAY).contains(&interval) || length.is_some_and(|length| length < interval) => return Err(Problem::InvalidValue),
                    Some(interval) => Some((interval, length)),
                    None if self.0.elements(id).next().is_some() => return Err(Problem::MissingNode),
                    None => None,
                }
            }
            None => None,
        };
        let delay = self.duration(id, "Delay")?.unwrap_or(0);
        let random = self.duration(id, "RandomDelay")?.unwrap_or(0);
        Ok(Trigger { when, enabled: self.truth(id, "Enabled", true)?, start, end: self.moment(id, "EndBoundary")?, delay, random, repeat })
    }
}

impl Task {
    pub fn read(text: &str) -> Found<Task> {
        Self::from_tree(&xml::parse(text, false).map_err(|_| Problem::Malformed)?)
    }
    pub fn from_tree(tree: &Tree) -> Found<Task> {
        let reader = Reader(tree);
        let root = tree.root().ok_or(Problem::Malformed)?;
        if tree.local(root) != "Task" {
            return Err(Problem::UnexpectedNode);
        }
        if tree.space(root, xml::split(tree.name(root)).0) != Some(SPACE) {
            return Err(Problem::Namespace);
        }
        reader.only(root, &["RegistrationInfo", "Triggers", "Principals", "Settings", "Data", "Actions"])?;
        if tree.children(root).iter().any(|&id| matches!(tree.kind(id), Kind::Text(_) | Kind::Data(_))) {
            return Err(Problem::UnexpectedNode);
        }
        let mut triggers = Vec::new();
        for id in tree.child(root, "Triggers").into_iter().flat_map(|id| tree.elements(id)) {
            triggers.push(reader.trigger(id)?);
        }
        let actions = tree.child(root, "Actions").ok_or(Problem::MissingNode)?;
        let mut commands = Vec::new();
        for id in tree.elements(actions) {
            if tree.local(id) != "Exec" {
                return Err(Problem::UnexpectedNode);
            }
            let path = reader.text(id, "Command").filter(|path| !path.is_empty()).ok_or(Problem::MissingNode)?;
            commands.push(Command { path, arguments: reader.text(id, "Arguments").unwrap_or_default(), folder: reader.text(id, "WorkingDirectory").unwrap_or_default() });
        }
        if commands.is_empty() {
            return Err(Problem::MissingNode);
        }
        if triggers.len() > MOST_TRIGGERS || commands.len() > MOST_ACTIONS {
            return Err(Problem::TooMany);
        }
        // Mehr als ein Konto gibt es auch bei Windows nicht. Sonst wäre unklar, welches zählt.
        let mut principals = tree.child(root, "Principals").into_iter().flat_map(|id| tree.elements(id));
        let principal = principals.next();
        if principals.next().is_some() || principal.is_some_and(|id| tree.local(id) != "Principal") {
            return Err(Problem::UnexpectedNode);
        }
        let who = |name| principal.and_then(|id| reader.text(id, name)).filter(|text| !text.is_empty());
        let highest = match who("RunLevel").as_deref() {
            None | Some("LeastPrivilege") => false,
            Some("HighestAvailable") => true,
            _ => return Err(Problem::InvalidValue),
        };
        let mut task = Task { triggers, commands, user: who("UserId"), group: who("GroupId"), highest, enabled: true, hidden: false, on_demand: true, catch_up: false,
            several: Several::IgnoreNew, limit: 3 * DAY, power: true, network: false, idle: false, patience: 3600, retry: None, description: String::new(), source: String::new() };
        if let Some(id) = tree.child(root, "RegistrationInfo") {
            (task.description, task.source) = (reader.text(id, "Description").unwrap_or_default(), reader.text(id, "Source").unwrap_or_default());
        }
        if let Some(id) = tree.child(root, "Settings") {
            reader.only(id, &["MultipleInstancesPolicy", "DisallowStartIfOnBatteries", "StopIfGoingOnBatteries", "AllowHardTerminate", "StartWhenAvailable",
                "RunOnlyIfNetworkAvailable", "NetworkSettings", "IdleSettings", "AllowStartOnDemand", "Enabled", "Hidden", "RunOnlyIfIdle", "WakeToRun", "Volatile",
                "DisallowStartOnRemoteAppSession", "UseUnifiedSchedulingEngine", "ExecutionTimeLimit", "DeleteExpiredTaskAfter", "Priority", "RestartOnFailure",
                "MaintenanceSettings"])?;
            task.enabled = reader.truth(id, "Enabled", true)?;
            task.hidden = reader.truth(id, "Hidden", false)?;
            task.on_demand = reader.truth(id, "AllowStartOnDemand", true)?;
            task.catch_up = reader.truth(id, "StartWhenAvailable", false)?;
            task.power = reader.truth(id, "DisallowStartIfOnBatteries", true)?;
            task.network = reader.truth(id, "RunOnlyIfNetworkAvailable", false)?;
            task.idle = reader.truth(id, "RunOnlyIfIdle", false)?;
            if let Some(id) = tree.child(id, "IdleSettings") {
                task.patience = reader.duration(id, "WaitTimeout")?.unwrap_or(task.patience);
            }
            if let Some(id) = tree.child(id, "RestartOnFailure") {
                let interval = reader.duration(id, "Interval")?.filter(|interval| (60..=31 * DAY).contains(interval)).ok_or(Problem::InvalidValue)?;
                task.retry = Some((reader.number(id, "Count", 255)?, interval));
            }
            task.limit = reader.duration(id, "ExecutionTimeLimit")?.unwrap_or(task.limit);
            task.several = match reader.text(id, "MultipleInstancesPolicy").as_deref() {
                None | Some("IgnoreNew") => Several::IgnoreNew,
                Some("Parallel") => Several::Parallel,
                Some("Queue") => Several::Queue,
                Some("StopExisting") => Several::StopExisting,
                _ => return Err(Problem::InvalidValue),
            };
        }
        Ok(task)
    }
    /// Der nächste Zeitpunkt nach `after`. Beides ist Zeit an der Wand, `here` der eigene Abstand zur Weltzeit.
    pub fn next(&self, after: i64, here: i64) -> Option<i64> {
        self.triggers.iter().filter_map(|trigger| trigger.next(after, here)).min()
    }
}

/// So weit wird gesucht. Ein fünfter Wochentag im Februar kommt nur alle 28 Jahre, um 2100 sogar alle 40.
const FAR: i64 = 41 * 366;
impl Trigger {
    fn on_day(&self, first: i64, day: i64) -> bool {
        let (year, month, of_month) = date(day);
        let last = month_length(year, month);
        match self.when {
            When::Once => day == first,
            When::Daily { every } => (day - first) % every == 0,
            // Wochen zählen ab dem Sonntag vor dem Beginn.
            When::Weekly { every, days } => days >> weekday(day) & 1 == 1 && ((day - (first - weekday(first))) / 7) % every == 0,
            When::Monthly { days, months } => months >> month & 1 == 1 && (days >> of_month & 1 == 1 || days & 1 == 1 && of_month == last),
            When::Weekdays { weeks, days, months } => months >> month & 1 == 1 && days >> weekday(day) & 1 == 1
                && ((of_month - 1) / 7 < 4 && weeks >> ((of_month - 1) / 7 + 1) & 1 == 1 || weeks & 1 == 1 && of_month + 7 > last),
            _ => false,
        }
    }
    pub fn next(&self, after: i64, here: i64) -> Option<i64> {
        let start = self.start.filter(|_| self.enabled)?.local(here);
        let (first, clock) = (start.div_euclid(DAY), start.rem_euclid(DAY));
        let today = after.div_euclid(DAY);
        let at = |day: i64| Some(day * DAY + clock).filter(|_| day >= first && self.on_day(first, day));
        let fresh = (today.max(first)..=today.max(first) + FAR).filter_map(at).find(|&time| time > after);
        // Läuft noch eine Wiederholung vom letzten Mal?
        let again = self.repeat.and_then(|(interval, length)| {
            let last = (first.max(today - FAR)..=today).rev().filter_map(at).find(|&time| time <= after)?;
            let next = last + ((after - last) / interval + 1) * interval;
            (length.is_none_or(|length| next < last + length)).then_some(next)
        });
        let next = fresh.into_iter().chain(again).min()?;
        self.end.is_none_or(|end| next <= end.local(here)).then_some(next)
    }
}

#[cfg(test)]
mod test;
