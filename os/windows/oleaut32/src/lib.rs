// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte und Werte von OLE Automation (BSTR und VARIANT)
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

mod array;
mod change;
mod picture;
mod times;

use client::ntdll::*;
use core::{ptr::{copy_nonoverlapping, null_mut}, sync::atomic::Ordering::SeqCst};

const BAD_VARIABLE_TYPE: u32 = 0x8002_0008;
const OUT_OF_MEMORY: u32 = 0x8007_000e;

/// Ein BSTR zeigt auf den Text. Davor steht seine Länge in Bytes, dahinter eine 0.
const HEAD: usize = 8;
unsafe fn allocate(from: *const u8, length: usize) -> *mut u16 {
    let Some(size) = length.checked_add(HEAD + 2).filter(|&size| size <= u32::MAX as usize) else { return null_mut() };
    let block = RtlAllocateHeap(client::heap(), 8, size); // geleert
    if block.is_null() {
        return null_mut();
    }
    block.add(HEAD - 4).cast::<u32>().write(length as u32);
    if !from.is_null() {
        copy_nonoverlapping(from, block.add(HEAD), length);
    }
    block.add(HEAD).cast()
}
#[bridge::export]
pub unsafe extern "system" fn SysAllocString(text: *const u16) -> *mut u16 {
    if text.is_null() { null_mut() } else { SysAllocStringLen(text, base::text::slice(text).len() as u32) }
}
#[bridge::export]
pub unsafe extern "system" fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16 {
    allocate(text.cast(), 2 * length as usize)
}
#[bridge::export]
pub unsafe extern "system" fn SysAllocStringByteLen(text: *const u8, length: u32) -> *mut u16 {
    allocate(text, length as usize)
}
#[bridge::export]
pub unsafe extern "system" fn SysFreeString(text: *mut u16) {
    if !text.is_null() {
        RtlFreeHeap(client::heap(), 0, text.cast::<u8>().sub(HEAD));
    }
}
#[bridge::export]
pub unsafe extern "system" fn SysReAllocString(place: *mut *mut u16, text: *const u16) -> i32 {
    let new = SysAllocString(text);
    replace(place, new, text.is_null())
}
#[bridge::export]
pub unsafe extern "system" fn SysReAllocStringLen(place: *mut *mut u16, text: *const u16, length: u32) -> i32 {
    let new = SysAllocStringLen(text, length);
    replace(place, new, false)
}
unsafe fn replace(place: *mut *mut u16, new: *mut u16, empty: bool) -> i32 {
    if new.is_null() && !empty {
        return 0;
    }
    SysFreeString(place.replace(new));
    1
}
#[bridge::export]
pub unsafe extern "system" fn SysStringByteLen(text: *const u16) -> u32 {
    if text.is_null() { 0 } else { text.cast::<u32>().sub(1).read() }
}
#[bridge::export]
pub unsafe extern "system" fn SysStringLen(text: *const u16) -> u32 {
    SysStringByteLen(text) / 2
}

