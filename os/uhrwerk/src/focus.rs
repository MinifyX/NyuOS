// SPDX-License-Identifier: GPL-2.0-or-later
//! Fokus: arbeiten, kurz Pause, und nach ein paar Runden eine lange. Dazu die Aufgaben und wie lange es jeden Tag war.
use crate::{clean, DAY, MINUTE, SECOND};
use alloc::{format, string::String, vec::Vec};

/// So lang kann eine Runde sein, in Minuten.
pub const LENGTHS: [u16; 3] = [25, 50, 90];
pub const MOST_TASKS: usize = 4;
/// Kleinster und größter Wert für Runden, kurze und lange Pause
pub const LIMITS: [(u8, u8); 3] = [(2, 8), (1, 20), (5, 60)];
const WEEK: u64 = 7;
/// War so lange niemand da, der weiterzählt, war der PC aus. Dann geht es nicht von selbst weiter.
const LATE: u64 = MINUTE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Task {
    pub name: String,
    pub done: bool,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Focus {
    /// Minuten einer Runde
    pub length: u16,
    pub rounds: u8,
    /// Kurze und lange Pause, in Minuten
    pub breaks: [u8; 2],
    /// Pause und nächste Runde fangen allein an.
    pub goes_on: bool,
    /// Solange gearbeitet wird: „Nicht stören“ ist an, und alles außer dem Fenster vorn ist dunkler.
    pub quiet: bool,
    pub calm: bool,
    /// Was unter „Wohlbefinden“ eine Grenze hat und Seiten zum Scrollen rücken in der Runde gleich zur Seite.
    pub shut: bool,
    /// Ab 0
    pub round: u8,
    pub pause: bool,
    /// Läuft seit und bis, in Millisekunden
    pub run: Option<(u64, u64)>,
    held: u64,
    pub tasks: Vec<Task>,
    /// Tag seit 1601 und wie lange gearbeitet wurde
    days: Vec<(u64, u64)>,
}
impl Focus {
    pub const NEW: Self = Focus { length: 25, rounds: 4, breaks: [5, 15], goes_on: true, quiet: true, calm: false, shut: false, round: 0, pause: false, run: None, held: 25 * MINUTE,
        tasks: Vec::new(), days: Vec::new() };
    pub fn is_running(&self) -> bool {
        self.run.is_some()
    }
    /// Wird gerade gearbeitet?
    pub fn works(&self) -> bool {
        self.is_running() && !self.pause
    }
    pub fn is_last(&self) -> bool {
        self.round + 1 >= self.rounds
    }
    pub fn total(&self) -> u64 {
        MINUTE * if self.pause { self.breaks[usize::from(self.is_last())].into() } else { u64::from(self.length) }
    }
    pub fn left(&self, now: u64) -> u64 {
        self.run.map_or(self.held, |(_, end)| end.saturating_sub(now))
    }
    /// Was als Nächstes zu tun ist
    pub fn task(&self) -> Option<&Task> {
        self.tasks.iter().find(|task| !task.done)
    }
    /// Hält an und schreibt auf, was bis hierhin gearbeitet wurde.
    fn hold(&mut self, now: u64, wall: u64) {
        let Some((since, end)) = self.run.take() else { return };
        self.held = end.saturating_sub(now);
        if !self.pause {
            self.add(now.min(end).saturating_sub(since), wall / DAY);
        }
    }
    fn add(&mut self, time: u64, day: u64) {
        self.days.retain(|own| own.0 <= day && own.0 + WEEK > day);
        match self.days.iter_mut().find(|own| own.0 == day) {
            Some(own) => own.1 += time,
            None if time > 0 => self.days.push((day, time)),
            None => {}
        }
    }
    fn go(&mut self, now: u64) {
        self.run = Some((now, now + self.held));
    }
    fn toggle(&mut self, now: u64, wall: u64) {
        if self.is_running() { self.hold(now, wall) } else { self.go(now) }
    }
    /// Diese Runde oder Pause noch einmal
    fn restart(&mut self, now: u64, wall: u64) {
        let runs = self.is_running();
        self.hold(now, wall);
        self.held = self.total();
        if runs {
            self.go(now);
        }
    }
    /// Nach jeder Runde kommt die Pause, nach der letzten die lange. Danach ist Schluss, sonst liefe es die ganze Nacht.
    fn turn(&mut self, now: u64, wall: u64) {
        self.hold(now, wall);
        let over = self.pause && self.is_last();
        if self.pause {
            self.round = if over { 0 } else { self.round + 1 };
        }
        self.pause = !self.pause;
        self.held = self.total();
        if self.goes_on && !over {
            self.go(now);
        }
    }
    /// `true`, wenn gerade etwas zu Ende ging
    pub fn tick(&mut self, now: u64, wall: u64) -> bool {
        let Some((_, end)) = self.run.filter(|run| run.1 <= now) else { return false };
        self.turn(end, wall);
        if now > end + LATE {
            // Niemand hat hier gearbeitet.
            (self.run, self.held) = (None, self.total());
        } else if let Some((since, end)) = &mut self.run {
            // Eine Pause ist nicht kürzer, weil jemand eine Sekunde später nachsah.
            (*since, *end) = (now, *end + (now - *since));
        }
        true
    }
    /// Der PC war aus. Dann beginnt die Runde von vorn, und niemand muss raten, wie viel davon gearbeitet war.
    pub fn wake(&mut self) {
        if self.run.take().is_some() {
            self.held = self.total();
        }
    }
    /// So lange wurde an den letzten sieben Tagen gearbeitet, heute zuletzt.
    pub fn week(&self, now: u64, wall: u64) -> [u64; 7] {
        let today = wall / DAY;
        let mut week = [0; 7];
        for &(day, time) in &self.days {
            if let Some(gone) = today.checked_sub(day).filter(|&gone| gone < WEEK) {
                week[6 - gone as usize] += time;
            }
        }
        if let Some((since, end)) = self.run.filter(|_| !self.pause) {
            week[6] += now.min(end).saturating_sub(since);
        }
        week
    }
    pub(crate) fn shift(&mut self, by: i64) {
        if let Some((since, end)) = &mut self.run {
            (*since, *end) = (since.saturating_add_signed(by), end.saturating_add_signed(by));
        }
    }
    /// Siehe `Clock::obey`. Das erste Wort ist immer „fokus“.
    pub(crate) fn obey(&mut self, parts: &[&str], now: u64, wall: u64) -> Option<()> {
        let number = |at: usize| parts.get(at)?.parse::<u64>().ok();
        match (*parts.get(1)?, parts.len()) {
            ("weiter", 2) => self.toggle(now, wall),
            ("neu", 2) => self.restart(now, wall),
            ("nächste", 2) => self.turn(now, wall),
            ("länge", 3) => {
                let length = LENGTHS.into_iter().find(|&length| Some(u64::from(length)) == number(2))?;
                self.length = length;
                if !self.pause {
                    self.restart(now, wall);
                }
            }
            ("einstellung", 6) => {
                let mut values = [0; 3];
                for (at, (value, (least, most))) in values.iter_mut().zip(LIMITS).enumerate() {
                    *value = number(at + 2).filter(|&own| (u64::from(least)..=most.into()).contains(&own))? as u8;
                }
                let old = self.total();
                self.set_bits(number(5)?);
                (self.rounds, self.breaks) = (values[0], [values[1], values[2]]);
                self.round = self.round.min(self.rounds - 1);
                // Was noch gar nicht angefangen hat, richtet sich gleich danach.
                if !self.is_running() && self.held == old {
                    self.held = self.total();
                }
            }
            ("aufgabe", 3) => {
                let name = clean(parts[2]);
                if name.is_empty() || self.tasks.len() >= MOST_TASKS {
                    return None;
                }
                self.tasks.push(Task { name, done: false });
            }
            ("erledigt", 3) => {
                let task = self.tasks.get_mut(number(2)? as usize)?;
                task.done = !task.done;
            }
            ("weg", 3) => {
                let at = number(2).filter(|&at| at < self.tasks.len() as u64)?;
                self.tasks.remove(at as usize);
            }
            _ => return None,
        }
        Some(())
    }
    pub fn bits(&self) -> u64 {
        u64::from(self.goes_on) | u64::from(self.quiet) << 1 | u64::from(self.calm) << 2 | u64::from(self.shut) << 3
    }
    fn set_bits(&mut self, bits: u64) {
        (self.goes_on, self.quiet, self.calm, self.shut) = (bits & 1 != 0, bits & 2 != 0, bits & 4 != 0, bits & 8 != 0);
    }
    pub(crate) fn write(&self) -> String {
        if *self == Self::NEW {
            return String::new();
        }
        let (since, end) = self.run.unwrap_or((0, 0));
        let mut text = format!("F\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{since}\t{end}\n", self.length, self.rounds, self.breaks[0], self.breaks[1], self.bits(), self.round, u8::from(self.pause), self.held);
        self.tasks.iter().for_each(|task| text += &format!("A\t{}\t{}\n", u8::from(task.done), task.name));
        self.days.iter().for_each(|(day, time)| text += &format!("D\t{day}\t{time}\n"));
        text
    }
    /// Eine Zeile davon ohne ihren Buchstaben
    pub(crate) fn read_line(&mut self, kind: &str, parts: &[&str]) -> Option<()> {
        let number = |at: usize| parts.get(at)?.parse::<u64>().ok();
        match kind {
            "F" => {
                let mut new = Focus { tasks: core::mem::take(&mut self.tasks), days: core::mem::take(&mut self.days), ..Self::NEW };
                new.length = LENGTHS.into_iter().find(|&length| Some(u64::from(length)) == number(0)).unwrap_or(25);
                let part = |at: usize| number(at + 1).unwrap_or(0).clamp(LIMITS[at].0.into(), LIMITS[at].1.into()) as u8;
                (new.rounds, new.breaks) = (part(0), [part(1), part(2)]);
                new.set_bits(number(4).unwrap_or(3));
                (new.round, new.pause) = (number(5).unwrap_or(0).min(u64::from(new.rounds) - 1) as u8, number(6) == Some(1));
                let total = new.total();
                new.held = number(7).filter(|&held| held <= total).unwrap_or(total);
                new.run = number(8).zip(number(9)).filter(|&(since, end)| end > since && end - since <= total);
                *self = new;
            }
            "A" if self.tasks.len() < MOST_TASKS => self.tasks.push(Task { name: clean(parts.get(1)?), done: number(0)? == 1 }),
            // Mehr als ein Tag passt nicht in einen Tag.
            "D" if self.days.len() < WEEK as usize => self.days.push((number(0)?, number(1).filter(|&time| time <= DAY * SECOND)?)),
            _ => {}
        }
        Some(())
    }
}
