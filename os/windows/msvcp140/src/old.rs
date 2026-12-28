// SPDX-License-Identifier: GPL-2.0-or-later
//! Was nur `msvcp110` und `msvcp120` haben: das Dateisystem aus `<filesystem>` von damals, der Start eines
//! `std::thread` und einige Helfer.
use crate::{files::*, ios::IosBase, ostream::Ostream, threads::*, *};

// ---- std::tr2::sys, Namen in char oder wchar_t ----

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetDiskFreeSpaceExW(folder: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, only_new: i32) -> i32;
}
const LONGEST: usize = 260;
type Name = [u16; LONGEST];
/// Zu lange Namen werden leer, die gibt es dann nicht.
unsafe fn wide<K: Kind>(name: *const K::Char) -> Name {
    let mut wide = [0; LONGEST];
    if name.is_null() {
        return wide;
    }
    if K::INDEX == 0 {
        if _To_wide(name.cast(), wide.as_mut_ptr()) == 0 {
            wide[0] = 0;
        }
        return wide;
    }
    let count = base::text::length(name);
    if count < LONGEST {
        wide.as_mut_ptr().copy_from_nonoverlapping(name.cast(), count);
    }
    wide
}
/// `name` hat Platz für 260 Zeichen.
unsafe fn give<K: Kind>(name: *mut K::Char, wide: &Name) -> *mut K::Char {
    if K::INDEX != 0 {
        name.cast::<u16>().copy_from_nonoverlapping(wide.as_ptr(), LONGEST);
    } else if _To_byte(wide.as_ptr(), name.cast()) == 0 {
        name.write(K::ascii(0));
    }
    name
}
/// Die Arten von Dateien zählen eins höher als später: 0 unbekannt, 1 gibt es nicht, 2 Datei, 3 Ordner.
fn old_kind(kind: i32) -> i32 {
    match kind {
        -1 => 1,
        0 => 0,
        kind => kind + 1,
    }
}
//= 2013: [DW] ?_Stat@sys@tr2@std@@YA?AW4file_type@123@PEB~AEAH@Z
//= 2013: [DW] ?_Lstat@sys@tr2@std@@YA?AW4file_type@123@PEB~AEAH@Z
pub unsafe extern "C" fn stat<K: Kind>(name: *const K::Char, error: *mut i32) -> i32 {
    let kind = _Stat(wide::<K>(name).as_ptr(), null_mut());
    error.write(if kind == 0 { client::last_error() as i32 } else { 0 });
    old_kind(kind)
}
//= 2013: [DW] ?_File_size@sys@tr2@std@@YA_KPEB~@Z
pub unsafe extern "C" fn file_size<K: Kind>(name: *const K::Char) -> u64 {
    _File_size(wide::<K>(name).as_ptr())
}
/// Damals in Sekunden
const SECOND: i64 = 10_000_000;
//= 2013: [DW] ?_Last_write_time@sys@tr2@std@@YA_JPEB~@Z
pub unsafe extern "C" fn write_time<K: Kind>(name: *const K::Char) -> i64 {
    _Last_write_time(wide::<K>(name).as_ptr()) / SECOND
}
//= 2013: [DW] ?_Last_write_time@sys@tr2@std@@YAXPEB~_J@Z
pub unsafe extern "C" fn set_write_time<K: Kind>(name: *const K::Char, time: i64) {
    _Set_last_write_time(wide::<K>(name).as_ptr(), time.wrapping_mul(SECOND));
}
//= 2013: [DW] ?_Statvfs@sys@tr2@std@@YA?AUspace_info@123@PEB~@Z
pub unsafe extern "C" fn space<K: Kind>(result: *mut [u64; 3], name: *const K::Char) -> *mut [u64; 3] {
    let (name, mut usable, mut all, mut free) = (wide::<K>(name), 0, 0, 0);
    // Ohne Namen ist das aktuelle Laufwerk gemeint.
    let place = if name[0] == 0 { core::ptr::null() } else { name.as_ptr() };
    let known = GetDiskFreeSpaceExW(place, &mut usable, &mut all, &mut free) != 0;
    result.write(if known { [all, free, usable] } else { [0; 3] });
    result
}
//= 2013: [DW] ?_Equivalent@sys@tr2@std@@YAHPEB~0@Z
pub unsafe extern "C" fn equivalent<K: Kind>(one: *const K::Char, other: *const K::Char) -> i32 {
    let (one, other) = (wide::<K>(one), wide::<K>(other));
    match _Equivalent(one.as_ptr(), other.as_ptr()) {
        // Fehlt nur eine der beiden, sind sie einfach verschieden.
        -1 if _Stat(one.as_ptr(), null_mut()) > 0 || _Stat(other.as_ptr(), null_mut()) > 0 => 0,
        same => same,
    }
}
//= 2013: [DW] ?_Copy_file@sys@tr2@std@@YAHPEB~0_N@Z
pub unsafe extern "C" fn copy_file<K: Kind>(from: *const K::Char, to: *const K::Char, only_new: bool) -> i32 {
    match CopyFileW(wide::<K>(from).as_ptr(), wide::<K>(to).as_ptr(), only_new.into()) {
        0 => client::last_error() as i32,
        _ => 0,
    }
}
//= 2013: [DW] ?_Rename@sys@tr2@std@@YAHPEB~0@Z
pub unsafe extern "C" fn rename<K: Kind>(from: *const K::Char, to: *const K::Char) -> i32 {
    _Rename(wide::<K>(from).as_ptr(), wide::<K>(to).as_ptr())
}
//= 2013: [DW] ?_Link@sys@tr2@std@@YAHPEB~0@Z
pub unsafe extern "C" fn link<K: Kind>(old: *const K::Char, new: *const K::Char) -> i32 {
    _Link(wide::<K>(old).as_ptr(), wide::<K>(new).as_ptr())
}
//= 2013: [DW] ?_Symlink@sys@tr2@std@@YAHPEB~0@Z
pub unsafe extern "C" fn symlink<K: Kind>(target: *const K::Char, new: *const K::Char) -> i32 {
    _Symlink(wide::<K>(target).as_ptr(), wide::<K>(new).as_ptr())
}
//= 2013: [DW] ?_Unlink@sys@tr2@std@@YAHPEB~@Z
pub unsafe extern "C" fn unlink<K: Kind>(name: *const K::Char) -> i32 {
    _Unlink(wide::<K>(name).as_ptr())
}
//= 2013: [DW] ?_Make_dir@sys@tr2@std@@YAHPEB~@Z
pub unsafe extern "C" fn make_folder<K: Kind>(name: *const K::Char) -> i32 {
    _Make_dir(wide::<K>(name).as_ptr(), null_mut())
}
//= 2013: [DW] ?_Remove_dir@sys@tr2@std@@YA_NPEB~@Z
pub unsafe extern "C" fn remove_folder<K: Kind>(name: *const K::Char) -> bool {
    _Remove_dir(wide::<K>(name).as_ptr())
}
//= 2013: [DW] ?_Current_get@sys@tr2@std@@YAPEA~AEAY0BAE@~@Z
//= 2013: [DW] ?_Current_get@sys@tr2@std@@YAPEA~PEA~@Z
pub unsafe extern "C" fn current<K: Kind>(name: *mut K::Char) -> *mut K::Char {
    let mut wide = [0; LONGEST];
    if !_Current_get(wide.as_mut_ptr()) {
        wide[0] = 0;
    }
    give::<K>(name, &wide)
}
//= 2013: [DW] ?_Current_set@sys@tr2@std@@YA_NPEB~@Z
pub unsafe extern "C" fn set_current<K: Kind>(name: *const K::Char) -> bool {
    _Current_set(wide::<K>(name).as_ptr())
}
//= 2013: [DW] ?_Open_dir@sys@tr2@std@@YAPEAXAEAY0BAE@~PEB~AEAHAEAW4file_type@123@@Z
//= 2013: [DW] ?_Open_dir@sys@tr2@std@@YAPEAXPEA~PEB~AEAHAEAW4file_type@123@@Z
pub unsafe extern "C" fn open_folder<K: Kind>(name: *mut K::Char, folder: *const K::Char, error: *mut i32, what: *mut i32) -> usize {
    const BAD_NAME: i32 = 161;
    let (mut found, mut kind) = ([0; LONGEST], 0);
    let search = _Open_dir(found.as_mut_ptr(), wide::<K>(folder).as_ptr(), error, &mut kind);
    if search == 0 && *error != 0 {
        // Warum genau, sagte es nie.
        error.write(BAD_NAME);
    } else {
        what.write(old_kind(kind));
    }
    give::<K>(name, &found);
    search as usize
}
//= 2013: [DW] ?_Read_dir@sys@tr2@std@@YAPEA~AEAY0BAE@~PEAXAEAW4file_type@123@@Z
//= 2013: [DW] ?_Read_dir@sys@tr2@std@@YAPEA~PEA~PEAXAEAW4file_type@123@@Z
pub unsafe extern "C" fn read_folder<K: Kind>(name: *mut K::Char, search: usize, what: *mut i32) -> *mut K::Char {
    let (mut found, mut kind) = ([0; LONGEST], 0);
    _Read_dir(found.as_mut_ptr(), search as u64, &mut kind);
    what.write(old_kind(kind));
    give::<K>(name, &found)
}
//= 2013: ?_Close_dir@sys@tr2@std@@YAXPEAX@Z
pub unsafe extern "C" fn close_folder(search: usize) {
    _Close_dir(search as u64);
}

