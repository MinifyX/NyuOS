// SPDX-License-Identifier: GPL-2.0-or-later
//! `codecvt`: Umwandeln zwischen den Zeichen eines Programms und den Bytes einer Datei. `char16_t` und `char32_t`
//! stehen in `unicode.rs`.
use crate::{ctype::{get_conversion, Conversion}, facet::Facet, locale::{Info, Locale}, *};

pub const DONE: i32 = 0;
pub const PART: i32 = 1;
pub const BROKEN: i32 = 2;
pub const SAME: i32 = 3;

#[repr(C)]
pub struct Codecvt {
    base: Facet,
    conversion: Conversion,
}
unsafe fn create<K: Kind>(this: *mut Codecvt, users: usize) -> *mut Codecvt {
    let table = if K::INDEX == 0 { place::vt_codecvt_char() } else { place::vt_codecvt_wide::<K>() };
    (&raw mut (*this).base).write(Facet::new(table, users as u32));
    if K::INDEX != 0 {
        get_conversion(&raw mut (*this).conversion);
    }
    this
}
pub unsafe fn make<K: Kind>() -> *mut Facet {
    create::<K>(allocate(size_of::<Codecvt>()).cast(), 0).cast()
}
//= ??0{cv}QEAA@AEBV_Locinfo@1@_K@Z
pub unsafe extern "system" fn new_info<K: Kind>(this: *mut Codecvt, _info: *const Info, users: usize) -> *mut Codecvt {
    create::<K>(this, users)
}
//= ??0{cv}QEAA@_K@Z
pub unsafe extern "system" fn new_users<K: Kind>(this: *mut Codecvt, users: usize) -> *mut Codecvt {
    create::<K>(this, users)
}
//= ??_F{cv}QEAAXXZ
pub unsafe extern "system" fn new_usual<K: Kind>(this: *mut Codecvt) {
    create::<K>(this, 0);
}
//= ?_Init@{cv}IEAAXAEBV_Locinfo@2@@Z
pub unsafe extern "system" fn init<K: Kind>(this: *mut Codecvt, _info: *const Info) {
    if K::INDEX != 0 {
        get_conversion(&raw mut (*this).conversion);
    }
}
//= ??1{cv}MEAA@XZ
pub extern "system" fn drop<K: Kind>(_this: *mut Codecvt) {}
//= 2015: ??1?$codecvt@_SDU_Mbstatet@@@std@@MEAA@XZ
//= 2015: ??1?$codecvt@_UDU_Mbstatet@@@std@@MEAA@XZ
#[cfg(not(old))]
pub extern "system" fn drop_utf(_this: *mut Codecvt) {}
//= ?_Getcat@{cv}SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    facet::give(result, make::<K>, 2)
}

// ---- codecvt_base ----

pub type Ask<R> = this_call!(fn(*const u8) -> R);
//= ?always_noconv@codecvt_base@std@@QEBA_NXZ
pub unsafe extern "system" fn always_same(this: *const u8) -> bool {
    facet::method::<Ask<bool>>(this, 3)(this)
}
//= ?max_length@codecvt_base@std@@QEBAHXZ
pub unsafe extern "system" fn max_length(this: *const u8) -> i32 {
    facet::method::<Ask<i32>>(this, 4)(this)
}
//= ?encoding@codecvt_base@std@@QEBAHXZ
pub unsafe extern "system" fn encoding(this: *const u8) -> i32 {
    facet::method::<Ask<i32>>(this, 5)(this)
}
//= ?do_always_noconv@codecvt_base@std@@MEBA_NXZ
//= ?do_always_noconv@?$codecvt@DDU_Mbstatet@@@std@@MEBA_NXZ
pub extern "system" fn same(_this: *const u8) -> bool {
    true
}
//= [WG] ?do_always_noconv@{cv}MEBA_NXZ
pub extern "system" fn differs<K: Kind>(_this: *const u8) -> bool {
    false
}
//= 2015: ?do_always_noconv@?$codecvt@_SDU_Mbstatet@@@std@@MEBA_NXZ
//= 2015: ?do_always_noconv@?$codecvt@_UDU_Mbstatet@@@std@@MEBA_NXZ
#[cfg(not(old))]
pub extern "system" fn differs_utf(_this: *const u8) -> bool {
    false
}
//= ?do_max_length@codecvt_base@std@@MEBAHXZ
//= ?do_encoding@codecvt_base@std@@MEBAHXZ
pub extern "system" fn one(_this: *const u8) -> i32 {
    1
}
//= [WG] ?do_max_length@{cv}MEBAHXZ
pub extern "system" fn longest<K: Kind>(_this: *const u8) -> i32 {
    if cfg!(old) { 5 } else { 1 }
}
//= [WG] ?do_encoding@{cv}MEBAHXZ
//= 2015: ?do_encoding@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHXZ => codecvt::varies
pub extern "system" fn fixed<K: Kind>(_this: *const u8) -> i32 {
    if cfg!(old) { 0 } else { 1 }
}
#[cfg(not(old))]
pub extern "system" fn varies(_this: *const u8) -> i32 {
    0
}

// ---- Aufrufe, die an die Tabelle gehen. Zeichen beider Seiten sind hier nur Zeiger. ----

