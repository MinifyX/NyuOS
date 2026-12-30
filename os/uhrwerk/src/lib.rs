// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Werk hinter der „Uhr“: Timer, Wecker und Stoppuhr, was davon wann klingelt, und die Datei, in der es steht.
//!
//! Kennt weder Kernel noch Uhr noch Ton, die Zeit kommt immer von außen. So rechnen das Programm „Uhr“, die Pille, der Sperrbildschirm und
//! die Suche mit demselben, unter NyuOS und unter Windows, und die Tests laufen auf jedem Rechner.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod focus;
pub mod sheet;
#[cfg(test)]
mod tests;
pub mod care;
pub mod times;
pub mod towns;
pub mod words;

use alloc::{format, string::String, vec::Vec};

pub const SECOND: u64 = 1000;
pub const MINUTE: u64 = 60 * SECOND;
pub const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 86_400;
/// Länger läuft kein Timer, und mehr gibt es nicht auf einmal.
pub const LONGEST: u64 = 100 * HOUR - SECOND;
pub const MOST: usize = 50;
const LONGEST_NAME: usize = 60;
/// So lange nach seiner Zeit klingelt ein Wecker noch, wenn der PC gerade nicht aufgepasst hat, in Sekunden.
const LATE: u64 = 3600;
const HEAD: &str = "NyuOS Uhr 1";

/// Vorlagen: Name und Dauer. Nur, was man am PC braucht.
pub const PRESETS: [(&str, u64); 8] = [("Pizza", 12 * MINUTE), ("Tee", 4 * MINUTE), ("Nudeln", 10 * MINUTE), ("Wäsche", 90 * MINUTE), ("Pause", 15 * MINUTE), ("Nickerchen", 20 * MINUTE),
    ("Besprechung", 30 * MINUTE), ("Stream", 5 * MINUTE)];

/// Zeiten sind Millisekunden, solange nichts anderes dabeisteht. Woher sie zählen, ist gleich.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Run {
    /// Bis dahin
    Until(u64),
    /// Angehalten, so viel ist noch übrig.
    Held(u64),
    /// Seitdem um, und niemand hat ihn abgehakt.
    Over(u64),
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Timer {
    pub id: u32,
    pub name: String,
    pub total: u64,
    pub run: Run,
}
impl Timer {
    pub fn left(&self, now: u64) -> u64 {
        match self.run {
            Run::Until(end) => end.saturating_sub(now),
            Run::Held(left) => left,
            Run::Over(_) => 0,
        }
    }
    pub fn is_running(&self) -> bool {
        matches!(self.run, Run::Until(_))
    }
    pub fn is_over(&self) -> bool {
        matches!(self.run, Run::Over(_))
    }
    /// Anhalten oder weiterlaufen lassen
    pub fn toggle(&mut self, now: u64) {
        self.run = match self.run {
            Run::Until(_) => Run::Held(self.left(now)),
            Run::Held(left) => Run::Until(now + left),
            over => over,
        };
    }
    /// Verlängert ihn. War er schon um, läuft er damit neu los.
    pub fn extend(&mut self, by: u64, now: u64) {
        let left = (self.left(now) + by).min(LONGEST);
        self.total = if self.is_over() { left } else { self.total.max(left) };
        self.run = if let Run::Held(_) = self.run { Run::Held(left) } else { Run::Until(now + left) };
    }
    pub fn restart(&mut self, now: u64) {
        self.run = Run::Until(now + self.total);
    }
}

