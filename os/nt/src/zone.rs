// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeitzonen. Intern gilt überall UTC, Ortszeit entsteht erst bei der Anzeige.
//!
//! Zeiten zählen wie bei NT in 100-Nanosekunden-Schritten seit 1601.

const MINUTE: i64 = 600_000_000;
const DAY: u64 = 24 * 60 * MINUTE as u64;

/// `TIME_ZONE_INFORMATION`. Abstände in Minuten, die auf Ortszeit addiert UTC ergeben.
/// Die Zeitpunkte sind SYSTEMTIMEs ohne Jahr: Der Tag ist dann die Woche im Monat, 5 = die letzte.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Zone {
    pub bias: i32,
    pub standard_name: [u16; 32],
    pub standard: [u16; 8],
    pub standard_bias: i32,
    pub daylight_name: [u16; 32],
    pub daylight: [u16; 8],
    pub daylight_bias: i32,
}

/// Beginn und Ende der Sommerzeit nach der Uhr an der Wand. Ohne Monat gibt es keine.
type Change = [[u16; 8]; 2];
const NONE: Change = [[0; 8]; 2];
/// Letzter Sonntag im März und im Oktober, überall im selben Augenblick
const fn europe(hour: u16) -> Change {
    [[0, 3, 0, 5, hour, 0, 0, 0], [0, 10, 0, 5, hour + 1, 0, 0, 0]]
}
const AMERICA: Change = [[0, 3, 0, 2, 2, 0, 0, 0], [0, 11, 0, 1, 2, 0, 0, 0]];
const CUBA: Change = [[0, 3, 0, 2, 0, 0, 0, 0], [0, 11, 0, 1, 1, 0, 0, 0]];
const AUSTRALIA: Change = [[0, 10, 0, 1, 2, 0, 0, 0], [0, 4, 0, 1, 3, 0, 0, 0]];
const NEW_ZEALAND: Change = [[0, 9, 0, 5, 2, 0, 0, 0], [0, 4, 0, 1, 3, 0, 0, 0]];
// Um Mitternacht nach einem bestimmten Tag. 24 Uhr gibt es in dieser Schreibweise nicht.
const CHILE: Change = [[0, 9, 6, 1, 23, 59, 59, 999], [0, 4, 6, 1, 23, 59, 59, 999]];
const EGYPT: Change = [[0, 4, 5, 5, 0, 0, 0, 0], [0, 10, 4, 5, 23, 59, 59, 999]];
const LEBANON: Change = [[0, 3, 0, 5, 0, 0, 0, 0], [0, 10, 0, 5, 0, 0, 0, 0]];

