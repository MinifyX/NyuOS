// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie andere Länder Datum, Uhrzeit, Zahlen und Geld schreiben. Die Angaben stehen in `laender/laender.txt`, eine Zeile je Sprache.
use crate::language;
use alloc::{borrow::Cow, format, string::String};

/// Felder einer Zeile, in der Reihenfolge von `erzeugen.mjs`
#[derive(Clone, Copy)]
pub enum Field {
    Name,
    Language,
    Land,
    Money,
    Sign,
    Point,
    Between,
    Groups,
    MoneyPoint,
    MoneyBetween,
    Cents,
    Positive,
    Negative,
    List,
    DateBetween,
    TimeBetween,
    ShortDate,
    LongDate,
    Month,
    Day,
    ShortTime,
    LongTime,
    Morning,
    Evening,
    Inches,
    FirstDay,
    FirstWeek,
    Days,
    ShortDays,
    Months,
    ShortMonths,
    /// So heißen sie hinter einem Tag, „5 марта“.
    MonthsOfDay,
    LanguageEnglish,
    LandEnglish,
    LanguageOwn,
    LandOwn,
    MoneyEnglish,
    MoneyOwn,
    Files,
}
use Field::*;
static LANDS: &str = include_str!("../laender/laender.txt");
/// Für Dateien und Protokolle, die überall gleich aussehen sollen
static INVARIANT: &str = "\tivl\tIVL\tXDR\t¤\t.\t,\t3;0\t.\t,\t2\t0\t0\t,\t/\t:\tMM/dd/yyyy\tdddd, dd MMMM yyyy\tyyyy MMMM\tMMMM dd\tHH:mm\tHH:mm:ss\tAM\tPM\t0\t6\t0\t\
    Monday|Tuesday|Wednesday|Thursday|Friday|Saturday|Sunday\tMon|Tue|Wed|Thu|Fri|Sat|Sun\t\
    January|February|March|April|May|June|July|August|September|October|November|December\tJan|Feb|Mar|Apr|May|Jun|Jul|Aug|Sep|Oct|Nov|Dec\t\
    January|February|March|April|May|June|July|August|September|October|November|December\t\
    Invariant Language\tInvariant Country\tInvariant Language\tInvariant Country\tInternational Monetary Fund\tInternational Monetary Fund\tIVL";

