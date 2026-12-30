// SPDX-License-Identifier: GPL-2.0-or-later
//! COM-Objekte: Grundlage und `IShellItem`, ein Eintrag im Dateisystem
#![no_std]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

pub mod object;

use client::{heap, kernel32::*, ntdll::*};
use alloc::{boxed::Box, vec::Vec};
use base::text::{from_utf16, slice};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

pub type Guid = [u8; 16];
pub const fn guid(a: u32, b: u16, c: u16, d: [u8; 8]) -> Guid {
    let ([a0, a1, a2, a3], [b0, b1], [c0, c1]) = (a.to_le_bytes(), b.to_le_bytes(), c.to_le_bytes());
    [a0, a1, a2, a3, b0, b1, c0, c1, d[0], d[1], d[2], d[3], d[4], d[5], d[6], d[7]]
}
pub const UNKNOWN: Guid = guid(0, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const STREAM: Guid = guid(12, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
pub const SEQUENTIAL: Guid = guid(0x0c73_3a30, 0x2a1c, 0x11ce, [0xad, 0xe5, 0, 0xaa, 0, 0x44, 0x77, 0x3d]);
pub const SHELL_ITEM: Guid = guid(0x4382_6d1e, 0xe718, 0x42ee, [0xbc, 0x55, 0xa1, 0xe2, 0x61, 0xc3, 0x7b, 0xfe]);
const ITEM_ARRAY: Guid = guid(0xb63e_a76d, 0x1f85, 0x456f, [0xa1, 0x9c, 0x48, 0x15, 0x9e, 0xfa, 0x85, 0x8b]);

pub const OK: u32 = 0;
/// S_FALSE
pub const NO: u32 = 1;
pub const NOT_IMPLEMENTED: u32 = 0x8000_4001;
pub const NO_INTERFACE: u32 = 0x8000_4002;
pub const NULL_POINTER: u32 = 0x8000_4003;
pub const FAILED: u32 = 0x8000_4005;
pub const UNEXPECTED: u32 = 0x8000_ffff;
pub const NO_MEMORY: u32 = 0x8007_000e;
pub const INVALID: u32 = 0x8007_0057;
const NOT_FOUND: u32 = 0x8007_0002;
const NO_OBJECT: u32 = 0x8004_01e5; // MK_E_NOOBJECT

/// Tabelle der Methoden einer Schnittstelle
#[repr(transparent)]
pub struct Table<const N: usize>(pub [*const (); N]);
unsafe impl<const N: usize> Sync for Table<N> {}

/// Für Methoden, die es nicht gibt. `N` ist die Anzahl ihrer Werte samt Objekt.
pub unsafe extern "system" fn refuse<const N: usize>(_: nt::Values<N>) -> u32 {
    NOT_IMPLEMENTED
}
/// Methode `number` eines fremden Objekts. Der Aufrufer nennt die richtige Form.
///
/// # Safety
/// `object` muss ein COM-Objekt mit dieser Methode sein.
pub unsafe fn method<T: Copy>(object: u64, number: usize) -> T {
    const { assert!(size_of::<T>() == size_of::<usize>()) };
    core::mem::transmute_copy(&address(object, number))
}
/// Adresse der Methode, für `bridge::call!`
///
/// # Safety
/// Wie bei `method`.
pub unsafe fn address(object: u64, number: usize) -> usize {
    (object as *const *const usize).read().add(number).read()
}
/// # Safety
/// `object` muss 0 oder ein gültiges COM-Objekt sein.
pub unsafe fn hold(object: u64) {
    if object != 0 {
        method::<unsafe extern "system" fn(nt::Word) -> u32>(object, 1)(object as nt::Word);
    }
}
/// # Safety
/// Wie `hold`, danach gehört dem Aufrufer eine Bindung weniger.
pub unsafe fn release(object: u64) {
    if object != 0 {
        method::<unsafe extern "system" fn(nt::Word) -> u32>(object, 2)(object as nt::Word);
    }
}
/// # Safety
/// `object` muss ein COM-Objekt sein, `kind` und `result` müssen gültig sein.
pub unsafe fn query(object: u64, kind: *const Guid, result: *mut u64) -> u32 {
    bridge::call!(address(object, 0); unsafe extern "system" fn(u64, *const Guid, *mut u64) -> u32; object, kind, result)
}
/// Übergibt einen Text, den der Empfänger mit `CoTaskMemFree` freigibt.
///
/// # Safety
/// `target` muss 0 sein oder auf Platz für einen Zeiger zeigen.
pub unsafe fn give(text: &[u16], target: *mut *mut u16) -> u32 {
    if target.is_null() {
        return NULL_POINTER;
    }
    let copy = RtlAllocateHeap(heap(), 0, (text.len() + 1) * 2).cast::<u16>();
    target.write(copy);
    if copy.is_null() {
        return NO_MEMORY;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), copy, text.len());
    copy.add(text.len()).write(0);
    OK
}
/// STATSTG
#[repr(C)]
#[derive(Default)]
pub struct StreamState {
    pub name: nt::Word,
    pub kind: u32,
    pub size: u64,
    /// Geändert, angelegt, gelesen
    pub times: [u64; 3],
    pub mode: u32,
    pub locks: u32,
    pub class: Guid,
    pub bits: u32,
    pub reserved: u32,
}
/// `IStream::CopyTo`: Stück für Stück und ohne Sperre, das Ziel ist fremd und darf auch die Quelle selbst sein.
///
/// # Safety
/// `source` muss ein `IStream` sein, `target` 0 oder auch einer, `got` und `put` 0 oder gültig.
pub unsafe fn pour(source: u64, target: u64, length: u64, got: *mut nt::Full, put: *mut nt::Full) -> u32 {
    if target == 0 {
        return 0x8003_0009; // STG_E_INVALIDPOINTER
    }
    let mut data = alloc::vec![0u8; 0x4000];
    let (mut left, mut answer, mut sums) = (length, OK, [0u64; 2]);
    while left > 0 && answer as i32 >= 0 {
        let (mut count, mut written) = (0, 0);
        answer = method::<unsafe extern "system" fn(nt::Word, *mut u8, u32, *mut u32) -> u32>(source, 3)(source as nt::Word, data.as_mut_ptr(),
            left.min(data.len() as u64) as u32, &mut count);
        if count == 0 || (answer as i32) < 0 {
            break;
        }
        answer = method::<unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32>(target, 4)(target as nt::Word, data.as_ptr(), count, &mut written);
        left -= u64::from(count);
        sums = [sums[0] + u64::from(count), sums[1] + u64::from(written)];
    }
    for (place, sum) in [got, put].into_iter().zip(sums) {
        if !place.is_null() {
            place.write(sum);
        }
    }
    if answer == NO { OK } else { answer }
}
/// Zählt eine Bindung weniger und sagt, wie viele bleiben.
pub fn drop_count(count: &AtomicU32) -> u32 {
    count.fetch_sub(1, SeqCst) - 1
}

#[repr(C)]
struct Item {
    table: &'static Table<8>,
    count: AtomicU32,
    /// Vollständig, ohne `\` am Ende außer ganz oben
    path: Vec<u16>,
}
static ITEM: Table<8> = Table([item_query as *const (), item_hold as *const (), item_release as *const (),
    refuse::<5> as *const (), item_parent as *const (), item_name as *const (), item_attributes as *const (),
    item_compare as *const ()]);

/// Neuer Eintrag. Die Datei muss es nicht geben.
pub fn item(path: &[u16]) -> u64 {
    Box::into_raw(Box::new(Item { table: &ITEM, count: AtomicU32::new(1), path: path.to_vec() })) as u64
}
/// Pfad eines beliebigen `IShellItem`
///
/// # Safety
/// `item` muss 0 oder ein gültiges `IShellItem` sein.
pub unsafe fn item_path(item: u64) -> Option<Vec<u16>> {
    if item == 0 {
        return None;
    }
    let mut text = core::ptr::null_mut();
    let work: unsafe extern "system" fn(nt::Word, u32, *mut *mut u16) -> u32 = method(item, 5);
    if work(item as nt::Word, FILE_PATH, &mut text) as i32 >= 0 && !text.is_null() {
        let path = slice(text).to_vec();
        RtlFreeHeap(heap(), 0, text.cast());
        return Some(path);
    }
    None
}
/// `SHCreateItemFromParsingName`: nur vollständige Pfade, die es gibt
///
/// # Safety
/// Die Zeiger müssen 0 oder gültig sein.
pub unsafe fn parse(name: *const u16, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if name.is_null() || kind.is_null() {
        return INVALID;
    }
    let given = slice(name);
    if given.len() < 2 || given[1] != u16::from(b':') {
        return NOT_FOUND;
    }
    let mut path = alloc::vec![0u16; 1024];
    let length = GetFullPathNameW(name, 1024, path.as_mut_ptr(), core::ptr::null_mut()) as usize;
    if length == 0 || length >= 1024 || GetFileAttributesW(path.as_ptr()) == u32::MAX {
        return NOT_FOUND;
    }
    path.truncate(length);
    while path.len() > 3 && path.last() == Some(&SLASH) {
        path.pop();
    }
    let item = item(&path);
    let answer = query(item, kind, result);
    release(item);
    answer
}
const SLASH: u16 = b'\\' as u16;
const FILE_PATH: u32 = 0x8005_8000;

#[bridge::callback]
unsafe extern "system" fn item_query(this: *mut Item, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, SHELL_ITEM].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    item_hold(this);
    OK
}
unsafe extern "system" fn item_hold(this: *mut Item) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn item_release(this: *mut Item) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
#[bridge::callback]
unsafe extern "system" fn item_parent(this: *mut Item, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let path = &(*this).path;
    let at = path.iter().rposition(|&c| c == SLASH).filter(|_| path.len() > 3);
    // `C:\Datei` liegt in `C:\`.
    result.write(at.map_or(0, |at| item(&path[..at.max(3)])));
    if at.is_some() { OK } else { NO_OBJECT }
}
unsafe extern "system" fn item_name(this: *mut Item, form: u32, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    let path = &(*this).path;
    let last = path.iter().rposition(|&c| c == SLASH).filter(|_| path.len() > 3).map_or(0, |at| at + 1);
    match form {
        // Nur der Name: zum Anzeigen, Bearbeiten und innerhalb des Ordners
        0 | 0x8001_8001 | 0x8003_1001 | 0x8007_c001 | 0x8008_0001 => give(&path[last..], result),
        0x8002_8000 | 0x8004_c000 | FILE_PATH => give(path, result),
        _ => NOT_IMPLEMENTED,
    }
}
unsafe extern "system" fn item_attributes(this: *mut Item, mask: u32, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let mut path = (*this).path.clone();
    path.push(0);
    let found = GetFileAttributesW(path.as_ptr());
    if found == u32::MAX {
        result.write(0);
        return NOT_FOUND;
    }
    // Kopieren, Umbenennen, Löschen und dass es im Dateisystem liegt, gilt für alle.
    let mut all = 0x4000_0000 | 0x33;
    for (from, to) in [(1, 0x4_0000), (2, 0x8_0000), (0x10, 0x3000_0000)] {
        all |= if found & from != 0 { to } else { 0 };
    }
    all |= if found & 0x10 == 0 { 0x40_0000 } else { 0 };
    result.write(all & mask);
    if all & mask == mask { OK } else { NO }
}
#[bridge::callback]
unsafe extern "system" fn item_compare(this: *mut Item, other: u64, _how: u32, order: *mut i32) -> u32 {
    let Some(other) = item_path(other).filter(|_| !order.is_null()) else { return INVALID };
    let lower = |text: &[u16]| from_utf16(text).flat_map(char::to_lowercase).collect::<Vec<_>>();
    let result = lower(&(*this).path).cmp(&lower(&other)) as i32;
    order.write(result);
    if result == 0 { OK } else { NO }
}

