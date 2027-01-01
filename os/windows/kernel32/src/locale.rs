// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichentabellen, Groß- und Kleinschreibung, Vergleiche.
//!
//! Unsere Zeichentabelle ist UTF-8. Die alten westeuropäischen Tabellen verstehen wir
//! beim Umwandeln trotzdem, denn Programme verlangen sie oft ausdrücklich.
use crate::{console::UTF8, system::{bar, twelve}, *};
use crate::lands::{Field, Land};
use alloc::{borrow::Cow, string::String};

const UTF7: u32 = 65000;
const ERROR_INVALID_FLAGS: u32 = 1004;
const LATIN: [u32; 2] = [1252, 28591];
const INVALID_CHARS: u32 = 0x8;
const ERROR_NO_UNICODE_TRANSLATION: u32 = 1113;

fn from_latin(byte: u8, page: u32) -> char {
    if page == 1252 { text::from_1252(byte) } else { byte.into() }
}
fn to_latin(c: char, page: u32) -> Option<u8> {
    if page == 1252 {
        if let Some(at) = text::SPECIAL.iter().position(|&s| s != 0 && u32::from(s) == c.into()) {
            return Some(0x80 + at as u8);
        }
    }
    u8::try_from(c).ok()
}
/// Tabelle 0 bis 3 heißt: die eingestellte.
pub fn page(page: u32) -> u32 {
    if page <= 3 { UTF8 } else { page }
}

unsafe fn input<'a, T: Copy + Default + PartialEq>(text: *const T, length: i32) -> Option<&'a [T]> {
    match length {
        _ if text.is_null() => None,
        // Mit der 0 am Ende
        ..0 => Some(core::slice::from_raw_parts(text, text::length(text) + 1)),
        1.. => Some(core::slice::from_raw_parts(text, length as usize)),
        0 => None,
    }
}
unsafe fn output<'a, T>(buffer: *mut T, size: i32) -> Option<&'a mut [T]> {
    match size {
        0 => Some(&mut []),
        1.. if !buffer.is_null() => Some(core::slice::from_raw_parts_mut(buffer, size as usize)),
        _ => None,
    }
}
fn count(result: Option<usize>) -> i32 {
    result.map_or_else(|| fail(ERROR_INSUFFICIENT_BUFFER), |count| count as i32)
}

