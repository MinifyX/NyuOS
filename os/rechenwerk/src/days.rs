// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnen mit Tagen, Wochen und Monaten nach dem heutigen Kalender
use alloc::{format, string::String};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Day {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Span {
    Days,
    Weeks,
    Months,
    Years,
}
/// Was zwischen zwei Tagen liegt
#[derive(PartialEq, Eq, Debug)]
pub struct Between {
    pub days: i64,
    /// Ganze Monate und was danach übrig bleibt
    pub months: i64,
    pub rest: i64,
    /// Montag bis Freitag, der letzte Tag zählt nicht mit
    pub working: i64,
}
const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const WEEK: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

pub fn length(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
impl Day {
    /// Nur Tage, die es gibt. Den Kalender von heute gibt es seit 1583.
    pub fn new(year: i64, month: i64, day: i64) -> Option<Self> {
        ((1583..=9999).contains(&year) && (1..=12).contains(&month) && (1..=length(year, month)).contains(&day)).then_some(Day { year, month, day })
    }
    /// „30.12.2026“, auch „1.2.27“
    pub fn read(text: &str) -> Option<Self> {
        let mut parts = text.trim().split('.').map(|part| part.trim().parse::<i64>().ok());
        let (day, month, year) = (parts.next()??, parts.next()??, parts.next()??);
        let year = if (0..100).contains(&year) { 2000 + year } else { year };
        Self::new(year, month, day).filter(|_| parts.next().is_none())
    }
    /// Tage seit dem 1.1.1970
    pub fn number(self) -> i64 {
        // Das Jahr fängt hier im März an, dann steht der Schalttag am Ende.
        let year = self.year - i64::from(self.month <= 2);
        let of_year = (153 * ((self.month + 9) % 12) + 2) / 5 + self.day - 1;
        year * 365 + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400) + of_year - 719_468
    }
    pub fn of(number: i64) -> Self {
        let days = number + 719_468;
        let era = days.div_euclid(146_097);
        let of_era = days.rem_euclid(146_097);
        let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
        let of_year = of_era - (365 * year + year / 4 - year / 100);
        let month = (5 * of_year + 2) / 153;
        let (day, month) = (of_year - (153 * month + 2) / 5 + 1, (month + 2) % 12 + 1);
        Day { year: year + era * 400 + i64::from(month <= 2), month, day }
    }
    /// 0 = Montag
    pub fn of_week(self) -> i64 {
        (self.number() + 3).rem_euclid(7)
    }
    /// Der 31. wird in einem kürzeren Monat zum letzten Tag.
    pub fn plus(self, count: i64, span: Span) -> Option<Self> {
        if count.abs() > 9_999_999 {
            return None;
        }
        let day = match span {
            Span::Days => Self::of(self.number() + count),
            Span::Weeks => Self::of(self.number() + 7 * count),
            Span::Months | Span::Years => {
                let months = self.year * 12 + self.month - 1 + count * if span == Span::Years { 12 } else { 1 };
                let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
                Day { year, month, day: self.day.min(length(year, month)) }
            }
        };
        Self::new(day.year, day.month, day.day)
    }
    /// Die Reihenfolge ist gleich.
    pub fn until(self, other: Self) -> Between {
        let (from, to) = (self.min(other), self.max(other));
        let days = to.number() - from.number();
        let mut months = (to.year - from.year) * 12 + to.month - from.month;
        // Vom 31.1. bis zum 28.2. ist ein Monat, denn weiter geht der Februar nicht.
        let mut near = from.plus(months, Span::Months).unwrap_or(from);
        if near > to {
            months -= 1;
            near = from.plus(months, Span::Months).unwrap_or(from);
        }
        let start = from.of_week();
        let working = days / 7 * 5 + (0..days % 7).filter(|at| (start + at) % 7 < 5).count() as i64;
        Between { days, months, rest: to.number() - near.number(), working }
    }
    pub fn text(self) -> String {
        format!("{:02}.{:02}.{}", self.day, self.month, self.year)
    }
    pub fn long(self) -> String {
        format!("{}, {}. {} {}", WEEK[self.of_week() as usize], self.day, MONTHS[self.month as usize - 1], self.year)
    }
}