// ---- Threads ----

/// `_Pad`: Der neue Thread holt sich hier seine Funktion ab. So lange wartet der alte.
#[repr(C)]
pub struct Pad {
    table: usize,
    condition: *mut Condition,
    lock: *mut Lock,
    launched: bool,
}
//= 2013: ??0_Pad@std@@QEAA@XZ
pub unsafe extern "system" fn pad_new(this: *mut Pad) -> *mut Pad {
    this.write(Pad { table: place::vt_pad(), condition: null_mut(), lock: null_mut(), launched: false });
    if _Cnd_init(&raw mut (*this).condition) != 0 || _Mtx_init(&raw mut (*this).lock, 0) != 0 {
        throw::bad_alloc();
    }
    _Mtx_lock(&raw mut (*this).lock);
    this
}
//= 2013: ??0_Pad@std@@QEAA@AEBV01@@Z
pub unsafe extern "system" fn pad_copy(this: *mut Pad, from: *const Pad) -> *mut Pad {
    (*this).table = place::vt_pad();
    pad_assign(this, from)
}
//= 2013: ??4_Pad@std@@QEAAAEAV01@AEBV01@@Z
pub unsafe extern "system" fn pad_assign(this: *mut Pad, from: *const Pad) -> *mut Pad {
    ((*this).condition, (*this).lock, (*this).launched) = ((*from).condition, (*from).lock, (*from).launched);
    this
}
//= 2013: ??1_Pad@std@@QEAA@XZ
pub unsafe extern "system" fn pad_drop(this: *mut Pad) {
    _Mtx_unlock(&raw mut (*this).lock);
    _Mtx_destroy(&raw mut (*this).lock);
    _Cnd_destroy(&raw mut (*this).condition);
}
/// Steht nur in der Tabelle der Basisklasse, jede echte hat ihre eigene.
pub unsafe extern "system" fn pad_go(_this: *mut Pad) -> u32 {
    abort()
}
pub unsafe extern "system" fn pad_run(this: *mut Pad) -> u32 {
    method::<this_call!(fn(*mut Pad) -> u32)>(this.cast(), 0)(this)
}
//= 2013: ?_Launch@_Pad@std@@QEAAXPEAU_Thrd_imp_t@@@Z
pub unsafe extern "system" fn pad_launch(this: *mut Pad, thread: *mut Thread) {
    const TRY_AGAIN: i32 = 6;
    if _Thrd_start(thread, pad_run as *const () as usize, this.cast()) != 0 {
        throw::cpp_error(TRY_AGAIN);
    }
    while !(&raw const (*this).launched).read_volatile() {
        _Cnd_wait(&raw mut (*this).condition, &raw mut (*this).lock);
    }
}
//= 2013: ?_Release@_Pad@std@@QEAAXXZ
pub unsafe extern "system" fn pad_release(this: *mut Pad) {
    // Sobald der andere Thread die Sperre hat, kann es `this` nicht mehr geben. Bis dahin hält er noch.
    _Mtx_lock(&raw mut (*this).lock);
    (&raw mut (*this).launched).write_volatile(true);
    _Cnd_signal(&raw mut (*this).condition);
    _Mtx_unlock(&raw mut (*this).lock);
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_lt(one: Thread, other: Thread) -> i32 {
    (one.number() < other.number()).into()
}
#[bridge::export]
pub unsafe extern "C" fn _Call_onceEx(once: *mut i32, work: unsafe extern "C" fn(*mut u8), value: *mut u8) {
    const ONCE: i32 = 4;
    locale::enter(ONCE);
    if (&raw const *once).read_volatile() == 0 {
        // Wirft `work` etwas, darf es der nächste noch einmal versuchen.
        throw::catch(|| work(value), || {
            locale::leave(ONCE);
            throw::again()
        });
        (&raw mut *once).write_volatile(1);
    }
    locale::leave(ONCE);
}
unsafe extern "C" fn call_plain(work: *mut u8) {
    core::mem::transmute::<*mut u8, unsafe extern "C" fn()>(work)();
}
#[bridge::export]
pub unsafe extern "C" fn _Call_once(once: *mut i32, work: *mut u8) {
    _Call_onceEx(once, call_plain, work);
}
#[bridge::export]
pub unsafe extern "C" fn _Do_call(this: *mut u8) {
    method::<this_call!(fn(*mut u8))>(this, 0)(this);
}

// ---- Buchführung über Iteratoren, mit der Programme beim Suchen von Fehlern übersetzt sein können ----

/// `_Container_proxy`
#[repr(C)]
pub struct Proxy {
    container: *mut Container,
    first: *mut u8,
}
/// `_Container_base12`
#[repr(C)]
pub struct Container {
    proxy: *mut Proxy,
}
//= 2013: ??0_Container_base12@std@@QEAA@XZ
pub unsafe extern "system" fn container_new(this: *mut Container) -> *mut Container {
    (*this).proxy = null_mut();
    this
}
//= 2013: ??0_Container_base12@std@@QEAA@AEBU01@@Z
pub unsafe extern "system" fn container_copy(this: *mut Container, _from: *const Container) -> *mut Container {
    container_new(this)
}
//= 2013: ??4_Container_base12@std@@QEAAAEAU01@AEBU01@@Z
//= 2013: ??4_Container_base0@std@@QEAAAEAU01@AEBU01@@Z
pub extern "system" fn container_assign(this: *mut Container, _from: *const Container) -> *mut Container {
    this
}
//= 2013: ??1_Container_base12@std@@QEAA@XZ
//= 2013: ?_Orphan_all@_Container_base12@std@@QEAAXXZ
//= 2013: ?_Orphan_all@_Container_base0@std@@QEAAXXZ
pub extern "system" fn container_forget(_this: *mut Container) {}
//= 2013: ?_Swap_all@_Container_base0@std@@QEAAXAEAU12@@Z
pub extern "system" fn container_nothing(_this: *mut Container, _other: *mut Container) {}
//= 2013: ?_Swap_all@_Container_base12@std@@QEAAXAEAU12@@Z
pub unsafe extern "system" fn container_swap(this: *mut Container, other: *mut Container) {
    core::ptr::swap(this, other);
    for container in [this, other] {
        if !(*container).proxy.is_null() {
            (*(*container).proxy).container = container;
        }
    }
}
//= 2013: ?_Getpfirst@_Container_base12@std@@QEBAPEAPEAU_Iterator_base12@2@XZ
pub unsafe extern "system" fn container_first(this: *const Container) -> *mut *mut u8 {
    if (*this).proxy.is_null() { null_mut() } else { &raw mut (*(*this).proxy).first }
}

// ---- Einzelnes ----

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn ldexp(x: f64, exponent: i32) -> f64;
}
/// Mal 2^`exponent`. Anders als bei `_Dtest` gilt auch eine fast verschwundene Zahl als gewöhnlich.
fn scaled(kind: i16) -> i16 {
    if kind == -2 { -1 } else { kind }
}
#[bridge::export]
pub unsafe extern "C" fn _Dscale(x: *mut f64, exponent: i32) -> i16 {
    *x = ldexp(*x, exponent);
    scaled(helpers::_Dtest(x))
}
#[bridge::export]
pub unsafe extern "C" fn _LDscale(x: *mut f64, exponent: i32) -> i16 {
    _Dscale(x, exponent)
}
#[bridge::export]
pub unsafe extern "C" fn _FDscale(x: *mut f32, exponent: i32) -> i16 {
    *x = ldexp((*x).into(), exponent) as f32;
    scaled(helpers::_FDtest(x))
}
//= 2013: ?_Winerror_map@std@@YAPEBDH@Z
pub extern "C" fn windows_text(error: i32) -> *const u8 {
    match helpers::errno_of(error) {
        0 => null_mut(),
        errno => throw::error_text(errno),
    }
}
//= 2013: ?_Get_future_error_what@std@@YAPEBDH@Z
pub extern "C" fn future_text(code: i32) -> *const u8 {
    // Nur bei Visual C++ 2012, dort zählten die Fehler noch ab 0.
    throw::future_text(code.wrapping_add(1)).map_or(null_mut(), |text| text.as_ptr().cast())
}