/// Liste von Einträgen (`IShellItemArray`)
#[repr(C)]
struct Items {
    table: &'static Table<10>,
    count: AtomicU32,
    paths: Vec<Vec<u16>>,
}
static ITEMS: Table<10> = Table([items_query as *const (), items_hold as *const (), items_release as *const (),
    refuse::<5> as *const (), refuse::<4> as *const (), refuse::<4> as *const (), refuse::<4> as *const (), items_count as *const (),
    items_at as *const (), refuse::<2> as *const ()]);
pub fn items(paths: Vec<Vec<u16>>) -> u64 {
    Box::into_raw(Box::new(Items { table: &ITEMS, count: AtomicU32::new(1), paths })) as u64
}
#[bridge::callback]
unsafe extern "system" fn items_query(this: *mut Items, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, ITEM_ARRAY].contains(&*kind);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    items_hold(this);
    OK
}
unsafe extern "system" fn items_hold(this: *mut Items) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn items_release(this: *mut Items) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
unsafe extern "system" fn items_count(this: *mut Items, result: *mut u32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write((*this).paths.len() as u32);
    OK
}
#[bridge::callback]
unsafe extern "system" fn items_at(this: *mut Items, at: u32, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let found = (&(*this).paths).get(at as usize).map(|path| item(path));
    result.write(found.unwrap_or(0));
    if found.is_some() { OK } else { INVALID }
}
