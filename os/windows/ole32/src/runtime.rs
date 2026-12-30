// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows Runtime: ihre Zeichenketten (HSTRING) und wie sich ein Thread anmeldet. Klassen stehen in `activation`.
use crate::{CoTaskMemAlloc, CoTaskMemFree, INVALID_ARGUMENT};
use alloc::vec::Vec;
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::*}};

const POINTER: u32 = 0x8000_4003;
const NO_MEMORY: u32 = 0x8007_000e;
const NOT_TERMINATED: u32 = 0x8000_0017;
const BOUNDS: u32 = 0x8000_000b;
const TOO_LONG: u32 = 0x8007_0216; // ERROR_ARITHMETIC_OVERFLOW
const TOO_BIG: u32 = 0x8008_0011; // MEM_E_INVALID_SIZE
/// So groß wie `HSTRING_HEADER`. Eine leere Zeichenkette hat keinen, dafür steht 0.
#[repr(C)]
pub struct Header {
    /// 1: gehört dem Aufrufer und liegt auf seinem Stapel, 2: noch kein Text, das Programm schreibt ihn gerade
    flags: u32,
    length: u32,
    unused: [u32; 2],
    text: *const u16,
}
/// Selbst angelegt: Kopf, Zähler, dann der Text mit einer 0 dahinter
#[repr(C)]
struct Owned {
    header: Header,
    count: AtomicU32,
}
const BORROWED: u32 = 1;
const BUFFER: u32 = 2;
static EMPTY: u16 = 0;
const _: () = assert!(size_of::<Header>() == 16 + size_of::<usize>());

