// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen und Nummern von Sprachen, Länder, und Zahlen so geschrieben, wie es hier üblich ist. Die Antworten sind an Windows abgelesen.
use crate::{lands::{Field::*, Land}, locale::write_names, *};
use alloc::{format, string::String, vec};

/// Bei mehreren Ländern steht vorn, was gilt, wenn nur die Sprache genannt ist.
const KNOWN: [(u32, &str); 60] = [(0x401, "ar-SA"), (0x402, "bg-BG"), (0x403, "ca-ES"), (0x804, "zh-CN"), (0x405, "cs-CZ"), (0x406, "da-DK"),
    (0x407, "de-DE"), (0x408, "el-GR"), (0x409, "en-US"), (0xc0a, "es-ES"), (0x40b, "fi-FI"), (0x40c, "fr-FR"), (0x40d, "he-IL"), (0x40e, "hu-HU"),
    (0x40f, "is-IS"), (0x410, "it-IT"), (0x411, "ja-JP"), (0x412, "ko-KR"), (0x413, "nl-NL"), (0x414, "nb-NO"), (0x415, "pl-PL"), (0x416, "pt-BR"),
    (0x418, "ro-RO"), (0x419, "ru-RU"), (0x41a, "hr-HR"), (0x41b, "sk-SK"), (0x41c, "sq-AL"), (0x41d, "sv-SE"), (0x41e, "th-TH"), (0x41f, "tr-TR"),
    (0x420, "ur-PK"), (0x421, "id-ID"), (0x422, "uk-UA"), (0x423, "be-BY"), (0x424, "sl-SI"), (0x425, "et-EE"), (0x426, "lv-LV"), (0x427, "lt-LT"),
    (0x429, "fa-IR"), (0x42a, "vi-VN"), (0x439, "hi-IN"), (0x404, "zh-TW"), (0x807, "de-CH"), (0x809, "en-GB"), (0x80a, "es-MX"), (0x80c, "fr-BE"),
    (0x810, "it-CH"), (0x813, "nl-BE"), (0x814, "nn-NO"), (0x816, "pt-PT"), (0xc04, "zh-HK"), (0xc07, "de-AT"), (0xc09, "en-AU"), (0xc0c, "fr-CA"),
    (0x1007, "de-LU"), (0x1009, "en-CA"), (0x100c, "fr-CH"), (0x1407, "de-LI"), (0x1409, "en-NZ"), (0x1809, "en-IE")];
/// Diese Sprachen haben ohne Land eine eigene Nummer.
const ALONE: [(u32, &str); 3] = [(0x7804, "zh"), (0x7c14, "nb"), (0x7814, "nn")];
/// Ein richtig geschriebener Name, zu dem es keine Nummer gibt
const UNNAMED: u32 = 0x1000;
const INVARIANT: u32 = 0x7f;
/// Sprachen ohne Land gelten auch, sonst kommt das übliche Land dazu.
const ALLOW_NEUTRAL: u32 = 0x0800_0000;

