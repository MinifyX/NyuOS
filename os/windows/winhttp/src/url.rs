// SPDX-License-Identifier: GPL-2.0-or-later
//! `WinHttpCrackUrl` und `WinHttpCreateUrl`, dazu Zeiten als Text
use crate::{errors::*, sys, yes};
use alloc::{format, string::String, vec::Vec};
use core::ops::Range;
use http::{date::Date, url::{bracket, escape, split, unescape, Bad, Escape, Scheme}};

/// URL_COMPONENTS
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
const ESCAPE: u32 = 0x8000_0000;
const DECODE: u32 = 0x1000_0000;
const NO_USER: u32 = 0x4000;

impl<T> Text<T> {
    /// `None`: Das Programm will es nicht wissen.
    unsafe fn read(&self) -> Option<String> {
        (self.at != 0).then(|| sys::text(self.at as *const u16, self.length))
    }
    fn both(&self) -> (nt::Word, u32) {
        (self.at, self.length)
    }
    fn parts(&mut self) -> (&mut nt::Word, &mut u32) {
        (&mut self.at, &mut self.length)
    }
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpCrackUrl(url: *const u16, length: u32, flags: u32, parts: *mut Components) -> i32 {
    yes(crack(url, length, flags, parts))
}
unsafe fn crack(url: *const u16, length: u32, flags: u32, parts: *mut Components) -> Result<(), u32> {
    let Some(parts) = parts.as_mut().filter(|parts| !url.is_null() && parts.size as usize == size_of::<Components>()) else { return Err(INVALID_PARAMETER) };
    let text = sys::text(url, if length == 0 { u32::MAX } else { length });
    let text = text.split('\0').next().unwrap_or_default();
    let rewrite = flags & (ESCAPE | DECODE) != 0;
    let fields = [parts.scheme.both(), parts.host.both(), parts.user.both(), parts.password.both(), parts.path.both(), parts.extra.both()];
    if fields.iter().any(|&(at, length)| at != 0 && length == 0 || rewrite && at == 0 && length != 0) {
        return Err(INVALID_PARAMETER);
    }
    let found = split(text).map_err(|bad| match bad {
        Bad::Scheme => UNRECOGNIZED_SCHEME,
        Bad::Address => INVALID_URL,
    })?;
    if flags & NO_USER != 0 && found.user.start != found.host.start {
        return Err(INVALID_URL);
    }
    (parts.scheme.more, parts.host.more) = (found.kind as i32, found.port);
    // Wer den Rest nicht einzeln will, bekommt ihn am Pfad.
    let path = if parts.extra.at == 0 && parts.extra.length == 0 { found.path.start..found.extra.end } else { found.path.clone() };
    let has_user = found.user.end > found.user.start;
    let has_password = found.password.end > found.password.start;
    let mut result = Ok(());
    let mut give = |(at, length): (&mut nt::Word, &mut u32), range: Range<usize>, exists: bool, is_path: bool| {
        let units = |text: &str| text.encode_utf16().count();
        if *at == 0 {
            if *length != 0 {
                (*at, *length) = if exists { (url.add(units(&text[..range.start])) as nt::Word, units(&text[range]) as u32) } else { (0, 0) };
            }
            return;
        }
        let mut value = String::from(&text[range]);
        if flags & DECODE != 0 {
            value = unescape(&value);
        }
        if flags & ESCAPE != 0 && is_path {
            value = escape(&value, Escape::ALL);
        }
        let value: Vec<u16> = value.encode_utf16().chain([0]).collect();
        if *length < value.len() as u32 {
            (*at as *mut u16).write_unaligned(0);
            *length = value.len() as u32;
            result = Err(INSUFFICIENT_BUFFER);
            return;
        }
        core::ptr::copy_nonoverlapping(value.as_ptr(), *at as *mut u16, value.len());
        *length = value.len() as u32 - 1;
    };
    give(parts.scheme.parts(), found.scheme, true, false);
    give(parts.host.parts(), found.host, true, false);
    give(parts.user.parts(), found.user, has_user, false);
    give(parts.password.parts(), found.password, has_password, false);
    give(parts.path.parts(), path, true, true);
    give(parts.extra.parts(), found.extra, true, true);
    result
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpCreateUrl(parts: *const Components, flags: u32, buffer: *mut u16, length: *mut u32) -> i32 {
    yes((|| {
        let Some(parts) = parts.as_ref().filter(|parts| !length.is_null() && parts.size as usize == size_of::<Components>()) else { return Err(INVALID_PARAMETER) };
        let [user, password, host, path, extra] = [parts.user.read(), parts.password.read(), parts.host.read(), parts.path.read(), parts.extra.read()];
        let scheme = parts.scheme.read().unwrap_or_else(|| ["http", "http", "https", "ftp"].get(parts.scheme.more as usize).copied().unwrap_or("http").into());
        let mut url = format!("{scheme}://");
        match (user, password) {
            (None, Some(_)) => return Err(INVALID_PARAMETER),
            (Some(user), Some(password)) => url += &format!("{user}:{password}@"),
            (Some(user), None) => url += &format!("{user}@"),
            _ => {}
        }
        let host = host.unwrap_or_default();
        url += &if host.starts_with('[') { host } else { bracket(&host) };
        if Scheme::read(&scheme).is_none_or(|kind| kind.port() != parts.host.more) {
            url += &format!(":{}", parts.host.more);
        }
        let mut path = path.unwrap_or_default();
        if !path.is_empty() && !path.starts_with('/') {
            path.insert(0, '/');
        }
        path += &extra.unwrap_or_default();
        url += &if flags & ESCAPE != 0 { escape(&path, Escape::ALL) } else { path };
        // Hier zählen Zeichen, nicht Bytes.
        let url = sys::wide(&url);
        if buffer.is_null() || (length.read() as usize) < url.len() {
            length.write(url.len() as u32);
            return Err(INSUFFICIENT_BUFFER);
        }
        core::ptr::copy_nonoverlapping(url.as_ptr(), buffer, url.len());
        length.write(url.len() as u32 - 1);
        Ok(())
    })())
}
const DAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
/// SYSTEMTIME: Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde, Tausendstel
#[bridge::export]
pub unsafe extern "system" fn WinHttpTimeFromSystemTime(time: *const [u16; 8], text: *mut u16) -> i32 {
    let parts = if time.is_null() || text.is_null() { None } else { Some(time.read()) };
    let line = parts.and_then(|[year, month, weekday, day, hour, minute, second, _]| {
        Some(format!("{}, {day:02} {} {year:04} {hour:02}:{minute:02}:{second:02} GMT", DAYS.get(usize::from(weekday))?, MONTHS.get(usize::from(month).wrapping_sub(1))?))
    });
    let Some(line) = line.map(|line| sys::wide(&line)).filter(|line| line.len() <= 31) else { return yes(Err(INVALID_PARAMETER)) };
    core::ptr::copy_nonoverlapping(line.as_ptr(), text, line.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn WinHttpTimeToSystemTime(text: *const u16, time: *mut [u16; 8]) -> i32 {
    let date = if text.is_null() || time.is_null() { None } else { Date::read(&sys::text(text, u32::MAX)) };
    let Some(date) = date else { return yes(Err(INVALID_PARAMETER)) };
    time.write([date.year, date.month, date.weekday(), date.day, date.hour, date.minute, date.second, 0]);
    1
}
