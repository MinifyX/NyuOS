// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeiten als Zahl der Tage seit dem 30. Dezember 1899, und was es noch nicht gibt.

/// SYSTEMTIME: Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde, Millisekunde
#[bridge::export]
pub unsafe extern "system" fn SystemTimeToVariantTime(time: *const [u16; 8], days: *mut f64) -> i32 {
    let [year, month, _, day, hour, minute, second, _] = time.read_unaligned().map(i64::from);
    // Zweistellige Jahre meinen bis 29 das Jahrhundert ab 2000.
    let year = match year { 0..=29 => 2000 + year, 30..=99 => 1900 + year, _ => year };
    // Einen 30. Februar nimmt auch Windows an und zählt in den März weiter.
    if year > 9999 || !(1..=12).contains(&month) || day > 31 || hour > 23 || minute > 59 || second > 59 {
        return 0;
    }
    // Das Jahr beginnt hier im März, dann steht der Schalttag am Ende.
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let date = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + day - 1 - 693_899;
    let part = (3600 * hour + 60 * minute + second) as f64 / 86400.0;
    // Vor dem ersten Tag läuft die Uhrzeit trotzdem vorwärts.
    days.write_unaligned(if date < 0 { date as f64 - part } else { date as f64 + part });
    1
}
/// Beschreibungen von Schnittstellen kann noch niemand lesen.
#[bridge::export]
pub unsafe extern "system" fn LoadTypeLib(_file: *const u16, library: *mut u64) -> u32 {
    const CANNOT_LOAD: u32 = 0x8002_9c4a;
    if library.is_null() {
        return 0x8007_0057;
    }
    library.cast::<nt::Word>().write(0);
    CANNOT_LOAD
}
#[bridge::export]
pub extern "system" fn LoadRegTypeLib(_: nt::Values<5>) -> u32 {
    0x8002_801d // TYPE_E_LIBNOTREGISTERED
}
/// Rückwärts, auf die Sekunde gerundet
#[bridge::export]
pub unsafe extern "system" fn VariantTimeToSystemTime(days: f64, time: *mut [u16; 8]) -> i32 {
    if !(-657_435.0 < days && days < 2_958_466.0) {
        return 0;
    }
    let mut date = days as i64;
    let mut second = ((days - date as f64).abs() * 86400.0 + 0.5) as i64;
    if second >= 86400 {
        (date, second) = (date + 1, second - 86400);
    }
    // Tage seit dem 1. März des Jahres 0
    let from_zero = date + 693_899;
    let (era, inside) = (from_zero.div_euclid(146_097), from_zero.rem_euclid(146_097));
    let year = (inside - inside / 1460 + inside / 36524 - inside / 146_096) / 365;
    let day = inside - (365 * year + year / 4 - year / 100);
    let part = (5 * day + 2) / 153;
    let month = if part < 10 { part + 3 } else { part - 9 };
    let year = year + 400 * era + i64::from(month <= 2);
    let day = day - (153 * part + 2) / 5 + 1;
    let weekday = (date + 6).rem_euclid(7); // Der 30. Dezember 1899 war ein Samstag.
    time.write_unaligned([year, month, weekday, day, second / 3600, second / 60 % 60, second % 60, 0].map(|value| value as u16));
    1
}
