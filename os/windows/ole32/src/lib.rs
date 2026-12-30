// SPDX-License-Identifier: GPL-2.0-or-later
//! Grundlage von COM: Speicher, Kennungen und Namen. Klassen stehen in `classes`, Objekte zwischen Threads in `passing`.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

mod classes;
mod clipboard;
mod drag;
mod files;
mod automation;
mod options;
mod passing;
mod remote;
mod runtime;
mod stream;

use client::{kernel32::*, ntdll::*};
use com::{guid, Guid};
use core::ptr::null_mut;

const INVALID_ARGUMENT: u32 = 0x8007_0057;
const CLASS_NOT_REGISTERED: u32 = 0x8004_0154;

const NO_AGGREGATION: u32 = 0x8004_0110;
/// Ende der Kennungen, die zu COM selbst gehören
const SYSTEM: [u8; 8] = [0xc0, 0, 0, 0, 0, 0, 0, 0x46];
#[bridge::export]
pub unsafe extern "system" fn CoTaskMemAlloc(size: usize) -> *mut u8 {
    RtlAllocateHeap(client::heap(), 0, size)
}
#[bridge::export]
pub unsafe extern "system" fn CoTaskMemRealloc(block: *mut u8, size: usize) -> *mut u8 {
    if block.is_null() {
        return CoTaskMemAlloc(size);
    }
    if size == 0 {
        CoTaskMemFree(block);
        return core::ptr::null_mut();
    }
    RtlReAllocateHeap(client::heap(), 0, block, size)
}
#[bridge::export]
pub unsafe extern "system" fn CoTaskMemFree(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
/// Zufällige Kennung nach RFC 9562, Version 4
#[bridge::export]
pub unsafe extern "system" fn CoCreateGuid(guid: *mut [u8; 16]) -> u32 {
    let mut bytes = [0u8; 16];
    let status = NtQuerySystemInformation(nt::SYSTEM_RANDOM, bytes.as_mut_ptr(), 16, core::ptr::null_mut());
    if status != nt::Status::SUCCESS {
        return 0x8000_ffff;
    }
    bytes[7] = bytes[7] & 0x0f | 0x40;
    bytes[8] = bytes[8] & 0x3f | 0x80;
    guid.write(bytes);
    0
}
/// Gibt frei, was in einem STGMEDIUM steckt.
#[bridge::export]
pub unsafe extern "system" fn ReleaseStgMedium(medium: *mut Medium) {
    let Some(medium) = medium.as_mut() else { return };
    let Medium { kind, value, owner } = core::mem::replace(medium, Medium { kind: 0, value: 0, owner: 0 });
    // Hat der Speicher einen Besitzer, räumt der auf. Nur Datenströme und Namen gehören immer dem Empfänger.
    match kind {
        2 => CoTaskMemFree(value as *mut u8),
        4 | 8 => com::release(client::sign(value)),
        1 if owner == 0 => {
            GlobalFree(client::sign(value));
        }
        16 if owner == 0 => {
            DeleteObject(client::sign(value));
        }
        _ => {}
    }
    com::release(client::sign(owner));
}
/// STGMEDIUM
#[repr(C)]
pub struct Medium {
    pub kind: u32,
    pub value: nt::Word,
    pub owner: nt::Word,
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalFree(block: u64) -> u64;
}
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysFreeString(text: *mut u16);
    fn SysAllocStringByteLen(text: *const u8, length: u32) -> *mut u16;
    fn SysStringByteLen(text: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn DeleteObject(object: u64) -> i32;
}
/// `{12345678-1234-1234-1234-123456789ABC}`
fn text(guid: &Guid) -> alloc::string::String {
    let g = guid;
    alloc::format!("{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        u32::from_le_bytes([g[0], g[1], g[2], g[3]]), u16::from_le_bytes([g[4], g[5]]), u16::from_le_bytes([g[6], g[7]]),
        g[8], g[9], g[10], g[11], g[12], g[13], g[14], g[15])
}
/// Umkehrung davon. Bei einem Fehler kommt zurück, was bis dahin gelesen ist und wie viele Bytes das sind.
fn parse(text: &[u16]) -> Result<Guid, (Guid, usize)> {
    // Stelle im Text, Ziffern, Stelle in der Kennung. Die ersten drei Zahlen stehen mit dem kleinsten Byte vorn.
    const PARTS: [(usize, usize, usize); 11] = [(1, 8, 0), (10, 4, 4), (15, 4, 6), (20, 2, 8), (22, 2, 9), (25, 2, 10), (27, 2, 11), (29, 2, 12),
        (31, 2, 13), (33, 2, 14), (35, 2, 15)];
    let is = |at: usize, c: u8| text.get(at) == Some(&c.into());
    let mut result = [0; 16];
    for (at, digits, target) in PARTS {
        let mut value = 0u32;
        for i in at..at + digits {
            let digit = text.get(i).and_then(|&c| char::from_u32(c.into())).and_then(|c| c.to_digit(16));
            value = value << 4 | digit.ok_or((result, target + digits / 2))?;
        }
        result[target..target + digits / 2].copy_from_slice(&value.to_le_bytes()[..digits / 2]);
        if matches!(at + digits, 9 | 14 | 19 | 24) && !is(at + digits, b'-') {
            return Err((result, target + digits / 2));
        }
    }
    if is(0, b'{') && is(37, b'}') && text.len() == 38 { Ok(result) } else { Err((result, 16)) }
}
/// Liefert die Länge mit der 0 oder 0, wenn der Platz nicht reicht.
#[bridge::export]
pub unsafe extern "system" fn StringFromGUID2(guid: *const Guid, target: *mut u16, size: i32) -> i32 {
    const LENGTH: usize = 39;
    if size < LENGTH as i32 {
        return 0;
    }
    for (i, unit) in text(&*guid).encode_utf16().chain([0]).enumerate() {
        target.add(i).write(unit);
    }
    LENGTH as i32
}
#[bridge::export]
pub unsafe extern "system" fn StringFromCLSID(guid: *const Guid, result: *mut *mut u16) -> u32 {
    com::give(&text(&*guid).encode_utf16().collect::<alloc::vec::Vec<_>>(), result)
}
#[bridge::export]
pub unsafe extern "system" fn StringFromIID(guid: *const Guid, result: *mut *mut u16) -> u32 {
    StringFromCLSID(guid, result)
}
const BAD_CLASS: u32 = 0x8004_01f3;
const BAD_INTERFACE: u32 = 0x8004_01f4;
unsafe fn read(given: &[u16], result: *mut Guid) -> bool {
    match parse(given) {
        Ok(guid) => {
            result.write(guid);
            true
        }
        // Auch Windows lässt den gelesenen Anfang stehen.
        Err((guid, length)) => {
            core::ptr::copy_nonoverlapping(guid.as_ptr(), result.cast(), length);
            false
        }
    }
}
/// Nimmt außer einer Kennung auch den Namen einer Klasse.
#[bridge::export]
pub unsafe extern "system" fn CLSIDFromString(given: *const u16, result: *mut Guid) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    if given.is_null() {
        result.write([0; 16]);
        return 0;
    }
    match base::text::slice(given) {
        [] => BAD_CLASS,
        given if given[0] == u16::from(b'{') => if read(given, result) { 0 } else { BAD_CLASS },
        given => match class_of(given) {
            Some(Ok(class)) => {
                result.write(class);
                0
            }
            Some(Err(_)) => BAD_CLASS,
            None => {
                result.write([0; 16]);
                BAD_CLASS
            }
        },
    }
}
#[bridge::export]
pub unsafe extern "system" fn IIDFromString(given: *const u16, result: *mut Guid) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    if given.is_null() {
        result.write([0; 16]);
        return 0;
    }
    let given = base::text::slice(given);
    if given.len() != 38 {
        return INVALID_ARGUMENT;
    }
    if read(given, result) { 0 } else { BAD_INTERFACE }
}
/// Klasse zu einem Namen wie `Programm.Dokument.1`. Ohne Nummer dahinter verweist er auf die neueste Fassung.
unsafe fn class_of(name: &[u16]) -> Option<Result<Guid, (Guid, usize)>> {
    let name = alloc::string::String::from_utf16(name).ok().filter(|name| name.len() < 256 && !name.contains(['\\', '/']))?;
    let direct = |name: &str| classes::setting(&alloc::format!(r"{name}\CLSID"), "");
    let class = direct(&name).or_else(|| {
        let newest = classes::setting(&alloc::format!(r"{name}\CurVer"), "")?;
        direct(&alloc::string::String::from_utf16(&newest).ok()?)
    });
    class.map(|class| parse(&class)).or_else(|| classes::built_in_name(&name).map(Ok))
}
#[bridge::export]
pub unsafe extern "system" fn CLSIDFromProgID(name: *const u16, class: *mut Guid) -> u32 {
    if class.is_null() || name.is_null() {
        return INVALID_ARGUMENT;
    }
    let found = class_of(base::text::slice(name)).and_then(Result::ok);
    class.write(found.unwrap_or([0; 16]));
    if found.is_some() { 0 } else { BAD_CLASS }
}
#[bridge::export]
pub unsafe extern "system" fn CLSIDFromProgIDEx(name: *const u16, class: *mut Guid) -> u32 {
    CLSIDFromProgID(name, class)
}
#[bridge::export]
pub unsafe extern "system" fn ProgIDFromCLSID(class: *const Guid, result: *mut *mut u16) -> u32 {
    if class.is_null() || result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(null_mut());
    match classes::setting(&alloc::format!(r"CLSID\{}\ProgID", text(&*class)), "") {
        Some(name) => com::give(&name, result),
        None => CLASS_NOT_REGISTERED,
    }
}

