// SPDX-License-Identifier: GPL-2.0-or-later
//! `ios_base` und `basic_ios`: Zustand und Einstellungen eines Stroms.
use crate::{buf::Buf, locale::Locale, ostream::Ostream, *};
use core::sync::atomic::{AtomicI32, Ordering::*};

pub const EOF: i32 = 1;
pub const FAIL: i32 = 2;
pub const BAD: i32 = 4;
const ALL: i32 = 0x17;

pub const SKIPWS: i32 = 1;
pub const UNITBUF: i32 = 2;
pub const UPPERCASE: i32 = 4;
pub const SHOWBASE: i32 = 8;
pub const SHOWPOINT: i32 = 0x10;
pub const SHOWPOS: i32 = 0x20;
pub const LEFT: i32 = 0x40;
pub const INTERNAL: i32 = 0x100;
pub const ADJUST: i32 = 0x1c0;
pub const DEC: i32 = 0x200;
pub const OCT: i32 = 0x400;
pub const HEX: i32 = 0x800;
pub const BASE: i32 = 0xe00;
pub const SCIENTIFIC: i32 = 0x1000;
pub const FIXED: i32 = 0x2000;
pub const FLOAT: i32 = 0x3000;
pub const BOOLALPHA: i32 = 0x4000;

#[repr(C)]
pub struct IosBase {
    pub table: usize,
    /// Die Klasse ist auf 8 Bytes ausgerichtet.
    #[cfg(target_arch = "x86")]
    space: usize,
    /// Platz in `STANDARD`, 0 bei allen gewöhnlichen
    standard: usize,
    pub state: i32,
    pub except: i32,
    pub flags: i32,
    pub precision: i64,
    pub width: i64,
    slots: *mut Slot,
    calls: *mut Call,
    pub locale: *mut Locale,
}
/// Hinter `iword` und `pword`
#[repr(C)]
pub struct Slot {
    next: *mut Slot,
    index: i32,
    number: i32,
    pointer: *mut u8,
}
pub type Callback = unsafe extern "C" fn(event: i32, ios: *mut IosBase, index: i32);
pub struct Call {
    next: *mut Call,
    index: i32,
    function: Callback,
}
const ERASE: i32 = 0;
const IMBUE: i32 = 1;
const COPY: i32 = 2;

#[repr(C)]
pub struct Ios<K: Kind> {
    pub base: IosBase,
    pub buffer: *mut Buf<K>,
    pub tie: *mut Ostream<K>,
    pub fill: K::Char,
}

const _: () = assert!(size_of::<Ios<Narrow>>() == if cfg!(target_arch = "x86") { 72 } else { 96 });
/// Seit 2012 steht direkt vor `basic_ios`, wie weit es vom üblichen Platz entfernt ist. Früher gab es das nicht.
pub const GAP: usize = if cfg!(v2010) { 8 } else { 0 };
pub unsafe fn set_distance<K: Kind>(ios: *mut Ios<K>, bases: *const i32, usual: usize) {
    if GAP == 0 {
        ios.cast::<i32>().sub(1).write(bases.add(1).read() - usual as i32);
    }
}

/// Die Standardströme und wie oft sie jemand angemeldet hat
static STANDARD: client::Mutex<[(usize, u32); 9]> = client::Mutex::new([(0, 0); 9]);