pub unsafe fn text<'a>(string: *const Header) -> &'a [u16] {
    string.as_ref().map_or(&[], |header| core::slice::from_raw_parts(header.text, header.length as usize))
}
#[bridge::export]
pub unsafe extern "system" fn WindowsCreateString(source: *const u16, length: u32, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(null_mut());
    if length == 0 {
        return 0;
    }
    if source.is_null() {
        return POINTER;
    }
    let Some(size) = (length as usize).checked_mul(2).and_then(|size| size.checked_add(size_of::<Owned>() + 2)) else { return NO_MEMORY };
    let owned = CoTaskMemAlloc(size).cast::<Owned>();
    if owned.is_null() {
        return NO_MEMORY;
    }
    let to = owned.add(1).cast::<u16>();
    to.copy_from_nonoverlapping(source, length as usize);
    to.add(length as usize).write(0);
    owned.write(Owned { header: Header { flags: 0, length, unused: [0; 2], text: to }, count: AtomicU32::new(1) });
    result.write(owned.cast());
    0
}
/// Ohne Kopie: Der Text muss so lange bleiben wie `header`, und hinter ihm muss eine 0 stehen.
#[bridge::export]
pub unsafe extern "system" fn WindowsCreateStringReference(source: *const u16, length: u32, header: *mut Header, result: *mut *mut Header) -> u32 {
    if result.is_null() || header.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(null_mut());
    if source.is_null() {
        return if length == 0 { 0 } else { POINTER };
    }
    if source.add(length as usize).read() != 0 {
        return NOT_TERMINATED;
    }
    if length != 0 {
        header.write(Header { flags: BORROWED, length, unused: [0; 2], text: source });
        result.write(header);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsDuplicateString(string: *mut Header, result: *mut *mut Header) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    if string.as_ref().is_none_or(|header| header.flags & BORROWED != 0) {
        let text = text(string);
        return WindowsCreateString(text.as_ptr(), text.len() as u32, result);
    }
    (*string.cast::<Owned>()).count.fetch_add(1, Relaxed);
    result.write(string);
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsDeleteString(string: *mut Header) -> u32 {
    let owned = string.as_ref().is_some_and(|header| header.flags & BORROWED == 0);
    if owned && (*string.cast::<Owned>()).count.fetch_sub(1, AcqRel) == 1 {
        CoTaskMemFree(string.cast());
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsGetStringLen(string: *const Header) -> u32 {
    text(string).len() as u32
}
/// Nie 0, auch nicht bei einer leeren
#[bridge::export]
pub unsafe extern "system" fn WindowsGetStringRawBuffer(string: *const Header, length: *mut u32) -> *const u16 {
    if let Some(length) = length.as_mut() {
        *length = text(string).len() as u32;
    }
    string.as_ref().map_or(&EMPTY, |header| header.text)
}
#[bridge::export]
pub unsafe extern "system" fn WindowsIsStringEmpty(string: *const Header) -> i32 {
    text(string).is_empty().into()
}
#[bridge::export]
pub unsafe extern "system" fn WindowsStringHasEmbeddedNull(string: *const Header, result: *mut i32) -> u32 {
    let Some(result) = result.as_mut() else { return INVALID_ARGUMENT };
    *result = text(string).contains(&0).into();
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsCompareStringOrdinal(a: *const Header, b: *const Header, result: *mut i32) -> u32 {
    let Some(result) = result.as_mut() else { return INVALID_ARGUMENT };
    *result = text(a).cmp(text(b)) as i32;
    0
}

/// Ein neuer Text aus Stücken
pub unsafe fn build(parts: &[&[u16]], result: *mut *mut Header) -> u32 {
    let all: Vec<u16> = parts.concat();
    match u32::try_from(all.len()) {
        Ok(length) => WindowsCreateString(all.as_ptr(), length, result),
        Err(_) => TOO_BIG,
    }
}
/// Ab `start` bis zum Ende
#[bridge::export]
pub unsafe extern "system" fn WindowsSubstring(string: *mut Header, start: u32, result: *mut *mut Header) -> u32 {
    let length = text(string).len() as u32;
    WindowsSubstringWithSpecifiedLength(string, start, length.saturating_sub(start), result)
}
#[bridge::export]
pub unsafe extern "system" fn WindowsSubstringWithSpecifiedLength(string: *mut Header, start: u32, length: u32, result: *mut *mut Header) -> u32 {
    let Some(place) = result.as_mut() else { return INVALID_ARGUMENT };
    *place = null_mut();
    let Some(end) = start.checked_add(length) else { return TOO_LONG };
    text(string).get(start as usize..end as usize).map_or(BOUNDS, |part| build(&[part], result))
}
#[bridge::export]
pub unsafe extern "system" fn WindowsConcatString(first: *mut Header, second: *mut Header, result: *mut *mut Header) -> u32 {
    let Some(place) = result.as_mut() else { return INVALID_ARGUMENT };
    *place = null_mut();
    match (text(first), text(second)) {
        (one, []) if !one.is_empty() => WindowsDuplicateString(first, result),
        ([], _) => WindowsDuplicateString(second, result),
        (one, two) => build(&[one, two], result),
    }
}
/// Ersetzt jedes Vorkommen, von vorn und ohne dass sich zwei überlappen.
#[bridge::export]
pub unsafe extern "system" fn WindowsReplaceString(string: *mut Header, old: *mut Header, new: *mut Header, result: *mut *mut Header) -> u32 {
    let Some(place) = result.as_mut() else { return INVALID_ARGUMENT };
    *place = null_mut();
    let (whole, old, new) = (text(string), text(old), text(new));
    if old.is_empty() {
        return INVALID_ARGUMENT;
    }
    let (mut made, mut rest) = (Vec::new(), whole);
    while let Some(at) = rest.windows(old.len()).position(|part| part == old) {
        made.extend_from_slice(&rest[..at]);
        made.extend_from_slice(new);
        rest = &rest[at + old.len()..];
    }
    if rest.len() == whole.len() {
        return WindowsDuplicateString(string, result);
    }
    build(&[&made, rest], result)
}
/// Schneidet vorn oder hinten alles weg, was in `signs` vorkommt.
unsafe fn trim(string: *mut Header, signs: *const Header, result: *mut *mut Header, front: bool) -> u32 {
    let Some(place) = result.as_mut() else { return INVALID_ARGUMENT };
    *place = null_mut();
    let (whole, signs) = (text(string), text(signs));
    if signs.is_empty() {
        return INVALID_ARGUMENT;
    }
    let stays = |sign: &u16| !signs.contains(sign);
    let left = if front {
        &whole[whole.iter().position(stays).unwrap_or(whole.len())..]
    } else {
        &whole[..whole.iter().rposition(stays).map_or(0, |at| at + 1)]
    };
    if left.len() == whole.len() { WindowsDuplicateString(string, result) } else { build(&[left], result) }
}
#[bridge::export]
pub unsafe extern "system" fn WindowsTrimStringStart(string: *mut Header, signs: *const Header, result: *mut *mut Header) -> u32 {
    trim(string, signs, result, true)
}
#[bridge::export]
pub unsafe extern "system" fn WindowsTrimStringEnd(string: *mut Header, signs: *const Header, result: *mut *mut Header) -> u32 {
    trim(string, signs, result, false)
}
/// Platz für einen Text, den das Programm selbst hineinschreibt. Danach wird er mit `WindowsPromoteStringBuffer` zum Text.
#[bridge::export]
pub unsafe extern "system" fn WindowsPreallocateStringBuffer(length: u32, place: *mut *mut u16, buffer: *mut *mut Header) -> u32 {
    if place.is_null() || buffer.is_null() {
        return POINTER;
    }
    buffer.write(null_mut());
    place.write(null_mut());
    // Kopf, Text und die 0 müssen zusammen in 4 GiB passen, mit 32 Bit in deutlich weniger.
    let Some(size) = u32::checked_mul(length, 2).and_then(|size| size.checked_add(size_of::<Owned>() as u32 + 2)) else { return TOO_BIG };
    let owned = CoTaskMemAlloc(size as usize).cast::<Owned>();
    if owned.is_null() {
        return NO_MEMORY;
    }
    let to = owned.add(1).cast::<u16>();
    to.write_bytes(0, length as usize + 1);
    owned.write(Owned { header: Header { flags: BUFFER, length, unused: [0; 2], text: to }, count: AtomicU32::new(1) });
    place.write(to);
    buffer.write(owned.cast());
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsPromoteStringBuffer(buffer: *mut Header, result: *mut *mut Header) -> u32 {
    let Some(place) = result.as_mut() else { return POINTER };
    *place = null_mut();
    let Some(header) = buffer.as_mut() else { return 0 };
    if header.flags != BUFFER || header.text.add(header.length as usize).read() != 0 {
        return INVALID_ARGUMENT;
    }
    // Ein leerer Text hat keinen Kopf.
    if header.length == 0 {
        CoTaskMemFree(buffer.cast());
        return 0;
    }
    header.flags = 0;
    *place = buffer;
    0
}
#[bridge::export]
pub unsafe extern "system" fn WindowsDeleteStringBuffer(buffer: *mut Header) -> u32 {
    match buffer.as_ref() {
        None => 0,
        Some(header) if header.flags == BUFFER => {
            CoTaskMemFree(buffer.cast());
            0
        }
        Some(_) => INVALID_ARGUMENT,
    }
}

/// 0: Dieser Thread bedient seine Objekte selbst, 1: alle zusammen
#[bridge::export]
pub unsafe extern "system" fn RoInitialize(kind: u32) -> u32 {
    match kind {
        0 => crate::classes::CoInitializeEx(0, 2),
        1 => crate::classes::CoInitializeEx(0, 0),
        _ => INVALID_ARGUMENT,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RoUninitialize() {
    crate::classes::CoUninitialize();
}
/// Hält das gemeinsame Apartment am Leben. Bei uns bleibt es ohnehin, bis das Programm endet, das Merkzeichen ist nur nicht leer.
#[bridge::export]
pub unsafe extern "system" fn CoIncrementMTAUsage(cookie: *mut usize) -> u32 {
    if cookie.is_null() {
        return INVALID_ARGUMENT;
    }
    cookie.write(1);
    0
}
#[bridge::export]
pub extern "system" fn CoDecrementMTAUsage(cookie: usize) -> u32 {
    if cookie == 1 { 0 } else { INVALID_ARGUMENT }
}