/// Eine Zeitzone zur Auswahl, mit den heutigen Regeln
pub struct Place {
    /// Name bei IANA. So steht sie auch in den gespeicherten Einstellungen.
    pub key: &'static str,
    /// So heißt sie in der Registry von Windows.
    pub windows: &'static str,
    pub cities: &'static str,
    /// Name im Winter und im Sommer
    pub names: [&'static str; 2],
    /// Minuten vor UTC, ohne Sommerzeit
    pub east: i32,
    change: Change,
}
/// Von West nach Ost. Es fehlen Länder, deren Regel sich so nicht ausdrücken lässt, etwa Israel.
pub static PLACES: [Place; 61] = [
    Place { key: "Pacific/Pago_Pago", windows: "UTC-11", cities: "Amerikanisch-Samoa", names: ["Samoa-Zeit", "Samoa-Zeit"], east: -660, change: NONE },
    Place { key: "Pacific/Honolulu", windows: "Hawaiian Standard Time", cities: "Honolulu", names: ["Hawaii-Zeit", "Hawaii-Zeit"], east: -600, change: NONE },
    Place { key: "America/Anchorage", windows: "Alaskan Standard Time", cities: "Anchorage", names: ["Alaska-Zeit", "Alaska-Sommerzeit"], east: -540, change: AMERICA },
    Place { key: "America/Los_Angeles", windows: "Pacific Standard Time", cities: "Los Angeles, San Francisco", names: ["Pazifische Zeit", "Pazifische Sommerzeit"], east: -480, change: AMERICA },
    Place { key: "America/Phoenix", windows: "US Mountain Standard Time", cities: "Phoenix", names: ["Gebirgszeit", "Gebirgszeit"], east: -420, change: NONE },
    Place { key: "America/Denver", windows: "Mountain Standard Time", cities: "Denver, Salt Lake City", names: ["Gebirgszeit", "Gebirgssommerzeit"], east: -420, change: AMERICA },
    Place { key: "America/Chicago", windows: "Central Standard Time", cities: "Chicago, Dallas", names: ["Zentralzeit", "Zentralsommerzeit"], east: -360, change: AMERICA },
    Place { key: "America/Mexico_City", windows: "Central Standard Time (Mexico)", cities: "Mexiko-Stadt", names: ["Zentralzeit", "Zentralzeit"], east: -360, change: NONE },
    Place { key: "America/New_York", windows: "Eastern Standard Time", cities: "New York, Toronto", names: ["Ostküstenzeit", "Ostküstensommerzeit"], east: -300, change: AMERICA },
    Place { key: "America/Bogota", windows: "SA Pacific Standard Time", cities: "Bogotá, Lima", names: ["Kolumbien-Zeit", "Kolumbien-Zeit"], east: -300, change: NONE },
    Place { key: "America/Havana", windows: "Cuba Standard Time", cities: "Havanna", names: ["Kuba-Zeit", "Kuba-Sommerzeit"], east: -300, change: CUBA },
    Place { key: "America/La_Paz", windows: "SA Western Standard Time", cities: "Caracas, La Paz, San Juan", names: ["Atlantikzeit", "Atlantikzeit"], east: -240, change: NONE },
    Place { key: "America/Halifax", windows: "Atlantic Standard Time", cities: "Halifax", names: ["Atlantikzeit", "Atlantiksommerzeit"], east: -240, change: AMERICA },
    Place { key: "America/Santiago", windows: "Pacific SA Standard Time", cities: "Santiago de Chile", names: ["Chile-Zeit", "Chile-Sommerzeit"], east: -240, change: CHILE },
    Place { key: "America/St_Johns", windows: "Newfoundland Standard Time", cities: "St. John’s", names: ["Neufundland-Zeit", "Neufundland-Sommerzeit"], east: -210, change: AMERICA },
    Place { key: "America/Sao_Paulo", windows: "E. South America Standard Time", cities: "São Paulo, Rio de Janeiro", names: ["Brasília-Zeit", "Brasília-Zeit"], east: -180, change: NONE },
    Place { key: "America/Argentina/Buenos_Aires", windows: "Argentina Standard Time", cities: "Buenos Aires", names: ["Argentinien-Zeit", "Argentinien-Zeit"], east: -180, change: NONE },
    Place { key: "Atlantic/Cape_Verde", windows: "Cape Verde Standard Time", cities: "Kap Verde", names: ["Kapverdische Zeit", "Kapverdische Zeit"], east: -60, change: NONE },
    Place { key: "Atlantic/Azores", windows: "Azores Standard Time", cities: "Azoren", names: ["Azoren-Zeit", "Azoren-Sommerzeit"], east: -60, change: europe(0) },
    Place { key: "Etc/UTC", windows: "UTC", cities: "Koordinierte Weltzeit (UTC)", names: ["Koordinierte Weltzeit", "Koordinierte Weltzeit"], east: 0, change: NONE },
    Place { key: "Atlantic/Reykjavik", windows: "Greenwich Standard Time", cities: "Reykjavik", names: ["Westeuropäische Zeit", "Westeuropäische Zeit"], east: 0, change: NONE },
    Place { key: "Europe/London", windows: "GMT Standard Time", cities: "London, Dublin, Lissabon", names: ["Westeuropäische Zeit", "Westeuropäische Sommerzeit"], east: 0, change: europe(1) },
    Place { key: "Europe/Berlin", windows: "W. Europe Standard Time", cities: "Berlin, Wien, Zürich", names: ["Mitteleuropäische Zeit", "Mitteleuropäische Sommerzeit"], east: 60, change: europe(2) },
    Place { key: "Europe/Paris", windows: "Romance Standard Time", cities: "Paris, Brüssel, Madrid", names: ["Mitteleuropäische Zeit", "Mitteleuropäische Sommerzeit"], east: 60, change: europe(2) },
    Place { key: "Europe/Warsaw", windows: "Central European Standard Time", cities: "Warschau, Zagreb", names: ["Mitteleuropäische Zeit", "Mitteleuropäische Sommerzeit"], east: 60, change: europe(2) },
    Place { key: "Europe/Budapest", windows: "Central Europe Standard Time", cities: "Prag, Budapest, Belgrad", names: ["Mitteleuropäische Zeit", "Mitteleuropäische Sommerzeit"], east: 60, change: europe(2) },
    Place { key: "Africa/Lagos", windows: "W. Central Africa Standard Time", cities: "Lagos, Algier", names: ["Westafrikanische Zeit", "Westafrikanische Zeit"], east: 60, change: NONE },
    Place { key: "Europe/Kyiv", windows: "FLE Standard Time", cities: "Kyjiw, Helsinki, Riga", names: ["Osteuropäische Zeit", "Osteuropäische Sommerzeit"], east: 120, change: europe(3) },
    Place { key: "Europe/Bucharest", windows: "GTB Standard Time", cities: "Athen, Bukarest", names: ["Osteuropäische Zeit", "Osteuropäische Sommerzeit"], east: 120, change: europe(3) },
    Place { key: "Asia/Beirut", windows: "Middle East Standard Time", cities: "Beirut", names: ["Osteuropäische Zeit", "Osteuropäische Sommerzeit"], east: 120, change: LEBANON },
    Place { key: "Africa/Cairo", windows: "Egypt Standard Time", cities: "Kairo", names: ["Osteuropäische Zeit", "Osteuropäische Sommerzeit"], east: 120, change: EGYPT },
    Place { key: "Africa/Johannesburg", windows: "South Africa Standard Time", cities: "Johannesburg, Kapstadt", names: ["Südafrikanische Zeit", "Südafrikanische Zeit"], east: 120, change: NONE },
    Place { key: "Europe/Istanbul", windows: "Turkey Standard Time", cities: "Istanbul", names: ["Türkische Zeit", "Türkische Zeit"], east: 180, change: NONE },
    Place { key: "Europe/Moscow", windows: "Russian Standard Time", cities: "Moskau", names: ["Moskauer Zeit", "Moskauer Zeit"], east: 180, change: NONE },
    Place { key: "Africa/Nairobi", windows: "E. Africa Standard Time", cities: "Nairobi", names: ["Ostafrikanische Zeit", "Ostafrikanische Zeit"], east: 180, change: NONE },
    Place { key: "Asia/Riyadh", windows: "Arab Standard Time", cities: "Riad, Kuwait", names: ["Arabische Zeit", "Arabische Zeit"], east: 180, change: NONE },
    Place { key: "Asia/Tehran", windows: "Iran Standard Time", cities: "Teheran", names: ["Iranische Zeit", "Iranische Zeit"], east: 210, change: NONE },
    Place { key: "Asia/Dubai", windows: "Arabian Standard Time", cities: "Dubai, Abu Dhabi", names: ["Golf-Zeit", "Golf-Zeit"], east: 240, change: NONE },
    Place { key: "Asia/Tbilisi", windows: "Georgian Standard Time", cities: "Tiflis", names: ["Georgische Zeit", "Georgische Zeit"], east: 240, change: NONE },
    Place { key: "Asia/Kabul", windows: "Afghanistan Standard Time", cities: "Kabul", names: ["Afghanische Zeit", "Afghanische Zeit"], east: 270, change: NONE },
    Place { key: "Asia/Karachi", windows: "Pakistan Standard Time", cities: "Karatschi, Islamabad", names: ["Pakistanische Zeit", "Pakistanische Zeit"], east: 300, change: NONE },
    Place { key: "Asia/Tashkent", windows: "West Asia Standard Time", cities: "Taschkent", names: ["Usbekische Zeit", "Usbekische Zeit"], east: 300, change: NONE },
    Place { key: "Asia/Kolkata", windows: "India Standard Time", cities: "Mumbai, Delhi, Kolkata", names: ["Indische Zeit", "Indische Zeit"], east: 330, change: NONE },
    Place { key: "Asia/Kathmandu", windows: "Nepal Standard Time", cities: "Kathmandu", names: ["Nepalesische Zeit", "Nepalesische Zeit"], east: 345, change: NONE },
    Place { key: "Asia/Dhaka", windows: "Bangladesh Standard Time", cities: "Dhaka", names: ["Bangladesch-Zeit", "Bangladesch-Zeit"], east: 360, change: NONE },
    Place { key: "Asia/Yangon", windows: "Myanmar Standard Time", cities: "Yangon", names: ["Myanmar-Zeit", "Myanmar-Zeit"], east: 390, change: NONE },
    Place { key: "Asia/Bangkok", windows: "SE Asia Standard Time", cities: "Bangkok, Hanoi, Jakarta", names: ["Indochina-Zeit", "Indochina-Zeit"], east: 420, change: NONE },
    Place { key: "Asia/Shanghai", windows: "China Standard Time", cities: "Peking, Hongkong", names: ["Chinesische Zeit", "Chinesische Zeit"], east: 480, change: NONE },
    Place { key: "Asia/Singapore", windows: "Singapore Standard Time", cities: "Singapur, Kuala Lumpur", names: ["Singapur-Zeit", "Singapur-Zeit"], east: 480, change: NONE },
    Place { key: "Asia/Taipei", windows: "Taipei Standard Time", cities: "Taipeh", names: ["Taiwanische Zeit", "Taiwanische Zeit"], east: 480, change: NONE },
    Place { key: "Australia/Perth", windows: "W. Australia Standard Time", cities: "Perth", names: ["Westaustralische Zeit", "Westaustralische Zeit"], east: 480, change: NONE },
    Place { key: "Asia/Tokyo", windows: "Tokyo Standard Time", cities: "Tokio, Osaka", names: ["Japanische Zeit", "Japanische Zeit"], east: 540, change: NONE },
    Place { key: "Asia/Seoul", windows: "Korea Standard Time", cities: "Seoul", names: ["Koreanische Zeit", "Koreanische Zeit"], east: 540, change: NONE },
    Place { key: "Australia/Darwin", windows: "AUS Central Standard Time", cities: "Darwin", names: ["Zentralaustralische Zeit", "Zentralaustralische Zeit"], east: 570, change: NONE },
    Place { key: "Australia/Adelaide", windows: "Cen. Australia Standard Time", cities: "Adelaide", names: ["Zentralaustralische Zeit", "Zentralaustralische Sommerzeit"], east: 570, change: AUSTRALIA },
    Place { key: "Australia/Brisbane", windows: "E. Australia Standard Time", cities: "Brisbane", names: ["Ostaustralische Zeit", "Ostaustralische Zeit"], east: 600, change: NONE },
    Place { key: "Australia/Sydney", windows: "AUS Eastern Standard Time", cities: "Sydney, Melbourne", names: ["Ostaustralische Zeit", "Ostaustralische Sommerzeit"], east: 600, change: AUSTRALIA },
    Place { key: "Pacific/Guadalcanal", windows: "Central Pacific Standard Time", cities: "Salomonen, Neukaledonien", names: ["Salomonen-Zeit", "Salomonen-Zeit"], east: 660, change: NONE },
    Place { key: "Pacific/Auckland", windows: "New Zealand Standard Time", cities: "Auckland, Wellington", names: ["Neuseeland-Zeit", "Neuseeland-Sommerzeit"], east: 720, change: NEW_ZEALAND },
    Place { key: "Asia/Kamchatka", windows: "Russia Time Zone 11", cities: "Kamtschatka, Fidschi", names: ["Kamtschatka-Zeit", "Kamtschatka-Zeit"], east: 720, change: NONE },
    Place { key: "Pacific/Tongatapu", windows: "Tonga Standard Time", cities: "Tonga", names: ["Tonga-Zeit", "Tonga-Zeit"], east: 780, change: NONE },
];
/// Gilt, bis der Benutzer etwas anderes wählt.
pub const DEFAULT: usize = 22;

impl Place {
    pub fn zone(&self) -> Zone {
        let [daylight, standard] = self.change;
        let names = self.names.map(name);
        Zone { bias: -self.east, standard_name: names[0], standard, standard_bias: 0, daylight_name: names[1], daylight,
            daylight_bias: if daylight[1] == 0 { 0 } else { -60 } }
    }
}

fn name(text: &str) -> [u16; 32] {
    let mut out = [0; 32];
    out[..31].iter_mut().zip(text.encode_utf16()).for_each(|(to, unit)| *to = unit);
    out
}

/// Tage von 1601 bis zu einem Datum
fn days(year: u64, month: u64, day: u64) -> u64 {
    // Das Jahr beginnt hier im März, dann steht der Schalttag am Ende.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    y * 365 + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 584_694
}
fn year(time: u64) -> u64 {
    // Spätere Zeiten gibt es bei Windows nicht. Hier liefe die Rechnung über.
    let time = time.min(i64::MAX as u64);
    let mut year = 1601 + time / DAY / 366;
    while days(year + 1, 1, 1) * DAY <= time {
        year += 1;
    }
    year
}
/// Wann in diesem Jahr umgestellt wird, nach der Uhr an der Wand. `None` = gar nicht
fn change(in_year: u64, date: &[u16; 8]) -> Option<u64> {
    let [year, month, weekday, day, hour, minute, second, milli] = date.map(u64::from);
    if !(1..=12).contains(&month) || weekday > 6 || day == 0 || day > if year == 0 { 5 } else { 31 } {
        return None;
    }
    let clock = (((hour * 60 + minute) * 60 + second) * 1000 + milli) * 10_000;
    if year != 0 {
        return (year == in_year && year >= 1601).then(|| days(year, month, day) * DAY + clock);
    }
    let first = days(in_year, month, 1);
    let end = if month == 12 { days(in_year + 1, 1, 1) } else { days(in_year, month + 1, 1) };
    // Der 1.1.1601 war ein Montag, Sonntag ist 0.
    let mut found = first + (weekday + 7 - (first + 1) % 7) % 7 + (day - 1) * 7;
    while found >= end {
        found -= 7;
    }
    Some(found * DAY + clock)
}
fn shifted(time: u64, minutes: i32) -> u64 {
    time.saturating_add_signed(i64::from(minutes) * MINUTE)
}

impl Zone {
    /// Abstand zu UTC in Minuten, wenn Sommerzeit gilt oder nicht
    fn bias(&self, summer: bool) -> i32 {
        // Ohne Umstellung zählen beide Zusätze nicht.
        if self.standard[1] == 0 {
            return self.bias;
        }
        self.bias.saturating_add(if summer { self.daylight_bias } else { self.standard_bias })
    }
    pub fn is_summer(&self, time: u64) -> bool {
        let year = year(shifted(time, self.bias(false).saturating_neg()));
        let (Some(start), Some(end)) = (change(year, &self.daylight), change(year, &self.standard)) else {
            return false;
        };
        let (start, end) = (shifted(start, self.bias(false)), shifted(end, self.bias(true)));
        // Im Süden liegt der Jahreswechsel im Sommer.
        if start < end { (start..end).contains(&time) } else { !(end..start).contains(&time) }
    }
    /// Minuten vor UTC, wenn Sommerzeit gilt oder nicht
    pub fn minutes_when(&self, summer: bool) -> i32 {
        self.bias(summer).saturating_neg()
    }
    /// Minuten, die Ortszeit vor UTC liegt
    pub fn minutes(&self, time: u64) -> i32 {
        self.bias(self.is_summer(time)).saturating_neg()
    }
    pub fn to_local(&self, time: u64) -> u64 {
        shifted(time, self.minutes(time))
    }
    /// Umkehrung, wenn bekannt ist, ob die Uhr auf Sommerzeit stand
    pub fn to_utc_from(&self, local: u64, summer: bool) -> u64 {
        shifted(local, self.bias(summer))
    }
    /// Umkehrung. Wie bei Windows gilt die doppelte Stunde im Herbst als Sommerzeit, und die im Frühling, die es nicht gibt, auch.
    pub fn to_utc(&self, local: u64) -> u64 {
        let year = year(local);
        let summer = match (change(year, &self.daylight), change(year, &self.standard)) {
            (Some(start), Some(end)) if start < end => (start..end).contains(&local),
            (Some(start), Some(end)) => !(end..start).contains(&local),
            _ => false,
        };
        self.to_utc_from(local, summer)
    }
}

#[cfg(test)]
mod tests {
    use super::PLACES;

    #[test]
    fn any_time_is_fine() {
        for zone in PLACES.iter().map(|place| place.zone()) {
            for time in [0, 1, i64::MAX as u64, i64::MAX as u64 + 1, u64::MAX - 1, u64::MAX] {
                let away = zone.to_local(time).abs_diff(time).max(zone.to_utc(time).abs_diff(time));
                assert!(away <= 14 * 60 * super::MINUTE as u64);
            }
        }
    }
}