//= ??0ios_base@std@@IEAA@XZ
pub unsafe extern "system" fn new_base(this: *mut IosBase) -> *mut IosBase {
    (*this).table = place::vt_ios_base();
    this
}
// Ohne die Region und die Listen gehören zwei Strömen, also nur zum Ableiten gedacht. So war es auch dort.
//= 2010: ??0ios_base@std@@QEAA@AEBV01@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn new_base_copy(this: *mut IosBase, from: *const IosBase) -> *mut IosBase {
    this.copy_from_nonoverlapping(from, 1);
    new_base(this)
}
//= 2010: ??4ios_base@std@@QEAAAEAV01@AEBV01@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn assign_base(this: *mut IosBase, from: *const IosBase) -> *mut IosBase {
    let table = (*this).table;
    this.copy_from(from, 1);
    (*this).table = table;
    this
}
//= ?_Init@ios_base@std@@IEAAXXZ
pub unsafe extern "system" fn init_base(this: *mut IosBase) {
    let table = (*this).table;
    this.write(IosBase { table, #[cfg(target_arch = "x86")] space: 0, standard: 0, state: 0, except: 0, flags: SKIPWS | DEC, precision: 6, width: 0,
        slots: null_mut(), calls: null_mut(), locale: null_mut() });
    (*this).locale = new(Locale::global());
}
//= ??1ios_base@std@@UEAA@XZ
//= ?_Ios_base_dtor@ios_base@std@@CAXPEAV12@@Z
pub unsafe extern "system" fn drop_base(this: *mut IosBase) {
    (*this).table = place::vt_ios_base();
    if (1..9).contains(&(*this).standard) {
        let mut standard = STANDARD.lock();
        let users = &mut standard[(*this).standard].1;
        *users = users.saturating_sub(1);
        if *users > 0 {
            return;
        }
    }
    tidy(this);
    if !(*this).locale.is_null() {
        (*(*this).locale).release();
        free((*this).locale.cast());
        (*this).locale = null_mut();
    }
}
pub unsafe extern "system" fn delete_base(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<IosBase>(), flags, |this| drop_base(this.cast()))
}
//= ?_Tidy@ios_base@std@@AEAAXXZ
pub unsafe extern "system" fn tidy(this: *mut IosBase) {
    call(this, ERASE);
    while !(*this).slots.is_null() {
        let slot = (*this).slots;
        (*this).slots = (*slot).next;
        free(slot.cast());
    }
    while !(*this).calls.is_null() {
        let call = (*this).calls;
        (*this).calls = (*call).next;
        free(call.cast());
    }
}
//= ?_Callfns@ios_base@std@@AEAAXW4event@12@@Z
pub unsafe extern "system" fn call(this: *mut IosBase, event: i32) {
    let mut call = (*this).calls;
    while !call.is_null() {
        ((*call).function)(event, this, (*call).index);
        call = (*call).next;
    }
}
//= ?register_callback@ios_base@std@@QEAAXP6AXW4event@12@AEAV12@H@ZH@Z
pub unsafe extern "system" fn register_callback(this: *mut IosBase, function: Callback, index: i32) {
    (*this).calls = new(Call { next: (*this).calls, index, function });
}
//= ?_Addstd@ios_base@std@@SAXPEAV12@@Z
pub unsafe extern "C" fn add_standard(this: *mut IosBase) {
    let mut standard = STANDARD.lock();
    let known = (1..9).find(|&i| standard[i].0 == 0 || standard[i].0 == this as usize).unwrap_or(8);
    standard[known].0 = this as usize;
    standard[known].1 += 1;
    (*this).standard = known;
}
//= ?_Findarr@ios_base@std@@AEAAAEAU_Iosarray@12@H@Z
pub unsafe extern "system" fn slot(this: *mut IosBase, index: i32) -> *mut Slot {
    if index < 0 {
        (*this).state |= BAD;
        clear(this, (*this).state, false);
    }
    let (mut slot, mut unused) = ((*this).slots, none::<Slot>());
    while !slot.is_null() {
        if (*slot).index == index {
            return slot;
        }
        if unused.is_null() && (*slot).number == 0 && (*slot).pointer.is_null() {
            unused = slot;
        }
        slot = (*slot).next;
    }
    if !unused.is_null() {
        (*unused).index = index;
        return unused;
    }
    (*this).slots = new(Slot { next: (*this).slots, index, number: 0, pointer: null_mut() });
    (*this).slots
}
//= ?iword@ios_base@std@@QEAAAEAJH@Z
pub unsafe extern "system" fn iword(this: *mut IosBase, index: i32) -> *mut i32 {
    &raw mut (*slot(this, index)).number
}
//= ?pword@ios_base@std@@QEAAAEAPEAXH@Z
pub unsafe extern "system" fn pword(this: *mut IosBase, index: i32) -> *mut *mut u8 {
    &raw mut (*slot(this, index)).pointer
}
//= ?xalloc@ios_base@std@@SAHXZ
pub unsafe extern "C" fn xalloc() -> i32 {
    AtomicI32::from_ptr(place::index() as *mut i32).fetch_add(1, Relaxed)
}

