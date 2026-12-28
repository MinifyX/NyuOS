// SPDX-License-Identifier: GPL-2.0-or-later
//! Windows Runtime: ihre Zeichenketten (HSTRING) und der Weg zu ihren Klassen. Klassen gibt es noch keine, danach zu fragen ist
//! trotzdem erlaubt, und Programme kommen mit „nicht registriert“ zurecht.
use crate::{CoTaskMemAlloc, CoTaskMemFree, CLASS_NOT_REGISTERED, INVALID_ARGUMENT};
use com::Guid;
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::*}};

const POINTER: u32 = 0x8000_4003;
const NO_MEMORY: u32 = 0x8007_000e;
const NOT_TERMINATED: u32 = 0x8000_0017;
/// So groß wie `HSTRING_HEADER`. Eine leere Zeichenkette hat keinen, dafür steht 0.
#[repr(C)]
pub struct Header {
    /// 1: gehört dem Aufrufer und liegt auf seinem Stapel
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
const _: () = assert!(size_of::<Header>() == 16 + size_of::<usize>());

unsafe fn text<'a>(string: *const Header) -> &'a [u16] {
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
    static EMPTY: u16 = 0;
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
/// Verweise, die in jedem Thread gelten, gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn RoGetAgileReference(_options: u32, _interface: *const Guid, _object: *mut u8, result: *mut *mut u8) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(core::ptr::null_mut());
    0x8000_4001
}
#[bridge::export]
pub unsafe extern "system" fn RoGetActivationFactory(class: *const Header, _interface: *const Guid, result: *mut *mut u8) -> u32 {
    RoActivateInstance(class, result)
}
#[bridge::export]
pub unsafe extern "system" fn RoActivateInstance(class: *const Header, result: *mut *mut u8) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(null_mut());
    if crate::classes::home().is_none() {
        return crate::classes::NOT_INITIALIZED;
    }
    if text(class).is_empty() { INVALID_ARGUMENT } else { CLASS_NOT_REGISTERED }
}
