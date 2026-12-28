// SPDX-License-Identifier: GPL-2.0-or-later
//! `std::exception` und was der Compiler selbst wirft. Bis 2013 standen diese Klassen in der C-Bibliothek, seitdem
//! hat jedes Programm seine eigenen. Die Tabellen dazu stehen in `classes.txt`.
use crate::{cpp::load, ucrt::What, *};
use core::ptr::null_mut;

#[repr(C)]
pub struct Exception {
    table: usize,
    what: What,
}
unsafe fn build(this: *mut Exception, table: usize, text: *const u8, owned: bool) -> *mut Exception {
    (*this).table = table;
    ucrt::__std_exception_copy(&What { text: text.cast_mut(), owned }, &raw mut (*this).what);
    this
}

//= ??0exception@std@@QEAA@XZ
#[bridge::callback]
pub unsafe extern "thiscall" fn empty(this: *mut Exception) -> *mut Exception {
    build(this, place::vt_exception(), null_mut(), false)
}
//= ??0exception@std@@QEAA@AEBQEBD@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn with_text(this: *mut Exception, text: *const *const u8) -> *mut Exception {
    build(this, place::vt_exception(), *text, true)
}
/// Der Text gehört weiter dem Aufrufer.
//= ??0exception@std@@QEAA@AEBQEBDH@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn with_fixed(this: *mut Exception, text: *const *const u8, _: i32) -> *mut Exception {
    build(this, place::vt_exception(), *text, false)
}
//= ??0exception@std@@QEAA@AEBV01@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn copy(this: *mut Exception, from: *const Exception) -> *mut Exception {
    build(this, place::vt_exception(), (*from).what.text, (*from).what.owned)
}
//= ??1exception@std@@UEAA@XZ
//= ??1bad_cast@std@@UEAA@XZ
//= ??1bad_typeid@std@@UEAA@XZ
//= ??1__non_rtti_object@std@@UEAA@XZ
#[bridge::callback]
pub unsafe extern "thiscall" fn destroy(this: *mut Exception) {
    ucrt::__std_exception_destroy(&raw mut (*this).what);
}
/// Anhängsel wie bei jeder Klasse mit Tabelle: 1 = auch den Speicher freigeben, 2 = eine Liste, davor steht die Anzahl
#[bridge::callback]
pub unsafe extern "thiscall" fn delete(this: *mut Exception, flags: u32) -> *mut Exception {
    if flags & 2 == 0 {
        destroy(this);
        if flags & 1 != 0 {
            memory::free(this.cast());
        }
        return this;
    }
    let start = this.cast::<usize>().sub(1);
    (0..*start).rev().for_each(|i| destroy(this.add(i)));
    if flags & 1 != 0 {
        memory::free(start.cast());
    }
    start.cast()
}
//= ?what@exception@std@@UEBAPEBDXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn what(this: *const Exception) -> *const u8 {
    let text = (*this).what.text;
    if text.is_null() { c"Unknown exception".as_ptr().cast() } else { text }
}
//= ??4exception@std@@QEAAAEAV01@AEBV01@@Z
//= ??4bad_cast@std@@QEAAAEAV01@AEBV01@@Z
//= ??4bad_typeid@std@@QEAAAEAV01@AEBV01@@Z
//= ??4__non_rtti_object@std@@QEAAAEAV01@AEBV01@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn assign(this: *mut Exception, from: *const Exception) -> *mut Exception {
    if !core::ptr::eq(this, from) {
        destroy(this);
        ucrt::__std_exception_copy(&raw const (*from).what, &raw mut (*this).what);
    }
    this
}
/// Für die Ausnahmen selbst: Tabelle und Text vom Vorbild
#[bridge::callback]
pub unsafe extern "thiscall" fn copy24(this: *mut Exception, from: *const Exception) -> *mut Exception {
    build(this, (*from).table, (*from).what.text, (*from).what.owned)
}
macro_rules! kinds {
    ($($module:ident $table:ident;)*) => { $(
        pub mod $module {
            use super::*;
            #[bridge::callback]
            pub unsafe extern "thiscall" fn copied(this: *mut Exception, from: *const Exception) -> *mut Exception {
                build(this, place::$table(), (*from).what.text, (*from).what.owned)
            }
            #[bridge::callback]
            pub unsafe extern "thiscall" fn new(this: *mut Exception, text: *const u8) -> *mut Exception {
                build(this, place::$table(), text, true)
            }
        }
    )* };
}
kinds! {
    cast vt_bad_cast; typeid vt_bad_typeid; unknown vt_non_rtti;
    old_cast vt_old_bad_cast; old_typeid vt_old_bad_typeid; old_unknown vt_old_non_rtti;
}
//= ??0bad_cast@std@@QEAA@AEBV01@@Z => throw::cast::copied
//= ??0bad_cast@std@@QEAA@PEBD@Z => throw::cast::new
//= ??0bad_typeid@std@@QEAA@AEBV01@@Z => throw::typeid::copied
//= ??0bad_typeid@std@@QEAA@PEBD@Z => throw::typeid::new
//= ??0__non_rtti_object@std@@QEAA@AEBV01@@Z => throw::unknown::copied
//= ??0__non_rtti_object@std@@QEAA@PEBD@Z => throw::unknown::new
//= ??0bad_cast@std@@AEAA@PEBQEBD@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn cast_from(this: *mut Exception, text: *const *const u8) -> *mut Exception {
    build(this, place::vt_bad_cast(), *text, true)
}
//= ??_Fbad_cast@std@@QEAAXXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn cast_default(this: *mut Exception) -> *mut Exception {
    cast::new(this, c"bad cast".as_ptr().cast())
}
//= ??_Fbad_typeid@std@@QEAAXXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn typeid_default(this: *mut Exception) -> *mut Exception {
    typeid::new(this, c"bad typeid".as_ptr().cast())
}

