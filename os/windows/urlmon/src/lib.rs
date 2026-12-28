// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen zerlegen, Dateien herunterladen und erkennen, was drinsteht. Das Netz selbst kommt aus wininet.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod load;
mod mime;
mod uri;

use alloc::string::String;
use client::{letters::Letters::{self, *}, Mutex};
use com::{FAILED, INVALID, NO, NOT_IMPLEMENTED, NO_MEMORY, NULL_POINTER, OK};
use http::shell;

/// Schreibt Text mit Null. `length` sagt danach, wie viele Zeichen es sind, oder wie viele es samt Null bräuchte.
unsafe fn put(text: &str, buffer: *mut u16, room: u32, length: *mut u32) -> bool {
    let (bytes, fits) = W.write(text, buffer.cast(), room as usize * 2);
    if !length.is_null() {
        length.write(bytes / 2 - u32::from(fits));
    }
    fits
}
/// `PARSEACTION`
#[bridge::export]
pub unsafe extern "system" fn CoInternetParseUrl(url: *const u16, action: u32, flags: u32, buffer: *mut u16, room: u32, length: *mut u32, _reserved: u32) -> u32 {
    let Some(text) = W.read(url.cast(), None).filter(|_| !buffer.is_null()) else { return INVALID };
    let is_url = shell::is(&text, 0);
    let is_file = shell::is(&text, 3);
    let (result, answer) = match action {
        1 => (OK, Some(shell::canonical(&text, flags))),
        4 => (OK, shell::part(&text, 2).ok().filter(|_| !is_file).and_then(|host| Some(alloc::format!("{}://{host}", shell::part(&text, 1).ok()?)))),
        7 => (OK, Some(shell::unescape(&text, flags))),
        8 => (OK, Some(shell::escape(&text, flags))),
        9 => {
            let Some(path) = shell::to_path(&text) else { return INVALID };
            (OK, Some(path))
        }
        10 if is_url => (NO, Some(text)),
        10 => (OK, Some(shell::from_path(&text))),
        13 => (OK, Some(shell::part(&text, 1).unwrap_or_default())),
        15 => (OK, shell::part(&text, 2).ok()),
        16 => (OK, text.find('#').filter(|_| is_url && !is_file).map(|at| text[at..].into())),
        _ => (OK, None),
    };
    let Some(answer) = answer else {
        // Nur wer nach der Raute fragt, erfährt auch, dass sie null Zeichen hat.
        if action == 16 && !length.is_null() {
            length.write(0);
        }
        return FAILED;
    };
    if put(&answer, buffer, room, length) { result } else { NULL_POINTER }
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetCombineUrl(base: *const u16, relative: *const u16, flags: u32, buffer: *mut u16, room: u32, length: *mut u32, _reserved: u32) -> u32 {
    let Some((base, relative)) = W.read(base.cast(), None).zip(W.read(relative.cast(), None)) else { return INVALID };
    if put(&shell::combine(&base, &relative, flags | shell::ESCAPE), buffer, room, length) { OK } else { NULL_POINTER }
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetCompareUrl(one: *const u16, other: *const u16, flags: u32) -> u32 {
    let Some((one, other)) = W.read(one.cast(), None).zip(W.read(other.cast(), None)) else { return INVALID };
    if shell::canonical(&one, flags) == shell::canonical(&other, flags) { OK } else { NO }
}
#[bridge::export]
pub unsafe extern "system" fn IsValidURL(_context: u64, url: *const u16, _reserved: u32) -> u32 {
    /// Dafür bringt das System selbst etwas mit.
    const KNOWN: [&str; 11] = ["http", "https", "ftp", "file", "mailto", "about", "javascript", "vbscript", "res", "mk", "local"];
    let Some(text) = W.read(url.cast(), None) else { return INVALID };
    let text = text.trim();
    let is_known = shell::part(text, 1).is_ok_and(|scheme| KNOWN.contains(&&scheme[..]));
    if is_known || shell::is_path(text) { OK } else { NO }
}

/// Wie wir uns bei Servern vorstellen, falls das Programm es selbst bestimmt hat
static AGENT: Mutex<Option<String>> = Mutex::new(None);
const USER_AGENT: u32 = 0x1000_0001;
pub(crate) fn agent() -> String {
    let own = AGENT.lock().clone();
    let kind = if cfg!(target_pointer_width = "64") { "Win64; x64" } else { "WOW64" };
    own.unwrap_or_else(|| alloc::format!("Mozilla/4.0 (compatible; MSIE 7.0; Windows NT 10.0; {kind}; Trident/7.0)"))
}
unsafe fn give_agent(buffer: *mut u8, length: *mut u32) -> u32 {
    let (bytes, fits) = A.write(&agent(), buffer, length.read() as usize);
    length.write(bytes);
    if fits { OK } else { NO_MEMORY }
}
#[bridge::export]
pub unsafe extern "system" fn ObtainUserAgentString(_option: u32, buffer: *mut u8, length: *mut u32) -> u32 {
    if length.is_null() { INVALID } else { give_agent(buffer, length) }
}
#[bridge::export]
pub unsafe extern "system" fn UrlMkSetSessionOption(option: u32, value: *const u8, length: u32, _reserved: u32) -> u32 {
    if option != USER_AGENT {
        return NOT_IMPLEMENTED;
    }
    let Some(text) = A.read(value, Some(length)) else { return INVALID };
    *AGENT.lock() = Some(text);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn UrlMkGetSessionOption(option: u32, buffer: *mut u8, room: u32, length: *mut u32, _reserved: u32) -> u32 {
    if length.is_null() {
        return INVALID;
    }
    if option != USER_AGENT {
        return NOT_IMPLEMENTED;
    }
    length.write(room);
    give_agent(buffer, length)
}
/// Schalter des Internet Explorers. Keiner davon ist an, und einschalten lässt sich keiner.
#[bridge::export]
pub unsafe extern "system" fn CoInternetIsFeatureEnabled(_feature: u32, _flags: u32) -> u32 {
    NO
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetSetFeatureEnabled(_feature: u32, _flags: u32, on: i32) -> u32 {
    if on == 0 { OK } else { NOT_IMPLEMENTED }
}
/// Sagt ab und lässt keinen Zeiger stehen, den das Programm für ein Objekt halten könnte.
unsafe fn refuse(result: *mut u64) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    NOT_IMPLEMENTED
}
// Moniker, Zonen und eigene Protokolle gehören zum Internet Explorer.
#[bridge::export]
pub unsafe extern "system" fn CreateURLMoniker(_context: u64, _url: *const u16, result: *mut u64) -> u32 {
    refuse(result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateURLMonikerEx(_context: u64, _url: *const u16, result: *mut u64, _flags: u32) -> u32 {
    refuse(result)
}
#[bridge::export]
pub unsafe extern "system" fn CreateAsyncBindCtx(_reserved: u32, _callback: u64, _formats: u64, result: *mut u64) -> u32 {
    refuse(result)
}
#[bridge::export]
pub unsafe extern "system" fn RegisterBindStatusCallback(_context: u64, _callback: u64, before: *mut u64, _reserved: u32) -> u32 {
    refuse(before)
}
#[bridge::export]
pub unsafe extern "system" fn RevokeBindStatusCallback(_context: u64, _callback: u64) -> u32 {
    NOT_IMPLEMENTED
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetGetSession(_mode: u32, result: *mut u64, _reserved: u32) -> u32 {
    refuse(result)
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetCreateSecurityManager(_provider: u64, result: *mut u64, _reserved: u32) -> u32 {
    refuse(result)
}
#[bridge::export]
pub unsafe extern "system" fn CoInternetCreateZoneManager(_provider: u64, result: *mut u64, _reserved: u32) -> u32 {
    refuse(result)
}
/// Text aus einer der beiden Fassungen einer Funktion
unsafe fn text(letters: Letters, text: *const u8) -> Option<String> {
    letters.read(text, None).filter(|text| !text.is_empty())
}