/// PROPVARIANT: Art, dann ab Byte 8 der Wert. Listen und Felder gelten als ungültige Art.
#[bridge::export]
pub unsafe extern "system" fn PropVariantClear(variant: *mut u8) -> u32 {
    const LIST: u32 = 0x1000;
    let variant = variant.cast::<u64>(); // so in den Werten stünde es bei 32 Bit für einen einzigen Zeiger
    if variant.is_null() {
        return 0;
    }
    let kind = u32::from(variant.cast::<u16>().read());
    let value = client::sign(variant.add(1).cast::<nt::Word>().read());
    match kind {
        0..=7 | 10 | 11 | 14 | 16..=23 | 64 => {}
        8 => SysFreeString(value as *mut u16),
        // Texte und Kennungen
        30 | 31 | 72 => CoTaskMemFree(value as *mut u8),
        // Objekte und Datenströme
        9 | 13 | 66..=69 => com::release(value),
        // Bytes: Länge, dahinter der Zeiger
        65 => CoTaskMemFree(client::sign(variant.add(1).cast::<nt::Word>().add(1).read()) as *mut u8),
        // Zahlen am Stück
        _ if kind & LIST != 0 && matches!(kind & !LIST, 2..=7 | 10 | 11 | 16..=23 | 64 | 72) => {
            CoTaskMemFree(client::sign(variant.add(1).cast::<nt::Word>().add(1).read()) as *mut u8);
        }
        _ => return 0x8003_0057, // STG_E_INVALIDPARAMETER
    }
    core::ptr::write_bytes(variant, 0, if size_of::<nt::Word>() == 8 { 3 } else { 2 });
    0
}
/// Eigene Kopie samt Texten und Bytes, Objekte bekommen eine Verbindung mehr. Listen kopiert das hier nicht.
#[bridge::export]
pub unsafe extern "system" fn PropVariantCopy(target: *mut u8, source: *const u8) -> u32 {
    const NARROW: bool = size_of::<nt::Word>() == 4;
    const NO_MEMORY: u32 = 0x8007_000e;
    let mut new = [0u64; 3];
    core::ptr::copy_nonoverlapping(source, new.as_mut_ptr().cast(), if NARROW { 16 } else { 24 });
    let kind = new[0] as u16;
    let words = new.as_mut_ptr().add(1).cast::<nt::Word>();
    let copy = |place: *mut nt::Word, size: usize| {
        let old = client::sign(place.read()) as *const u8;
        if old.is_null() {
            return true;
        }
        let block = CoTaskMemAlloc(size);
        if !block.is_null() {
            core::ptr::copy_nonoverlapping(old, block, size);
            place.write(block as usize as nt::Word);
        }
        !block.is_null()
    };
    let text = client::sign(words.read());
    let done = match kind {
        0..=7 | 10 | 11 | 14 | 16..=23 | 64 => true,
        8 if text == 0 => true,
        8 => {
            let text = SysAllocStringByteLen(text as *const u8, SysStringByteLen(text as *const u16));
            words.write(text as usize as nt::Word);
            !text.is_null()
        }
        30 | 31 if text == 0 => true,
        30 => copy(words, base::text::slice(text as *const u8).len() + 1),
        31 => copy(words, 2 * base::text::slice(text as *const u16).len() + 2),
        72 => copy(words, 16),
        65 => copy(words.add(1), words.cast::<u32>().read() as usize),
        9 | 13 | 66 | 67 => {
            com::hold(text);
            true
        }
        12 | 15 => return 0x8003_0057, // STG_E_INVALIDPARAMETER
        _ => return 0x8002_0008, // DISP_E_BADVARTYPE
    };
    if !done {
        return NO_MEMORY;
    }
    core::ptr::copy_nonoverlapping(new.as_ptr().cast::<u8>(), target, if NARROW { 16 } else { 24 });
    0
}
/// Wer ein Objekt aus einem anderen Prozess ruft. Das gibt es bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn CoGetCallerTID(thread: *mut u32) -> u32 {
    if thread.is_null() {
        return INVALID_ARGUMENT;
    }
    thread.write(0);
    0x8001_0117 // RPC_E_CALL_COMPLETE
}
#[bridge::export]
pub extern "system" fn CoRegisterChannelHook(_extension: *const Guid, _hook: u64) -> u32 {
    0x8000_4001
}
/// Verbunddateien gibt es noch nicht.
#[bridge::export]
pub unsafe extern "system" fn StgCreateStorageEx(_name: *const u16, _mode: u32, _format: u32, _attributes: u32, _options: u64, _security: u64,
    _kind: *const Guid, object: *mut nt::Word) -> u32 {
    if object.is_null() {
        return 0x8003_0009; // STG_E_INVALIDPOINTER
    }
    object.write(0);
    0x8003_0001 // STG_E_INVALIDFUNCTION
}