// In der ersten `msvcrt.dll` standen dieselben Klassen noch außerhalb von `std`.

//= ??0exception@@QEAA@XZ
#[bridge::callback]
pub unsafe extern "thiscall" fn old_empty(this: *mut Exception) -> *mut Exception {
    build(this, place::vt_old_exception(), null_mut(), false)
}
//= ??0exception@@QEAA@AEBQEBD@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn old_with_text(this: *mut Exception, text: *const *const u8) -> *mut Exception {
    build(this, place::vt_old_exception(), *text, true)
}
//= ??0exception@@QEAA@AEBQEBDH@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn old_with_fixed(this: *mut Exception, text: *const *const u8, _: i32) -> *mut Exception {
    build(this, place::vt_old_exception(), *text, false)
}
//= ??0exception@@QEAA@AEBV0@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn old_copy(this: *mut Exception, from: *const Exception) -> *mut Exception {
    build(this, place::vt_old_exception(), (*from).what.text, (*from).what.owned)
}
//= ??0bad_cast@@AEAA@PEBQEBD@Z
//= ??0bad_cast@@QEAA@AEBQEBD@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn old_cast_from(this: *mut Exception, text: *const *const u8) -> *mut Exception {
    old_cast::new(this, *text)
}
//= ??_Fbad_cast@@QEAAXXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn old_cast_default(this: *mut Exception) -> *mut Exception {
    old_cast::new(this, c"bad cast".as_ptr().cast())
}
//= ??_Fbad_typeid@@QEAAXXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn old_typeid_default(this: *mut Exception) -> *mut Exception {
    old_typeid::new(this, c"bad typeid".as_ptr().cast())
}
//= ??0bad_cast@@QEAA@AEBV0@@Z => throw::old_cast::copied
//= ??0bad_cast@@QEAA@PEBD@Z => throw::old_cast::new
//= ??0bad_typeid@@QEAA@AEBV0@@Z => throw::old_typeid::copied
//= ??0bad_typeid@@QEAA@PEBD@Z => throw::old_typeid::new
//= ??0__non_rtti_object@@QEAA@AEBV0@@Z => throw::old_unknown::copied
//= ??0__non_rtti_object@@QEAA@PEBD@Z => throw::old_unknown::new
//= ??1exception@@UEAA@XZ => throw::destroy
//= ??1bad_cast@@UEAA@XZ => throw::destroy
//= ??1bad_typeid@@UEAA@XZ => throw::destroy
//= ??1__non_rtti_object@@UEAA@XZ => throw::destroy
//= ??4exception@@QEAAAEAV0@AEBV0@@Z => throw::assign
//= ??4bad_cast@@QEAAAEAV0@AEBV0@@Z => throw::assign
//= ??4bad_typeid@@QEAAAEAV0@AEBV0@@Z => throw::assign
//= ??4__non_rtti_object@@QEAAAEAV0@AEBV0@@Z => throw::assign
//= ?what@exception@@UEBAPEBDXZ => throw::what

