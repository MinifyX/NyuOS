// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeitpunkte und Dauern, wie sie in Aufgaben stehen (ISO 8601). Gerechnet wird in Sekunden seit 1970 nach der Uhr an der Wand.

pub const DAY: i64 = 86_400;

/// Tage seit dem 1.1.1970
pub fn days(year: i64, month: i64, day: i64) -> i64 {
    // Das Jahr beginnt im März, dann liegt der Schalttag am Ende.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}
/// Jahr, Monat und Tag
pub fn date(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    (era * 400 + year + i64::from(month <= 2), month, day)
}
pub fn month_length(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}
/// 0 ist Sonntag.
pub fn weekday(days: i64) -> i64 {
    (days + 4).rem_euclid(7)
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Moment {
    pub seconds: i64,
    /// Abstand zur Weltzeit in Sekunden. Ohne gilt die Zeitzone des PCs.
    pub zone: Option<i64>,
}
impl Moment {
    /// Als Zeit an der Wand, `here` ist der eigene Abstand zur Weltzeit in Sekunden.
    pub fn local(self, here: i64) -> i64 {
        self.zone.map_or(self.seconds, |zone| self.seconds - zone + here)
    }
}
fn number(text: &str, width: usize) -> Option<(i64, &str)> {
    let digits = text.get(..width).filter(|digits| digits.bytes().all(|byte| byte.is_ascii_digit()))?;
    Some((digits.parse().ok()?, &text[width..]))
}
/// `2026-01-02T03:04:05`, auf Wunsch mit Bruchteilen und Zeitzone
pub fn moment(text: &str) -> Option<Moment> {
    let (year, rest) = number(text, 4)?;
    let (month, rest) = number(rest.strip_prefix('-')?, 2)?;
    let (day, rest) = number(rest.strip_prefix('-')?, 2)?;
    let (hour, rest) = number(rest.strip_prefix('T')?, 2)?;
    let (minute, rest) = number(rest.strip_prefix(':')?, 2)?;
    let (second, mut rest) = number(rest.strip_prefix(':')?, 2)?;
    if !(1..=12).contains(&month) || day < 1 || day > month_length(year, month) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    if let Some(part) = rest.strip_prefix('.') {
        rest = part.trim_start_matches(|c: char| c.is_ascii_digit());
        if rest.len() == part.len() {
            return None;
        }
    }
    let zone = match rest {
        "" => None,
        "Z" => Some(0),
        _ => {
            let sign = if rest.starts_with('+') { 1 } else if rest.starts_with('-') { -1 } else { return None };
            let (hours, rest) = number(&rest[1..], 2)?;
            let (minutes, rest) = number(rest.strip_prefix(':')?, 2)?;
            if !rest.is_empty() || hours > 14 || minutes > 59 {
                return None;
            }
            Some(sign * (hours * 60 + minutes) * 60)
        }
    };
    Some(Moment { seconds: days(year, month, day) * DAY + hour * 3600 + minute * 60 + second, zone })
}
/// Zeit an der Wand als Text, ohne Zeitzone
pub fn write(seconds: i64) -> alloc::string::String {
    let ((year, month, day), clock) = (date(seconds.div_euclid(DAY)), seconds.rem_euclid(DAY));
    alloc::format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}", clock / 3600, clock / 60 % 60, clock % 60)
}
/// `P1DT2H`, `PT15M` in Sekunden. Ein Monat gilt als 30 Tage, ein Jahr als 365.
pub fn duration(text: &str) -> Option<i64> {
    let mut rest = text.strip_prefix('P')?;
    let mut all = 0i64;
    let mut units: &[(char, i64)] = &[('Y', 365 * DAY), ('M', 30 * DAY), ('D', DAY)];
    let mut any = false;
    while !rest.is_empty() {
        if let Some(time) = rest.strip_prefix('T') {
            if units.last()?.0 == 'S' || time.is_empty() {
                return None;
            }
            (units, rest) = (&[('H', 3600), ('M', 60), ('S', 1)], time);
        }
        let end = rest.find(|c: char| !c.is_ascii_digit())?;
        let count: i64 = rest[..end].parse().ok()?;
        let unit = rest[end..].chars().next()?;
        // Jede Einheit höchstens einmal und in dieser Reihenfolge
        let at = units.iter().position(|known| known.0 == unit)?;
        all = all.checked_add(count.checked_mul(units[at].1)?)?;
        // Nach den Sekunden darf nichts mehr kommen, deshalb bleibt die letzte Einheit als Merkmal stehen.
        (units, rest, any) = (&units[at + 1..], &rest[end + 1..], true);
        if units.is_empty() && !rest.is_empty() && (unit != 'D' || !rest.starts_with('T')) {
            return None;
        }
        if units.is_empty() {
            units = &[('?', 0)];
        }
    }
    any.then_some(all)
}
