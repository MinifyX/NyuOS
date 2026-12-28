// SPDX-License-Identifier: GPL-2.0-or-later
//! `std::exception_ptr` hebt eine Ausnahme auf, bis sie jemand in einem anderen Thread noch einmal wirft.
use crate::{cpp::{construct, load, Record, THROWN}, *};
use core::{ptr::null_mut, sync::atomic::{AtomicUsize, Ordering::*}};

/// Aufgehobene Ausnahme, dahinter eine Kopie des geworfenen Objekts
#[repr(C, align(16))]
pub struct Kept {
    users: AtomicUsize,
    record: Record,
}
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Pointer {
    record: *const Record,
    kept: *mut Kept,
}
/// Größe des Objekts, relative Adresse des Kopierkonstruktors und ob er eine virtuelle Basis erwartet
unsafe fn object_of(record: &Record) -> (usize, u64, bool) {
    let word = |at: u64| u64::from(load::<u32>(at));
    let module = record.module();
    let list = module + word(cpp::word(record.information[2]) + 12);
    let words: [u32; 7] = load(module + word(list + 4));
    (words[5] as usize, if words[6] == 0 { 0 } else { module + u64::from(words[6]) }, words[0] & 4 != 0)
}
/// Kopiert das geworfene Objekt.
unsafe fn copy_object(to: *mut u8, record: &Record) {
    let from = cpp::word(record.information[1]);
    match object_of(record) {
        (size, 0, _) => to.copy_from_nonoverlapping(from as *const u8, size),
        (_, copy, virtual_base) => construct(copy, virtual_base, to as u64, from),
    }
}
fn has_object(record: &Record) -> bool {
    record.code == THROWN && record.information[1] != 0 && record.information[2] != 0
}
const EMPTY: Pointer = Pointer { record: core::ptr::null(), kept: null_mut() };
unsafe fn keep(record: &Record) -> Pointer {
    let size = if has_object(record) { object_of(record).0 } else { 0 };
    let kept = throw::allocate(size_of::<Kept>() + size).cast::<Kept>();
    kept.write(Kept { users: AtomicUsize::new(1), record: *record });
    if has_object(record) {
        let copy = kept.add(1).cast::<u8>();
        copy_object(copy, record);
        (*kept).record.information[1] = copy as nt::Word;
    }
    Pointer { record: &raw const (*kept).record, kept }
}
unsafe fn share(from: *const Pointer) -> Pointer {
    if let Some(kept) = (*from).kept.as_ref() {
        kept.users.fetch_add(1, Relaxed);
    }
    *from
}
//= ?__ExceptionPtrCreate@@YAXPEAX@Z
pub unsafe extern "C" fn pointer_new(this: *mut Pointer) {
    this.write(EMPTY);
}
//= ?__ExceptionPtrDestroy@@YAXPEAX@Z
pub unsafe extern "C" fn pointer_drop(this: *mut Pointer) {
    let kept = core::mem::replace(&mut *this, EMPTY).kept;
    if kept.is_null() || (*kept).users.fetch_sub(1, AcqRel) != 1 {
        return;
    }
    cpp::destroy(&(*kept).record);
    memory::free(kept.cast());
}
//= ?__ExceptionPtrCopy@@YAXPEAXPEBX@Z
pub unsafe extern "C" fn pointer_copy(this: *mut Pointer, from: *const Pointer) {
    this.write(share(from));
}
//= ?__ExceptionPtrAssign@@YAXPEAXPEBX@Z
pub unsafe extern "C" fn pointer_assign(this: *mut Pointer, from: *const Pointer) {
    let new = share(from);
    pointer_drop(this);
    this.write(new);
}
//= ?__ExceptionPtrSwap@@YAXPEAX0@Z
pub unsafe extern "C" fn pointer_swap(this: *mut Pointer, other: *mut Pointer) {
    core::ptr::swap(this, other);
}
//= ?__ExceptionPtrCompare@@YA_NPEBX0@Z
pub unsafe extern "C" fn pointer_equal(this: *const Pointer, other: *const Pointer) -> bool {
    (*this).record == (*other).record
}
//= ?__ExceptionPtrToBool@@YA_NPEBX@Z
pub unsafe extern "C" fn pointer_any(this: *const Pointer) -> bool {
    !(*this).record.is_null()
}
/// Was gerade behandelt wird, außerhalb eines `catch` nichts
//= ?__ExceptionPtrCurrentException@@YAXPEAX@Z
pub unsafe extern "C" fn pointer_current(this: *mut Pointer) {
    this.write(match (*cpp::__current_exception() as *const Record).as_ref() {
        Some(record) => keep(record),
        None => EMPTY,
    });
}
/// Aus einem Objekt, ohne es zu werfen
//= ?__ExceptionPtrCopyException@@YAXPEAXPEBX1@Z
pub unsafe extern "C" fn pointer_from(this: *mut Pointer, object: usize, description: usize) {
    this.write(keep(&Record::thrown(object as u64, description as u64)));
}
/// Geworfen wird eine weitere Kopie, die der `catch`-Block danach zerstört. Sie liegt auf dem Stapel, der bis dahin
/// stehen bleibt. Nur für sehr große Objekte holen wir Speicher, den niemand mehr freigeben kann.
unsafe fn throw_again(this: Pointer, last: bool) -> ! {
    let Some(record) = this.record.as_ref() else {
        throw::bad_exception();
    };
    let mut record = *record;
    let mut place = core::mem::MaybeUninit::<[u128; 128]>::uninit();
    if has_object(&record) {
        let size = object_of(&record).0;
        let copy = if size <= size_of_val(&place) { place.as_mut_ptr().cast() } else { throw::allocate(size) };
        copy_object(copy, &record);
        if last {
            pointer_drop(&mut { this });
        }
        cpp::_CxxThrowException(copy as u64, cpp::word(record.information[2]));
        unreachable!()
    }
    if last {
        pointer_drop(&mut { this });
    }
    record.next = null_mut();
    ntdll::RtlRaiseException((&raw mut record).cast());
    start::abort()
}
//= ?__ExceptionPtrRethrow@@YAXPEBX@Z
pub unsafe extern "C" fn pointer_throw(this: *const Pointer) -> ! {
    throw_again(*this, false)
}
/// Bekommt eine Kopie des Zeigers, die sie auch wieder aufräumt. Mit 64 Bit liegt die beim Aufrufer, mit 32 Bit bei den Werten.
//= ?_Rethrow_future_exception@std@@YAXVexception_ptr@1@@Z
#[cfg(not(target_arch = "x86"))]
pub unsafe extern "C" fn future_throw(this: *mut Pointer) -> ! {
    throw_again(*this, true)
}
#[cfg(target_arch = "x86")]
pub unsafe extern "C" fn future_throw(record: *const Record, kept: *mut Kept) -> ! {
    throw_again(Pointer { record, kept }, true)
}
