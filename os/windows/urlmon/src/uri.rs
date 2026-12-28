// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Adresse als Objekt (`IUri`), einmal zerlegt und danach unveränderlich
use crate::*;
use alloc::{boxed::Box, format, vec::Vec};
use com::{drop_count, guid, Guid, Table, NO_INTERFACE, UNKNOWN};
use core::{net::{Ipv4Addr, Ipv6Addr}, sync::atomic::{AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
}
const URI: Guid = guid(0xa39e_e748, 0x6a27, 0x4817, [0xa6, 0xf2, 0x13, 0x91, 0x4b, 0xef, 0x58, 0x90]);
const TEXTS: usize = 15;
const HOST_KIND: u32 = 15;
const PORT: u32 = 16;
const KIND: u32 = 17;
const ZONE: u32 = 18;

#[repr(C)]
struct Uri {
    table: &'static Table<28>,
    count: AtomicU32,
    /// `Uri_PROPERTY_ABSOLUTE_URI` bis `Uri_PROPERTY_USER_NAME`
    texts: [Option<String>; TEXTS],
    host_kind: u32,
    port: Option<u32>,
    kind: u32,
}
/// Die einzelnen Angaben sind Methoden, die der allgemeinen mit fester Nummer entsprechen.
macro_rules! table {
    ($($text:literal)*; $($number:literal)*) => { Table([uri_query as *const (), uri_hold as *const (), uri_release as *const (), uri_text as *const (), uri_length as *const (),
        uri_number as *const (), uri_has as *const (), $(one_text::<$text> as *const (),)* $(one_number::<$number> as *const (),)* uri_properties as *const (), uri_equal as *const ()]) };
}
static TABLE: Table<28> = table!(0 1 2 3 4 5 6 7 8 9 10 11 12 13 14; 15 16 17 18);

fn escape(text: &str, is_file: bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c <= ' ' || "<>\"{}|^`".contains(c) || c == '#' && is_file { out += &format!("%{:02X}", u32::from(c)) } else { out.push(c) }
    }
    out
}
fn split(raw: &str, flags: u32) -> Option<Uri> {
    const RELATIVE: u32 = 1;
    const FROM_PATH: u32 = 4;
    const KEEP: u32 = 0x10;
    let mut uri = Uri { table: &TABLE, count: AtomicU32::new(1), texts: Default::default(), host_kind: 0, port: None, kind: 0 };
    let is_path = !shell::is(raw, 0) && raw.get(1..3) == Some(":\\") || raw.starts_with("\\\\");
    let text = if is_path && flags & FROM_PATH != 0 { shell::from_path(raw) } else { raw.into() };
    if raw.is_empty() || !shell::is(&text, 0) && flags & RELATIVE == 0 {
        return None;
    }
    let text = if flags & KEEP != 0 { text } else { shell::canonical(&text, 0) };
    let is_file = shell::is(&text, 3);
    // Umgeschrieben wird nur bei Protokollen, die Windows kennt, und weniger als bei shlwapi.
    let is_known = is_file || shell::part(&text, 2).is_ok() || shell::part(&text, 1).is_ok_and(|scheme| scheme == "mailto");
    let text = if is_known { escape(&text, is_file) } else { text };
    let extra = text.find(['?', '#']).unwrap_or(text.len());
    let hash = text.find('#').filter(|_| !is_file).unwrap_or(text.len());
    let end = shell::end(&text);
    let mut start = end.map_or(0, |end| end + 1);
    let mut shown = text.clone();
    if let Some(end) = end {
        uri.kind = shell::kind(&text[..end]);
        uri.texts[12] = Some(text[..end].into());
    }
    if end.is_some_and(|end| text[end + 1..].starts_with("//")) {
        let found = http::uri::split(&text).ok()?;
        let of = |range: Option<core::ops::Range<usize>>| range.map(|range| text[range].into());
        let from = start + 2;
        start = found.path.start;
        uri.port = Some(u32::from(found.port)).filter(|&port| port != 0);
        let mut host: Option<String> = of(found.host.clone());
        if let Some(host) = &host {
            uri.texts[1] = Some(text[from..start].into());
            let is_new = host.trim_matches(['[', ']']).parse::<Ipv6Addr>().is_ok();
            uri.host_kind = if host.parse::<Ipv4Addr>().is_ok() { 2 } else if is_new { 3 } else { 1 };
            // Der Name ohne den Rechner davor. Endungen wie `co.uk` kennen wir nicht.
            let dots: Vec<usize> = host.match_indices('.').map(|dot| dot.0).collect();
            if let (1, [.., _]) = (uri.host_kind, &dots[..]) {
                uri.texts[3] = Some(host[dots.len().checked_sub(2).map_or(0, |at| dots[at] + 1)..].into());
            }
        }
        host = host.map(|host| host.trim_matches(['[', ']']).into());
        if let Some(user) = &found.user {
            let host = found.host.as_ref().map_or(start, |host| host.start);
            uri.texts[13] = Some(text[user.start..host - 1].into());
            shown = format!("{}{}", &text[..from], &text[host..]);
        }
        (uri.texts[6], uri.texts[7], uri.texts[14]) = (host, of(found.password), of(found.user));
    }
    let path = &text[start..extra];
    let name = &path[path.rfind('/').map_or(0, |at| at + 1)..];
    uri.texts[4] = name.rfind('.').map(|at| name[at..].into());
    uri.texts[5] = (hash < text.len()).then(|| text[hash..].into());
    uri.texts[8] = (!path.is_empty()).then(|| path.into());
    uri.texts[9] = (start < hash).then(|| text[start..hash].into());
    uri.texts[10] = (extra < hash).then(|| text[extra..hash].into());
    (uri.texts[0], uri.texts[2], uri.texts[11]) = (Some(text), Some(shown), Some(raw.into()));
    Some(uri)
}
#[bridge::export]
pub unsafe extern "system" fn CreateUri(url: *const u16, flags: u32, reserved: u64, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(0);
    let Some(uri) = W.read(url.cast(), None).filter(|_| reserved == 0).and_then(|text| split(&text, flags)) else { return INVALID };
    result.write(Box::into_raw(Box::new(uri)) as u64);
    OK
}

