// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeiten in Kopfzeilen: `Thu, 01 Jan 2026 12:34:56 GMT` und die beiden alten Schreibweisen (RFC 9110, 5.6.7)

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Date {
    pub year: u16,
    pub month: u16,
    pub day: u16,
    pub hour: u16,
    pub minute: u16,
    pub second: u16,
}
const MONTHS: &[u8] = b"janfebmaraprmayjunjulaugsepoctnovdec";
impl Date {
    /// Nimmt wie Browser die Teile in beliebiger Reihenfolge (RFC 6265, 5.1.1).
    pub fn read(text: &str) -> Option<Date> {
        let (mut time, mut day, mut month, mut year) = (None, None, None, None);
        for part in text.split(|c: char| !c.is_ascii_alphanumeric() && c != ':').filter(|part| !part.is_empty()) {
            let digits = part.bytes().take_while(u8::is_ascii_digit).count();
            if time.is_none() && part.contains(':') {
                let mut parts = part.split(':').map(|part| part.parse::<u16>());
                time = Some((parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?));
            } else if day.is_none() && matches!(digits, 1..=2) {
                day = part[..digits].parse::<u16>().ok();
            } else if month.is_none() && digits == 0 && part.len() >= 3 {
                let short = part[..3].to_ascii_lowercase();
                month = MONTHS.chunks(3).position(|one| one == short.as_bytes()).map(|at| at as u16 + 1);
            } else if year.is_none() && matches!(digits, 2..=4) {
                year = part[..digits].parse::<u16>().ok().map(|year| match year {
                    0..=69 => 2000 + year,
                    70..=99 => 1900 + year,
                    year => year,
                });
            }
        }
        let ((hour, minute, second), day, month, year) = (time?, day?, month?, year?);
        let leap = year % 4 == 0 && year % 100 != 0 || year % 400 == 0;
        let most = [31, 28 + u16::from(leap), 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][usize::from(month - 1)];
        (year >= 1601 && (1..=most).contains(&day) && hour < 24 && minute < 60 && second < 60).then_some(Date { year, month, day, hour, minute, second })
    }
    /// Tage seit dem 1. Januar 1970
    fn days(&self) -> i64 {
        // Das Jahr fängt hier im März an, dann steht der Schalttag am Ende.
        let (year, month) = (i64::from(self.year) - i64::from(self.month <= 2), (i64::from(self.month) + 9) % 12);
        year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + i64::from(self.day) - 719_469
    }
    /// 0 ist Sonntag.
    pub fn weekday(&self) -> u16 {
        (self.days() + 4).rem_euclid(7) as u16
    }
    /// Sekunden seit 1970
    pub fn seconds(&self) -> i64 {
        self.days() * 86400 + i64::from(self.hour) * 3600 + i64::from(self.minute) * 60 + i64::from(self.second)
    }
}
