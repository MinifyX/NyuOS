// SPDX-License-Identifier: GPL-2.0-or-later
//! Adressen säubern, zusammensetzen, umschreiben und in Pfade verwandeln
use alloc::{format, string::String};
use client::letters::Letters::{self, *};
use http::shell::{self, Missing};

const OK: u32 = 0;
const NO: u32 = 1; // S_FALSE
const INVALID: u32 = 0x8007_0057; // E_INVALIDARG
const FAILED: u32 = 0x8000_4005; // E_FAIL
const UNEXPECTED: u32 = 0x8000_ffff; // E_UNEXPECTED
const NO_ROOM: u32 = 0x8000_4003; // E_POINTER
const BAD_SYNTAX: u32 = 0x8004_1001; // URL_E_INVALID_SYNTAX

/// `length` zählt vorher den Platz und danach die Zeichen, ohne die Null. Passt es nicht, steht dort der Bedarf mit ihr.
unsafe fn give(letters: Letters, text: &str, buffer: *mut u8, length: *mut u32) -> u32 {
    let (bytes, fits) = letters.write(text, buffer, length.read() as usize * letters.size());
    let count = bytes / letters.size() as u32;
    length.write(if fits { count - 1 } else { count });
    if fits { OK } else { NO_ROOM }
}
unsafe fn change(letters: Letters, url: *const u8, buffer: *mut u8, length: *mut u32, work: impl FnOnce(&str) -> Option<String>) -> u32 {
    if buffer.is_null() || length.is_null() || length.read() == 0 {
        return INVALID;
    }
    let Some(text) = letters.read(url, None).and_then(|text| work(&text)) else { return INVALID };
    give(letters, &text, buffer, length)
}
unsafe fn unescape(letters: Letters, url: *mut u8, buffer: *mut u8, length: *mut u32, flags: u32) -> u32 {
    const IN_PLACE: u32 = 0x10_0000;
    if flags & IN_PLACE == 0 {
        return change(letters, url, buffer, length, |text| Some(shell::unescape(text, flags)));
    }
    let Some(text) = letters.read(url, None) else { return INVALID };
    // Der Text wird dabei nie länger.
    let room = letters.bytes(&text).len();
    letters.write(&shell::unescape(&text, flags), url, room);
    OK
}
unsafe fn combine(letters: Letters, base: *const u8, relative: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> u32 {
    let Some(relative) = letters.read(relative, None) else { return INVALID };
    change(letters, base, buffer, length, |base| Some(shell::combine(base, &relative, flags)))
}
unsafe fn part(letters: Letters, url: *const u8, buffer: *mut u8, length: *mut u32, which: u32, flags: u32) -> u32 {
    const KEEP_SCHEME: u32 = 1;
    if which == 0 {
        return INVALID;
    }
    let mut result = OK;
    let answer = change(letters, url, buffer, length, |text| match shell::part(text, which) {
        Ok(part) if flags & KEEP_SCHEME != 0 && matches!(which, 2..=5) && !shell::is(text, 3) => Some(format!("{}:{part}", shell::part(text, 1).ok()?)),
        Ok(part) => Some(part),
        Err(missing) => {
            result = match missing {
                Missing::Never => FAILED,
                Missing::Here => INVALID,
                Missing::Unknown => UNEXPECTED,
            };
            None
        }
    });
    if result == OK { answer } else { result }
}
unsafe fn from_path(letters: Letters, path: *const u8, buffer: *mut u8, length: *mut u32) -> u32 {
    let is_url = letters.read(path, None).is_some_and(|text| shell::is(&text, 0));
    let result = change(letters, path, buffer, length, |text| Some(if is_url { text.into() } else { shell::from_path(text) }));
    if result == OK && is_url { NO } else { result }
}
unsafe fn apply(letters: Letters, url: *const u8, buffer: *mut u8, length: *mut u32, flags: u32) -> u32 {
    let Some(text) = letters.read(url, None) else { return INVALID };
    match shell::apply(&text, flags) {
        Some(text) => change(letters, url, buffer, length, |_| Some(text)),
        None => NO,
    }
}
unsafe fn is(letters: Letters, url: *const u8, what: u32) -> i32 {
    letters.read(url, None).is_some_and(|text| shell::is(&text, what)).into()
}
/// Wo in der Adresse das `#` steht, 0 ohne eins
unsafe fn location(letters: Letters, url: *const u8) -> u64 {
    let Some(text) = letters.read(url, None).filter(|text| shell::is(text, 0) && !shell::is(text, 1) && !shell::is(text, 3)) else { return 0 };
    text.find('#').map_or(0, |at| (url as usize + letters.bytes(&text[..at]).len() - letters.size()) as u64)
}
unsafe fn compare(letters: Letters, one: *const u8, other: *const u8, ignore_slash: i32) -> i32 {
    let look = |url| letters.read(url, None).map(|text| {
        let text = shell::unescape(&text, 0);
        W.bytes(text.strip_suffix('/').filter(|_| ignore_slash != 0).unwrap_or(&text))
    });
    // Verglichen wird wie in einem Wörterbuch, Groß und Klein zählt nur bei sonst gleichen.
    let (Some(one), Some(other)) = (look(one), look(other)) else { return 0 };
    client::kernel32::CompareStringW(0x400, 0, one.as_ptr().cast(), -1, other.as_ptr().cast(), -1) - 2
}
/// PARSEDURL
#[repr(C)]
pub struct Parsed {
    size: u32,
    protocol: nt::Word,
    protocol_length: u32,
    suffix: nt::Word,
    suffix_length: u32,
    kind: u32,
}
unsafe fn parse(letters: Letters, url: *const u8, parsed: *mut Parsed) -> u32 {
    let Some(parsed) = parsed.as_mut().filter(|parsed| parsed.size as usize == size_of::<Parsed>()) else { return INVALID };
    let Some(text) = letters.read(url, None) else { return INVALID };
    let Some(end) = shell::end(&text) else { return BAD_SYNTAX };
    // Vor dem Doppelpunkt steht nur ASCII.
    let after = &text[end + 1..];
    let after = after.strip_prefix("//").filter(|_| text[..end].eq_ignore_ascii_case("file")).map_or(after, |after| {
        after.strip_prefix('/').filter(|path| path.get(1..2) == Some(":")).unwrap_or(after)
    });
    (parsed.protocol, parsed.protocol_length) = (url as nt::Word, end as u32);
    parsed.suffix = (url as usize + (text.len() - after.len()) * letters.size()) as nt::Word;
    parsed.suffix_length = (letters.bytes(after).len() / letters.size() - 1) as u32;
    parsed.kind = shell::kind(&text[..end]);
    OK
}

/// Jede Funktion in beiden Fassungen
macro_rules! both {
    ($($a:ident $w:ident ($($name:ident: $kind:tt),*) -> $result:ty = $work:expr;)*) => {$(
        #[bridge::export]
        pub unsafe extern "system" fn $a($($name: both!(@$kind u8)),*) -> $result {
            $work(A, $(both!(@pass $kind $name)),*)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $w($($name: both!(@$kind u16)),*) -> $result {
            $work(W, $(both!(@pass $kind $name)),*)
        }
    )*};
    (@text $unit:ty) => { *const $unit };
    (@room $unit:ty) => { *mut $unit };
    (@count $unit:ty) => { *mut u32 };
    (@flags $unit:ty) => { u32 };
    (@yes $unit:ty) => { i32 };
    (@parsed $unit:ty) => { *mut Parsed };
    (@pass text $name:ident) => { $name.cast() };
    (@pass room $name:ident) => { $name.cast() };
    (@pass $kind:tt $name:ident) => { $name };
}
both! {
    UrlCanonicalizeA UrlCanonicalizeW (url: text, buffer: room, length: count, flags: flags) -> u32
        = |letters, url, buffer, length, flags| change(letters, url, buffer, length, |text| Some(shell::canonical(text, flags)));
    UrlEscapeA UrlEscapeW (url: text, buffer: room, length: count, flags: flags) -> u32
        = |letters, url, buffer, length, flags| change(letters, url, buffer, length, |text| Some(shell::escape(text, flags)));
    UrlCombineA UrlCombineW (base: text, relative: text, buffer: room, length: count, flags: flags) -> u32 = combine;
    UrlUnescapeA UrlUnescapeW (url: room, buffer: room, length: count, flags: flags) -> u32 = unescape;
    UrlGetPartA UrlGetPartW (url: text, buffer: room, length: count, which: flags, flags: flags) -> u32 = part;
    UrlApplySchemeA UrlApplySchemeW (url: text, buffer: room, length: count, flags: flags) -> u32 = apply;
    UrlCreateFromPathA UrlCreateFromPathW (path: text, buffer: room, length: count, _reserved: flags) -> u32
        = |letters, path, buffer, length, _| from_path(letters, path, buffer, length);
    PathCreateFromUrlA PathCreateFromUrlW (url: text, buffer: room, length: count, _reserved: flags) -> u32
        = |letters, url, buffer, length, _| change(letters, url, buffer, length, shell::to_path);
    UrlIsA UrlIsW (url: text, what: flags) -> i32 = is;
    UrlIsOpaqueA UrlIsOpaqueW (url: text) -> i32 = |letters, url| is(letters, url, 1);
    UrlIsNoHistoryA UrlIsNoHistoryW (url: text) -> i32 = |letters, url| is(letters, url, 2);
    PathIsURLA PathIsURLW (url: text) -> i32 = |letters, url| is(letters, url, 0);
    UrlGetLocationA UrlGetLocationW (url: text) -> u64 = location;
    UrlCompareA UrlCompareW (one: text, other: text, ignore_slash: yes) -> i32 = compare;
}
#[bridge::export]
pub unsafe extern "system" fn ParseURLA(url: *const u8, parsed: *mut Parsed) -> u32 {
    parse(A, url, parsed)
}
#[bridge::export]
pub unsafe extern "system" fn ParseURLW(url: *const u16, parsed: *mut Parsed) -> u32 {
    parse(W, url.cast(), parsed)
}
