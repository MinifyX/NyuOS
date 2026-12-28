// SPDX-License-Identifier: GPL-2.0-or-later
//! `CUIAutomation`: fremde Oberflächen lesen und bedienen. Noch bietet hier kein Fenster Elemente an, deshalb findet jede Suche ehrlich
//! nichts. Anfragen und Bedingungen lassen sich schon anlegen, das prüfen Programme nämlich nicht nach.
use crate::*;
use alloc::boxed::Box;
use com::{drop_count, refuse, Table, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicI32, AtomicU32, Ordering::SeqCst};

const INVALID: u32 = 0x8007_0057;
const NOT_AVAILABLE: u32 = 0x8004_0201; // UIA_E_ELEMENTNOTAVAILABLE
const AUTOMATION: Guid = guid(0x30cb_e57d, 0xd9d0, 0x452a, [0xab, 0x13, 0x7a, 0xc5, 0xac, 0x48, 0x25, 0xee]);
const REQUEST: Guid = guid(0xb32a_92b5, 0xbc25, 0x4078, [0x9c, 0x08, 0xd7, 0xee, 0x95, 0xc4, 0x8e, 0x03]);
const CONDITION: Guid = guid(0x352f_fba8, 0x0973, 0x437c, [0xa6, 0x1f, 0xf6, 0x4c, 0xaf, 0xd8, 0x1d, 0xf9]);
const WALKER: Guid = guid(0x4042_c624, 0x389c, 0x4afc, [0xa6, 0x30, 0x9d, 0xf8, 0x54, 0xa5, 0x41, 0xfc]);

#[repr(C)]
struct Object {
    table: *const (),
    count: AtomicU32,
    kind: Guid,
    /// Nur bei einer Anfrage: wie weit sie reicht und ob die Elemente danach noch erreichbar sind
    scope: AtomicI32,
    mode: AtomicI32,
}
fn new(table: *const (), kind: Guid) -> usize {
    Box::into_raw(Box::new(Object { table, count: AtomicU32::new(1), kind, scope: AtomicI32::new(1), mode: AtomicI32::new(1) })) as usize
}
unsafe fn hand_out(table: *const (), kind: Guid, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(new(table, kind));
    OK
}
unsafe extern "system" fn find(this: *mut Object, kind: *const Guid, result: *mut usize) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let known = *kind == UNKNOWN || *kind == (*this).kind;
    result.write(if known { this as usize } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
unsafe extern "system" fn hold(this: *mut Object) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release(this: *mut Object) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}

const FIND: *const () = find as *const ();
const HOLD: *const () = hold as *const ();
const RELEASE: *const () = release as *const ();
/// Eine Bedingung merkt sich nichts, denn es gibt nichts, woran sie sich messen ließe.
static CONDITION_TABLE: Table<3> = Table([FIND, HOLD, RELEASE]);
static WALKER_TABLE: Table<16> = Table([FIND, HOLD, RELEASE, refuse::<3> as *const (), refuse::<3> as *const (), refuse::<3> as *const (), refuse::<3> as *const (),
    refuse::<3> as *const (), refuse::<3> as *const (), refuse::<4> as *const (), refuse::<4> as *const (), refuse::<4> as *const (), refuse::<4> as *const (),
    refuse::<4> as *const (), refuse::<4> as *const (), condition as *const ()]);
static REQUEST_TABLE: Table<12> = Table([FIND, HOLD, RELEASE, add_property as *const (), add_pattern as *const (), copy as *const (), scope as *const (),
    set_scope as *const (), condition as *const (), set_filter as *const (), mode as *const (), set_mode as *const ()]);
static AUTOMATION_TABLE: Table<58> = Table([FIND, HOLD, RELEASE,
    refuse::<4> as *const (), refuse::<4> as *const (), // Elemente und ihre Kennungen vergleichen
    nothing as *const (), nothing_at as *const (), nothing_below as *const (), nothing as *const (),
    nothing_at as *const (), nothing_with as *const (), nothing_below_with as *const (), nothing_at as *const (),
    walker_with as *const (), walker as *const (), walker as *const (), walker as *const (),
    condition as *const (), condition as *const (), condition as *const (),
    request as *const (),
    condition as *const (), condition as *const (), property as *const (), property_with as *const (),
    both as *const (), refuse::<3> as *const (), refuse::<4> as *const (),
    both as *const (), refuse::<3> as *const (), refuse::<4> as *const (), opposite as *const (),
    // Auf Ereignisse warten
    refuse::<6> as *const (), refuse::<4> as *const (), refuse::<7> as *const (), refuse::<6> as *const (), refuse::<3> as *const (),
    refuse::<5> as *const (), refuse::<3> as *const (), refuse::<3> as *const (), refuse::<2> as *const (), no_events as *const (),
    // Felder und Rechtecke umwandeln
    refuse::<4> as *const (), refuse::<4> as *const (), REFUSE_RECTANGLE, REFUSE_VARIANT, refuse::<4> as *const (),
    refuse::<3> as *const (), refuse::<2> as *const (), refuse::<3> as *const (), refuse::<3> as *const (),
    refuse::<4> as *const (), refuse::<4> as *const (), REFUSE_VARIANT, refuse::<2> as *const (), refuse::<2> as *const (),
    refuse::<4> as *const (), refuse::<5> as *const ()]);