// Mit Visual C++ 2012 übersetzte Programme rufen diese Funktionen, statt sie selbst mitzubringen.
//= 2013: ??Bios_base@std@@QEBAPEAXXZ
pub unsafe extern "system" fn as_pointer(this: *const IosBase) -> *const IosBase {
    if ios::fail(this) { null_mut() } else { this }
}
//= 2013: ?flush@std@@YAAEAV?$basic_ostream@~U?$char_traits@~@std@@@1@AEAV21@@Z
pub unsafe extern "C" fn flush<K: Kind>(this: *mut Ostream<K>) -> *mut Ostream<K> {
    ostream::flush(this)
}
//= 2013: ?ends@std@@YAAEAV?$basic_ostream@~U?$char_traits@~@std@@@1@AEAV21@@Z
pub unsafe extern "C" fn ends<K: Kind>(this: *mut Ostream<K>) -> *mut Ostream<K> {
    ostream::put(this, K::ascii(0))
}
//= 2013: ?endl@std@@YAAEAV?$basic_ostream@~U?$char_traits@~@std@@@1@AEAV21@@Z
pub unsafe extern "C" fn endl<K: Kind>(this: *mut Ostream<K>) -> *mut Ostream<K> {
    ostream::put(this, ios::widen(ostream::ios(this), b'\n'));
    ostream::flush(this)
}
