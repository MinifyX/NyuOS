// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen zerlegen, zusammensetzen und säubern, dazu Zeiten als Text
use crate::{errors::*, sys::{Letters, Letters::*}, yes};
use alloc::{format, string::String};
use core::ops::Range;
use http::{date::Date, uri::{self, Bad, Clean}, url::unescape};

/// URL_COMPONENTS, für „A“ und „W“ gleich
#[repr(C)]
pub struct Components {
    size: u32,
    scheme: Text<i32>,
    host: Text<u16>,
    user: Text,
    password: Text,
    path: Text,
    extra: Text,
}
/// Text und was hinter seiner Länge steht: beim Protokoll dessen Nummer, beim Rechner der Port. Ohne das läge dazwischen eine Lücke, die es bei Windows nicht gibt.
#[repr(C)]
struct Text<T = ()> {
    at: nt::Word,
    length: u32,
    more: T,
}
const _: () = assert!(size_of::<Components>() == if size_of::<nt::Word>() == 8 { 104 } else { 60 });
const DECODE: u32 = 0x1000_0000;
const ESCAPE: u32 = 0x8000_0000;

impl<T> Text<T> {
    unsafe fn read(&self, letters: Letters) -> Option<String> {
        letters.read(self.at as *const u8, (self.length != 0).then_some(self.length))
    }
    fn parts(&mut self) -> (&mut nt::Word, &mut u32) {
        (&mut self.at, &mut self.length)
    }
}
pub fn bad(bad: Bad) -> u32 {
    if bad == Bad::Scheme { UNRECOGNIZED_SCHEME } else { INVALID_URL }
}
/// Wie viele Einheiten der Text in der Fassung des Programms hat
fn units(letters: Letters, text: &str) -> usize {
    letters.bytes(text).len() / letters.size() - 1
}
unsafe fn crack(letters: Letters, url: *const u8, length: u32, flags: u32, parts: *mut Components) -> Result<(), u32> {
    let Some(parts) = parts.as_mut().filter(|parts| parts.size as usize == size_of::<Components>()) else { return Err(INVALID_PARAMETER) };
    let text = letters.read(url, (length != 0).then_some(length)).ok_or(INVALID_PARAMETER)?;
    let fields = [parts.host.at, parts.user.at, parts.password.at, parts.path.at, parts.extra.at].into_iter().zip([parts.host.length, parts.user.length, parts.password.length, parts.path.length, parts.extra.length]);
    // Umgeschriebenes kann nicht mehr auf den ursprünglichen Text zeigen.
    if flags & (DECODE | ESCAPE) != 0 && fields.into_iter().any(|(at, length)| at == 0 && length != 0) {
        return Err(INVALID_PARAMETER);
    }
    let mut found = uri::split(&text).map_err(bad)?;
    if found.kind == uri::FILE {
        if !text[found.scheme.end + 1..].starts_with("//") {
            return Err(UNRECOGNIZED_SCHEME);
        }
        // Ein fremder Rechner gehört hier zum Pfad.
        found.path.start = found.host.take().map_or(found.path.start, |host| host.start);
    }
    (parts.scheme.more, parts.host.more) = (found.kind, found.port);
    // Wer den Rest nicht einzeln will, bekommt ihn am Pfad.
    let path = if parts.extra.at == 0 && parts.extra.length == 0 { found.path.start..found.extra.end } else { found.path.clone() };
    let mut result = Ok(());
    let mut give = |(at, length): (&mut nt::Word, &mut u32), range: Option<Range<usize>>, is_file: bool| {
        if *length == 0 {
            return;
        }
        let value = range.clone().map_or("", |range| &text[range]);
        if *at == 0 {
            (*at, *length) = range.map_or((0, 0), |range| ((url as usize + units(letters, &text[..range.start]) * letters.size()) as nt::Word, units(letters, value) as u32));
            return;
        }
        let whole = units(letters, value) as u32;
        let is_shared = is_file && !value.starts_with(['/', '\\']) && !value.is_empty();
        let value = if is_file { format!("{}{}", if is_shared { "\\\\" } else { "" }, uri::file(value)) } else if flags & DECODE != 0 { unescape(value) } else { value.into() };
        let (bytes, fits) = letters.write(&value, *at as *mut u8, *length as usize * letters.size());
        let count = bytes / letters.size() as u32;
        // Umgeschriebenes meldet Windows so lang, wie es vorher war.
        *length = if !fits { count } else if is_file { count - 1 } else { whole };
        if !fits {
            result = Err(INSUFFICIENT_BUFFER);
        }
    };
    let extra = Some(found.extra).filter(|extra| !extra.is_empty());
    give(parts.scheme.parts(), Some(found.scheme), false);
    give(parts.host.parts(), found.host, false);
    give(parts.user.parts(), found.user, false);
    give(parts.password.parts(), found.password, false);
    give(parts.path.parts(), Some(path), found.kind == uri::FILE);
    give(parts.extra.parts(), extra, false);
    result
}
unsafe fn create(letters: Letters, parts: *const Components, flags: u32, buffer: *mut u8, length: *mut u32) -> Result<(), u32> {
    let Some(parts) = parts.as_ref().filter(|parts| parts.size as usize == size_of::<Components>() && !length.is_null()) else { return Err(INVALID_PARAMETER) };
    let named = parts.scheme.read(letters);
    let known = uri::scheme(parts.scheme.more).or_else(|| uri::scheme(uri::kind(named.as_deref()?)));
    let scheme = named.unwrap_or_else(|| known.map_or("http", |one| one.0).into());
    let mut text = format!("{scheme}:");
    if parts.scheme.more != 7 {
        text += "//";
    }
    if let Some(host) = parts.host.read(letters) {
        if let Some(user) = parts.user.read(letters) {
            text += &user;
            if let Some(password) = parts.password.read(letters) {
                text += &format!(":{password}");
            }
            text.push('@');
        }
        text += &host;
        if known.map_or(0, |one| one.1) != parts.host.more || known.is_none() {
            text += &format!(":{}", parts.host.more);
        }
    }
    let mut rest = parts.path.read(letters).unwrap_or_default() + &parts.extra.read(letters).unwrap_or_default();
    if flags & ESCAPE != 0 {
        rest = uri::canonical(&rest, Clean { only_spaces: true, dots: false, ..Clean::USUAL });
    }
    // Zwischen Rechner und Pfad gehört ein Strich.
    if parts.host.at != 0 && !rest.is_empty() && !rest.starts_with(['/', '?', '#', '\\']) {
        text.push('/');
    }
    text += &rest;
    let (bytes, fits) = letters.write(&text, buffer, length.read() as usize * letters.size());
    length.write(if fits { bytes / letters.size() as u32 - 1 } else { bytes });
    if fits { Ok(()) } else { Err(INSUFFICIENT_BUFFER) }
}
fn clean(flags: u32) -> Clean {
    const NO_ENCODE: u32 = 0x2000_0000;
    const NO_META: u32 = 0x0800_0000;
    const ONLY_SPACES: u32 = 0x0400_0000;
    const PERCENT: u32 = 0x1000;
    Clean { unescape: flags & DECODE != 0, escape: flags & NO_ENCODE == 0, only_spaces: flags & ONLY_SPACES != 0, percent: flags & PERCENT != 0, dots: flags & NO_META == 0 }
}
unsafe fn give(letters: Letters, text: &str, buffer: *mut u8, length: *mut u32) -> Result<(), u32> {
    let (bytes, fits) = letters.write(text, buffer, length.read() as usize * letters.size());
    let count = bytes / letters.size() as u32;
    length.write(if fits { count - 1 } else { count });
    if fits { Ok(()) } else { Err(INSUFFICIENT_BUFFER) }
}
unsafe fn canonicalize(letters: Letters, url: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> Result<(), u32> {
    let text = letters.read(url, None).filter(|_| !length.is_null()).ok_or(INVALID_PARAMETER)?;
    give(letters, &uri::canonical(&text, clean(flags)), buffer, length)
}
unsafe fn combine(letters: Letters, base: *const u8, relative: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> Result<(), u32> {
    let texts = letters.read(base, None).zip(letters.read(relative, None)).filter(|_| !length.is_null());
    let (base, relative) = texts.ok_or(INVALID_PARAMETER)?;
    give(letters, &uri::combine(&base, &relative, clean(flags)), buffer, length)
}
#[bridge::export]
pub unsafe extern "system" fn InternetCrackUrlA(url: *const u8, length: u32, flags: u32, parts: *mut Components) -> i32 {
    yes(crack(A, url, length, flags, parts))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCrackUrlW(url: *const u16, length: u32, flags: u32, parts: *mut Components) -> i32 {
    yes(crack(W, url.cast(), length, flags, parts))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCreateUrlA(parts: *const Components, flags: u32, buffer: *mut u8, length: *mut u32) -> i32 {
    yes(create(A, parts, flags, buffer, length))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCreateUrlW(parts: *const Components, flags: u32, buffer: *mut u16, length: *mut u32) -> i32 {
    yes(create(W, parts, flags, buffer.cast(), length))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCanonicalizeUrlA(url: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> i32 {
    yes(canonicalize(A, url, buffer, length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCanonicalizeUrlW(url: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> i32 {
    yes(canonicalize(W, url.cast(), buffer.cast(), length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCombineUrlA(base: *const u8, relative: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> i32 {
    yes(combine(A, base, relative, buffer, length, flags))
}
#[bridge::export]
pub unsafe extern "system" fn InternetCombineUrlW(base: *const u16, relative: *const u16, buffer: *mut u16, length: *mut u32, flags: u32) -> i32 {
    yes(combine(W, base.cast(), relative.cast(), buffer.cast(), length, flags))
}

const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// SYSTEMTIME: Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde, Tausendstel. `room` zählt Bytes.
unsafe fn write_time(letters: Letters, time: *const [u16; 8], format: u32, text: *mut u8, room: u32) -> Result<(), u32> {
    if time.is_null() || text.is_null() || format != 0 {
        return Err(INVALID_PARAMETER);
    }
    let [year, month, weekday, day, hour, minute, second, _] = time.read();
    let names = DAYS.get(usize::from(weekday)).zip(MONTHS.get(usize::from(month).wrapping_sub(1)));
    let (weekday, month) = names.ok_or(INVALID_PARAMETER)?;
    let line = format!("{weekday}, {day:02} {month} {year:04} {hour:02}:{minute:02}:{second:02} GMT");
    if letters.write(&line, text, room as usize).1 { Ok(()) } else { Err(INSUFFICIENT_BUFFER) }
}
unsafe fn read_time(letters: Letters, text: *const u8, time: *mut [u16; 8]) -> Result<(), u32> {
    let date = letters.read(text, None).filter(|_| !time.is_null()).and_then(|text| Date::read(&text)).ok_or(INVALID_PARAMETER)?;
    time.write([date.year, date.month, date.weekday(), date.day, date.hour, date.minute, date.second, 0]);
    Ok(())
}
#[bridge::export]
pub unsafe extern "system" fn InternetTimeFromSystemTimeA(time: *const [u16; 8], format: u32, text: *mut u8, room: u32) -> i32 {
    yes(write_time(A, time, format, text, room))
}
#[bridge::export]
pub unsafe extern "system" fn InternetTimeFromSystemTimeW(time: *const [u16; 8], format: u32, text: *mut u16, room: u32) -> i32 {
    yes(write_time(W, time, format, text.cast(), room))
}
#[bridge::export]
pub unsafe extern "system" fn InternetTimeToSystemTimeA(text: *const u8, time: *mut [u16; 8], _reserved: u32) -> i32 {
    yes(read_time(A, text, time))
}
#[bridge::export]
pub unsafe extern "system" fn InternetTimeToSystemTimeW(text: *const u16, time: *mut [u16; 8], _reserved: u32) -> i32 {
    yes(read_time(W, text.cast(), time))
}