#[bridge::export]
pub unsafe extern "system" fn MultiByteToWideChar(code: u32, flags: u32, from: *const u8, length: i32,
    to: *mut u16, size: i32) -> i32 {
    let (Some(from), Some(to)) = (input(from, length), output(to, size)) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    // MB_PRECOMPOSED bis MB_ERR_INVALID_CHARS
    if flags & !0xf != 0 || code == UTF7 && flags != 0 {
        return fail(ERROR_INVALID_FLAGS);
    }
    match page(code) {
        UTF7 => count(utf7::decode(from, to)),
        UTF8 => {
            if flags & INVALID_CHARS != 0 && core::str::from_utf8(from).is_err() {
                return fail(ERROR_NO_UNICODE_TRANSLATION);
            }
            // Nur wer die eingestellte Tabelle verlangt, kann auch 1252 meinen.
            if code == UTF8 {
                count(text::put(text::utf16(text::from_utf8(from)), to))
            } else {
                count(text::put(text::utf16(text::from_ansi(from)), to))
            }
        }
        page if LATIN.contains(&page) || page == 20127 => {
            count(text::put(text::utf16(from.iter().map(|&b| from_latin(b, page))), to))
        }
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn WideCharToMultiByte(code: u32, flags: u32, from: *const u16, length: i32,
    to: *mut u8, size: i32, default: *const u8, used_default: *mut i32) -> i32 {
    const INVALID_UTF16: u32 = 0x80;
    let (Some(from), Some(to)) = (input(from, length), output(to, size)) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    // WC_COMPOSITECHECK und seine Zusätze, WC_NO_BEST_FIT_CHARS, und nur bei UTF-8 WC_ERR_INVALID_CHARS
    let known = match page(code) {
        UTF7 if !default.is_null() || !used_default.is_null() => return fail(ERROR_INVALID_PARAMETER),
        UTF7 => 0,
        UTF8 => 0x6f0,
        _ => 0x670,
    };
    if flags & !known != 0 {
        return fail(ERROR_INVALID_FLAGS);
    }
    match page(code) {
        UTF7 => count(utf7::encode(from, to)),
        UTF8 => {
            if flags & INVALID_UTF16 != 0 && char::decode_utf16(from.iter().copied()).any(|c| c.is_err()) {
                return fail(ERROR_NO_UNICODE_TRANSLATION);
            }
            if !used_default.is_null() {
                used_default.write(0);
            }
            count(text::put(text::utf8(text::from_utf16(from)), to))
        }
        page if LATIN.contains(&page) || page == 20127 => {
            let default = if default.is_null() { b'?' } else { default.read() };
            let mut missing = false;
            let bytes = text::from_utf16(from).map(|c| {
                let byte = to_latin(c, page).filter(|&b| page != 20127 || b < 128);
                missing |= byte.is_none();
                byte.unwrap_or(default)
            });
            let result = text::put(bytes, to);
            if !used_default.is_null() {
                used_default.write(missing.into());
            }
            count(result)
        }
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub extern "system" fn GetACP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn GetOEMCP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn IsValidCodePage(page: u32) -> i32 {
    (page == UTF8 || page == 20127 || LATIN.contains(&page)).into()
}
/// CPINFO: Bytes je Zeichen, Ersatzzeichen, Bereiche für erste Bytes. Die gibt es laut
/// Doku nur bei den alten asiatischen Tabellen, nicht bei UTF-8.
#[bridge::export]
pub unsafe extern "system" fn GetCPInfo(code: u32, info: *mut u8) -> i32 {
    let page = page(code);
    if IsValidCodePage(page) == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    info.write_bytes(0, 20);
    info.cast::<u32>().write(if page == UTF8 { 4 } else { 1 });
    info.add(4).write(b'?');
    1
}
#[bridge::export]
pub extern "system" fn IsDBCSLeadByteEx(_page: u32, _byte: u8) -> i32 {
    0
}
#[bridge::export]
pub extern "system" fn IsDBCSLeadByte(_byte: u8) -> i32 {
    0
}

/// Umwandlung in ein einzelnes Zeichen. Wird es zu mehreren (ß zu SS), bleibt es stehen.
pub fn upper(unit: u16) -> u16 {
    nt::upper(unit)
}
pub fn lower(unit: u16) -> u16 {
    single(unit, |c| { let mut all = c.to_lowercase(); (all.next(), all.next()) })
}
fn single(unit: u16, convert: impl Fn(char) -> (Option<char>, Option<char>)) -> u16 {
    match char::from_u32(unit.into()).map(convert) {
        Some((Some(c), None)) => u16::try_from(u32::from(c)).unwrap_or(unit),
        _ => unit,
    }
}
fn mapped(text: &[u16], flags: u32) -> Option<Vec<u16>> {
    match flags & 0xffff {
        0x100 => Some(text.iter().map(|&c| lower(c)).collect()),
        0x200 => Some(text.iter().map(|&c| upper(c)).collect()),
        _ => None,
    }
}
#[bridge::export]
pub unsafe extern "system" fn LCMapStringW(_locale: u32, flags: u32, from: *const u16, length: i32,
    to: *mut u16, size: i32) -> i32 {
    let (Some(from), Some(to)) = (input(from, length), output(to, size)) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    match mapped(from, flags) {
        Some(text) => count(text::put(text.into_iter(), to)),
        None => fail(1004), // ERROR_INVALID_FLAGS
    }
}
#[bridge::export]
pub unsafe extern "system" fn LCMapStringEx(_locale: *const u16, flags: u32, from: *const u16, length: i32,
    to: *mut u16, size: i32, _version: u64, _reserved: u64, _handle: u64) -> i32 {
    LCMapStringW(0, flags, from, length, to, size)
}
#[bridge::export]
pub unsafe extern "system" fn LCMapStringA(_locale: u32, flags: u32, from: *const u8, length: i32,
    to: *mut u8, size: i32) -> i32 {
    let (Some(from), Some(to)) = (input(from, length), output(to, size)) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    let units: Vec<u16> = text::utf16(text::from_utf8(from)).collect();
    match mapped(&units, flags) {
        Some(text) => count(text::put(text::utf8(text::from_utf16(&text)), to)),
        None => fail(1004),
    }
}

/// CT_CTYPE1: 1 groß, 2 klein, 4 Ziffer, 8 Leerraum, 0x10 Satzzeichen, 0x20 Steuerzeichen,
/// 0x40 Leerzeichen, 0x80 Hexziffer, 0x100 Buchstabe, 0x200 belegt
fn class(unit: u16) -> u16 {
    let Some(c) = char::from_u32(unit.into()) else { return 0 };
    let mut class = 0x200;
    let mut add = |yes: bool, bit: u16| class |= if yes { bit } else { 0 };
    add(c.is_uppercase(), 1);
    add(c.is_lowercase(), 2);
    let raised = matches!(c, '¹' | '²' | '³'); // hochgestellte Ziffern
    add(c.is_ascii_digit() || raised, 4);
    add(c.is_whitespace(), 8);
    add(c.is_control() || c == '\u{ad}', 0x20);
    add(matches!(c, ' ' | '\t' | '\u{a0}'), 0x40);
    add(c.is_ascii_hexdigit(), 0x80);
    add(c.is_alphabetic(), 0x100);
    let sign = raised || matches!(c, 'ª' | 'µ' | 'º' | '¼'..='¾');
    add(sign || !c.is_alphanumeric() && !c.is_whitespace() && !c.is_control(), 0x10);
    class
}
#[bridge::export]
pub unsafe extern "system" fn GetStringTypeW(kind: u32, from: *const u16, length: i32, types: *mut u16) -> i32 {
    let Some(from) = input(from, length) else { return fail(ERROR_INVALID_PARAMETER) };
    for (i, &unit) in from.iter().enumerate() {
        // Schreibrichtung (2) und weitere Angaben (4) braucht fast niemand.
        types.add(i).write(if kind == 1 { class(unit) } else { 0 });
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetStringTypeExW(_locale: u32, kind: u32, from: *const u16, length: i32,
    types: *mut u16) -> i32 {
    GetStringTypeW(kind, from, length, types)
}
#[bridge::export]
pub unsafe extern "system" fn GetStringTypeExA(locale: u32, kind: u32, from: *const u8, length: i32, types: *mut u16) -> i32 {
    GetStringTypeA(locale, kind, from, length, types)
}
#[bridge::export]
pub unsafe extern "system" fn GetStringTypeA(_locale: u32, kind: u32, from: *const u8, length: i32,
    types: *mut u16) -> i32 {
    let Some(from) = input(from, length) else { return fail(ERROR_INVALID_PARAMETER) };
    for (i, &byte) in from.iter().enumerate() {
        types.add(i).write(if kind == 1 && byte < 128 { class(byte.into()) } else { 0 });
    }
    1
}

/// 1 = kleiner, 2 = gleich, 3 = größer
fn compare(flags: u32, a: &[u16], b: &[u16]) -> i32 {
    crate::order::compare(flags, a, b) as i32 + 2
}
#[bridge::export]
pub unsafe extern "system" fn CompareStringW(_locale: u32, flags: u32, a: *const u16, a_length: i32,
    b: *const u16, b_length: i32) -> i32 {
    let length = |text, length: i32| if length < 0 { text::length(text) } else { length as usize };
    if a.is_null() || b.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    compare(flags, core::slice::from_raw_parts(a, length(a, a_length)),
        core::slice::from_raw_parts(b, length(b, b_length)))
}
#[bridge::export]
pub unsafe extern "system" fn CompareStringEx(_locale: *const u16, flags: u32, a: *const u16, a_length: i32,
    b: *const u16, b_length: i32, _version: u64, _reserved: u64, _parameter: u64) -> i32 {
    CompareStringW(0, flags, a, a_length, b, b_length)
}
#[bridge::export]
pub unsafe extern "system" fn CompareStringOrdinal(a: *const u16, a_length: i32, b: *const u16, b_length: i32,
    ignore_case: i32) -> i32 {
    if a.is_null() || b.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let get = |text, length: i32| -> Vec<u16> {
        let length = if length < 0 { text::length(text) } else { length as usize };
        let text = core::slice::from_raw_parts(text, length);
        text.iter().map(|&c| if ignore_case != 0 { upper(c) } else { c }).collect()
    };
    get(a, a_length).cmp(&get(b, b_length)) as i32 + 2
}
#[bridge::export]
pub unsafe extern "system" fn CompareStringA(_locale: u32, flags: u32, a: *const u8, a_length: i32,
    b: *const u8, b_length: i32) -> i32 {
    if a.is_null() || b.is_null() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let get = |text, length: i32| -> Vec<u16> {
        let length = if length < 0 { text::length(text) } else { length as usize };
        text::utf16(text::from_utf8(core::slice::from_raw_parts(text, length))).collect()
    };
    compare(flags, &get(a, a_length), &get(b, b_length))
}

const GERMAN: u32 = 0x407;
#[bridge::export]
pub extern "system" fn GetUserDefaultLCID() -> u32 {
    GERMAN
}
#[bridge::export]
pub extern "system" fn GetSystemDefaultLCID() -> u32 {
    GERMAN
}
#[bridge::export]
pub extern "system" fn GetUserDefaultLangID() -> u16 {
    GERMAN as u16
}
/// Platz im TEB für die Sprache des Threads, 0 = noch die übliche
const TEB_LOCALE: u64 = if size_of::<Word>() == 8 { 0x108 } else { 0xc4 };
#[bridge::export]
pub extern "system" fn GetThreadLocale() -> u32 {
    match unsafe { base::thread_field::<u32>(TEB_LOCALE).read() } {
        0 => GERMAN,
        chosen => chosen,
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadLocale(locale: u32) -> i32 {
    let chosen = match locale {
        0 | 0x400 | 0x800 => GERMAN,
        _ if language::LCIDToLocaleName(locale, core::ptr::null_mut(), 0, 0) == 0 => return fail(ERROR_INVALID_PARAMETER),
        _ => locale,
    };
    base::thread_field::<u32>(TEB_LOCALE).write(chosen);
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsValidLocale(locale: u32, flags: u32) -> i32 {
    // Die Platzhalter für „meine Sprache“ gelten nicht, eine Sprache ohne Land nur, wenn sie zu keiner gehört. Einen Fehler setzt Windows nie.
    let has_land = locale & 0xfc00 != 0 || locale == 0x7f;
    (flags <= 2 && has_land && !matches!(locale, 0x400 | 0x800) && language::is_known(locale)).into()
}
pub unsafe fn write_names(buffer: *mut u16, size: i32, name: &str) -> i32 {
    let Some(to) = output(buffer, size) else { return fail(ERROR_INVALID_PARAMETER) };
    count(text::put(name.encode_utf16().chain([0]), to))
}
#[bridge::export]
pub unsafe extern "system" fn GetUserDefaultLocaleName(buffer: *mut u16, size: i32) -> i32 {
    write_names(buffer, size, "de-DE")
}
/// Wer nach dem Kalender fragt, bekommt dieselben Namen und Muster wie bei `GetLocaleInfo`. Es gilt nur der gregorianische.
fn calendar(land: &Land, kind: u32) -> Option<Cow<'static, str>> {
    let german = land.get(Field::Name).starts_with("de");
    Some(match kind {
        1 => "1",
        2 => if german { "Gregorianischer Kalender" } else { "Gregorian Calendar" },
        3 => "0",
        4 | 0x39 => if german { "n. Chr." } else { "A.D." },
        5 => land.get(Field::ShortDate),
        6 => land.get(Field::LongDate),
        7..=0xd => land.one(Field::Days, kind as usize - 7),
        0xe..=0x14 => land.one(Field::ShortDays, kind as usize - 0xe),
        0x15..=0x20 => land.one(Field::Months, kind as usize - 0x15),
        0x22..=0x2d => land.one(Field::ShortMonths, kind as usize - 0x22),
        0x21 | 0x2e => "",
        0x2f => land.get(Field::Month),
        0x30 => "2049",
        0x31..=0x37 => return information(land, kind - 0x31 + 0x60, true),
        0x38 | 0x3a => land.get(Field::Day),
        _ => return None,
    }.into())
}
pub unsafe fn calendar_info(land: Option<Land>, calendar_id: u32, kind: u32, has_buffer: bool, size: i32, number: *mut u32) -> Result<Option<Cow<'static, str>>, u32> {
    const AS_NUMBER: u32 = 0x2000_0000;
    let as_number = kind & AS_NUMBER != 0;
    // Von den übrigen Kalendern ist nur bekannt, bis wohin zwei Stellen für ein Jahr reichen.
    let most = match calendar_id {
        2 | 9..=13 => "2049",
        3 | 4 | 14..=21 | 24 => "99",
        5 => "4382",
        6 | 23 => "1451",
        7 => "2592",
        8 => "5810",
        22 => "1429",
        _ => "",
    };
    let is_other = kind & 0xffff == 0x30 && !most.is_empty();
    let Some(land) = land else { return Err(ERROR_INVALID_PARAMETER) };
    if calendar_id != 1 && !is_other || size < 0 || as_number != !number.is_null() || as_number && (has_buffer || size != 0) || size > 0 && !has_buffer {
        return Err(ERROR_INVALID_PARAMETER);
    }
    let text = if is_other { most.into() } else { calendar(&land, kind & 0xffff).ok_or(ERROR_INVALID_FLAGS)? };
    if !as_number {
        return Ok(Some(text));
    }
    number.write(text.parse().map_err(|_| ERROR_INVALID_FLAGS)?);
    Ok(None)
}
unsafe fn write_calendar(land: Option<Land>, calendar: u32, kind: u32, buffer: *mut u16, size: i32, number: *mut u32) -> i32 {
    match calendar_info(land, calendar, kind, !buffer.is_null(), size, number) {
        Ok(Some(text)) => write_names(buffer, size, &text),
        Ok(None) => 2,
        Err(error) => fail(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetCalendarInfoW(locale: u32, calendar: u32, kind: u32, buffer: *mut u16, size: i32, number: *mut u32) -> i32 {
    write_calendar(Land::of(locale), calendar, kind, buffer, size, number)
}
#[bridge::export]
pub unsafe extern "system" fn GetCalendarInfoA(locale: u32, calendar: u32, kind: u32, buffer: *mut u8, size: i32, number: *mut u32) -> i32 {
    match (calendar_info(Land::of(locale), calendar, kind, !buffer.is_null(), size, number), output(buffer, size)) {
        (Ok(Some(text)), Some(to)) => count(text::put(String::from(text).bytes().chain([0]), to)),
        (Ok(None), _) => 4,
        (Err(error), _) => fail(error),
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetCalendarInfoEx(locale: *const u16, calendar: u32, _reserved: *const u16, kind: u32, buffer: *mut u16, size: i32,
    number: *mut u32) -> i32 {
    write_calendar(Land::with_name(locale), calendar, kind, buffer, size, number)
}
/// `plain`: so, wie es im Land üblich ist, ohne die Einstellungen des Benutzers
pub fn information(land: &Land, kind: u32, plain: bool) -> Option<Cow<'static, str>> {
    if land.is_own && !plain {
        let twelve = twelve();
        match kind {
            0x23 | 0x25 if twelve => return Some("0".into()),
            0x79 if twelve => return Some("h:mm tt".into()),
            0x1003 if twelve => return Some("h:mm:ss tt".into()),
            // Die Hälften des Tages, bei 24 Stunden gibt es sie nicht.
            0x28 | 0x29 if !twelve => return Some("".into()),
            // Erster Tag der Woche, Montag ist 0
            0x100c => return Some(["0", "1", "2", "3", "4", "5", "6"][nt::option::first_day(bar()) as usize % 7].into()),
            _ => {}
        }
    }
    land.information(kind)
}
/// Die verbreiteten Sprachen, ihre Namen sind an Windows gemessen. 0x800 und 0x1000 meinen die Sprache des Nutzers.
pub static LANGUAGE_NAMES: [(u16, &str); 98] = [
    (0x1, "Arabisch"), (0x2, "Bulgarisch"), (0x3, "Katalanisch"), (0x4, "Chinesisch (vereinfacht)"), (0x5, "Tschechisch"), (0x6, "Dänisch"),
    (0x7, "Deutsch"), (0x8, "Griechisch"), (0x9, "Englisch"), (0xa, "Spanisch"), (0xb, "Finnisch"), (0xc, "Französisch"), (0xd, "Hebräisch"),
    (0xe, "Ungarisch"), (0x10, "Italienisch"), (0x11, "Japanisch"), (0x12, "Koreanisch"), (0x13, "Niederländisch"), (0x14, "Norwegisch"),
    (0x15, "Polnisch"), (0x16, "Portugiesisch"), (0x18, "Rumänisch"), (0x19, "Russisch"), (0x1a, "Kroatisch"), (0x1b, "Slowakisch"),
    (0x1d, "Schwedisch"), (0x1e, "Thai"), (0x1f, "Türkisch"), (0x22, "Ukrainisch"), (0x24, "Slowenisch"), (0x25, "Estnisch"), (0x26, "Lettisch"),
    (0x27, "Litauisch"), (0x2a, "Vietnamesisch"), (0x7f, "Unveränderliche Sprache (Unveränderliches Land bzw. unveränderliche Region)"),
    (0x400, "Standardsprache des Prozesses"), (0x401, "Arabisch (Saudi-Arabien)"), (0x402, "Bulgarisch (Bulgarien)"),
    (0x403, "Katalanisch (Katalanisch)"), (0x404, "Chinesisch (traditionell, Taiwan)"), (0x405, "Tschechisch (Tschechien)"),
    (0x406, "Dänisch (Dänemark)"), (0x407, "Deutsch (Deutschland)"), (0x408, "Griechisch (Griechenland)"), (0x409, "Englisch (Vereinigte Staaten)"),
    (0x40a, "Spanisch (Spanien, traditionelle Sortierung)"), (0x40b, "Finnisch (Finnland)"), (0x40c, "Französisch (Frankreich)"),
    (0x40d, "Hebräisch (Israel)"), (0x40e, "Ungarisch (Ungarn)"), (0x410, "Italienisch (Italien)"), (0x411, "Japanisch (Japan)"),
    (0x412, "Koreanisch (Korea)"), (0x413, "Niederländisch (Niederlande)"), (0x414, "Norwegisch, Bokmål (Norwegen)"), (0x415, "Polnisch (Polen)"),
    (0x416, "Portugiesisch (Brasilien)"), (0x418, "Rumänisch (Rumänien)"), (0x419, "Russisch (Russische Föderation)"),
    (0x41a, "Kroatisch (Kroatien)"), (0x41b, "Slowakisch (Slowakei)"), (0x41d, "Schwedisch (Schweden)"), (0x41e, "Thailändisch (Thailand)"),
    (0x41f, "Türkisch (Türkei)"), (0x421, "Indonesisch (Indonesien)"), (0x422, "Ukrainisch (Ukraine)"), (0x424, "Slowenisch (Slowenien)"),
    (0x425, "Estnisch (Estland)"), (0x426, "Lettisch (Lettland)"), (0x427, "Litauisch (Litauen)"), (0x42a, "Vietnamesisch (Vietnam)"),
    (0x42d, "Baskisch (Baskisch)"), (0x439, "Hindi (Indien)"), (0x43e, "Malaiisch (Malaysia)"), (0x456, "Galicisch (Spanien)"),
    (0x800, "Deutsch (Deutschland)"), (0x804, "Chinesisch (vereinfacht, Festlandchina)"), (0x807, "Deutsch (Schweiz)"),
    (0x809, "Englisch (Vereinigtes Königreich)"), (0x80a, "Spanisch (Mexiko)"), (0x80c, "Französisch (Belgien)"), (0x810, "Italienisch (Schweiz)"),
    (0x813, "Niederländisch (Belgien)"), (0x814, "Norwegisch, Nynorsk (Norwegen)"), (0x816, "Portugiesisch (Portugal)"),
    (0xc04, "Chinesisch (traditionell, Hongkong SAR)"), (0xc07, "Deutsch (Österreich)"), (0xc09, "Englisch (Australien)"),
    (0xc0a, "Spanisch (Spanien, internationale Sortierung)"), (0xc0c, "Französisch (Kanada)"), (0x1000, "Deutsch (Deutschland)"),
    (0x1004, "Chinesisch (vereinfacht, Singapur)"), (0x1007, "Deutsch (Luxemburg)"), (0x1009, "Englisch (Kanada)"),
    (0x100c, "Französisch (Schweiz)"), (0x1407, "Deutsch (Liechtenstein)"), (0x1409, "Englisch (Neuseeland)"), (0x140c, "Französisch (Luxemburg)"),
];
/// Steht in den Angaben zur Version einer Datei. Zu kleiner Platz schneidet ab, wie bei Windows. Was keine Sprache ist, heißt dort „Sprachneutral“.
#[bridge::export]
pub unsafe extern "system" fn VerLanguageNameW(language: u32, buffer: *mut u16, size: u32) -> u32 {
    let name = LANGUAGE_NAMES.iter().find(|known| u32::from(known.0) == language).map_or("Sprachneutral", |known| known.1);
    if buffer.is_null() || size == 0 {
        return 0;
    }
    let count = name.encode_utf16().take(size as usize - 1).enumerate().map(|(at, unit)| buffer.add(at).write(unit)).count();
    buffer.add(count).write(0);
    count as u32
}
/// Was `GetLocaleInfo` in `kind` außer der Frage mitbekommt
const PLAIN: u32 = 0x8000_0000;
const AS_NUMBER: u32 = 0x2000_0000;
/// Monate so, wie sie hinter einem Tag heißen
const OF_DAY: u32 = 0x1000_0000;
fn asked(land: Option<Land>, kind: u32) -> Result<Cow<'static, str>, u32> {
    let land = land.ok_or(ERROR_INVALID_PARAMETER)?;
    let what = kind & 0xffff;
    if kind & OF_DAY != 0 && (0x38..=0x43).contains(&what) {
        return Ok(land.one(Field::MonthsOfDay, what as usize - 0x38).into());
    }
    information(&land, what, kind & PLAIN != 0).ok_or(ERROR_INVALID_FLAGS)
}
fn as_number(kind: u32, value: &str) -> Option<u32> {
    // Die Nummer der Sprache steht dort in Hexadezimal.
    u32::from_str_radix(value, if matches!(kind & 0xffff, 1 | 9) { 16 } else { 10 }).ok()
}
unsafe fn write_information(land: Option<Land>, kind: u32, buffer: *mut u16, size: i32) -> i32 {
    let value = match asked(land, kind) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    if kind & AS_NUMBER != 0 {
        let Some(number) = as_number(kind, &value) else { return fail(ERROR_INVALID_FLAGS) };
        if size >= 2 {
            buffer.cast::<u32>().write_unaligned(number);
        }
        return 2;
    }
    write_names(buffer, size, &value)
}
#[bridge::export]
pub unsafe extern "system" fn GetLocaleInfoW(locale: u32, kind: u32, buffer: *mut u16, size: i32) -> i32 {
    write_information(Land::of(locale), kind, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetLocaleInfoEx(locale: *const u16, kind: u32, buffer: *mut u16, size: i32) -> i32 {
    write_information(Land::with_name(locale), kind, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetLocaleInfoA(locale: u32, kind: u32, buffer: *mut u8, size: i32) -> i32 {
    let value = match asked(Land::of(locale), kind) {
        Ok(value) => value,
        Err(error) => return fail(error),
    };
    let Some(to) = output(buffer, size) else { return fail(ERROR_INVALID_PARAMETER) };
    if kind & AS_NUMBER != 0 {
        let Some(number) = as_number(kind, &value) else { return fail(ERROR_INVALID_FLAGS) };
        return count(text::put(number.to_le_bytes().into_iter(), to));
    }
    count(text::put(value.bytes().chain([0]), to))
}

#[bridge::export]
pub unsafe extern "system" fn lstrlenA(text: *const u8) -> i32 {
    text::slice(text).len() as i32
}
#[bridge::export]
pub unsafe extern "system" fn lstrlenW(text: *const u16) -> i32 {
    text::slice(text).len() as i32
}
#[bridge::export]
pub unsafe extern "system" fn lstrcpyW(to: *mut u16, from: *const u16) -> *mut u16 {
    core::ptr::copy(from, to, text::slice(from).len() + 1);
    to
}
#[bridge::export]
pub unsafe extern "system" fn lstrcatW(to: *mut u16, from: *const u16) -> *mut u16 {
    lstrcpyW(to.add(text::slice(to).len()), from);
    to
}
#[bridge::export]
pub unsafe extern "system" fn lstrcpyA(to: *mut u8, from: *const u8) -> *mut u8 {
    core::ptr::copy(from, to, text::slice(from).len() + 1);
    to
}
#[bridge::export]
pub unsafe extern "system" fn lstrcatA(to: *mut u8, from: *const u8) -> *mut u8 {
    lstrcpyA(to.add(text::slice(to).len()), from);
    to
}
#[bridge::export]
pub unsafe extern "system" fn lstrcmpW(a: *const u16, b: *const u16) -> i32 {
    compare(0, text::slice(a), text::slice(b)) - 2
}
#[bridge::export]
pub unsafe extern "system" fn lstrcmpiW(a: *const u16, b: *const u16) -> i32 {
    compare(1, text::slice(a), text::slice(b)) - 2
}
#[bridge::export]
pub unsafe extern "system" fn lstrcmpiA(a: *const u8, b: *const u8) -> i32 {
    compare(1, &wide(a), &wide(b)) - 2
}
/// Höchstens `size` Zeichen, die 0 am Ende zählt mit und steht immer da.
unsafe fn copy_some<T: Copy + Default + PartialEq>(to: *mut T, from: *const T, size: i32) -> *mut T {
    if size > 0 && !to.is_null() && !from.is_null() {
        // Dahinter muss nichts Lesbares kommen, deshalb nicht erst die ganze Länge suchen.
        let count = (0..size as usize - 1).take_while(|&i| from.add(i).read() != T::default()).count();
        core::ptr::copy(from, to, count);
        to.add(count).write(T::default());
    }
    to
}
#[bridge::export]
pub unsafe extern "system" fn lstrcpynW(to: *mut u16, from: *const u16, size: i32) -> *mut u16 {
    copy_some(to, from, size)
}
#[bridge::export]
pub unsafe extern "system" fn lstrcpynA(to: *mut u8, from: *const u8, size: i32) -> *mut u8 {
    copy_some(to, from, size)
}
#[bridge::export]
pub unsafe extern "system" fn lstrcmpA(a: *const u8, b: *const u8) -> i32 {
    compare(0, &wide(a), &wide(b)) - 2
}