//= ?clear@ios_base@std@@QEAAXH_N@Z
pub unsafe extern "system" fn clear(this: *mut IosBase, state: i32, again: bool) {
    (*this).state = state & ALL;
    let failed = (*this).state & (*this).except;
    if failed == 0 {
        return;
    }
    if again {
        throw::again();
    }
    throw::failure(match failed {
        _ if failed & BAD != 0 => b"ios_base::badbit set",
        _ if failed & FAIL != 0 => b"ios_base::failbit set",
        _ => b"ios_base::eofbit set",
    })
}
//= ?clear@ios_base@std@@QEAAXH@Z
//= ?clear@ios_base@std@@QEAAXI@Z
pub unsafe extern "system" fn clear_simple(this: *mut IosBase, state: i32) {
    clear(this, state, false);
}
//= ?setstate@ios_base@std@@QEAAXH_N@Z
pub unsafe extern "system" fn set_state_again(this: *mut IosBase, state: i32, again: bool) {
    if state != 0 {
        clear(this, (*this).state | state, again);
    }
}
//= ?setstate@ios_base@std@@QEAAXH@Z
//= ?setstate@ios_base@std@@QEAAXI@Z
pub unsafe extern "system" fn set_state_base(this: *mut IosBase, state: i32) {
    set_state_again(this, state, false);
}
//= ?exceptions@ios_base@std@@QEAAXH@Z
//= ?exceptions@ios_base@std@@QEAAXI@Z
pub unsafe extern "system" fn set_exceptions(this: *mut IosBase, except: i32) {
    (*this).except = except & ALL;
    clear(this, (*this).state, false);
}
//= ?exceptions@ios_base@std@@QEBAHXZ
pub unsafe extern "system" fn exceptions(this: *const IosBase) -> i32 {
    (*this).except
}
//= ?rdstate@ios_base@std@@QEBAHXZ
pub unsafe extern "system" fn rdstate(this: *const IosBase) -> i32 {
    (*this).state
}
//= ?good@ios_base@std@@QEBA_NXZ
pub unsafe extern "system" fn good(this: *const IosBase) -> bool {
    (*this).state == 0
}
//= ?eof@ios_base@std@@QEBA_NXZ
pub unsafe extern "system" fn eof(this: *const IosBase) -> bool {
    (*this).state & EOF != 0
}
//= ?bad@ios_base@std@@QEBA_NXZ
pub unsafe extern "system" fn bad(this: *const IosBase) -> bool {
    (*this).state & BAD != 0
}
//= ?fail@ios_base@std@@QEBA_NXZ
//= ??7ios_base@std@@QEBA_NXZ
pub unsafe extern "system" fn fail(this: *const IosBase) -> bool {
    (*this).state & (BAD | FAIL) != 0
}
//= ??Bios_base@std@@QEBA_NXZ
pub unsafe extern "system" fn fine(this: *const IosBase) -> bool {
    !fail(this)
}
//= ?flags@ios_base@std@@QEBAHXZ
pub unsafe extern "system" fn flags(this: *const IosBase) -> i32 {
    (*this).flags
}
//= ?flags@ios_base@std@@QEAAHH@Z
pub unsafe extern "system" fn set_flags(this: *mut IosBase, flags: i32) -> i32 {
    core::mem::replace(&mut (*this).flags, flags & 0xffff)
}
//= ?setf@ios_base@std@@QEAAHH@Z
pub unsafe extern "system" fn setf(this: *mut IosBase, flags: i32) -> i32 {
    set_flags(this, (*this).flags | flags)
}
//= ?setf@ios_base@std@@QEAAHHH@Z
pub unsafe extern "system" fn setf_mask(this: *mut IosBase, flags: i32, mask: i32) -> i32 {
    set_flags(this, (*this).flags & !mask | flags & mask)
}
//= ?unsetf@ios_base@std@@QEAAXH@Z
pub unsafe extern "system" fn unsetf(this: *mut IosBase, mask: i32) {
    (*this).flags &= !mask;
}
//= ?precision@ios_base@std@@QEBA_JXZ
pub unsafe extern "system" fn precision(this: *const IosBase) -> i64 {
    (*this).precision
}
//= ?precision@ios_base@std@@QEAA_J_J@Z
pub unsafe extern "system" fn set_precision(this: *mut IosBase, value: i64) -> i64 {
    core::mem::replace(&mut (*this).precision, value)
}
//= ?width@ios_base@std@@QEBA_JXZ
pub unsafe extern "system" fn width(this: *const IosBase) -> i64 {
    (*this).width
}
//= ?width@ios_base@std@@QEAA_J_J@Z
pub unsafe extern "system" fn set_width(this: *mut IosBase, value: i64) -> i64 {
    core::mem::replace(&mut (*this).width, value)
}
//= ?getloc@ios_base@std@@QEBA?AVlocale@2@XZ
pub unsafe extern "system" fn getloc(this: *const IosBase, result: *mut Locale) -> *mut Locale {
    result.write((*(*this).locale).share());
    result
}
//= ?imbue@ios_base@std@@QEAA?AVlocale@2@AEBV32@@Z
pub unsafe extern "system" fn imbue_base(this: *mut IosBase, result: *mut Locale, locale: *const Locale) -> *mut Locale {
    result.write(core::mem::replace(&mut *(*this).locale, (*locale).share()));
    call(this, IMBUE);
    result
}
//= ?copyfmt@ios_base@std@@QEAAAEAV12@AEBV12@@Z
pub unsafe extern "system" fn copy_format_base(this: *mut IosBase, from: *const IosBase) -> *mut IosBase {
    if this.cast_const() == from {
        return this;
    }
    tidy(this);
    let old = core::mem::replace(&mut *(*this).locale, (*(*from).locale).share());
    old.release();
    ((*this).flags, (*this).precision, (*this).width) = ((*from).flags, (*from).precision, (*from).width);
    let mut other = (*from).slots;
    while !other.is_null() {
        if (*other).number != 0 || !(*other).pointer.is_null() {
            iword(this, (*other).index).write((*other).number);
            pword(this, (*other).index).write((*other).pointer);
        }
        other = (*other).next;
    }
    // Die Kopien kommen wie bei Windows in umgekehrter Reihenfolge dran.
    let mut other = (*from).calls;
    while !other.is_null() {
        register_callback(this, (*other).function, (*other).index);
        other = (*other).next;
    }
    call(this, COPY);
    set_exceptions(this, (*from).except);
    this
}
//= ?swap@ios_base@std@@QEAAXAEAV12@@Z
pub unsafe extern "system" fn swap_base(this: *mut IosBase, other: *mut IosBase) {
    if this != other {
        // Tabelle und Platz unter den Standardströmen bleiben, wo sie sind.
        let fixed = ((*this).table, (*this).standard, (*other).table, (*other).standard);
        core::ptr::swap(this, other);
        ((*this).table, (*this).standard, (*other).table, (*other).standard) = fixed;
    }
}
//= ?sync_with_stdio@ios_base@std@@SA_N_N@Z
pub unsafe extern "C" fn sync_with_stdio(sync: bool) -> bool {
    let place = place::sync() as *mut bool;
    core::mem::replace(&mut *place, sync)
}