#[bridge::callback]
unsafe extern "system" fn uri_query(this: *mut Uri, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, URI].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    uri_hold(this);
    OK
}
unsafe extern "system" fn uri_hold(this: *mut Uri) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn uri_release(this: *mut Uri) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
unsafe extern "system" fn uri_text(this: *mut Uri, which: u32, result: *mut *mut u16, _flags: u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    let this = &*this;
    let Some(text) = this.texts.get(which as usize) else { return INVALID };
    // Was fehlt, ist ein leerer Text und kein Zeiger auf nichts.
    let units: Vec<u16> = text.iter().flat_map(|text| text.encode_utf16()).collect();
    result.write(SysAllocStringLen(units.as_ptr(), units.len() as u32));
    if (*result).is_null() { NO_MEMORY } else if text.is_some() { OK } else { NO }
}
unsafe extern "system" fn uri_length(this: *mut Uri, which: u32, result: *mut u32, _flags: u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let this = &*this;
    let Some(text) = this.texts.get(which as usize) else { return INVALID };
    result.write(text.as_ref().map_or(0, |text| text.encode_utf16().count() as u32));
    if text.is_some() { OK } else { NO }
}
unsafe extern "system" fn uri_number(this: *mut Uri, which: u32, result: *mut u32, _flags: u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let (value, answer) = match which {
        HOST_KIND => ((*this).host_kind, OK),
        PORT => ((*this).port.unwrap_or(0), if (*this).port.is_some() { OK } else { NO }),
        KIND => ((*this).kind, OK),
        ZONE => (u32::MAX, NOT_IMPLEMENTED),
        _ => (0, INVALID),
    };
    result.write(value);
    answer
}
unsafe fn properties(this: *const Uri) -> u32 {
    let this = &*this;
    let texts = this.texts.iter().enumerate().filter(|(_, text)| text.is_some()).fold(0, |all, (at, _)| all | 1 << at);
    texts | 1 << HOST_KIND | u32::from(this.port.is_some()) << PORT | 1 << KIND
}
unsafe extern "system" fn uri_has(this: *mut Uri, which: u32, result: *mut i32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write((which <= ZONE && properties(this) >> which & 1 != 0).into());
    if which <= ZONE { OK } else { INVALID }
}
unsafe extern "system" fn one_text<const WHICH: u32>(this: *mut Uri, result: *mut *mut u16) -> u32 {
    uri_text(this, WHICH, result, 0)
}
unsafe extern "system" fn one_number<const WHICH: u32>(this: *mut Uri, result: *mut u32) -> u32 {
    uri_number(this, WHICH, result, 0)
}
unsafe extern "system" fn uri_properties(this: *mut Uri, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(properties(this));
    OK
}
#[bridge::callback]
unsafe extern "system" fn uri_equal(this: *mut Uri, other: u64, result: *mut i32) -> u32 {
    if result.is_null() || other == 0 {
        return NULL_POINTER;
    }
    // Auch Objekte aus fremder Hand, deshalb über deren eigene Methode.
    let mut text: *mut u16 = core::ptr::null_mut();
    let status = bridge::call!(com::address(other, 7); unsafe extern "system" fn(u64, *mut *mut u16) -> u32; other, &mut text);
    let theirs = W.read(text.cast(), None);
    SysFreeString(text);
    result.write((theirs == (&(*this).texts)[0]).into());
    if status as i32 >= 0 { OK } else { status }
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysFreeString(text: *mut u16);
}
