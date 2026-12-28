// SPDX-License-Identifier: GPL-2.0-or-later
//! Was alle Facetten gemeinsam haben: eine Tabelle und wie oft sie benutzt werden.
use crate::*;
use core::sync::atomic::Ordering::*;

#[cfg(not(v2010))]
type Count = core::sync::atomic::AtomicU32;
#[cfg(v2010)]
type Count = core::sync::atomic::AtomicUsize;
#[repr(C)]
pub struct Facet {
    table: usize,
    users: Count,
}
/// So viele Benutzer heißt: lebt immer.
#[cfg(not(v2010))]
const FOREVER: u32 = u32::MAX;
#[cfg(v2010)]
const FOREVER: usize = usize::MAX;
impl Facet {
    pub const fn new(table: usize, users: u32) -> Self {
        Facet { table, users: Count::new(users as _) }
    }
}
//= 2012: ?_Incref@facet@locale@std@@UEAAXXZ
//= 2010: ?_Incref@facet@locale@std@@QEAAXXZ
pub unsafe extern "system" fn increase(this: *mut Facet) {
    let _held = held();
    if (*this).users.load(Relaxed) != FOREVER {
        (*this).users.fetch_add(1, Relaxed);
    }
}
/// Programme von 2010 zählen auch selbst, aber nicht atomar, sondern unter der Sperre für Regionen.
#[cfg(v2010)]
struct Held;
#[cfg(v2010)]
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { locale::leave(0) }
    }
}
#[cfg(v2010)]
fn held() -> Held {
    unsafe { locale::enter(0) }
    Held
}
#[cfg(not(v2010))]
fn held() {}
/// Funktion einer Facette. Die Tabelle beginnt mit dem Löschen und, außer 2010, zwei Funktionen zum Zählen.
pub unsafe fn method<F: Copy>(facet: *const u8, slot: usize) -> F {
    crate::method(facet, if cfg!(v2010) { slot - 2 } else { slot })
}
/// Liefert die Facette, wenn sie niemand mehr benutzt.
//= 2012: ?_Decref@facet@locale@std@@UEAAPEAV_Facet_base@3@XZ
//= 2010: ?_Decref@facet@locale@std@@QEAAPEAV123@XZ
pub unsafe extern "system" fn decrease(this: *mut Facet) -> *mut Facet {
    let _held = held();
    match (*this).users.load(Relaxed) {
        0 => this,
        FOREVER => null_mut(),
        _ if (*this).users.fetch_sub(1, AcqRel) == 1 => this,
        _ => null_mut(),
    }
}
pub unsafe fn share(this: *mut Facet) {
    if cfg!(v2010) {
        return increase(this);
    }
    method::<this_call!(fn(*mut Facet))>(this.cast(), 1)(this);
}
pub unsafe fn release(this: *mut Facet) {
    if this.is_null() {
        return;
    }
    let unused = match cfg!(v2010) {
        true => decrease(this),
        false => method::<this_call!(fn(*mut Facet) -> *mut Facet)>(this.cast(), 2)(this),
    };
    if !unused.is_null() {
        crate::method::<this_call!(fn(*mut Facet, u32))>(unused.cast(), 0)(unused, 1);
    }
}
pub unsafe extern "system" fn delete(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Facet>(), flags, |_| ())
}
/// Für `_Getcat`: legt die Facette an, falls gewünscht, und nennt ihre Kategorie.
pub unsafe fn give(result: *mut *mut Facet, make: unsafe fn() -> *mut Facet, category: usize) -> usize {
    if !result.is_null() && (*result).is_null() {
        *result = make();
    }
    category
}
macro_rules! base {
    ($($new:ident $usual:ident $table:ident ;)*) => { $(
        pub unsafe extern "system" fn $new(this: *mut Facet, users: usize) -> *mut Facet {
            this.write(Facet::new(place::$table(), users as u32));
            this
        }
        pub unsafe extern "system" fn $usual(this: *mut Facet) {
            $new(this, 0);
        }
    )* };
}
base! {
    new_facet usual_facet vt_facet;
    new_ctype usual_ctype vt_ctype_base;
    new_codecvt usual_codecvt vt_codecvt_base;
}
//= ??0facet@locale@std@@IEAA@_K@Z => facet::new_facet
//= ??_Ffacet@locale@std@@QEAAXXZ => facet::usual_facet
//= ??0ctype_base@std@@QEAA@_K@Z => facet::new_ctype
//= ??_Fctype_base@std@@QEAAXXZ => facet::usual_ctype
//= ??0codecvt_base@std@@QEAA@_K@Z => facet::new_codecvt
//= ??_Fcodecvt_base@std@@QEAAXXZ => facet::usual_codecvt
//= 2012: ??0_Facet_base@std@@QEAA@XZ
//= 2012: ??0_Facet_base@std@@QEAA@AEBV01@@Z
#[cfg(not(v2010))]
pub unsafe extern "system" fn new_base(this: *mut usize) -> *mut usize {
    this.write(place::vt_facet_base());
    this
}
//= 2012: ??1facet@locale@std@@MEAA@XZ
//= 2010: ??1facet@locale@std@@UEAA@XZ
//= ??1ctype_base@std@@UEAA@XZ
//= ??1codecvt_base@std@@UEAA@XZ
//= 2012: ??1_Facet_base@std@@UEAA@XZ
//= ??1{ng}MEAA@XZ
//= ??1{np}MEAA@XZ
pub extern "system" fn nothing(_this: *mut Facet) {}
//= ?_Getcat@facet@locale@std@@SA_KPEAPEBV123@PEBV23@@Z
pub extern "C" fn no_category(_result: *mut *mut Facet, _locale: *const u8) -> usize {
    usize::MAX
}