/// Eine Sprache mit Land. Ab Werk die des Benutzers, dann gelten auch seine Einstellungen.
#[derive(Clone, Copy)]
pub struct Land {
    line: &'static str,
    pub id: u32,
    pub is_own: bool,
}
impl Land {
    fn named(name: &str, id: u32) -> Option<Self> {
        if name.is_empty() {
            return Some(Land { line: INVARIANT, id: 0x7f, is_own: false });
        }
        let line = LANDS.lines().find(|line| line.split('\t').next().is_some_and(|own| own.eq_ignore_ascii_case(name)))?;
        Some(Land { line, id, is_own: id == 0x407 })
    }
    pub fn own() -> Self {
        Self::named("de-DE", 0x407).unwrap_or(Land { line: INVARIANT, id: 0x7f, is_own: false })
    }
    /// `None`: Diese Nummer gibt es nicht.
    pub fn of(id: u32) -> Option<Self> {
        match id {
            0 | 0x400 | 0x800 | 0xc00 | 0x1000 => Some(Self::own()),
            _ => language::known(id).and_then(|(id, name)| Self::named(name, id)),
        }
    }
    /// Nichts heißt: die des Benutzers. Von Sprachen, die hier fehlen, gilt die allgemeine Form.
    pub unsafe fn with_name(name: *const u16) -> Option<Self> {
        if name.is_null() {
            return Some(Self::own());
        }
        language::named(name).and_then(|(id, name)| Self::named(name, id))
    }
    pub fn get(&self, field: Field) -> &'static str {
        self.line.split('\t').nth(field as usize).unwrap_or("")
    }
    /// Eintrag einer Liste
    pub fn one(&self, field: Field, at: usize) -> &'static str {
        self.get(field).split('|').nth(at).unwrap_or("")
    }
    pub fn number(&self, field: Field) -> u32 {
        self.get(field).parse().unwrap_or(0)
    }
    /// Von rechts nach links geschrieben?
    fn is_leftward(&self) -> bool {
        ["ar", "he", "ur", "fa"].iter().any(|start| self.get(Name).starts_with(start))
    }
    /// Antwort auf `GetLocaleInfo`, ohne was der Benutzer eingestellt hat
    pub fn information(&self, kind: u32) -> Option<Cow<'static, str>> {
        let yes = |on: bool| if on { "1" } else { "0" };
        let (date, long, time) = (self.get(ShortDate), self.get(LongDate), self.get(LongTime));
        // Was zuerst kommt: Monat, Tag oder Jahr
        let order = |picture: &str| match without_words(picture).replace("dddd", "").chars().find(|c| matches!(c, 'M' | 'd' | 'y')) {
            Some('M') => "0",
            Some('d') => "1",
            _ => "2",
        };
        let (positive, negative) = (self.number(Positive), self.number(Negative));
        let local = || language::german_name(self.id);
        let (tongue, place) = local().split_once(" (").map_or((local(), ""), |(tongue, place)| (tongue, place.trim_end_matches(')')));
        Some(Cow::Borrowed(match kind {
            1 | 9 => return Some(format!("{:04x}", self.id).into()),
            2 => local(),
            0x73 => return Some(format!("{} ({})", self.get(LanguageOwn), self.get(LandOwn)).into()),
            3 => self.get(Files),
            4 => self.get(LanguageOwn),
            6 => place,
            7 | 0x68 => if self.id == 0x7f { "" } else { self.get(Land) },
            8 => self.get(LandOwn),
            0xb | 0x1004 => "65001",
            0xc => self.get(List),
            0xd => self.get(Inches),
            0xe => self.get(Point),
            0xf => self.get(Between),
            0x10 | 0x18 => self.get(Groups),
            0x11 => "2",
            0x12 | 0x1010 | 0x24 | 0x1009 => "1",
            0x71 | 0x7d | 0x1005 => "0",
            0x13 => "0123456789",
            0x14 => self.get(Sign),
            0x15 => self.get(Money),
            0x16 => self.get(MoneyPoint),
            0x17 => self.get(MoneyBetween),
            0x19 | 0x1a => self.get(Cents),
            0x1b => self.get(Positive),
            0x1c => self.get(Negative),
            0x1d => self.get(DateBetween),
            0x1e => self.get(TimeBetween),
            0x1f => date,
            0x20 => long,
            0x21 => order(date),
            0x22 => order(long),
            0x23 => yes(time.contains('H')),
            0x25 => yes(time.contains("HH") || time.contains("hh")),
            0x26 => yes(date.contains("dd")),
            0x27 => yes(date.contains("MM")),
            0x28 => self.get(Morning),
            0x29 => self.get(Evening),
            0x2a..=0x30 => self.one(Days, kind as usize - 0x2a),
            0x31..=0x37 => self.one(ShortDays, kind as usize - 0x31),
            0x38..=0x43 => self.one(Months, kind as usize - 0x38),
            0x44..=0x4f => self.one(ShortMonths, kind as usize - 0x44),
            0x50 | 0x100e | 0x100f => "",
            0x51 => "-",
            // Steht das Zeichen der Währung vorn, und ist etwas dazwischen?
            0x54 => yes(positive % 2 == 0),
            0x55 => yes(positive >= 2),
            0x56 => yes(matches!(negative, 0..=3 | 9 | 11 | 12 | 14)),
            0x57 => yes(matches!(negative, 8..=15)),
            0x59 | 0x6d => self.get(Name).split('-').next().filter(|part| !part.is_empty()).unwrap_or(if kind == 0x59 { "iv" } else { "" }),
            0x5a => self.get(Name).split_once('-').map_or("IV", |parts| parts.1),
            0x5c | 0x6e | 0x7b => self.get(Name),
            0x60..=0x66 => {
                let day = self.one(ShortDays, kind as usize - 0x60);
                &day[..day.char_indices().nth(2).map_or(day.len(), |at| at.0)]
            }
            0x67 => self.get(Language),
            0x69 => "NaN",
            0x6a => if self.id == 0x7f { "Infinity" } else { "∞" },
            0x6b => if self.id == 0x7f { "-Infinity" } else { "-∞" },
            0x6f => tongue,
            0x70 => yes(self.is_leftward()),
            0x72 => return Some(format!("{} ({})", self.get(LanguageEnglish), self.get(LandEnglish)).into()),
            0x76 => "%",
            0x77 => "‰",
            0x78 => self.get(Day),
            0x79 => self.get(ShortTime),
            0x1001 => self.get(LanguageEnglish),
            0x1002 => self.get(LandEnglish),
            0x1003 => time,
            0x1006 => self.get(Month),
            0x1007 => self.get(MoneyEnglish),
            0x1008 => self.get(MoneyOwn),
            0x100c => self.get(FirstDay),
            0x100d => self.get(FirstWeek),
            0x1011 => "10000",
            _ => return None,
        }))
    }
}
/// Ein Muster ohne das, was wörtlich darin steht
pub fn without_words(picture: &str) -> String {
    picture.split('\'').step_by(2).collect()
}