macro_rules! raise {
    ($($name:ident $table:ident $throw:ident $text:literal;)*) => { $(
        pub unsafe fn $name() -> ! {
            let mut object = Exception { table: place::$table(), what: What { text: $text.as_ptr().cast_mut().cast(), owned: false } };
            cpp::_CxxThrowException(&raw mut object as u64, place::$throw() as u64);
            start::abort()
        }
    )* };
}
raise! {
    bad_alloc vt_bad_alloc throw_bad_alloc c"bad allocation";
    bad_exception vt_bad_exception throw_bad_exception c"bad exception";
    bad_cast vt_bad_cast throw_cast c"Bad dynamic_cast!";
    bad_typeid vt_bad_typeid throw_typeid c"Attempted a typeid of nullptr pointer!";
}
/// Speicher wie bei `new`: Geht er aus, fragt es erst das Programm und wirft dann.
pub unsafe fn allocate(size: usize) -> *mut u8 {
    loop {
        let block = memory::malloc(size.max(1));
        if !block.is_null() {
            return block;
        }
        if ucrt::_callnewh(size) == 0 {
            bad_alloc();
        }
    }
}
//= ??2@YAPEAX_KHPEBDH@Z
//= ??_U@YAPEAX_KHPEBDH@Z
pub unsafe extern "C" fn new_at(size: usize, _kind: i32, _file: *const u8, _line: i32) -> *mut u8 {
    allocate(size)
}
/// Diese Form nimmt nur den Wert null an, sie schaltet ab, was `_set_new_handler` eingestellt hat.
//= ?set_new_handler@@YAP6AXXZP6AXXZ@Z
pub extern "C" fn no_handler(_handler: usize) -> usize {
    ucrt::_set_new_handler(0);
    0
}

// ---- type_info: Tabelle, lesbarer Name, Name im Programm ----

const LINK: u64 = cpp::NAME / 2;

//= ??8type_info@@QEBA_NAEBV0@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn same_type(this: u64, other: u64) -> bool {
    ucrt::__std_type_info_compare((this + LINK) as *const u8, (other + LINK) as *const u8) == 0
}
//= ??9type_info@@QEBA_NAEBV0@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn other_type(this: u64, other: u64) -> bool {
    !wide_same_type(this, other)
}
//= ?before@type_info@@QEBA_NAEBV1@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn before(this: u64, other: u64) -> bool {
    ucrt::__std_type_info_compare((this + LINK) as *const u8, (other + LINK) as *const u8) < 0
}
/// Früher als Zahl
//= ?before@type_info@@QEBAHAEBV1@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn before_as_number(this: u64, other: u64) -> i32 {
    wide_before(this, other).into()
}
//= ?name@type_info@@QEBAPEBDXZ
#[bridge::callback]
pub unsafe extern "thiscall" fn type_name(this: u64) -> *const u8 {
    ucrt::__std_type_info_name((this + LINK) as *const u8, 0)
}
/// Die Liste der lesbaren Namen führt hier niemand.
//= ?name@type_info@@QEBAPEBDPEAU__type_info_node@@@Z
//= ?_name_internal_method@type_info@@QEBAPEBDPEAU__type_info_node@@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn type_name_from(this: u64, _list: u64) -> *const u8 {
    ucrt::__std_type_info_name((this + LINK) as *const u8, 0)
}
//= ?raw_name@type_info@@QEBAPEBDXZ
#[bridge::callback]
pub extern "thiscall" fn raw_name(this: u64) -> u64 {
    this + cpp::NAME
}
/// Ob eine laufende Ausnahme (EXCEPTION_POINTERS) von diesem Typ ist
//= ?_is_exception_typeof@@YAHAEBVtype_info@@PEAU_EXCEPTION_POINTERS@@@Z
#[bridge::callback]
pub unsafe extern "C" fn is_type(wanted: u64, pointers: *const *const cpp::Record) -> i32 {
    let record = &**pointers;
    let (description, module) = (cpp::word(record.information[2]), record.module());
    if record.code != cpp::THROWN || description == 0 {
        return 0;
    }
    let word = |at: u64| u64::from(load::<u32>(at));
    let list = module + word(description + 12);
    (1..=word(list)).any(|i| wide_same_type(module + word(module + word(list + 4 * i) + 4), wanted)).into()
}

static UNEXPECTED: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
//= ?set_unexpected@@YAP6AXXZP6AXXZ@Z
pub extern "C" fn set_unexpected(handler: usize) -> usize {
    UNEXPECTED.swap(handler, core::sync::atomic::Ordering::AcqRel)
}
#[bridge::export]
pub extern "C" fn _get_unexpected() -> usize {
    UNEXPECTED.load(core::sync::atomic::Ordering::Acquire)
}
//= ?unexpected@@YAXXZ
pub unsafe extern "C" fn unexpected() -> ! {
    let handler = _get_unexpected();
    if handler != 0 {
        core::mem::transmute::<usize, extern "C" fn()>(handler)();
    }
    cpp::terminate()
}
