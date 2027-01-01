// SPDX-License-Identifier: GPL-2.0-or-later
//! Dates from 9999 BC to 9999 AD with a time of day: what lies between two of them, and what comes before or after.
//! Up to 4 October 1582 the Julian calendar counts, from 15 October 1582 the Gregorian one, as in history books.
use alloc::{format, string::String, vec::Vec};

/// Years count like in astronomy: 1 is 1 AD, 0 is 1 BC, -1 is 2 BC.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Day {
    pub year: i64,
    pub month: i64,
    pub day: i64,
}
/// A day and the seconds since midnight
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub struct Moment {
    pub day: Day,
    pub second: i64,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Span {
    Seconds,
    Minutes,
    Hours,
    Days,
    Weeks,
    Months,
    Years,
}
impl Span {
    /// Months and years are not always equally long.
    pub fn seconds(self) -> Option<i64> {
        match self {
            Span::Seconds => Some(1),
            Span::Minutes => Some(60),
            Span::Hours => Some(3600),
            Span::Days => Some(DAY),
            Span::Weeks => Some(7 * DAY),
            Span::Months | Span::Years => None,
        }
    }
}
/// Why a text is not a date
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Wrong {
    Unclear,
    /// 1 BC is followed by 1 AD.
    NoYear,
    /// 5 to 14 October 1582 were skipped.
    Skipped,
}
/// What lies between two moments
#[derive(PartialEq, Eq, Debug)]
pub struct Between {
    pub seconds: i64,
    /// Whole months and the seconds left after them
    pub months: i64,
    pub rest: i64,
    /// Monday to Friday, the last day does not count
    pub working: i64,
}
pub const DAY: i64 = 86_400;
/// The last year in either direction
const MOST: i64 = 9999;
const GREGORIAN: Day = Day { year: 1582, month: 10, day: 15 };
/// 15 October 1582 in days since 1 January 1970
const SWITCH: i64 = -141_427;
const MONTHS: [&str; 12] = ["Januar", "Februar", "März", "April", "Mai", "Juni", "Juli", "August", "September", "Oktober", "November", "Dezember"];
const WEEK: [&str; 7] = ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"];

pub fn length(year: i64, month: i64) -> i64 {
    match month {
        2 if year.rem_euclid(4) == 0 && (year <= 1582 || year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
impl Day {
    /// Only days that exist
    pub fn new(year: i64, month: i64, day: i64) -> Option<Self> {
        let new = Day { year, month, day };
        ((1 - MOST..=MOST).contains(&year) && (1..=12).contains(&month) && (1..=length(year, month)).contains(&day) && !new.is_skipped()).then_some(new)
    }
    fn is_skipped(self) -> bool {
        (self.year, self.month) == (1582, 10) && (5..15).contains(&self.day)
    }
    pub fn is_julian(self) -> bool {
        self < GREGORIAN
    }
    /// Days since 1 January 1970
    pub fn number(self) -> i64 {
        // The year starts in March here, so the leap day is at its end.
        let year = self.year - i64::from(self.month <= 2);
        let days = year * 365 + year.div_euclid(4) + (153 * ((self.month + 9) % 12) + 2) / 5 + self.day - 1;
        if self.is_julian() { days - 719_470 } else { days - year.div_euclid(100) + year.div_euclid(400) - 719_468 }
    }
    pub fn of(number: i64) -> Self {
        let (years, of_year) = if number < SWITCH {
            let days = number + 719_470;
            let of_era = days.rem_euclid(1461);
            let year = (of_era - of_era / 1460) / 365;
            (year + 4 * days.div_euclid(1461), of_era - 365 * year)
        } else {
            let days = number + 719_468;
            let of_era = days.rem_euclid(146_097);
            let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
            (year + 400 * days.div_euclid(146_097), of_era - (365 * year + year / 4 - year / 100))
        };
        let month = (5 * of_year + 2) / 153;
        let (day, month) = (of_year - (153 * month + 2) / 5 + 1, (month + 2) % 12 + 1);
        Day { year: years + i64::from(month <= 2), month, day }
    }
    /// 0 is Monday
    pub fn of_week(self) -> i64 {
        (self.number() + 3).rem_euclid(7)
    }
    /// The 31st becomes the last day of a shorter month. May lead past the last year.
    fn months(self, count: i64) -> Self {
        let months = self.year * 12 + self.month - 1 + count;
        let (year, month) = (months.div_euclid(12), months.rem_euclid(12) + 1);
        let day = Day { year, month, day: self.day.min(length(year, month)) };
        if day.is_skipped() { GREGORIAN } else { day }
    }
    /// The year as people write it. Short ones say which era they mean.
    fn of_era(self) -> String {
        match self.year {
            year @ ..=0 => format!("{} v. Chr.", 1 - year),
            year @ 1..=99 => format!("{year} n. Chr."),
            year => format!("{year}"),
        }
    }
    pub fn text(self) -> String {
        format!("{:02}.{:02}.{}", self.day, self.month, self.of_era())
    }
    pub fn long(self) -> String {
        format!("{}, {}. {} {}", WEEK[self.of_week() as usize], self.day, MONTHS[self.month as usize - 1], self.of_era())
    }
}
/// Only digits, so neither a sign nor nothing at all
fn digits(text: &str) -> Option<i64> {
    text.parse().ok().filter(|_| text.bytes().all(|c| c.is_ascii_digit()))
}
/// "14:30" or "14:30:15"
fn clock(text: &str) -> Option<i64> {
    let parts: Option<Vec<i64>> = text.split(':').map(digits).collect();
    match parts?[..] {
        [hour @ 0..=23, minute @ 0..=59] => Some(hour * 3600 + minute * 60),
        [hour @ 0..=23, minute @ 0..=59, second @ 0..=59] => Some(hour * 3600 + minute * 60 + second),
        _ => None,
    }
}
impl Moment {
    /// "30.12.2026", "1.2.27" for 2027, "15.3.44 v. Chr.", "30.12.2026 14:30"
    pub fn read(text: &str) -> Result<Self, Wrong> {
        let (mut date, mut era, mut time) = (String::new(), String::new(), None);
        // "44v.Chr." without a space is fine too.
        let mut spaced = String::new();
        for c in text.chars() {
            if c.is_alphabetic() && spaced.ends_with(|last: char| last.is_ascii_digit()) {
                spaced.push(' ');
            }
            spaced.extend(c.to_lowercase());
        }
        for word in spaced.split_whitespace() {
            if word.contains(':') {
                if time.replace(clock(word).ok_or(Wrong::Unclear)?).is_some() {
                    return Err(Wrong::Unclear);
                }
            } else if word.starts_with(char::is_alphabetic) {
                if word != "uhr" {
                    era.push_str(word);
                }
            } else {
                date.push_str(word.trim_end_matches(','));
            }
        }
        let before = match era.trim_end_matches(['.', ',']) {
            "" => None,
            "v" | "v.c" | "v.ch" | "v.chr" | "v.u.z" | "vor" | "vorchristus" | "vorchr" | "bc" | "bce" => Some(true),
            "n" | "n.c" | "n.ch" | "n.chr" | "u.z" | "n.u.z" | "nach" | "nachchristus" | "nachchr" | "ad" | "ce" => Some(false),
            _ => return Err(Wrong::Unclear),
        };
        let parts: Vec<&str> = date.split('.').collect();
        let [day, month, year] = parts[..] else { return Err(Wrong::Unclear) };
        // Only two digits without an era are short for this century.
        let short = before.is_none() && year.len() == 2;
        let (Some(day), Some(month), Some(year)) = (digits(day), digits(month), digits(year)) else { return Err(Wrong::Unclear) };
        let year = match year {
            year if short => 2000 + year,
            0 => return Err(Wrong::NoYear),
            1..=MOST => if before == Some(true) { 1 - year } else { year },
            _ => return Err(Wrong::Unclear),
        };
        let wrong = if (Day { year, month, day }).is_skipped() { Wrong::Skipped } else { Wrong::Unclear };
        Ok(Moment { day: Day::new(year, month, day).ok_or(wrong)?, second: time.unwrap_or(0) })
    }
    /// The same text with the other era. A short year stays what it says.
    pub fn other_era(text: &str) -> Option<String> {
        let moment = Self::read(text).ok()?;
        let day = Day::new(1 - moment.day.year, moment.day.month, moment.day.day)?;
        Some(Moment { day, ..moment }.text())
    }
    fn number(self) -> i64 {
        self.day.number() * DAY + self.second
    }
    pub fn plus(self, count: i64, span: Span) -> Option<Self> {
        if count.abs() > 999_999_999_999 {
            return None;
        }
        let new = match span.seconds() {
            Some(seconds) => {
                let number = self.number() + count * seconds;
                Moment { day: Day::of(number.div_euclid(DAY)), second: number.rem_euclid(DAY) }
            }
            None => self.months(count * if span == Span::Years { 12 } else { 1 }),
        };
        Day::new(new.day.year, new.day.month, new.day.day).map(|_| new)
    }
    fn months(self, count: i64) -> Self {
        Moment { day: self.day.months(count), ..self }
    }
    /// The order does not matter.
    pub fn until(self, other: Self) -> Between {
        let (from, to) = (self.min(other), self.max(other));
        let months = from.whole(to, 1);
        let days = to.day.number() - from.day.number();
        let start = from.day.of_week();
        let working = days / 7 * 5 + (0..days % 7).filter(|at| (start + at) % 7 < 5).count() as i64;
        Between { seconds: to.number() - from.number(), months, rest: to.number() - from.months(months).number(), working }
    }
    /// How often `step` months fit in between
    fn whole(self, to: Self, step: i64) -> i64 {
        // From 31 January to 28 February is a month, because February goes no further.
        let most = ((to.day.year - self.day.year) * 12 + to.day.month - self.day.month) / step;
        if self.months(most * step) > to { most - 1 } else { most }
    }
    /// What lies between, in tenths of a span and never rounded up
    pub fn tenths(self, other: Self, span: Span) -> i64 {
        let (from, to) = (self.min(other), self.max(other));
        if let Some(seconds) = span.seconds() {
            return (to.number() - from.number()) * 10 / seconds;
        }
        let step = if span == Span::Years { 12 } else { 1 };
        let whole = from.whole(to, step);
        let (start, end) = (from.months(whole * step).number(), from.months((whole + 1) * step).number());
        whole * 10 + (to.number() - start) * 10 / (end - start)
    }
    /// Midnight is not worth mentioning.
    pub fn time(self) -> String {
        let (hour, minute, second) = (self.second / 3600, self.second / 60 % 60, self.second % 60);
        match (self.second, second) {
            (0, _) => String::new(),
            (_, 0) => format!("{hour:02}:{minute:02}"),
            _ => format!("{hour:02}:{minute:02}:{second:02}"),
        }
    }
    pub fn text(self) -> String {
        format!("{} {}", self.day.text(), self.time()).trim_end().into()
    }
}