/// Nummer, und der Name mit Land
fn find(name: &str, neutral: bool) -> Option<(u32, &'static str)> {
    let name = name.split('_').next().map(|first| if first.len() == 2 && name.len() == 5 { name.replace('_', "-") } else { first.into() })?;
    if name.is_empty() {
        return Some((INVARIANT, ""));
    }
    if name.eq_ignore_ascii_case("!x-sys-default-locale") {
        return find("de-DE", neutral);
    }
    if let Some(&known) = KNOWN.iter().find(|known| known.1.eq_ignore_ascii_case(&name)) {
        return Some(known);
    }
    if let Some(&(id, full)) = KNOWN.iter().find(|known| known.1[..2].eq_ignore_ascii_case(&name)) {
        let alone = ALONE.iter().find(|alone| alone.1.eq_ignore_ascii_case(&name)).map_or(id & 0x3ff, |alone| alone.0);
        return Some((if neutral { alone } else { id }, full));
    }
    let mut parts = name.split('-');
    let letters = |part: &str, long: core::ops::RangeInclusive<usize>| long.contains(&part.len()) && part.bytes().all(|byte| byte.is_ascii_alphanumeric());
    (letters(parts.next()?, 2..=3) && parts.all(|part| letters(part, 1..=8))).then_some((UNNAMED, ""))
}
unsafe fn read(name: *const u16) -> String {
    if name.is_null() { "de-DE".into() } else { text::from_utf16(text::slice(name)).collect() }
}
#[bridge::export]
pub unsafe extern "system" fn LocaleNameToLCID(name: *const u16, flags: u32) -> u32 {
    match find(&read(name), flags & ALLOW_NEUTRAL != 0) {
        Some((id, _)) if flags & !ALLOW_NEUTRAL == 0 => id,
        _ => fail(ERROR_INVALID_PARAMETER) as u32,
    }
}
#[bridge::export]
pub unsafe extern "system" fn LCIDToLocaleName(id: u32, buffer: *mut u16, size: i32, flags: u32) -> i32 {
    let name = match id {
        _ if flags & !ALLOW_NEUTRAL != 0 => None,
        0 | 0x400 | 0x800 | 0xc00 | UNNAMED => Some("de-DE"),
        INVARIANT => Some(""),
        4 if flags != 0 => Some("zh-Hans"),
        0x14 if flags != 0 => Some("no"),
        1..0x400 => KNOWN.iter().find(|known| known.0 & 0x3ff == id).map(|known| if flags != 0 { &known.1[..2] } else { known.1 }),
        _ => KNOWN.iter().find(|known| known.0 == id).map(|known| known.1),
    };
    name.map_or_else(|| fail(ERROR_INVALID_PARAMETER), |name| write_names(buffer, size, name))
}
pub fn is_known(id: u32) -> bool {
    matches!(id, 0xc00 | UNNAMED | INVARIANT) || KNOWN.iter().any(|known| known.0 == id)
}
/// Zu einer Nummer die mit Land, `9` meint Englisch in den Vereinigten Staaten
pub fn known(id: u32) -> Option<(u32, &'static str)> {
    match id {
        INVARIANT => Some((INVARIANT, "")),
        1..0x400 => KNOWN.iter().copied().find(|known| known.0 & 0x3ff == id),
        // Darüber steht nur, wie sortiert wird.
        _ => KNOWN.iter().copied().find(|known| known.0 == id & 0xffff).or_else(|| find(ALONE.iter().find(|alone| alone.0 == id)?.1, false)),
    }
}
/// Zu einem Namen. Fehlt das Land hier, gilt dieselbe Sprache in einem anderen.
pub unsafe fn named(name: *const u16) -> Option<(u32, &'static str)> {
    let name = read(name);
    match find(&name, false)? {
        (UNNAMED, _) => Some(find(name.split('-').next()?, false).filter(|found| found.0 != UNNAMED).unwrap_or((INVARIANT, ""))),
        found => Some(found),
    }
}
/// Alle mit Namen
pub fn all() -> impl Iterator<Item = (u32, &'static str)> {
    KNOWN.iter().copied()
}
pub fn german_name(id: u32) -> &'static str {
    locale::LANGUAGE_NAMES.iter().find(|known| u32::from(known.0) == id).map_or("", |known| known.1)
}
/// Was von einem Namen wirklich benutzt wird
#[bridge::export]
pub unsafe extern "system" fn ResolveLocaleName(name: *const u16, buffer: *mut u16, size: i32) -> i32 {
    write_names(buffer, size, find(&read(name), false).map_or("", |known| known.1))
}