// Einstellungen für `<<` und `>>`: Funktion und ihr Wert
#[repr(C)]
pub struct Setting<T> {
    function: unsafe extern "C" fn(*mut IosBase, T),
    value: T,
}
pub unsafe extern "C" fn apply_reset(ios: *mut IosBase, mask: i32) {
    (*ios).flags &= !(mask);
}
pub unsafe extern "C" fn apply_set(ios: *mut IosBase, mask: i32) {
    (*ios).flags |= mask & 0xffff;
}
pub unsafe extern "C" fn apply_base(ios: *mut IosBase, base: i32) {
    let flag = match base {
        8 => OCT,
        10 => DEC,
        16 => HEX,
        _ => 0,
    };
    setf_mask(ios, flag, BASE);
}
pub unsafe extern "C" fn apply_precision(ios: *mut IosBase, value: i64) {
    (*ios).precision = value;
}
pub unsafe extern "C" fn apply_width(ios: *mut IosBase, value: i64) {
    (*ios).width = value;
}
//= ?resetiosflags@std@@YA?AU?$_Smanip@H@1@H@Z
pub unsafe extern "C" fn resetiosflags(result: *mut Setting<i32>, mask: i32) -> *mut Setting<i32> {
    result.write(Setting { function: apply_reset, value: mask });
    result
}
//= ?setiosflags@std@@YA?AU?$_Smanip@H@1@H@Z
pub unsafe extern "C" fn setiosflags(result: *mut Setting<i32>, mask: i32) -> *mut Setting<i32> {
    result.write(Setting { function: apply_set, value: mask });
    result
}
//= ?setbase@std@@YA?AU?$_Smanip@H@1@H@Z
pub unsafe extern "C" fn setbase(result: *mut Setting<i32>, base: i32) -> *mut Setting<i32> {
    result.write(Setting { function: apply_base, value: base });
    result
}
//= ?setprecision@std@@YA?AU?$_Smanip@_J@1@_J@Z
pub unsafe extern "C" fn setprecision(result: *mut Setting<i64>, value: i64) -> *mut Setting<i64> {
    result.write(Setting { function: apply_precision, value });
    result
}
//= ?setw@std@@YA?AU?$_Smanip@_J@1@_J@Z
pub unsafe extern "C" fn setw(result: *mut Setting<i64>, value: i64) -> *mut Setting<i64> {
    result.write(Setting { function: apply_width, value });
    result
}

