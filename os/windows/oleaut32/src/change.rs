// SPDX-License-Identifier: GPL-2.0-or-later
//! Werte umrechnen: ganze Zahlen, Wahrheitswerte und Texte. Kommazahlen, Geld und Zeiten noch nicht, das sagt ein Fehler.
use crate::*;
use alloc::{format, string::String, vec::Vec};

const OTHER_TYPE: u32 = 0x8002_0005;
const TOO_LARGE: u32 = 0x8002_000a;
const NO_BYTES: u32 = 0x8007_0057;
const BOOL: u16 = 11;

/// Kleinster und größter Wert einer Art und ihre Größe in Bytes
fn range(kind: u16) -> Option<(i128, i128, usize)> {
    Some(match kind {
        2 | BOOL => (i16::MIN.into(), i16::MAX.into(), 2),
        3 | 22 => (i32::MIN.into(), i32::MAX.into(), 4),
        16 => (i8::MIN.into(), i8::MAX.into(), 1),
        17 => (0, u8::MAX.into(), 1),
        18 => (0, u16::MAX.into(), 2),
        19 | 23 => (0, u32::MAX.into(), 4),
        20 => (i64::MIN.into(), i64::MAX.into(), 8),
        21 => (0, u64::MAX.into(), 8),
        _ => return None,
    })
}
unsafe fn text_of(text: *const u16) -> String {
    let units = if text.is_null() { &[] } else { core::slice::from_raw_parts(text, SysStringLen(text) as usize) };
    base::text::from_utf16(units).collect()
}
fn number(text: &str) -> Result<i128, u32> {
    let text = text.trim_matches(' ');
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return Err(OTHER_TYPE);
    }
    text.parse().map_err(|_| TOO_LARGE)
}
unsafe fn value(from: &Variant) -> Result<i128, u32> {
    match from.kind {
        0 => Ok(0),
        TEXT => number(&text_of(from.place() as *const u16)),
        kind => {
            let (least, _, size) = range(kind).ok_or(OTHER_TYPE)?;
            let mask = u64::MAX >> (64 - 8 * size);
            let bits = from.value & mask;
            let is_negative = least < 0 && bits >> (8 * size - 1) & 1 != 0;
            Ok(i128::from(bits) - if is_negative { 1 << (8 * size) } else { 0 })
        }
    }
}
unsafe fn changed(from: &Variant, kind: u16) -> Result<u64, u32> {
    if kind == TEXT {
        let text = if from.kind == 0 { String::new() } else { format!("{}", value(from)?) };
        let units: alloc::vec::Vec<u16> = text.encode_utf16().collect();
        let new = SysAllocStringLen(units.as_ptr(), units.len() as u32);
        return if new.is_null() { Err(OUT_OF_MEMORY) } else { Ok(new as u64) };
    }
    let (least, most, size) = range(kind).ok_or(OTHER_TYPE)?;
    if kind == BOOL {
        let is_true = match from.kind {
            TEXT => match text_of(from.place() as *const u16) {
                text if text.eq_ignore_ascii_case("true") => true,
                text if text.eq_ignore_ascii_case("false") => false,
                text => match number(&text) {
                    Err(TOO_LARGE) => true,
                    value => value? != 0,
                },
            },
            _ => value(from)? != 0,
        };
        return Ok(if is_true { 0xffff } else { 0 });
    }
    // Gleich große Arten übernimmt Windows Bit für Bit, auch wenn sich dabei das Vorzeichen ändert. „Wahr“ heißt überall lauter Einsen.
    let is_same_size = from.kind != TEXT && range(from.kind).is_some_and(|other| other.2 == size);
    match value(from)? {
        value if is_same_size || from.kind == BOOL => Ok(value as u64 & u64::MAX >> (64 - 8 * size)),
        value if (least..=most).contains(&value) => Ok(value as u64 & u64::MAX >> (64 - 8 * size)),
        _ => Err(TOO_LARGE),
    }
}
#[bridge::export]
pub unsafe extern "system" fn VariantChangeType(target: *mut Variant, source: *const Variant, _flags: u16, kind: u16) -> u32 {
    if target.is_null() || source.is_null() {
        return NO_BYTES;
    }
    if (*source).kind == kind {
        return VariantCopy(target, source);
    }
    let new = match changed(&*source, kind) {
        Ok(new) => new,
        Err(error) => return error,
    };
    let status = VariantClear(target);
    if status != 0 {
        return status;
    }
    VariantInit(target);
    ((*target).kind, (*target).value) = (kind, new);
    0
}
/// Die Sprache spielt nur bei Kommazahlen und Zeiten eine Rolle.
#[bridge::export]
pub unsafe extern "system" fn VariantChangeTypeEx(target: *mut Variant, source: *const Variant, _locale: u32, flags: u16, kind: u16) -> u32 {
    VariantChangeType(target, source, flags, kind)
}
#[bridge::export]
pub unsafe extern "system" fn VarUI4FromStr(text: *const u16, _locale: u32, _flags: u32, result: *mut u32) -> u32 {
    if text.is_null() {
        return OTHER_TYPE;
    }
    let text: String = base::text::from_utf16(base::text::slice(text)).collect();
    match number(&text).and_then(|value| u32::try_from(value).map_err(|_| TOO_LARGE)) {
        Ok(value) => {
            result.write(value);
            0
        }
        Err(error) => error,
    }
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLocaleInfoW(locale: u32, kind: u32, buffer: *mut u16, size: i32) -> i32;
}
/// Geld als Text. Es zählt in Zehntausendsteln, Nullen am Ende fallen weg.
#[bridge::export]
pub unsafe extern "system" fn VarBstrFromCy(money: nt::Full, locale: u32, _flags: u32, result: *mut nt::Word) -> u32 {
    const DECIMAL: u32 = 14;
    if result.is_null() {
        return com::INVALID;
    }
    let money = money as i64;
    let (whole, part) = (money.unsigned_abs() / 10_000, money.unsigned_abs() % 10_000);
    let mut text = format!("{}{whole}", if money < 0 { "-" } else { "" });
    if part != 0 {
        let mut point = [0; 4];
        let length = GetLocaleInfoW(locale, DECIMAL, point.as_mut_ptr(), 4).clamp(0, 4) as usize;
        text.extend(base::text::from_utf16(&point[..length.saturating_sub(1)]));
        text += format!("{part:04}").trim_end_matches('0');
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let new = SysAllocStringLen(units.as_ptr(), units.len() as u32);
    result.write(new as usize as nt::Word);
    if new.is_null() { com::NO_MEMORY } else { 0 }
}
/// Nummern zu Namen, wie sie in der Beschreibung einer Schnittstelle stehen
#[bridge::export]
pub unsafe extern "system" fn DispGetIDsOfNames(description: u64, names: *const nt::Word, count: u32, numbers: *mut i32) -> u32 {
    if description == 0 {
        return com::INVALID;
    }
    com::method::<unsafe extern "system" fn(nt::Word, *const nt::Word, u32, *mut i32) -> u32>(description, 10)(description as nt::Word, names, count, numbers)
}
/// Ein fertiges `IDispatch` aus so einer Beschreibung gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn CreateStdDispatch(_outer: u64, _object: u64, _description: u64, result: *mut u64) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    com::NOT_IMPLEMENTED
}
/// Hängt zwei Texte aneinander, auch solche mit ungerader Zahl von Bytes. Das Ergebnis ist immer ein neuer.
#[bridge::export]
pub unsafe extern "system" fn VarBstrCat(one: *const u16, two: *const u16, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return com::INVALID;
    }
    let (length, other) = (SysStringByteLen(one), SysStringByteLen(two));
    let new = length.checked_add(other).map_or(core::ptr::null_mut(), |all| SysAllocStringByteLen(core::ptr::null(), all));
    result.write(new as usize as nt::Word);
    if new.is_null() {
        return com::NO_MEMORY;
    }
    for (text, count, at) in [(one, length, 0), (two, other, length)] {
        if count > 0 {
            core::ptr::copy_nonoverlapping(text.cast::<u8>(), new.cast::<u8>().add(at as usize), count as usize);
        }
    }
    0
}
/// 0 kleiner, 1 gleich, 2 größer. Keiner ist dasselbe wie ein leerer.
#[bridge::export]
pub unsafe extern "system" fn VarBstrCmp(one: *const u16, two: *const u16, locale: u32, flags: u32) -> u32 {
    let (length, other) = (SysStringLen(one), SysStringLen(two));
    if length == 0 || other == 0 {
        return 1 + u32::from(length > 0) - u32::from(other > 0);
    }
    client::kernel32::CompareStringW(locale, flags, one, length as i32, two, other as i32) as u32 - 1
}
/// Schriften und Bilder als Objekte
#[bridge::export]
pub unsafe extern "system" fn OleCreateFontIndirect(_about: u64, _kind: u64, result: *mut u64) -> u32 {
    if !result.is_null() {
        result.cast::<nt::Word>().write(0);
    }
    com::NOT_IMPLEMENTED
}
#[bridge::export]
pub unsafe extern "system" fn OleLoadPicture(_stream: u64, _size: i32, _keep: i32, _kind: u64, result: *mut u64) -> u32 {
    if !result.is_null() {
        result.cast::<nt::Word>().write(0);
    }
    com::NOT_IMPLEMENTED
}
#[bridge::export]
pub extern "system" fn OleCreatePropertyFrame(_: nt::Values<11>) -> u32 {
    com::NOT_IMPLEMENTED
}
