// SPDX-License-Identifier: GPL-2.0-or-later
//! Felder von OLE Automation (SAFEARRAY): Beschreibung, dahinter die Grenzen je Richtung, und die Werte in einem eigenen Block.
use crate::*;

const UNEXPECTED: u32 = 0x8000_ffff;
const INVALID: u32 = 0x8007_0057;
const BAD_INDEX: u32 = 0x8002_000b;
const LOCKED: u32 = 0x8002_000d;

/// Was die Elemente sind, wichtig beim Kopieren und Wegwerfen
const TEXTS: u16 = 0x100;
const UNKNOWNS: u16 = 0x200;
const DISPATCHES: u16 = 0x400;
const VARIANTS: u16 = 0x800;
/// Die Art steht vor der Beschreibung.
const HAS_KIND: u16 = 0x80;
/// Liegt nicht im Heap oder darf seine Größe nicht ändern: AUTO, STATIC, EMBEDDED, FIXEDSIZE
const NOT_OURS: u16 = 0x17;
const FIXED: u16 = 0x10;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Bound {
    count: u32,
    first: i32,
}
/// SAFEARRAY. Die Grenzen stehen dahinter, die letzte Richtung zuerst.
#[repr(C)]
pub struct Array {
    dimensions: u16,
    features: u16,
    size: u32,
    locks: u32,
    data: *mut u8,
}
/// Platz vor der Beschreibung, darin ganz hinten die Art
const FRONT: usize = 16;