pub type Convert = this_call!(fn(*const u8, *mut nt::Full, *const u8, *const u8, *mut *const u8, *mut u8, *mut u8, *mut *mut u8) -> i32);
//= ?in@{cv}QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA~3AEAPEA~@Z => codecvt::call_in
//= 2015: ?in@?$codecvt@_SDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_S3AEAPEA_S@Z => codecvt::call_in
//= 2015: ?in@?$codecvt@_UDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_U3AEAPEA_U@Z => codecvt::call_in
pub unsafe extern "system" fn call_in(this: *const u8, state: *mut nt::Full, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    facet::method::<Convert>(this, 6)(this, state, first, last, next, to, to_end, to_next)
}
//= ?out@{cv}QEBAHAEAU_Mbstatet@@PEB~1AEAPEB~PEAD3AEAPEAD@Z => codecvt::call_out
//= 2015: ?out@?$codecvt@_SDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEB_S1AEAPEB_SPEAD3AEAPEAD@Z => codecvt::call_out
//= 2015: ?out@?$codecvt@_UDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEB_U1AEAPEB_UPEAD3AEAPEAD@Z => codecvt::call_out
pub unsafe extern "system" fn call_out(this: *const u8, state: *mut nt::Full, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    facet::method::<Convert>(this, 7)(this, state, first, last, next, to, to_end, to_next)
}
pub type Unshift = this_call!(fn(*const u8, *mut nt::Full, *mut u8, *mut u8, *mut *mut u8) -> i32);
//= ?unshift@{cv}QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z => codecvt::call_unshift
//= 2015: ?unshift@?$codecvt@_SDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z => codecvt::call_unshift
//= 2015: ?unshift@?$codecvt@_UDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z => codecvt::call_unshift
pub unsafe extern "system" fn call_unshift(this: *const u8, state: *mut nt::Full, to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    facet::method::<Unshift>(this, 8)(this, state, to, to_end, to_next)
}
pub type Length = this_call!(fn(*const u8, *mut nt::Full, *const u8, *const u8, usize) -> i32);
//= ?length@{cv}QEBAHAEAU_Mbstatet@@PEBD1_K@Z => codecvt::call_length
//= 2015: ?length@?$codecvt@_SDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1_K@Z => codecvt::call_length
//= 2015: ?length@?$codecvt@_UDU_Mbstatet@@@std@@QEBAHAEAU_Mbstatet@@PEBD1_K@Z => codecvt::call_length
pub unsafe extern "system" fn call_length(this: *const u8, state: *mut nt::Full, first: *const u8, last: *const u8, count: usize) -> i32 {
    facet::method::<Length>(this, 9)(this, state, first, last, count)
}

// ---- char: nichts umzuwandeln ----

//= ?do_in@?$codecvt@DDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z
//= ?do_out@?$codecvt@DDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEAD3AEAPEAD@Z
pub unsafe extern "system" fn convert_same(_this: *const u8, _state: *mut nt::Full, first: *const u8, _last: *const u8, next: *mut *const u8,
    to: *mut u8, _to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    (*next, *to_next) = (first, to);
    SAME
}
//= ?do_unshift@?$codecvt@DDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z
pub unsafe extern "system" fn unshift_same(_this: *const u8, _state: *mut nt::Full, to: *mut u8, _to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    *to_next = to;
    SAME
}
//= ?do_length@?$codecvt@DDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1_K@Z
pub unsafe extern "system" fn length_same(_this: *const u8, _state: *mut nt::Full, first: *const u8, last: *const u8, count: usize) -> i32 {
    count.min(last as usize - first as usize) as i32
}

// ---- wchar_t in der Region „C“: ein Byte je Zeichen ----

/// Kein Platz mehr. Bis 2013 war das nur dann ein halbes Ergebnis, wenn noch gar nichts umgewandelt war.
fn full(some: bool) -> i32 {
    if cfg!(old) && some { DONE } else { PART }
}

//= [WG] ?do_in@{cv}MEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA~3AEAPEA~@Z
pub unsafe extern "system" fn wide_in<K: Kind>(_this: *const u8, _state: *mut nt::Full, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut K::Char, to_end: *mut K::Char, to_next: *mut *mut K::Char) -> i32 {
    (*next, *to_next) = (first, to);
    while *next != last {
        if *to_next == to_end {
            return full(*next != first);
        }
        (*to_next).write(K::ascii(**next));
        (*next, *to_next) = ((*next).add(1), (*to_next).add(1));
    }
    DONE
}
//= [WG] ?do_out@{cv}MEBAHAEAU_Mbstatet@@PEB~1AEAPEB~PEAD3AEAPEAD@Z
pub unsafe extern "system" fn wide_out<K: Kind>(_this: *const u8, _state: *mut nt::Full, first: *const K::Char, last: *const K::Char, next: *mut *const K::Char,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    (*next, *to_next) = (first, to);
    while *next != last {
        let Ok(c) = u8::try_from(K::code(**next)) else { return BROKEN };
        if *to_next == to_end {
            return full(*next != first);
        }
        (*to_next).write(c);
        (*next, *to_next) = ((*next).add(1), (*to_next).add(1));
    }
    DONE
}
//= [WG] ?do_unshift@{cv}MEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z
pub unsafe extern "system" fn wide_unshift<K: Kind>(_this: *const u8, _state: *mut nt::Full, to: *mut u8, _to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    *to_next = to;
    DONE
}
//= [WG] ?do_length@{cv}MEBAHAEAU_Mbstatet@@PEBD1_K@Z
pub unsafe extern "system" fn wide_length<K: Kind>(_this: *const u8, _state: *mut nt::Full, first: *const u8, last: *const u8, count: usize) -> i32 {
    count.min(last as usize - first as usize) as i32
}