/// Filter für Aufrufe zwischen Programmen. Solche Aufrufe gibt es nicht, gefragt würde er nie. CO_E_NOT_SUPPORTED
#[bridge::export]
pub extern "system" fn CoRegisterMessageFilter(_: nt::Values<2>) -> u32 {
    0x8000_4021
}
/// Der übliche Stellvertreter, eingebaut in ein eigenes Objekt. Zu anderen Programmen kommt noch keiner.
#[bridge::export]
pub unsafe extern "system" fn CoGetStdMarshalEx(_outer: u64, _flags: u32, result: *mut nt::Word) -> u32 {
    if result.is_null() {
        return 0x8007_0057;
    }
    result.write(0);
    0x8000_4001
}
/// Verbunddateien im Arbeitsspeicher
#[bridge::export]
pub extern "system" fn CreateILockBytesOnHGlobal(_: nt::Values<3>) -> u32 {
    0x8000_4001
}
#[bridge::export]
pub extern "system" fn GetHGlobalFromILockBytes(_: nt::Values<2>) -> u32 {
    0x8000_4001
}
#[bridge::export]
pub extern "system" fn StgCreateDocfileOnILockBytes(_: nt::Values<4>) -> u32 {
    0x8003_0001 // STG_E_INVALIDFUNCTION
}

#[bridge::export]
pub extern "system" fn StgOpenStorageOnILockBytes(_: nt::Values<6>) -> u32 {
    0x8003_0001 // STG_E_INVALIDFUNCTION
}
/// Namen für Objekte (Moniker) gibt es nicht, also auch nichts, worin man sie auflöst.
#[bridge::export]
pub extern "system" fn CreateBindCtx(_: nt::Values<2>) -> u32 {
    0x8000_4001
}

/// Wer nach vorn darf, sagt der Kernel, weitergeben lässt sich das nicht. Ein Objekt braucht es aber.
#[bridge::export]
pub extern "system" fn CoAllowSetForegroundWindow(object: *mut u8, _reserved: *mut u8) -> u32 {
    if object.is_null() { 0x8007_0057 } else { 0x8000_4001 }
}