// ---- Land ----
const GERMANY: i32 = 94;
/// Nur 16 fragt nach dem Land, 14 nach der Gegend der Welt. Die gibt niemand an.
#[bridge::export]
pub extern "system" fn GetUserGeoID(class: u32) -> i32 {
    if class == 16 { GERMANY } else { -1 }
}
#[bridge::export]
pub unsafe extern "system" fn GetGeoInfoW(place: i32, kind: u32, buffer: *mut u16, size: i32, _language: u16) -> i32 {
    let text = match (place, kind) {
        (GERMANY, 1) => "94",
        (GERMANY, 4) => "DE",
        (GERMANY, 5) => "DEU",
        (GERMANY, 8) => "Deutschland",
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    write_names(buffer, size, text)
}
#[bridge::export]
pub unsafe extern "system" fn GetGeoInfoA(place: i32, kind: u32, buffer: *mut u8, size: i32, language: u16) -> i32 {
    let mut text = [0u16; 32];
    let length = GetGeoInfoW(place, kind, text.as_mut_ptr(), 32, language);
    if length == 0 || size == 0 {
        return length;
    }
    if size < length {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    // Hier kommen nur einfache Buchstaben vor.
    (0..length as usize).for_each(|at| buffer.add(at).write(text[at] as u8));
    length
}
/// Sprachen der Oberfläche, jede mit 0 am Ende und dahinter noch einer
#[bridge::export]
pub unsafe extern "system" fn GetUserPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32 {
    let name = match flags {
        0 | 8 => "de-DE\0\0",
        4 => "0407\0\0",
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    write_languages(name, 1, count, buffer, size)
}
/// Der Rechner hat dieselbe wie der Benutzer.
#[bridge::export]
pub unsafe extern "system" fn GetSystemPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32 {
    GetUserPreferredUILanguages(flags, count, buffer, size)
}
/// Als Nummer. Eine eigene hat kein Thread.
#[bridge::export]
pub extern "system" fn GetThreadUILanguage() -> u16 {
    0x407
}
/// Dasselbe für den laufenden Thread, mit dem, was gilt, wenn es etwas in der ersten nicht gibt. Eigene Sprachen hat kein Thread.
#[bridge::export]
pub unsafe extern "system" fn GetThreadPreferredUILanguages(flags: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32 {
    const NUMBERS: u32 = 4;
    const NAMES: u32 = 8;
    const ONLY_THREAD: u32 = 0x40;
    let (name, all) = match (flags & !(NUMBERS | NAMES), flags & NUMBERS != 0) {
        _ if flags & (NUMBERS | NAMES) == NUMBERS | NAMES => return fail(ERROR_INVALID_PARAMETER),
        (ONLY_THREAD, _) => ("\0\0", 0),
        (0 | 0x10 | 0x20 | 0x30, false) => ("de-DE\0de\0\0", 2),
        (0 | 0x10 | 0x20 | 0x30, true) => ("0407\00007\0\0", 2),
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    write_languages(name, all, count, buffer, size)
}
/// Eigene Sprachen bekommt kein Thread, es bleibt bei der des Systems. Sie zurückzunehmen gelingt deshalb immer.
#[bridge::export]
pub unsafe extern "system" fn SetThreadPreferredUILanguages(flags: u32, names: *const u16, _count: *mut u32) -> i32 {
    const FILTERS: u32 = 0x100 | 0x200;
    if flags & !(4 | 8 | FILTERS) != 0 || flags & 12 == 12 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if names.is_null() { 1 } else { fail(50) }
}
unsafe fn write_languages(name: &str, all: u32, count: *mut u32, buffer: *mut u16, size: *mut u32) -> i32 {
    let (room, needed) = (size.read(), name.len() as u32);
    size.write(needed);
    count.write(all);
    if buffer.is_null() && room == 0 {
        return 1;
    }
    if buffer.is_null() || room < needed {
        return fail(ERROR_INSUFFICIENT_BUFFER);
    }
    (0..).zip(name.encode_utf16()).for_each(|(i, unit)| buffer.add(i).write(unit));
    1
}

// ---- Zahlen ----
/// NUMBERFMTW und der Anfang von CURRENCYFMTW
#[repr(C)]
pub struct Digits {
    after: u32,
    zero: u32,
    /// Ziffern je Gruppe: 3 heißt immer drei, 32 erst drei und dann immer zwei, 30 nur einmal drei
    groups: u32,
    point: *const u16,
    between: *const u16,
    negative: u32,
}
#[repr(C)]
pub struct Money {
    digits: Digits,
    positive: u32,
    sign: *const u16,
}
struct Look {
    after: usize,
    zero: bool,
    groups: u32,
    point: String,
    between: String,
}
impl Look {
    const NEGATIVE: u32 = 1;
    /// Ohne eigene Form gilt die des Landes, bei Geld (`cash`) mit dessen Zeichen.
    unsafe fn of(digits: *const Digits, land: &Land, cash: bool) -> Self {
        if digits.is_null() {
            let [point, between] = if cash { [MoneyPoint, MoneyBetween] } else { [Point, Between] };
            // „3;0“ wird 3, „3;2;0“ wird 32.
            let groups = land.get(Groups).trim_end_matches(";0").replace(';', "").parse().unwrap_or(3);
            return Look { after: if cash { land.number(Cents) as usize } else { 2 }, zero: true, groups, point: land.get(point).into(), between: land.get(between).into() };
        }
        let digits = &*digits;
        Look { after: digits.after.min(9) as usize, zero: digits.zero != 0, groups: digits.groups, point: read(digits.point), between: read(digits.between) }
    }
    /// Zahl ohne Vorzeichen, und ob sie negativ ist. `None`, wenn es keine Zahl ist.
    fn write(&self, number: &str) -> Option<(String, bool)> {
        let (negative, plain) = number.strip_prefix('-').map_or((false, number), |rest| (true, rest));
        let (whole, part) = plain.split_once('.').unwrap_or((plain, ""));
        if !whole.bytes().chain(part.bytes()).all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        // Alle Ziffern, die bleiben, davor eine 0 für den Übertrag
        let mut digits: Vec<u8> = [b'0'].into_iter().chain(whole.bytes()).chain(part.bytes().chain(core::iter::repeat(b'0')).take(self.after)).collect();
        if part.as_bytes().get(self.after).is_some_and(|&next| next >= b'5') {
            for digit in digits.iter_mut().rev() {
                if *digit < b'9' {
                    *digit += 1;
                    break;
                }
                *digit = b'0';
            }
        }
        let split = digits.len() - self.after;
        let start = digits[..split].iter().position(|&digit| digit != b'0').unwrap_or(split);
        let mut result = self.grouped(&digits[start..split]);
        if start == split && (self.zero || self.after == 0) {
            result.push('0');
        }
        if self.after > 0 {
            result += &self.point;
            result.extend(digits[split..].iter().map(|&digit| char::from(digit)));
        }
        Some((result, negative && digits.iter().any(|&digit| digit != b'0')))
    }
    fn grouped(&self, digits: &[u8]) -> String {
        let mut sizes: Vec<usize> = format!("{}", self.groups).bytes().map(|digit| usize::from(digit - b'0')).collect();
        // Eine 0 am Ende heißt: danach keine Gruppen mehr.
        let mut again = *sizes.last().unwrap_or(&0);
        if again == 0 {
            sizes.pop();
            again = usize::MAX;
        }
        let (mut end, mut parts, mut sizes) = (digits.len(), vec![], sizes.into_iter());
        while end > 0 {
            let start = end.saturating_sub(sizes.next().unwrap_or(again).max(1));
            parts.push(core::str::from_utf8(&digits[start..end]).unwrap_or(""));
            end = start;
        }
        parts.reverse();
        parts.join(&self.between)
    }
}
/// Eine eigene Form und `flags` zugleich gehen nicht.
unsafe fn number(look: *const Digits, land: &Land, cash: bool, flags: u32, value: *const u16) -> Option<(String, bool)> {
    if value.is_null() || !look.is_null() && flags != 0 {
        return None;
    }
    Look::of(look, land, cash).write(&read(value))
}
/// In den Mustern steht `1` für die Zahl und `$` für das Zeichen der Währung.
fn fill(pattern: &str, number: &str, sign: &str) -> String {
    let mut result = String::new();
    for c in pattern.chars() {
        match c {
            '1' => result += number,
            '$' => result += sign,
            _ => result.push(c),
        }
    }
    result
}
unsafe fn write_number(land: Option<Land>, flags: u32, value: *const u16, look: *const Digits, buffer: *mut u16, size: i32) -> i32 {
    let order = if look.is_null() { Look::NEGATIVE } else { (*look).negative };
    let written = land.and_then(|land| number(look, &land, false, flags, value));
    let (Some((number, negative)), Some(pattern)) = (written, ["(1)", "-1", "- 1", "1-", "1 -"].get(order as usize)) else {
        return fail(ERROR_INVALID_PARAMETER);
    };
    write_names(buffer, size, &if negative { fill(pattern, &number, "") } else { number })
}
#[bridge::export]
pub unsafe extern "system" fn GetNumberFormatEx(locale: *const u16, flags: u32, value: *const u16, look: *const Digits, buffer: *mut u16, size: i32) -> i32 {
    write_number(Land::with_name(locale), flags, value, look, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetNumberFormatW(locale: u32, flags: u32, value: *const u16, look: *const Digits, buffer: *mut u16, size: i32) -> i32 {
    write_number(Land::of(locale), flags, value, look, buffer, size)
}
unsafe fn write_money(land: Option<Land>, flags: u32, value: *const u16, look: *const Money, buffer: *mut u16, size: i32) -> i32 {
    const POSITIVE: [&str; 4] = ["$1", "1$", "$ 1", "1 $"];
    const NEGATIVE: [&str; 16] = ["($1)", "-$1", "$-1", "$1-", "(1$)", "-1$", "1-$", "1$-", "-1 $", "-$ 1", "1 $-", "$ 1-", "$ -1", "1- $", "($ 1)", "(1 $)"];
    let Some(land) = land else { return fail(ERROR_INVALID_PARAMETER) };
    let (positive, negative, sign) = if look.is_null() { (land.number(Positive), land.number(Negative), land.get(Sign).into()) } else {
        ((*look).positive, (*look).digits.negative, read((*look).sign))
    };
    let Some((number, below)) = number(look.cast(), &land, true, flags, value) else { return fail(ERROR_INVALID_PARAMETER) };
    let pattern = if below { NEGATIVE.get(negative as usize) } else { POSITIVE.get(positive as usize) };
    let Some(pattern) = pattern else { return fail(ERROR_INVALID_PARAMETER) };
    write_names(buffer, size, &fill(pattern, &number, &sign))
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrencyFormatEx(locale: *const u16, flags: u32, value: *const u16, look: *const Money, buffer: *mut u16, size: i32) -> i32 {
    write_money(Land::with_name(locale), flags, value, look, buffer, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrencyFormatW(locale: u32, flags: u32, value: *const u16, look: *const Money, buffer: *mut u16, size: i32) -> i32 {
    write_money(Land::of(locale), flags, value, look, buffer, size)
}
