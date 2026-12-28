// SPDX-License-Identifier: GPL-2.0-or-later
//! Uhrzeit, Zeitzone und Zeitmessung
use crate::*;
use client::place;
use nt::zone::Zone;

const DAY: u64 = 24 * 3600 * 10_000_000;

/// Tage vom 1.3.0000 bis zum 1.1.1601, dem Beginn der Zeitrechnung von NT
const EPOCH: u64 = 584_694;

fn now() -> u64 {
    let mut time = 0;
    unsafe { NtQuerySystemTime(&mut time) };
    time
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemTimeAsFileTime(time: *mut nt::Full) {
    time.write_unaligned(now()); // FILETIME ist nur auf 4 Byte ausgerichtet
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemTimePreciseAsFileTime(time: *mut nt::Full) {
    GetSystemTimeAsFileTime(time);
}
fn counter() -> (u64, u64) {
    let (mut counter, mut frequency) = (0, 0);
    unsafe { NtQueryPerformanceCounter(&mut counter, &mut frequency) };
    (counter, frequency)
}
#[bridge::export]
pub unsafe extern "system" fn QueryPerformanceCounter(value: *mut nt::Full) -> i32 {
    value.write(counter().0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn QueryPerformanceFrequency(value: *mut nt::Full) -> i32 {
    value.write(counter().1);
    1
}
#[bridge::export]
pub extern "system" fn GetTickCount64() -> nt::Full {
    let (counter, frequency) = counter();
    (u128::from(counter) * 1000 / u128::from(frequency)) as u64
}
#[bridge::export]
pub extern "system" fn GetTickCount() -> u32 {
    GetTickCount64() as u32
}

/// Zeit seit dem Start in 100 ns. Schlafen kann der Rechner noch nicht, deshalb ist sie mit und ohne Schlaf gleich.
fn running() -> u64 {
    let (counter, frequency) = counter();
    (u128::from(counter) * 10_000_000 / u128::from(frequency)) as u64
}
#[bridge::export]
pub unsafe extern "system" fn QueryUnbiasedInterruptTime(time: *mut nt::Full) -> i32 {
    if time.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    time.write(running());
    1
}
#[bridge::export]
pub unsafe extern "system" fn QueryUnbiasedInterruptTimePrecise(time: *mut nt::Full) {
    time.write(running());
}
#[bridge::export]
pub unsafe extern "system" fn QueryInterruptTime(time: *mut nt::Full) {
    time.write(running());
}
#[bridge::export]
pub unsafe extern "system" fn QueryInterruptTimePrecise(time: *mut nt::Full) {
    time.write(running());
}

/// SYSTEMTIME: Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde, Millisekunde
type Parts = [u16; 8];
fn split(time: u64) -> Option<Parts> {
    let (days, rest) = (time / DAY, time % DAY / 10_000);
    // Tage seit dem 1.3.0000. Mit dem Jahresanfang im März steht der Schalttag am Ende.
    let shifted = days + EPOCH;
    let era = shifted / 146_097;
    let day = shifted % 146_097;
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = era * 400 + year + u64::from(month <= 2);
    if year > 30827 {
        return None;
    }
    Some([year, month, (days + 1) % 7, date, rest / 3_600_000, rest / 60_000 % 60, rest / 1000 % 60,
        rest % 1000].map(|part| part as u16))
}
fn join([year, month, _, date, hour, minute, second, milli]: Parts) -> Option<u64> {
    let [year, month, date] = [year, month, date].map(u64::from);
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let length = match month {
        2 => 28 + u64::from(leap),
        4 | 6 | 9 | 11 => 30,
        1..=12 => 31,
        _ => return None,
    };
    if !(1601..=30827).contains(&year) || !(1..=length).contains(&date) || hour > 23 || minute > 59
        || second > 59 || milli > 999 {
        return None;
    }
    let (y, m) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = 365 * y + y / 4 - y / 100 + y / 400 + (153 * m + 2) / 5 + date - 1 - EPOCH;
    let millis = ((u64::from(hour) * 60 + u64::from(minute)) * 60 + u64::from(second)) * 1000 + u64::from(milli);
    Some(days * DAY + millis * 10_000)
}
#[bridge::export]
pub unsafe extern "system" fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut Parts) -> i32 {
    match split(time.read_unaligned()) {
        Some(new) => {
            parts.write(new);
            1
        }
        None => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn SystemTimeToFileTime(parts: *const Parts, time: *mut nt::Full) -> i32 {
    match join(parts.read()) {
        Some(new) => {
            time.write_unaligned(new);
            1
        }
        None => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetSystemTime(parts: *mut Parts) {
    FileTimeToSystemTime(&now(), parts);
}
#[bridge::export]
pub unsafe extern "system" fn GetLocalTime(parts: *mut Parts) {
    FileTimeToSystemTime(&place().zone().to_local(now()), parts);
}
/// Laut Doku zählt hier, ob jetzt Sommerzeit ist, nicht zu der genannten Zeit.
pub fn shift_now() -> i64 {
    i64::from(place().zone().minutes(now())) * 600_000_000
}
#[bridge::export]
pub unsafe extern "system" fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32 {
    local.write_unaligned(time.read_unaligned().saturating_add_signed(shift_now()));
    1
}
#[bridge::export]
pub unsafe extern "system" fn LocalFileTimeToFileTime(local: *const nt::Full, time: *mut nt::Full) -> i32 {
    time.write_unaligned(local.read_unaligned().saturating_add_signed(-shift_now()));
    1
}
unsafe fn convert_parts(zone: *const Zone, from: *const Parts, to: *mut Parts, work: impl Fn(&Zone, u64) -> u64) -> i32 {
    let zone = if zone.is_null() { place().zone() } else { zone.read_unaligned() };
    match join(from.read()) {
        Some(time) => FileTimeToSystemTime(&work(&zone, time), to),
        None => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn SystemTimeToTzSpecificLocalTime(zone: *const Zone, time: *const Parts, local: *mut Parts) -> i32 {
    convert_parts(zone, time, local, |zone, time| zone.to_local(time))
}
#[bridge::export]
pub unsafe extern "system" fn TzSpecificLocalTimeToSystemTime(zone: *const Zone, local: *const Parts, time: *mut Parts) -> i32 {
    convert_parts(zone, local, time, |zone, local| zone.to_utc(local))
}
#[bridge::export]
pub unsafe extern "system" fn GetTimeZoneInformation(zone: *mut Zone) -> u32 {
    let own = place().zone();
    zone.write_unaligned(own);
    // 0: Hier gibt es keine Sommerzeit.
    if own.daylight[1] == 0 { 0 } else { 1 + u32::from(own.is_summer(now())) }
}
/// DYNAMIC_TIME_ZONE_INFORMATION: wie `Zone`, dahinter der Name in der Registry und ob die Sommerzeit abgeschaltet ist. Wir kennen je Zone
/// nur die Regeln von heute, sie gelten also für jedes Jahr. Ohne Zeiger ist die eingestellte Zone gemeint.
unsafe fn chosen(dynamic: *const Zone) -> Option<Zone> {
    if dynamic.is_null() {
        return Some(place().zone());
    }
    let key = core::slice::from_raw_parts(dynamic.add(1).cast::<u16>(), 128);
    let key = key.split(|&unit| unit == 0).next().unwrap_or(key);
    if key.is_empty() {
        return Some(dynamic.read_unaligned());
    }
    let mut zone = nt::zone::PLACES.iter().find(|place| place.windows.encode_utf16().eq(key.iter().copied()))?.zone();
    if dynamic.cast::<u8>().add(DYNAMIC_OFF).read() != 0 {
        (zone.standard, zone.daylight, zone.daylight_bias) = ([0; 8], [0; 8], zone.standard_bias);
    }
    Some(zone)
}
const DYNAMIC_OFF: usize = size_of::<Zone>() + 256;
#[bridge::export]
pub unsafe extern "system" fn GetTimeZoneInformationForYear(_year: u16, dynamic: *const Zone, zone: *mut Zone) -> i32 {
    let Some(found) = chosen(dynamic) else { return fail(2) };
    zone.write_unaligned(found);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SystemTimeToTzSpecificLocalTimeEx(dynamic: *const Zone, time: *const Parts, local: *mut Parts) -> i32 {
    let Some(zone) = chosen(dynamic) else { return fail(2) };
    convert_parts(&zone, time, local, |zone, time| zone.to_local(time))
}
#[bridge::export]
pub unsafe extern "system" fn TzSpecificLocalTimeToSystemTimeEx(dynamic: *const Zone, local: *const Parts, time: *mut Parts) -> i32 {
    let Some(zone) = chosen(dynamic) else { return fail(2) };
    convert_parts(&zone, local, time, |zone, local| zone.to_utc(local))
}
#[bridge::export]
pub unsafe extern "system" fn GetDynamicTimeZoneInformation(zone: *mut Zone) -> u32 {
    // Dahinter: Name in der Registry mit 128 Zeichen, dann ob die Sommerzeit abgeschaltet ist
    let key = zone.add(1).cast::<u16>();
    key.write_bytes(0, 130);
    for (i, unit) in place().windows.encode_utf16().enumerate() {
        key.add(i).write(unit);
    }
    GetTimeZoneInformation(zone)
}
/// Die Uhr stellt nur der Benutzer in den Einstellungen, kein Programm.
macro_rules! forbidden {
    ($($name:ident)*) => {$(
        #[bridge::export]
        pub extern "system" fn $name(_value: u64) -> i32 {
            fail(1314) // ERROR_PRIVILEGE_NOT_HELD
        }
    )*};
}
forbidden!(SetSystemTime SetLocalTime SetTimeZoneInformation SetDynamicTimeZoneInformation);
#[bridge::export]
pub unsafe extern "system" fn CompareFileTime(a: *const nt::Full, b: *const nt::Full) -> i32 {
    a.read_unaligned().cmp(&b.read_unaligned()) as i32
}

/// Datum und Uhrzeit wie auf FAT-Datenträgern, auf zwei Sekunden genau
#[bridge::export]
pub unsafe extern "system" fn FileTimeToDosDateTime(time: *const nt::Full, date: *mut u16, clock: *mut u16) -> i32 {
    // Aufgerundet, sonst wäre die Kopie einer Datei älter als das Original.
    let Some([year, month, _, day, hour, minute, second, _]) = split(time.read_unaligned().saturating_add(19_999_999))
        .filter(|parts| (1980..2108).contains(&parts[0])) else { return fail(ERROR_INVALID_PARAMETER) };
    date.write_unaligned((year - 1980) << 9 | month << 5 | day);
    clock.write_unaligned(hour << 11 | minute << 5 | second / 2);
    1
}
#[bridge::export]
pub unsafe extern "system" fn DosDateTimeToFileTime(date: u16, clock: u16, time: *mut nt::Full) -> i32 {
    SystemTimeToFileTime(&[1980 + (date >> 9), date >> 5 & 15, 0, date & 31, clock >> 11, clock >> 5 & 63,
        (clock & 31) * 2, 0], time)
}