// ---- basic_ios ----

//= ??0{ios}IEAA@XZ
pub unsafe extern "system" fn new_empty<K: Kind>(this: *mut Ios<K>) -> *mut Ios<K> {
    (*this).base.table = place::vt_ios::<K>();
    this
}
//= ??0{ios}QEAA@PEAV{buf1}@Z
pub unsafe extern "system" fn new_with<K: Kind>(this: *mut Ios<K>, buffer: *mut Buf<K>) -> *mut Ios<K> {
    new_empty(this);
    init(this, buffer, false);
    this
}
//= ??1{ios}UEAA@XZ
pub unsafe extern "system" fn drop<K: Kind>(this: *mut Ios<K>) {
    (*this).base.table = place::vt_ios::<K>();
    drop_base(this.cast());
}
pub unsafe extern "system" fn delete<K: Kind>(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Ios<K>>(), flags, |this| drop(this.cast::<Ios<K>>()))
}
//= ?init@{ios}IEAAXPEAV{buf2}_N@Z
pub unsafe extern "system" fn init<K: Kind>(this: *mut Ios<K>, buffer: *mut Buf<K>, standard: bool) {
    init_base(this.cast());
    ((*this).buffer, (*this).tie) = (buffer, null_mut());
    (*this).fill = widen(this, b' ');
    if buffer.is_null() {
        set_state(this, BAD);
    }
    if standard {
        add_standard(this.cast());
    }
}
//= ?clear@{ios}QEAAXH_N@Z
pub unsafe extern "system" fn clear_again<K: Kind>(this: *mut Ios<K>, state: i32, again: bool) {
    clear(this.cast(), if (*this).buffer.is_null() { state | BAD } else { state }, again);
}
//= ?clear@{ios}QEAAXI@Z
pub unsafe extern "system" fn clear_state<K: Kind>(this: *mut Ios<K>, state: i32) {
    clear_again(this, state, false);
}
//= ?setstate@{ios}QEAAXH_N@Z
pub unsafe extern "system" fn set_again<K: Kind>(this: *mut Ios<K>, state: i32, again: bool) {
    if state != 0 {
        clear_again(this, (*this).base.state | state, again);
    }
}
//= ?setstate@{ios}QEAAXI@Z
pub unsafe extern "system" fn set_state<K: Kind>(this: *mut Ios<K>, state: i32) {
    set_again(this, state, false);
}
//= ?copyfmt@{ios}QEAAAEAV12@AEBV12@@Z
pub unsafe extern "system" fn copy_format<K: Kind>(this: *mut Ios<K>, from: *const Ios<K>) -> *mut Ios<K> {
    if this.cast_const() != from {
        ((*this).tie, (*this).fill) = ((*from).tie, (*from).fill);
        copy_format_base(this.cast(), from.cast());
    }
    this
}
//= ?fill@{ios}QEBA~XZ
pub unsafe extern "system" fn fill<K: Kind>(this: *const Ios<K>) -> K::Char {
    (*this).fill
}
//= ?fill@{ios}QEAA~~@Z
pub unsafe extern "system" fn set_fill<K: Kind>(this: *mut Ios<K>, fill: K::Char) -> K::Char {
    core::mem::replace(&mut (*this).fill, fill)
}
//= ?imbue@{ios}QEAA?AVlocale@2@AEBV32@@Z
pub unsafe extern "system" fn imbue<K: Kind>(this: *mut Ios<K>, result: *mut Locale, locale: *const Locale) -> *mut Locale {
    imbue_base(this.cast(), result, locale);
    if !(*this).buffer.is_null() {
        let mut old = Locale::empty();
        buf::pubimbue((*this).buffer, &mut old, locale);
        old.release();
    }
    result
}
//= ?narrow@{ios}QEBAD~D@Z
pub unsafe extern "system" fn narrow<K: Kind>(this: *const Ios<K>, c: K::Char, default: u8) -> u8 {
    ctype::narrow_with::<K>(&*(*this).base.locale, c, default)
}
//= ?widen@{ios}QEBA~D@Z
pub unsafe extern "system" fn widen<K: Kind>(this: *const Ios<K>, c: u8) -> K::Char {
    ctype::widen_with::<K>(&*(*this).base.locale, c)
}
//= ?rdbuf@{ios}QEBAPEAV{buf2}XZ
pub unsafe extern "system" fn rdbuf<K: Kind>(this: *const Ios<K>) -> *mut Buf<K> {
    (*this).buffer
}
//= ?rdbuf@{ios}QEAAPEAV{buf2}PEAV32@@Z
pub unsafe extern "system" fn set_rdbuf<K: Kind>(this: *mut Ios<K>, buffer: *mut Buf<K>) -> *mut Buf<K> {
    let old = core::mem::replace(&mut (*this).buffer, buffer);
    clear_state(this, 0);
    old
}
//= ?set_rdbuf@{ios}QEAAXPEAV{buf2}@Z
pub unsafe extern "system" fn replace_rdbuf<K: Kind>(this: *mut Ios<K>, buffer: *mut Buf<K>) {
    (*this).buffer = buffer;
}
//= ?tie@{ios}QEBAPEAV{os2}XZ
pub unsafe extern "system" fn tie<K: Kind>(this: *const Ios<K>) -> *mut Ostream<K> {
    (*this).tie
}
//= ?tie@{ios}QEAAPEAV{os2}PEAV32@@Z
pub unsafe extern "system" fn set_tie<K: Kind>(this: *mut Ios<K>, tie: *mut Ostream<K>) -> *mut Ostream<K> {
    core::mem::replace(&mut (*this).tie, tie)
}
//= ?swap@{ios}QEAAXAEAV12@@Z
pub unsafe extern "system" fn swap<K: Kind>(this: *mut Ios<K>, other: *mut Ios<K>) {
    if this != other {
        swap_base(this.cast(), other.cast());
        core::mem::swap(&mut (*this).tie, &mut (*other).tie);
        core::mem::swap(&mut (*this).fill, &mut (*other).fill);
    }
}
//= ?move@{ios}QEAAXAEAV12@@Z
//= ?move@{ios}QEAAX$$QEAV12@@Z
pub unsafe extern "system" fn move_from<K: Kind>(this: *mut Ios<K>, other: *mut Ios<K>) {
    if this != other {
        ((*this).buffer, (*this).tie) = (null_mut(), null_mut());
        swap(this, other);
    }
}
