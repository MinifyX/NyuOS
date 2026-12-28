// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeit seit 1970 und ihre Zerlegung
use crate::*;
use alloc::{format, string::String};
use base::text;
use core::ptr::null_mut;
use client::place;

/// Sekunden vom 1.1.1601 bis zum 1.1.1970
pub const EPOCH: u64 = 11_644_473_600;

#[bridge::export]
pub unsafe extern "C" fn _time64(target: *mut i64) -> nt::FullSigned {
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let time = (now / 10_000_000) as i64 - EPOCH as i64;
    if !target.is_null() {
        target.write(time);
    }
    time
}
#[cfg(not(target_arch = "x86"))]
#[bridge::export]
pub unsafe extern "C" fn time(target: *mut i64) -> i64 {
    _time64(target)
}
/// Millisekunden seit dem Start des Programms, wie bei Microsoft in echter Zeit.
#[bridge::export]
pub unsafe extern "C" fn clock() -> i32 {
    let ([mut start, mut end, mut kernel, mut user], mut now) = ([0; 4], 0);
    GetProcessTimes(nt::CURRENT_PROCESS, &mut start, &mut end, &mut kernel, &mut user);
    GetSystemTimeAsFileTime(&mut now);
    (now.saturating_sub(start) / 10_000) as i32
}