unsafe fn bounds<'a>(array: *const Array) -> &'a mut [Bound] {
    core::slice::from_raw_parts_mut(array.add(1).cast::<Bound>().cast_mut(), (*array).dimensions.into())
}
/// Zahl der Elemente, `None`, wenn sie nicht in den Speicher passen könnten
fn count(bounds: &[Bound], size: u32) -> Option<usize> {
    let count = bounds.iter().try_fold(1usize, |all, bound| all.checked_mul(bound.count as usize))?;
    count.checked_mul(size as usize).filter(|&bytes| bytes <= i32::MAX as usize).map(|_| count)
}
fn size_of_kind(kind: u16) -> Option<(u32, u16)> {
    const WORD: u32 = size_of::<nt::Word>() as u32;
    Some(match kind {
        16 | 17 => (1, 0),
        2 | 11 | 18 => (2, 0),
        3 | 4 | 10 | 19 | 22 | 23 => (4, 0),
        5..=7 | 20 | 21 => (8, 0),
        TEXT => (WORD, TEXTS),
        DISPATCH => (WORD, DISPATCHES),
        OBJECT => (WORD, UNKNOWNS),
        12 => (size_of::<Variant>() as u32, VARIANTS),
        14 => (16, 0),
        _ => return None,
    })
}
/// Beschreibung ohne Werte
unsafe fn describe(kind: u16, dimensions: u32) -> *mut Array {
    let Some((size, features)) = size_of_kind(kind) else { return null_mut() };
    let Some(dimensions) = u16::try_from(dimensions).ok().filter(|&count| count > 0) else { return null_mut() };
    let block = RtlAllocateHeap(client::heap(), 8, FRONT + size_of::<Array>() + usize::from(dimensions) * size_of::<Bound>());
    if block.is_null() {
        return null_mut();
    }
    block.add(FRONT - 4).cast::<u32>().write(kind.into());
    let array = block.add(FRONT).cast::<Array>();
    array.write(Array { dimensions, features: features | HAS_KIND, size, locks: 0, data: null_mut() });
    array
}
unsafe fn fill(array: *mut Array) -> bool {
    let Some(count) = count(bounds(array), (*array).size) else { return false };
    (*array).data = RtlAllocateHeap(client::heap(), 8, (count * (*array).size as usize).max(1)); // geleert
    !(*array).data.is_null()
}
unsafe fn free(array: *mut Array) {
    RtlFreeHeap(client::heap(), 0, array.cast::<u8>().sub(FRONT));
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayCreate(kind: u16, dimensions: u32, wanted: *const Bound) -> *mut Array {
    if wanted.is_null() {
        return null_mut();
    }
    let array = describe(kind, dimensions);
    if array.is_null() {
        return array;
    }
    for (at, bound) in bounds(array).iter_mut().rev().enumerate() {
        *bound = wanted.add(at).read();
    }
    if !fill(array) {
        free(array);
        return null_mut();
    }
    array
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayCreateVector(kind: u16, first: i32, count: u32) -> *mut Array {
    SafeArrayCreate(kind, 1, &Bound { count, first })
}
/// Gibt frei, was an einem Element hängt, und leert es.
unsafe fn clear(features: u16, place: *mut u8) {
    if features & VARIANTS != 0 {
        VariantClear(place.cast());
    } else if features & (TEXTS | UNKNOWNS | DISPATCHES) != 0 {
        let old = place.cast::<nt::Word>().replace(0);
        if features & TEXTS != 0 { SysFreeString(old as *mut u16) } else { com::release(old.into()) }
    }
}
/// Schreibt eine eigene Fassung des Elements an eine leere Stelle.
unsafe fn copy(array: &Array, from: *const u8, to: *mut u8) -> u32 {
    if array.features & VARIANTS != 0 {
        VariantInit(to.cast());
        return VariantCopy(to.cast(), from.cast());
    }
    if array.features & TEXTS != 0 {
        let text = from.cast::<nt::Word>().read() as *const u16;
        let new = if text.is_null() { null_mut() } else { SysAllocStringByteLen(text.cast(), SysStringByteLen(text)) };
        to.cast::<nt::Word>().write(new as nt::Word);
        return if new.is_null() && !text.is_null() { OUT_OF_MEMORY } else { 0 };
    }
    if array.features & (UNKNOWNS | DISPATCHES) != 0 {
        com::hold(from.cast::<nt::Word>().read().into());
    }
    copy_nonoverlapping(from, to, array.size as usize);
    0
}
unsafe fn clear_from(array: &Array, start: usize, end: usize) {
    if array.features & (TEXTS | UNKNOWNS | DISPATCHES | VARIANTS) != 0 && !array.data.is_null() {
        for at in start..end {
            clear(array.features, array.data.add(at * array.size as usize));
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayDestroy(array: *mut Array) -> u32 {
    if array.is_null() {
        return 0;
    }
    if (*array).locks != 0 {
        return LOCKED;
    }
    let status = SafeArrayDestroyData(array);
    if status == 0 { SafeArrayDestroyDescriptor(array) } else { status }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayDestroyData(array: *mut Array) -> u32 {
    if array.is_null() {
        return INVALID;
    }
    if (*array).locks != 0 {
        return LOCKED;
    }
    let all = count(bounds(array), (*array).size).unwrap_or(0);
    clear_from(&*array, 0, all);
    // Was nicht im Heap liegt, wird nur geleert.
    if (*array).features & NOT_OURS == 0 && !(*array).data.is_null() {
        RtlFreeHeap(client::heap(), 0, (*array).data);
        (*array).data = null_mut();
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayDestroyDescriptor(array: *mut Array) -> u32 {
    if array.is_null() {
        return 0;
    }
    if (*array).locks != 0 {
        return LOCKED;
    }
    if (*array).features & NOT_OURS & !FIXED == 0 {
        free(array);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetDim(array: *const Array) -> u32 {
    if array.is_null() { 0 } else { (*array).dimensions.into() }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetElemsize(array: *const Array) -> u32 {
    if array.is_null() { 0 } else { (*array).size }
}
/// Richtungen zählen ab 1, die erste steht ganz hinten.
unsafe fn bound(array: *const Array, dimension: u32) -> Result<Bound, u32> {
    if array.is_null() {
        return Err(INVALID);
    }
    let all = bounds(array);
    (all.len() as u32).checked_sub(dimension).filter(|_| dimension > 0).map(|at| all[at as usize]).ok_or(BAD_INDEX)
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetUBound(array: *const Array, dimension: u32, last: *mut i32) -> u32 {
    if last.is_null() {
        return INVALID;
    }
    match bound(array, dimension) {
        Ok(bound) => {
            last.write(bound.first.wrapping_add_unsigned(bound.count).wrapping_sub(1));
            0
        }
        Err(status) => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetLBound(array: *const Array, dimension: u32, first: *mut i32) -> u32 {
    if first.is_null() {
        return INVALID;
    }
    match bound(array, dimension) {
        Ok(bound) => {
            first.write(bound.first);
            0
        }
        Err(status) => status,
    }
}
unsafe fn locks<'a>(array: *mut Array) -> &'a core::sync::atomic::AtomicU32 {
    core::sync::atomic::AtomicU32::from_ptr(&raw mut (*array).locks)
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayLock(array: *mut Array) -> u32 {
    if array.is_null() {
        return INVALID;
    }
    let locked = locks(array).try_update(SeqCst, SeqCst, |locks| (locks < 0xffff).then(|| locks + 1));
    if locked.is_ok() { 0 } else { UNEXPECTED }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayUnlock(array: *mut Array) -> u32 {
    if array.is_null() {
        return INVALID;
    }
    if locks(array).try_update(SeqCst, SeqCst, |locks| locks.checked_sub(1)).is_ok() { 0 } else { UNEXPECTED }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayAccessData(array: *mut Array, data: *mut *mut u8) -> u32 {
    if array.is_null() || data.is_null() {
        return INVALID;
    }
    let status = SafeArrayLock(array);
    data.write(if status == 0 { (*array).data } else { null_mut() });
    status
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayUnaccessData(array: *mut Array) -> u32 {
    SafeArrayUnlock(array)
}
/// Stelle eines Elements. `at` nennt die erste Richtung zuerst, und die läuft im Speicher am schnellsten.
unsafe fn place(array: *const Array, at: *const i32) -> Result<*mut u8, u32> {
    if array.is_null() || at.is_null() {
        return Err(INVALID);
    }
    let (mut index, mut step) = (0usize, 1usize);
    for (i, bound) in bounds(array).iter().rev().enumerate() {
        let inside = i64::from(at.add(i).read()) - i64::from(bound.first);
        let inside = usize::try_from(inside).ok().filter(|&inside| inside < bound.count as usize).ok_or(BAD_INDEX)?;
        index += inside * step;
        step *= bound.count as usize;
    }
    Ok((*array).data.add(index * (*array).size as usize))
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayPtrOfIndex(array: *mut Array, at: *const i32, data: *mut *mut u8) -> u32 {
    if data.is_null() {
        return INVALID;
    }
    match place(array, at) {
        Ok(found) => {
            data.write(found);
            0
        }
        Err(status) => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetElement(array: *mut Array, at: *const i32, value: *mut u8) -> u32 {
    if value.is_null() {
        return INVALID;
    }
    match place(array, at) {
        Ok(found) => copy(&*array, found, value),
        Err(status) => status,
    }
}
/// Bei Texten und Objekten ist `value` selbst schon der Zeiger, sonst zeigt er auf den Wert.
#[bridge::export]
pub unsafe extern "system" fn SafeArrayPutElement(array: *mut Array, at: *const i32, value: *const u8) -> u32 {
    let found = match place(array, at) {
        Ok(found) => found,
        Err(status) => return status,
    };
    let direct = (*array).features & (TEXTS | UNKNOWNS | DISPATCHES) != 0;
    if value.is_null() && !direct {
        return INVALID;
    }
    let pointer = value as nt::Word;
    let mut new = [0u8; size_of::<Variant>()];
    let status = copy(&*array, if direct { (&raw const pointer).cast() } else { value }, new.as_mut_ptr());
    if status == 0 {
        clear((*array).features, found);
        copy_nonoverlapping(new.as_ptr(), found, (*array).size as usize);
    }
    status
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayCopy(array: *mut Array, result: *mut *mut Array) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    if array.is_null() {
        return 0;
    }
    let mut kind = 0;
    if SafeArrayGetVartype(array, &mut kind) != 0 {
        return INVALID;
    }
    let new = describe(kind, (*array).dimensions.into());
    if new.is_null() {
        return OUT_OF_MEMORY;
    }
    bounds(new).copy_from_slice(bounds(array));
    if !fill(new) {
        free(new);
        return OUT_OF_MEMORY;
    }
    let size = (*array).size as usize;
    for at in 0..count(bounds(array), (*array).size).unwrap_or(0) {
        let status = copy(&*new, (*array).data.add(at * size), (*new).data.add(at * size));
        if status != 0 {
            SafeArrayDestroy(new);
            return status;
        }
    }
    result.write(new);
    0
}
/// Ändert die letzte Richtung. Was wegfällt, wird freigegeben, was dazukommt, ist leer.
#[bridge::export]
pub unsafe extern "system" fn SafeArrayRedim(array: *mut Array, wanted: *const Bound) -> u32 {
    if array.is_null() || wanted.is_null() || (*array).features & FIXED != 0 {
        return INVALID;
    }
    if (*array).locks != 0 {
        return LOCKED;
    }
    let size = (*array).size;
    let mut new = bounds(array).to_vec();
    new[0] = wanted.read();
    let (Some(before), Some(after)) = (count(bounds(array), size), count(&new, size)) else { return OUT_OF_MEMORY };
    let data = RtlAllocateHeap(client::heap(), 8, (after * size as usize).max(1));
    if data.is_null() {
        return OUT_OF_MEMORY;
    }
    clear_from(&*array, after.min(before), before);
    if !(*array).data.is_null() {
        copy_nonoverlapping((*array).data, data, before.min(after) * size as usize);
        RtlFreeHeap(client::heap(), 0, (*array).data);
    }
    (*array).data = data;
    bounds(array).copy_from_slice(&new);
    0
}
#[bridge::export]
pub unsafe extern "system" fn SafeArrayGetVartype(array: *mut Array, kind: *mut u16) -> u32 {
    if array.is_null() || kind.is_null() {
        return INVALID;
    }
    let features = (*array).features;
    kind.write(match features {
        _ if features & HAS_KIND != 0 => array.cast::<u32>().sub(1).read() as u16,
        _ if features & TEXTS != 0 => TEXT,
        _ if features & UNKNOWNS != 0 => OBJECT,
        _ if features & DISPATCHES != 0 => DISPATCH,
        _ if features & VARIANTS != 0 => 12,
        _ => return INVALID,
    });
    0
}