/// VARIANT: Art, dann ab Byte 8 der Wert
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    kind: u16,
    reserved: [u16; 3],
    value: u64,
    #[cfg(target_pointer_width = "64")]
    more: u64,
}
impl Variant {
    /// Der Wert als Zeiger. Mit 32 Bit kann dahinter noch Altes stehen.
    fn place(&self) -> u64 {
        (self.value as nt::Word).into()
    }
}
const TEXT: u16 = 8;
const DISPATCH: u16 = 9;
const OBJECT: u16 = 13;
const BY_REFERENCE: u16 = 0x4000;
const FIELD: u16 = 0x2000;
/// Arten, bei denen der Wert schon alles ist: Zahlen, Datum, Fehler, Wahrheitswert, FILETIME
fn is_simple(kind: u16) -> bool {
    matches!(kind, 0..=7 | 10 | 11 | 14 | 16..=23 | 64) || kind & BY_REFERENCE != 0
}
#[bridge::export]
pub unsafe extern "system" fn VariantInit(variant: *mut Variant) {
    variant.write(Variant { kind: 0, reserved: [0; 3], value: 0, #[cfg(target_pointer_width = "64")] more: 0 });
}
#[bridge::export]
pub unsafe extern "system" fn VariantClear(variant: *mut Variant) -> u32 {
    match (*variant).kind {
        TEXT => SysFreeString((*variant).place() as *mut u16),
        OBJECT | DISPATCH => com::release((*variant).place()),
        kind if is_simple(kind) => {}
        kind if kind & FIELD != 0 => {
            let status = array::SafeArrayDestroy((*variant).place() as *mut array::Array);
            if status != 0 {
                return status;
            }
        }
        _ => return BAD_VARIABLE_TYPE,
    }
    (*variant).kind = 0;
    0
}
#[bridge::export]
pub unsafe extern "system" fn VariantCopy(target: *mut Variant, source: *const Variant) -> u32 {
    if core::ptr::eq(target, source) {
        return 0;
    }
    let mut copy = source.read();
    if copy.kind == TEXT && copy.place() != 0 {
        let text = copy.place() as *const u16;
        copy.value = SysAllocStringByteLen(text.cast(), SysStringByteLen(text)) as u64;
        if copy.value == 0 {
            return OUT_OF_MEMORY;
        }
    } else if matches!(copy.kind, OBJECT | DISPATCH) {
        com::hold(copy.place());
    } else if copy.kind & (FIELD | BY_REFERENCE) == FIELD {
        let mut new = null_mut();
        let status = array::SafeArrayCopy(copy.place() as *mut array::Array, &mut new);
        if status != 0 {
            return status;
        }
        copy.value = new as u64;
    } else if copy.kind != TEXT && !is_simple(copy.kind) {
        return BAD_VARIABLE_TYPE;
    }
    let status = VariantClear(target);
    if status != 0 {
        VariantClear(&mut copy);
        return status;
    }
    target.write(copy);
    0
}
/// Ein Fehlerobjekt je Thread, dieses hält die Bibliothek selbst fest.
fn last_error() -> &'static client::Mutex<alloc::vec::Vec<(u32, u64)>> {
    static LAST: client::Mutex<alloc::vec::Vec<(u32, u64)>> = client::Mutex::new(alloc::vec::Vec::new());
    &LAST
}
unsafe fn take_error() -> u64 {
    let thread = base::thread_block(nt::offset::TEB_THREAD_ID) as u32;
    let mut last = last_error().lock();
    last.iter().position(|entry| entry.0 == thread).map_or(0, |at| last.swap_remove(at).1)
}
/// Gibt das Fehlerobjekt ab, danach ist keines mehr da. 1 (S_FALSE), wenn es keines gab.
#[bridge::export]
pub unsafe extern "system" fn GetErrorInfo(_reserved: u32, info: *mut u64) -> u32 {
    let found = take_error();
    info.cast::<nt::Word>().write(found as nt::Word);
    u32::from(found == 0)
}
#[bridge::export]
pub unsafe extern "system" fn SetErrorInfo(_reserved: u32, info: u64) -> u32 {
    com::hold(info);
    com::release(take_error());
    if info != 0 {
        last_error().lock().push((base::thread_block(nt::offset::TEB_THREAD_ID) as u32, info));
    }
    0
}

/// Zeichenketten geben wir immer sofort frei, da gibt es keinen Vorrat abzuschalten.
#[bridge::export]
pub extern "system" fn SetOaNoCache() {}
/// Objekte, die laufende Programme anderen anbieten. Das tut hier keines. MK_E_UNAVAILABLE
#[bridge::export]
pub unsafe extern "system" fn GetActiveObject(_class: *const com::Guid, _reserved: *mut u8, object: *mut nt::Word) -> u32 {
    if object.is_null() {
        return com::INVALID;
    }
    object.write(0);
    0x8004_01e3
}