/// Tage vom 1.3.0000 bis zum 1.1.1970
const DAYS: i64 = 719_468;
fn split(time: i64) -> Option<[i32; 9]> {
    if !(0..=32_535_215_999).contains(&time) {
        return None;
    }
    let (days, rest) = (time / 86_400, (time % 86_400) as i32);
    let shifted = days + DAYS;
    let (era, day) = (shifted / 146_097, shifted % 146_097);
    let year = (day - day / 1460 + day / 36_524 - day / 146_096) / 365;
    let day = day - (365 * year + year / 4 - year / 100);
    let month = (5 * day + 2) / 153;
    let date = day - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 2 } else { month - 10 }; // 0 = Januar
    let year = era * 400 + year + i64::from(month < 2);
    let since = days - start_of_year(year);
    Some([rest % 60, rest / 60 % 60, rest / 3600, date as i32, month as i32, (year - 1900) as i32,
        ((days + 4) % 7) as i32, since as i32, 0])
}
/// Tage von 1970 bis zum 1. Januar des Jahres
fn start_of_year(year: i64) -> i64 {
    let y = year - 1;
    365 * y + y / 4 - y / 100 + y / 400 + 306 - DAYS
}
#[bridge::export]
pub unsafe extern "C" fn _gmtime64(time: *const i64) -> *mut [i32; 9] {
    match split(time.read()) {
        Some(parts) => {
            own().time = parts;
            &mut own().time
        }
        None => {
            set_errno(code::EINVAL);
            null_mut()
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn _localtime64(time: *const i64) -> *mut [i32; 9] {
    let parts = &mut own().time;
    if _localtime64_s(parts, time) == 0 { parts } else { null_mut() }
}
/// Zählung von NT, für die Zeitzone
fn ticks(time: i64) -> u64 {
    time.saturating_add(EPOCH as i64).max(0) as u64 * 10_000_000
}
fn split_local(time: i64) -> Option<[i32; 9]> {
    split(time)?;
    let zone = place().zone();
    let mut parts = split((time + i64::from(zone.minutes(ticks(time))) * 60).max(0))?;
    parts[8] = zone.is_summer(ticks(time)).into();
    Some(parts)
}
/// Nimmt auch Werte außerhalb der üblichen Grenzen an und rechnet sie um.
#[bridge::export]
pub unsafe extern "C" fn _mktime64(parts: *mut [i32; 9]) -> nt::FullSigned {
    let local = join(&*parts);
    if local < -86_400 {
        return -1;
    }
    let time = match (*parts)[8] {
        ..0 => place().zone().to_utc(ticks(local)),
        summer => place().zone().to_utc_from(ticks(local), summer != 0),
    };
    let time = (time / 10_000_000) as i64 - EPOCH as i64;
    give_back(parts, time, split_local(time))
}
unsafe fn give_back(parts: *mut [i32; 9], time: i64, new: Option<[i32; 9]>) -> i64 {
    match new {
        Some(new) => {
            *parts = new;
            time
        }
        None => -1,
    }
}
fn join(parts: &[i32; 9]) -> i64 {
    let [second, minute, hour, date, month, year, ..] = (*parts).map(i64::from);
    let (year, month) = (year + 1900 + month.div_euclid(12), month.rem_euclid(12));
    const BEFORE: [i64; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = start_of_year(year) + BEFORE[month as usize] + i64::from(leap && month > 1) + date - 1;
    ((days * 24 + hour) * 60 + minute) * 60 + second
}
#[bridge::export]
pub unsafe extern "C" fn asctime(parts: *const [i32; 9]) -> *mut u8 {
    let [second, minute, hour, date, month, year, weekday, ..] = *parts;
    let short = |names: &[&'static str], at: i32| pick(names, at).get(..3).unwrap_or("???");
    let text = format!("{} {} {date:02} {hour:02}:{minute:02}:{second:02} {}\n\0", short(&DAY_NAMES, weekday),
        short(&MONTHS, month), i64::from(year) + 1900);
    let target = &mut own().text;
    let length = text.len().min(31);
    target[..length].copy_from_slice(&text.as_bytes()[..length]);
    target.as_mut_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn _ctime64(time: *const i64) -> *mut u8 {
    let parts = _localtime64(time);
    if parts.is_null() { null_mut() } else { asctime(parts) }
}

const DAY_NAMES: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September",
    "October", "November", "December"];
fn pick(names: &[&'static str], at: i32) -> &'static str {
    usize::try_from(at).ok().and_then(|at| names.get(at)).unwrap_or(&"???")
}
/// Jahr und Woche nach ISO 8601: Woche 1 enthält den ersten Donnerstag.
fn iso(year: i64, weekday: i64, day: i64) -> (i64, i64) {
    let week = (day - (weekday + 6) % 7 + 10) / 7;
    let weeks = |year: i64| {
        let first = (start_of_year(year) + 4).rem_euclid(7);
        if first == 4 || first == 3 && start_of_year(year + 1) - start_of_year(year) == 366 { 53 } else { 52 }
    };
    match week {
        0 => (year - 1, weeks(year - 1)),
        53 if weeks(year) == 52 => (year + 1, 1),
        week => (year, week),
    }
}
fn formatted(format: &str, parts: &[i32; 9]) -> Option<String> {
    let [second, minute, hour, date, month, year, weekday, day, _] = parts.map(i64::from);
    let year = year + 1900;
    let (weekday_name, month_name) = (pick(&DAY_NAMES, weekday as i32), pick(&MONTHS, month as i32));
    let short = |name: &'static str| name.get(..3).unwrap_or(name);
    let twelve = (hour + 11) % 12 + 1;
    let half = if hour < 12 { "AM" } else { "PM" };
    let mut out = String::new();
    let mut chars = format.chars();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let mut kind = chars.next()?;
        // `#` lässt führende Nullen weg, `E` und `O` ändern hier nichts.
        let plain = kind == '#';
        if matches!(kind, '#' | 'E' | 'O') {
            kind = chars.next()?;
        }
        let number = |value: i64, digits: usize| if plain { format!("{value}") } else { format!("{value:0digits$}") };
        let again = |format: &str| formatted(format, parts);
        out += &match kind {
            '%' => "%".into(),
            'n' => "\n".into(),
            't' => "\t".into(),
            'a' => short(weekday_name).into(),
            'A' => weekday_name.into(),
            'b' | 'h' => short(month_name).into(),
            'B' => month_name.into(),
            'c' if plain => again("%A, %B %d, %Y %H:%M:%S")?,
            'c' => again("%a %b %e %H:%M:%S %Y")?,
            'C' => number(year / 100, 2),
            'd' => number(date, 2),
            'D' => again(if plain { "%#m/%#d/%y" } else { "%m/%d/%y" })?,
            'e' => format!("{date:2}"),
            'F' => again(if plain { "%Y-%#m-%#d" } else { "%Y-%m-%d" })?,
            'g' => number(iso(year, weekday, day).0 % 100, 2),
            'G' => number(iso(year, weekday, day).0, 4),
            'H' => number(hour, 2),
            'I' => number(twelve, 2),
            'j' => number(day + 1, 3),
            'm' => number(month + 1, 2),
            'M' => number(minute, 2),
            'p' => half.into(),
            'r' => again(if plain { "%#I:%#M:%#S %p" } else { "%I:%M:%S %p" })?,
            'R' => again(if plain { "%#H:%#M" } else { "%H:%M" })?,
            'S' => number(second, 2),
            'T' if plain => again("%#H:%#M:%#S")?,
            'T' | 'X' => again("%H:%M:%S")?,
            'u' => format!("{}", (weekday + 6) % 7 + 1),
            'U' => number((day + 7 - weekday) / 7, 2),
            'V' => number(iso(year, weekday, day).1, 2),
            'w' => format!("{weekday}"),
            'W' => number((day + 7 - (weekday + 6) % 7) / 7, 2),
            'x' if plain => again("%A, %B %d, %Y")?,
            'x' => again("%m/%d/%y")?,
            'y' => number(year.rem_euclid(100), 2),
            'Y' => format!("{year}"),
            'z' => {
                let minutes = place().zone().minutes_when(parts[8] > 0);
                format!("{}{:02}{:02}", if minutes < 0 { '-' } else { '+' }, minutes.abs() / 60, minutes.abs() % 60)
            }
            'Z' => {
                place().names[usize::from(parts[8] > 0)].into()
            }
            _ => {
                set_errno(code::EINVAL);
                return None;
            }
        };
    }
    Some(out)
}
unsafe fn write_time<T: Copy + Default>(units: &[T], to: *mut T, room: usize) -> usize {
    if units.len() >= room {
        if room > 0 {
            to.write(T::default());
        }
        set_errno(code::ERANGE);
        return 0;
    }
    string::put(to, units, Some(T::default()));
    units.len()
}
#[bridge::export]
pub unsafe extern "C" fn strftime(to: *mut u8, room: usize, format: *const u8, parts: *const [i32; 9]) -> usize {
    let format: String = text::from_utf8(text::slice(format)).collect();
    formatted(&format, &*parts).map_or(0, |text| write_time(text.as_bytes(), to, room))
}
#[bridge::export]
pub unsafe extern "C" fn wcsftime(to: *mut u16, room: usize, format: *const u16, parts: *const [i32; 9]) -> usize {
    let format: String = text::from_utf16(text::slice(format)).collect();
    let text = formatted(&format, &*parts);
    text.map_or(0, |text| write_time(&text.encode_utf16().collect::<alloc::vec::Vec<_>>(), to, room))
}
#[bridge::export]
pub unsafe extern "C" fn _strftime_l(to: *mut u8, room: usize, format: *const u8, parts: *const [i32; 9], _locale: u64)
    -> usize {
    strftime(to, room, format, parts)
}

#[bridge::export]
pub unsafe extern "C" fn _gmtime64_s(to: *mut [i32; 9], time: *const i64) -> i32 {
    store(to, split(time.read()))
}
unsafe fn store(to: *mut [i32; 9], parts: Option<[i32; 9]>) -> i32 {
    to.write(parts.unwrap_or([-1; 9]));
    if parts.is_some() {
        return 0;
    }
    set_errno(code::EINVAL);
    code::EINVAL
}
#[bridge::export]
pub unsafe extern "C" fn _localtime64_s(to: *mut [i32; 9], time: *const i64) -> i32 {
    store(to, split_local(time.read()))
}
#[bridge::export]
pub unsafe extern "C" fn _mkgmtime64(parts: *mut [i32; 9]) -> nt::FullSigned {
    let time = join(&*parts);
    give_back(parts, time, split(time))
}
#[bridge::export]
pub unsafe extern "C" fn asctime_s(to: *mut u8, room: usize, parts: *const [i32; 9]) -> i32 {
    wide::strcpy_s(to, room, asctime(parts))
}
#[bridge::export]
pub unsafe extern "C" fn _ctime64_s(to: *mut u8, room: usize, time: *const i64) -> i32 {
    let text = _ctime64(time);
    if text.is_null() { code::EINVAL } else { wide::strcpy_s(to, room, text) }
}
#[bridge::export]
pub extern "C" fn _difftime64(end: nt::FullSigned, start: nt::FullSigned) -> f64 {
    (end - start) as f64
}
#[cfg(not(target_arch = "x86"))]
#[bridge::export]
pub extern "C" fn difftime(end: i64, start: i64) -> f64 {
    _difftime64(end, start)
}
/// Sekunden und Nanosekunden seit 1970
#[bridge::export]
pub unsafe extern "C" fn _timespec64_get(to: *mut [i64; 2], base: i32) -> i32 {
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    let [seconds, nanoseconds] = [now / 10_000_000 - EPOCH, now % 10_000_000 * 100];
    // Der zweite Wert ist nur 4 Byte groß, dahinter ist Füllung.
    to.write([seconds as i64, nanoseconds as i64]);
    base
}
/// Sekunden, Millisekunden, Abstand zu UTC, Sommerzeit
#[bridge::export]
pub unsafe extern "C" fn _ftime64(to: *mut (i64, [i16; 4])) {
    let mut now = 0;
    GetSystemTimeAsFileTime(&mut now);
    (*to).0 = (now / 10_000_000) as i64 - EPOCH as i64;
    let zone = place().zone();
    (*to).1 = [(now / 10_000 % 1000) as i16, zone.bias as i16, zone.is_summer(now).into(), 0];
}
#[bridge::export]
pub unsafe extern "C" fn _ftime64_s(to: *mut (i64, [i16; 4])) -> i32 {
    _ftime64(to);
    0
}

/// Übernimmt die eingestellte Zeitzone in die Variablen für alte Programme. Läuft auch beim Laden.
#[bridge::export]
pub extern "C" fn _tzset() {
    let place = place();
    unsafe {
        _timezone = -place.east * 60;
        _daylight = (place.zone().daylight[1] != 0).into();
        for (i, name) in place.names.iter().enumerate() {
            let to = (&raw mut NAMES).cast::<[u8; 64]>().add(i).cast::<u8>();
            let length = name.len().min(63);
            core::ptr::copy_nonoverlapping(name.as_ptr(), to, length);
            to.add(length).write(0);
        }
    }
}
/// Sekunden bis UTC, ob es Sommerzeit gibt, und um wie viele Sekunden sie verschiebt
#[no_mangle]
pub static mut _timezone: i32 = -3600;
#[no_mangle]
pub static mut _daylight: i32 = 1;
#[no_mangle]
pub static mut _dstbias: i32 = -3600;
static mut NAMES: [[u8; 64]; 2] = [[0; 64]; 2];
#[bridge::export]
pub extern "C" fn __timezone() -> *mut i32 {
    &raw mut _timezone
}
#[bridge::export]
pub extern "C" fn __daylight() -> *mut i32 {
    &raw mut _daylight
}
#[bridge::export]
pub extern "C" fn __dstbias() -> *mut i32 {
    &raw mut _dstbias
}
pub struct Names([*const u8; 2]);
unsafe impl Sync for Names {}
#[no_mangle]
pub static _tzname: Names = Names([(&raw const NAMES).cast(), unsafe { (&raw const NAMES).cast::<u8>().add(64) }]);
#[bridge::export]
pub extern "C" fn __tzname() -> *const *const u8 {
    _tzname.0.as_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn _get_tzname(length: *mut usize, to: *mut u8, room: usize, which: i32) -> i32 {
    let Some(&name) = usize::try_from(which).ok().and_then(|which| _tzname.0.get(which)) else {
        set_errno(code::EINVAL);
        return code::EINVAL;
    };
    length.write(text::slice(name).len() + 1);
    if to.is_null() { 0 } else { wide::strcpy_s(to, room, name) }
}
#[bridge::export]
pub unsafe extern "C" fn _get_timezone(to: *mut i32) -> i32 {
    to.write(_timezone);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_daylight(to: *mut i32) -> i32 {
    to.write(_daylight);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_dstbias(to: *mut i32) -> i32 {
    to.write(_dstbias);
    0
}

// Dasselbe mit Zeiten in 4 Byte. Sie reichen bis zum 18.1.2038.

fn short(time: i64) -> i32 {
    i32::try_from(time).unwrap_or_else(|_| {
        set_errno(code::EINVAL);
        -1
    })
}
#[bridge::export]
pub unsafe extern "C" fn _time32(target: *mut i32) -> i32 {
    let time = short(_time64(null_mut()));
    if !target.is_null() {
        target.write(time);
    }
    time
}
macro_rules! four_bytes {
    ($($name:ident = $wide:ident($($before:ident: $kind:ty,)*) -> $result:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name($($before: $kind,)* time: *const i32) -> $result {
            $wide($($before,)* &time.read().into())
        }
    )* };
}
four_bytes! {
    _gmtime32 = _gmtime64() -> *mut [i32; 9];
    _localtime32 = _localtime64() -> *mut [i32; 9];
    _gmtime32_s = _gmtime64_s(to: *mut [i32; 9],) -> i32;
    _localtime32_s = _localtime64_s(to: *mut [i32; 9],) -> i32;
    _ctime32 = _ctime64() -> *mut u8;
    _ctime32_s = _ctime64_s(to: *mut u8, room: usize,) -> i32;
    _wctime32 = _wctime64() -> *const u16;
    _wctime32_s = _wctime64_s(to: *mut u16, room: usize,) -> i32;
}
#[bridge::export]
pub unsafe extern "C" fn _mktime32(parts: *mut [i32; 9]) -> i32 {
    // Der letzte volle Tag, den 32 Bit fassen, endet am 18. Januar 2038.
    let time = _mktime64(parts);
    if time > 0x7fff_d27f { short(i64::MAX) } else { short(time) }
}
#[bridge::export]
pub unsafe extern "C" fn _mkgmtime32(parts: *mut [i32; 9]) -> i32 {
    short(_mkgmtime64(parts))
}
#[bridge::export]
pub extern "C" fn _difftime32(end: i32, start: i32) -> f64 {
    f64::from(end) - f64::from(start)
}
#[bridge::export]
pub unsafe extern "C" fn _ftime32(to: *mut (i32, [i16; 4])) {
    let mut long = (0, [0; 4]);
    _ftime64(&mut long);
    to.write((short(long.0), long.1));
}
#[bridge::export]
pub unsafe extern "C" fn _ftime32_s(to: *mut (i32, [i16; 4])) -> i32 {
    _ftime32(to);
    0
}

// Zeiten als breiter Text, dazu Datum und Uhrzeit von jetzt

/// Nur für Texte aus ASCII
unsafe fn widened(text: *const u8) -> *const u16 {
    if text.is_null() {
        return core::ptr::null();
    }
    let place = &mut own().wide_message;
    *place = text::slice(text).iter().map(|&c| c.into()).chain([0]).collect();
    place.as_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn _wasctime(parts: *const [i32; 9]) -> *const u16 {
    widened(asctime(parts))
}
#[bridge::export]
pub unsafe extern "C" fn _wasctime_s(to: *mut u16, room: usize, parts: *const [i32; 9]) -> i32 {
    wide::wcscpy_s(to, room, _wasctime(parts))
}
#[bridge::export]
pub unsafe extern "C" fn _wctime64(time: *const i64) -> *const u16 {
    widened(_ctime64(time))
}
#[bridge::export]
pub unsafe extern "C" fn _wctime64_s(to: *mut u16, room: usize, time: *const i64) -> i32 {
    let text = _wctime64(time);
    if text.is_null() { code::EINVAL } else { wide::wcscpy_s(to, room, text) }
}
unsafe fn stamp(date: bool) -> [u8; 9] {
    let [second, minute, hour, day, month, year, ..] = split_local(_time64(null_mut())).unwrap_or_default();
    let text = match date {
        true => format!("{:02}/{day:02}/{:02}\0", month + 1, year % 100),
        false => format!("{hour:02}:{minute:02}:{second:02}\0"),
    };
    text.as_bytes().try_into().unwrap_or_default()
}
macro_rules! stamps {
    ($($plain:ident $checked:ident $wide:ident $wide_checked:ident $date:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $plain(to: *mut u8) -> *mut u8 {
            string::put(to, &stamp($date), None);
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $checked(to: *mut u8, room: usize) -> i32 {
            wide::strcpy_s(to, room, stamp($date).as_ptr())
        }
        #[bridge::export]
        pub unsafe extern "C" fn $wide(to: *mut u16) -> *mut u16 {
            string::put(to, &stamp($date).map(u16::from), None);
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $wide_checked(to: *mut u16, room: usize) -> i32 {
            wide::wcscpy_s(to, room, stamp($date).map(u16::from).as_ptr())
        }
    )* };
}
stamps! { _strdate _strdate_s _wstrdate _wstrdate_s true; _strtime _strtime_s _wstrtime _wstrtime_s false; }

// Namen für die C++-Bibliothek: ":Sun:Sunday:Mon:…", der Aufrufer gibt den Speicher frei.

fn name_list(names: &[&str]) -> alloc::string::String {
    names.iter().map(|name| format!(":{}:{name}", &name[..3])).collect::<alloc::string::String>() + "\0"
}
unsafe fn handed_over<T: Copy>(units: &[T]) -> *mut T {
    let place = memory::malloc(size_of_val(units)).cast::<T>();
    if !place.is_null() {
        string::put(place, units, None);
    }
    place
}
#[bridge::export]
pub unsafe extern "C" fn _Getdays() -> *mut u8 {
    handed_over(name_list(&DAY_NAMES).as_bytes())
}
#[bridge::export]
pub unsafe extern "C" fn _Getmonths() -> *mut u8 {
    handed_over(name_list(&MONTHS).as_bytes())
}
#[bridge::export]
pub unsafe extern "C" fn _W_Getdays() -> *mut u16 {
    handed_over(&name_list(&DAY_NAMES).encode_utf16().collect::<alloc::vec::Vec<_>>())
}
#[bridge::export]
pub unsafe extern "C" fn _W_Getmonths() -> *mut u16 {
    handed_over(&name_list(&MONTHS).encode_utf16().collect::<alloc::vec::Vec<_>>())
}
/// Undurchsichtig, nur für `_Strftime`. Die Namen stehen fest, also braucht es keinen Inhalt.
#[bridge::export]
pub unsafe extern "C" fn _Gettnames() -> *mut u8 {
    memory::calloc(1, 0x160)
}