/// Hier steht ein `RECT` (16 Byte) oder ein `VARIANT` selbst in den Werten. Bei 64 Bit ist das ein Zeiger, bei 32 Bit sind es vier Wörter.
const WIDE: usize = if size_of::<usize>() == 4 { 4 } else { 1 };
const REFUSE_RECTANGLE: *const () = refuse::<{ 2 + WIDE }> as *const ();
const REFUSE_VARIANT: *const () = refuse::<{ 2 + WIDE }> as *const ();

pub unsafe fn object(kind: *const Guid, result: *mut u64) -> u32 {
    let made = new((&raw const AUTOMATION_TABLE).cast(), AUTOMATION);
    let answer = com::query(made as u64, kind, result);
    com::release(made as u64);
    answer
}

unsafe fn no_element(result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    NOT_AVAILABLE
}
unsafe extern "system" fn nothing(_this: usize, result: *mut usize) -> u32 {
    no_element(result)
}
unsafe extern "system" fn nothing_at(_this: usize, _where: usize, result: *mut usize) -> u32 {
    no_element(result)
}
unsafe extern "system" fn nothing_with(_this: usize, _window: usize, _request: usize, result: *mut usize) -> u32 {
    no_element(result)
}
#[repr(C)]
struct Point(i32, i32);
unsafe extern "system" fn nothing_below(_this: usize, _at: Point, result: *mut usize) -> u32 {
    no_element(result)
}
unsafe extern "system" fn nothing_below_with(_this: usize, _at: Point, _request: usize, result: *mut usize) -> u32 {
    no_element(result)
}
extern "system" fn no_events(_this: usize) -> u32 {
    OK
}

unsafe extern "system" fn condition(_this: usize, result: *mut usize) -> u32 {
    hand_out((&raw const CONDITION_TABLE).cast(), CONDITION, result)
}
unsafe extern "system" fn walker(_this: usize, result: *mut usize) -> u32 {
    hand_out((&raw const WALKER_TABLE).cast(), WALKER, result)
}
unsafe extern "system" fn walker_with(this: usize, filter: usize, result: *mut usize) -> u32 {
    if filter == 0 { NULL_POINTER } else { walker(this, result) }
}
unsafe extern "system" fn both(this: usize, one: usize, two: usize, result: *mut usize) -> u32 {
    if one == 0 || two == 0 { NULL_POINTER } else { condition(this, result) }
}
unsafe extern "system" fn opposite(this: usize, of: usize, result: *mut usize) -> u32 {
    if of == 0 { NULL_POINTER } else { condition(this, result) }
}
/// VARIANT
#[repr(C)]
struct Variant {
    kind: u16,
    gap: [u16; 3],
    value: [usize; 2],
}
fn is_property(number: i32) -> bool {
    (30_000..=30_173).contains(&number)
}
unsafe extern "system" fn property(this: usize, number: i32, value: Variant, result: *mut usize) -> u32 {
    const NUMBER: u16 = 3;
    const TEXT: u16 = 8;
    const TRUTH: u16 = 11;
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let fits = match number {
        30_002 | 30_003 | 30_012 | 30_020 | 30_023 => value.kind == NUMBER,
        30_004..=30_007 | 30_011 | 30_013 | 30_021 | 30_024 | 30_026 => value.kind == TEXT,
        30_008..=30_010 | 30_016 | 30_017 | 30_019 | 30_022 | 30_025 => value.kind == TRUTH,
        _ => is_property(number) && value.kind != 0,
    };
    if fits { condition(this, result) } else { INVALID }
}
unsafe extern "system" fn property_with(this: usize, number: i32, value: Variant, _how: u32, result: *mut usize) -> u32 {
    property(this, number, value, result)
}

unsafe extern "system" fn request(_this: usize, result: *mut usize) -> u32 {
    hand_out((&raw const REQUEST_TABLE).cast(), REQUEST, result)
}
extern "system" fn add_property(_this: usize, number: i32) -> u32 {
    if is_property(number) { OK } else { INVALID }
}
extern "system" fn add_pattern(_this: usize, number: i32) -> u32 {
    if (10_000..=10_034).contains(&number) { OK } else { INVALID }
}
unsafe extern "system" fn copy(this: *const Object, result: *mut usize) -> u32 {
    let answer = request(0, result);
    if answer == OK {
        let new = result.read() as *const Object;
        (*new).scope.store((*this).scope.load(SeqCst), SeqCst);
        (*new).mode.store((*this).mode.load(SeqCst), SeqCst);
    }
    answer
}
unsafe fn tell(value: &AtomicI32, result: *mut i32) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(value.load(SeqCst));
    OK
}
unsafe extern "system" fn scope(this: *const Object, result: *mut i32) -> u32 {
    tell(&(*this).scope, result)
}
/// Element, Kinder und alles darunter. Nach oben sucht keine Anfrage.
unsafe extern "system" fn set_scope(this: *const Object, value: i32) -> u32 {
    if !(1..=7).contains(&value) {
        return INVALID;
    }
    (*this).scope.store(value, SeqCst);
    OK
}
extern "system" fn set_filter(_this: usize, filter: usize) -> u32 {
    if filter == 0 { NULL_POINTER } else { OK }
}
unsafe extern "system" fn mode(this: *const Object, result: *mut i32) -> u32 {
    tell(&(*this).mode, result)
}
unsafe extern "system" fn set_mode(this: *const Object, value: i32) -> u32 {
    if !(0..=1).contains(&value) {
        return INVALID;
    }
    (*this).mode.store(value, SeqCst);
    OK
}