/// Ein Wecker richtet sich nach der Uhr an der Wand. Deren Zeit sind Sekunden seit dem 1.1.1601, einem Montag, in Ortszeit.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Alarm {
    pub id: u32,
    pub name: String,
    /// Minuten seit Mitternacht
    pub minute: u16,
    /// Bit 0 ist Montag. Ohne Tag klingelt er einmal und ist dann aus.
    pub days: u8,
    pub on: bool,
    /// Name eines Weckertons oder ein Pfad, leer ist der übliche.
    pub sound: String,
    /// Klingelt gerade, seit
    pub rings: Option<u64>,
    /// Schlummert bis dahin.
    pub again: Option<u64>,
    /// Für diese Zeit hat er schon geklingelt. Wird die Uhr auf Winterzeit gestellt, kommt sie ein zweites Mal.
    rang: u64,
}
impl Alarm {
    /// Wann er nach `wall` das nächste Mal klingelt, auch wenn er aus ist
    pub fn next(&self, wall: u64) -> u64 {
        let today = wall / DAY;
        (today..).map(|day| (day, day * DAY + u64::from(self.minute) * 60)).find(|&(day, at)| at > wall && (self.days & 127 == 0 || self.days >> (day % 7) & 1 != 0)).map_or(u64::MAX, |found| found.1)
    }
    /// Dasselbe mit Schlummern, und nichts, wenn er aus ist
    pub fn wakes(&self, wall: u64) -> Option<u64> {
        self.again.or_else(|| (self.on && self.rings.is_none()).then(|| self.next(wall)))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stopwatch {
    /// Läuft seit, und was davor schon war
    pub since: Option<u64>,
    pub before: u64,
    /// Länge jeder fertigen Runde
    pub laps: Vec<u64>,
}
impl Stopwatch {
    pub const NEW: Self = Stopwatch { since: None, before: 0, laps: Vec::new() };
    pub fn time(&self, now: u64) -> u64 {
        self.before + self.since.map_or(0, |since| now.saturating_sub(since))
    }
    /// Die Runde, die gerade läuft
    pub fn lap(&self, now: u64) -> u64 {
        self.time(now).saturating_sub(self.laps.iter().sum())
    }
    pub fn toggle(&mut self, now: u64) {
        (self.before, self.since) = (self.time(now), if self.since.is_some() { None } else { Some(now) });
    }
    pub fn round(&mut self, now: u64) {
        let lap = self.lap(now);
        if lap > 0 && self.laps.len() < 1000 {
            self.laps.push(lap);
        }
    }
    /// Die schnellste und die langsamste Runde, wenn es etwas zu vergleichen gibt
    pub fn best(&self) -> Option<(usize, usize)> {
        let by = |at: &usize| self.laps[*at];
        let all = 0..self.laps.len();
        Some((all.clone().min_by_key(by)?, all.max_by_key(by)?)).filter(|(best, worst)| by(best) != by(worst))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Options {
    /// Der Ring läuft bunt, wenn ein Timer um ist.
    pub rainbow: bool,
    /// In Minuten
    pub snooze: u8,
    pub grows: bool,
    pub brightens: bool,
    /// Wecker klingeln auch bei „Nicht stören“.
    pub despite_quiet: bool,
    pub on_lock: bool,
    pub in_bar: bool,
}
impl Options {
    pub const FIRST: Self = Options { rainbow: true, snooze: 10, grows: true, brightens: true, despite_quiet: true, on_lock: true, in_bar: true };
    /// Die Schalter als Bits, in der Reihenfolge, in der sie oben stehen
    pub fn bits(&self) -> u32 {
        [self.rainbow, self.grows, self.brightens, self.despite_quiet, self.on_lock, self.in_bar].iter().enumerate().fold(0, |all, (at, &on)| all | u32::from(on) << at)
    }
    pub fn read(bits: u64, snooze: u64) -> Self {
        let on = |at: u32| bits >> at & 1 != 0;
        Options { rainbow: on(0), snooze: snooze.clamp(1, 60) as u8, grows: on(1), brightens: on(2), despite_quiet: on(3), on_lock: on(4), in_bar: on(5) }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ring {
    Timer(u32),
    Alarm(u32),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clock {
    pub timers: Vec<Timer>,
    pub alarms: Vec<Alarm>,
    pub watch: Stopwatch,
    pub focus: focus::Focus,
    /// Was die Zeiterfassung zählen darf. Die Zeiten selbst stehen je Tag in einer eigenen Datei.
    pub times: times::Rules,
    pub care: care::Care,
    pub options: Options,
    /// Bis hierhin sind die Wecker geprüft. 0: noch nie
    seen: u64,
    last: u32,
}
/// Ein Name bleibt in seiner Zeile und in der Datei in seinem Feld.
fn clean(name: &str) -> String {
    let name: String = name.chars().map(|c| if c.is_control() { ' ' } else { c }).take(LONGEST_NAME).collect();
    name.trim().into()
}
impl Clock {
    pub const NEW: Self = Clock { timers: Vec::new(), alarms: Vec::new(), watch: Stopwatch::NEW, focus: focus::Focus::NEW, times: times::Rules::NEW, care: care::Care::NEW, options: Options::FIRST, seen: 0, last: 0 };
    fn fresh(&mut self) -> u32 {
        let taken = |id: u32| id == 0 || self.timers.iter().any(|timer| timer.id == id) || self.alarms.iter().any(|alarm| alarm.id == id);
        let mut id = self.last.wrapping_add(1);
        while taken(id) {
            id = id.wrapping_add(1);
        }
        self.last = id;
        id
    }
    /// Startet einen Timer. `None`: zu kurz, zu lang oder zu viele
    pub fn start(&mut self, name: &str, total: u64, now: u64) -> Option<u32> {
        if !(SECOND..=LONGEST).contains(&total) || self.timers.len() >= MOST {
            return None;
        }
        let (id, name) = (self.fresh(), clean(name));
        self.timers.push(Timer { id, name: if name.is_empty() { "Timer".into() } else { name }, total, run: Run::Until(now + total) });
        Some(id)
    }
    pub fn timer(&mut self, id: u32) -> Option<&mut Timer> {
        self.timers.iter_mut().find(|timer| timer.id == id)
    }
    pub fn alarm(&mut self, id: u32) -> Option<&mut Alarm> {
        self.alarms.iter_mut().find(|alarm| alarm.id == id)
    }
    /// Legt einen Wecker an oder ändert den mit derselben Kennung. Er ist damit an.
    pub fn set_alarm(&mut self, mut alarm: Alarm) -> Option<u32> {
        (alarm.name, alarm.sound) = (clean(&alarm.name), alarm.sound.chars().filter(|c| !c.is_control()).collect());
        (alarm.minute, alarm.on, alarm.rings, alarm.again, alarm.rang) = (alarm.minute.min(1439), true, None, None, 0);
        if let Some(old) = self.alarm(alarm.id) {
            let id = alarm.id;
            *old = alarm;
            return Some(id);
        }
        if self.alarms.len() >= MOST {
            return None;
        }
        alarm.id = self.fresh();
        self.alarms.push(alarm);
        Some(self.last)
    }
    pub fn remove(&mut self, id: u32) {
        self.timers.retain(|timer| timer.id != id);
        self.alarms.retain(|alarm| alarm.id != id);
    }
    /// Der Timer, der als Nächstes um ist. Fertige gehen vor, angehaltene kommen zuletzt.
    pub fn first(&self, now: u64) -> Option<&Timer> {
        self.timers.iter().min_by_key(|timer| match timer.run {
            Run::Over(since) => (0, since),
            Run::Until(end) => (1, end),
            Run::Held(_) => (2, timer.left(now)),
        })
    }
    /// Der Wecker, der als Nächstes klingelt, und wann
    pub fn next_alarm(&self, wall: u64) -> Option<(&Alarm, u64)> {
        self.alarms.iter().filter_map(|alarm| Some((alarm, alarm.wakes(wall)?))).min_by_key(|found| found.1)
    }
    /// Was seit dem letzten Mal losgeht. Es reicht, das einmal je Sekunde zu fragen.
    pub fn tick(&mut self, now: u64, wall: u64) -> Vec<Ring> {
        let mut rings = Vec::new();
        for timer in &mut self.timers {
            if let Run::Until(end) = timer.run {
                if end <= now {
                    timer.run = Run::Over(end);
                    rings.push(Ring::Timer(timer.id));
                }
            }
        }
        // Wurde die Uhr verstellt oder war der PC lange aus, zählt nur, was gerade erst gewesen wäre.
        let from = if self.seen == 0 || self.seen > wall { wall } else { self.seen.max(wall.saturating_sub(LATE)) };
        self.seen = wall;
        for alarm in &mut self.alarms {
            if alarm.again.is_some_and(|again| again <= wall || again > wall + DAY) {
                alarm.again = None;
            } else {
                let at = alarm.next(from);
                if !alarm.on || at > wall || at == alarm.rang || alarm.rings.is_some() {
                    continue;
                }
                alarm.rang = at;
                alarm.on = alarm.days & 127 != 0;
            }
            alarm.rings = Some(wall);
            rings.push(Ring::Alarm(alarm.id));
        }
        rings
    }
    /// Der Wecker gibt für eine Weile Ruhe.
    pub fn snooze(&mut self, id: u32, wall: u64) {
        let minutes = u64::from(self.options.snooze);
        if let Some(alarm) = self.alarm(id).filter(|alarm| alarm.rings.is_some()) {
            (alarm.rings, alarm.again) = (None, Some(wall + minutes * 60));
        }
    }
    /// Aus: ein Timer ist damit weg, ein Wecker klingelt erst an seinem nächsten Tag wieder.
    pub fn stop(&mut self, id: u32) {
        self.timers.retain(|timer| timer.id != id);
        if let Some(alarm) = self.alarm(id) {
            (alarm.rings, alarm.again) = (None, None);
        }
    }
    /// Die Uhr, nach der die Timer laufen, wurde um so viel verstellt.
    pub fn shift(&mut self, by: i64) {
        let moved = |time: &mut u64| *time = time.saturating_add_signed(by);
        for timer in &mut self.timers {
            if let Run::Until(time) | Run::Over(time) = &mut timer.run {
                moved(time);
            }
        }
        self.focus.shift(by);
        // Lief die Stoppuhr schon vor dem Einschalten, liegt ihr Anfang vor der Null der neuen Uhr. Das Stück davor zählt trotzdem.
        if let Some(since) = &mut self.watch.since {
            self.watch.before += by.min(0).unsigned_abs().saturating_sub(*since);
            moved(since);
        }
    }

    /// Führt aus, was das Programm „Uhr“ schickt: ein Wort und dahinter mit Tabulatoren, was es dazu braucht. So passt alles, was es kann,
    /// durch einen einzigen Aufruf. Liefert die Kennung, um die es ging, sonst 0. `None`: So geht das nicht, und nichts ist anders.
    pub fn obey(&mut self, order: &str, now: u64, wall: u64) -> Option<u32> {
        let parts: Vec<&str> = order.split('\t').collect();
        let number = |at: usize| parts.get(at)?.parse::<u64>().ok();
        let id = || u32::try_from(number(1)?).ok();
        let word = *parts.first()?;
        match (word, parts.len()) {
            ("start", 3) => return self.start(parts[2], number(1)?, now),
            ("weiter", 2) => self.timer(id()?)?.toggle(now),
            ("länger", 3) => self.timer(id()?)?.extend(number(2).filter(|&by| by <= LONGEST)?, now),
            ("neu", 2) => self.timer(id()?)?.restart(now),
            ("wecker", 6) => {
                let (minute, days) = (number(2).filter(|&minute| minute < 1440)?, number(3).filter(|&days| days < 128)?);
                return self.set_alarm(Alarm { id: id()?, minute: minute as u16, days: days as u8, sound: parts[4].into(), name: parts[5].into(), ..Alarm::default() });
            }
            ("an" | "aus", 2) => {
                let alarm = self.alarm(id()?)?;
                (alarm.on, alarm.rings, alarm.again) = (word == "an", None, None);
            }
            ("schlummern", 2) => {
                self.alarm(id()?)?.rings?;
                self.snooze(id()?, wall);
            }
            ("fertig", 2) => self.stop(id()?),
            ("weg", 2) => self.remove(id()?),
            ("stoppuhr", 1) => self.watch.toggle(now),
            ("runde", 1) => self.watch.round(now),
            ("null", 1) => self.watch = Stopwatch::NEW,
            // Hier steht hinter dem Wort keine Kennung.
            ("fokus", _) => return self.focus.obey(&parts, now, wall).map(|_| 0),
            ("zeiten", _) => return self.times.obey(&parts[1..]).map(|_| 0),
            ("wohl", _) => return self.care.obey(&parts[1..]).map(|_| 0),
            ("einstellung", 3) => self.options = Options::read(number(1)?, number(2)?),
            _ => return None,
        }
        Some(id().unwrap_or(0))
    }

    pub fn write(&self) -> String {
        let watch = &self.watch;
        let mut text = format!("{HEAD}\nO\t{}\t{}\n", self.options.bits(), self.options.snooze);
        for timer in &self.timers {
            let (kind, time) = match timer.run {
                Run::Until(time) => ('l', time),
                Run::Held(time) => ('h', time),
                Run::Over(time) => ('f', time),
            };
            text += &format!("T\t{}\t{}\t{kind}\t{time}\t{}\n", timer.id, timer.total, timer.name);
        }
        for alarm in &self.alarms {
            text += &format!("W\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n", alarm.id, alarm.minute, alarm.days, u8::from(alarm.on), alarm.again.unwrap_or(0), alarm.rang, alarm.sound, alarm.name);
        }
        if *watch != Stopwatch::NEW {
            text += &format!("S\t{}\t{}", watch.since.map_or("-".into(), |since| format!("{since}")), watch.before);
            watch.laps.iter().for_each(|lap| text += &format!("\t{lap}"));
            text.push('\n');
        }
        text + &self.focus.write() + &self.times.write() + &self.care.write()
    }
    /// Was nicht passt, wird übergangen. Eine kaputte Datei darf niemanden um seine übrigen Wecker bringen.
    pub fn read(text: &str) -> Self {
        let mut clock = Clock::NEW;
        let mut lines = text.lines();
        if lines.next() != Some(HEAD) {
            return clock;
        }
        for line in lines {
            let _ = clock.read_line(line);
        }
        clock
    }
    fn read_line(&mut self, line: &str) -> Option<()> {
        let mut parts = line.split('\t');
        let kind = parts.next()?;
        let mut number = || parts.next()?.parse::<u64>().ok();
        match kind {
            "O" => self.options = Options::read(number()?, number()?),
            "T" if self.timers.len() < MOST => {
                let (id, total, kind) = (u32::try_from(number()?).ok()?, number()?, parts.next()?);
                let time = parts.next()?.parse().ok()?;
                let run = match kind {
                    "l" => Run::Until(time),
                    "h" if time <= LONGEST => Run::Held(time),
                    "f" => Run::Over(time),
                    _ => return None,
                };
                let name = clean(parts.next()?);
                if self.is_free(id) && (SECOND..=LONGEST).contains(&total) {
                    self.timers.push(Timer { id, name, total, run });
                }
            }
            "W" if self.alarms.len() < MOST => {
                let (id, minute, days, on, again, rang) = (u32::try_from(number()?).ok()?, number()?, number()?, number()? == 1, number()?, number()?);
                let (sound, name) = (parts.next()?.into(), clean(parts.next()?));
                if self.is_free(id) && minute < 1440 && days < 128 {
                    self.alarms.push(Alarm { id, name, minute: minute as u16, days: days as u8, on, sound, rings: None, again: (again != 0).then_some(again), rang });
                }
            }
            "S" => {
                let since = parts.next()?;
                let since = if since == "-" { None } else { Some(since.parse().ok()?) };
                let before = parts.next()?.parse().ok()?;
                // Eine Runde ist kürzer als ein Jahr. So kann auch die Summe nicht überlaufen.
                let laps = parts.map(|lap| lap.parse().ok().filter(|&lap: &u64| lap < 400 * DAY * SECOND)).take(1000).collect::<Option<_>>()?;
                self.watch = Stopwatch { since, before, laps };
            }
            "F" | "A" | "D" => self.focus.read_line(kind, &parts.collect::<Vec<_>>())?,
            _ if kind.starts_with('G') => self.care.read_line(kind, &parts.collect::<Vec<_>>())?,
            _ if kind.starts_with('Z') => self.times.read_line(kind, &parts.collect::<Vec<_>>())?,
            _ => {}
        }
        Some(())
    }
    fn is_free(&self, id: u32) -> bool {
        id != 0 && self.timers.iter().all(|timer| timer.id != id) && self.alarms.iter().all(|alarm| alarm.id != id)
    }
}

/// Restzeit: „9:41“, ab einer Stunde „1:09:41“. Aufgerundet, damit „0:00“ erst dasteht, wenn wirklich nichts mehr übrig ist.
pub fn left_text(left: u64) -> String {
    let seconds = left.div_ceil(SECOND);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02}") } else { format!("{minutes}:{seconds:02}") }
}
/// Stoppuhr: „01:41,48“, ab einer Stunde mit den Stunden davor
pub fn watch_text(time: u64) -> String {
    let (seconds, part) = (time / SECOND, time % SECOND / 10);
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{seconds:02},{part:02}") } else { format!("{minutes:02}:{seconds:02},{part:02}") }
}
/// Dauer in Worten: „12 Min.“, „1 Std. 30 Min.“, „45 Sek.“
pub fn long_text(total: u64) -> String {
    let seconds = total / SECOND;
    let parts = [(seconds / 3600, "Std."), (seconds / 60 % 60, "Min."), (seconds % 60, "Sek.")];
    let parts: Vec<String> = parts.iter().filter(|part| part.0 > 0).map(|(count, unit)| format!("{count} {unit}")).collect();
    parts.join(" ")
}
