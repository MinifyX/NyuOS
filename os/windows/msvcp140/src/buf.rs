// SPDX-License-Identifier: GPL-2.0-or-later
//! `basic_streambuf`: Puffer zwischen einem Strom und seiner Quelle oder seinem Ziel. Was darin leer oder voll ist,
//! füllen und leeren die abgeleiteten Klassen über die virtuellen Funktionen.
use crate::{locale::Locale, *};

#[repr(C)]
pub struct Buf<K: Kind> {
    table: usize,
    #[cfg(v2010)]
    own_lock: locale::Lock,
    get_first: *mut K::Char,
    put_first: *mut K::Char,
    /// Woher der Puffer seine Zeiger wirklich nimmt. Eine Datei zeigt damit auf die der C-Bibliothek.
    i_get_first: *mut *mut K::Char,
    i_put_first: *mut *mut K::Char,
    get_next: *mut K::Char,
    put_next: *mut K::Char,
    i_get_next: *mut *mut K::Char,
    i_put_next: *mut *mut K::Char,
    get_count: i32,
    put_count: i32,
    i_get_count: *mut i32,
    i_put_count: *mut i32,
    locale: *mut Locale,
}
/// `fpos`: Stelle in einem Strom
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Position {
    offset: i64,
    place: i64,
    state: u64,
}
const BAD: Position = at(-1);
const fn at(offset: i64) -> Position {
    Position { offset, place: 0, state: 0 }
}
impl Position {
    pub fn is_bad(&self) -> bool {
        self.offset.wrapping_add(self.place) == -1
    }
}

const LOCK: usize = 1;
const UNLOCK: usize = 2;
const OVERFLOW: usize = 3;
const PBACKFAIL: usize = 4;
const SHOWMANYC: usize = 5;
const UNDERFLOW: usize = 6;
const UFLOW: usize = 7;
const XSGETN: usize = 8;
const XSPUTN: usize = 9;
const SEEKOFF: usize = 10;
const SEEKPOS: usize = 11;
const SETBUF: usize = 12;
const SYNC: usize = 13;
const IMBUE_SLOT: usize = 14;

pub unsafe fn lock(this: *mut u8) {
    method::<this_call!(fn(*mut u8))>(this, LOCK)(this);
}
pub unsafe fn unlock(this: *mut u8) {
    method::<this_call!(fn(*mut u8))>(this, UNLOCK)(this);
}

//= ??0{buf}IEAA@XZ
pub unsafe extern "system" fn new_buf<K: Kind>(this: *mut Buf<K>) -> *mut Buf<K> {
    new_later(this, 0);
    (*this).locale = new(Locale::global());
    init(this);
    this
}
//= ??0{buf}IEAA@W4_Uninitialized@1@@Z
pub unsafe extern "system" fn new_later<K: Kind>(this: *mut Buf<K>, _later: i32) -> *mut Buf<K> {
    (*this).table = place::vt_buf::<K>();
    #[cfg(v2010)]
    locale::lock_new(&raw mut (*this).own_lock);
    this
}
//= ??0{buf}IEAA@AEBV01@@Z
pub unsafe extern "system" fn new_copy<K: Kind>(this: *mut Buf<K>, from: *const Buf<K>) -> *mut Buf<K> {
    new_later(this, 0);
    (*this).locale = new((*(*from).locale).share());
    init(this);
    copy_areas(this, from);
    this
}
//= ??4{buf}IEAAAEAV01@AEBV01@@Z
pub unsafe extern "system" fn assign<K: Kind>(this: *mut Buf<K>, from: *const Buf<K>) -> *mut Buf<K> {
    if this.cast_const() != from {
        copy_areas(this, from);
        let mut old = Locale::empty();
        pubimbue(this, &mut old, (*from).locale);
        old.release();
    }
    this
}
unsafe fn copy_areas<K: Kind>(this: *mut Buf<K>, from: *const Buf<K>) {
    setg(this, eback(from), gptr(from), egptr(from));
    setp3(this, pbase(from), pptr(from), epptr(from));
}
//= ??1{buf}UEAA@XZ
pub unsafe extern "system" fn drop<K: Kind>(this: *mut Buf<K>) {
    (*this).table = place::vt_buf::<K>();
    #[cfg(v2010)]
    locale::lock_drop(&raw mut (*this).own_lock);
    if !(*this).locale.is_null() {
        (*(*this).locale).release();
        free((*this).locale.cast());
        (*this).locale = null_mut();
    }
}
pub unsafe extern "system" fn delete<K: Kind>(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Buf<K>>(), flags, |this| drop(this.cast::<Buf<K>>()))
}
//= ?_Init@{buf}IEAAXXZ
pub unsafe extern "system" fn init<K: Kind>(this: *mut Buf<K>) {
    let b = &mut *this;
    (b.i_get_first, b.i_put_first) = (&mut b.get_first, &mut b.put_first);
    (b.i_get_next, b.i_put_next) = (&mut b.get_next, &mut b.put_next);
    (b.i_get_count, b.i_put_count) = (&mut b.get_count, &mut b.put_count);
    setp(this, null_mut(), null_mut());
    setg(this, null_mut(), null_mut(), null_mut());
}
//= ?_Init@{buf}IEAAXPEAPEA~0PEAH001@Z
pub unsafe extern "system" fn init_with<K: Kind>(this: *mut Buf<K>, get_first: *mut *mut K::Char, get_next: *mut *mut K::Char,
    get_count: *mut i32, put_first: *mut *mut K::Char, put_next: *mut *mut K::Char, put_count: *mut i32) {
    ((*this).i_get_first, (*this).i_get_next, (*this).i_get_count) = (get_first, get_next, get_count);
    ((*this).i_put_first, (*this).i_put_next, (*this).i_put_count) = (put_first, put_next, put_count);
}
//= ?_Lock@{buf}UEAAXXZ
pub unsafe extern "system" fn own_lock<K: Kind>(this: *mut Buf<K>) {
    #[cfg(v2010)]
    locale::lock_enter(&raw mut (*this).own_lock);
    let _ = this;
}
//= ?_Unlock@{buf}UEAAXXZ
pub unsafe extern "system" fn own_unlock<K: Kind>(this: *mut Buf<K>) {
    #[cfg(v2010)]
    locale::lock_leave(&raw mut (*this).own_lock);
    let _ = this;
}

//= ?eback@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn eback<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    *(*this).i_get_first
}
//= ?gptr@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn gptr<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    *(*this).i_get_next
}
//= ?egptr@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn egptr<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    gptr(this).wrapping_offset(*(*this).i_get_count as isize)
}
//= ?pbase@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn pbase<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    *(*this).i_put_first
}
//= ?pptr@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn pptr<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    *(*this).i_put_next
}
//= ?epptr@{buf}IEBAPEA~XZ
pub unsafe extern "system" fn epptr<K: Kind>(this: *const Buf<K>) -> *mut K::Char {
    pptr(this).wrapping_offset(*(*this).i_put_count as isize)
}
fn distance<T>(from: *mut T, to: *mut T) -> i32 {
    ((to as isize).wrapping_sub(from as isize) / size_of::<T>() as isize) as i32
}
//= ?setg@{buf}IEAAXPEA~00@Z
pub unsafe extern "system" fn setg<K: Kind>(this: *mut Buf<K>, first: *mut K::Char, next: *mut K::Char, end: *mut K::Char) {
    (*(*this).i_get_first, *(*this).i_get_next, *(*this).i_get_count) = (first, next, distance(next, end));
}
//= ?setp@{buf}IEAAXPEA~0@Z
pub unsafe extern "system" fn setp<K: Kind>(this: *mut Buf<K>, first: *mut K::Char, end: *mut K::Char) {
    setp3(this, first, first, end);
}
//= ?setp@{buf}IEAAXPEA~00@Z
pub unsafe extern "system" fn setp3<K: Kind>(this: *mut Buf<K>, first: *mut K::Char, next: *mut K::Char, end: *mut K::Char) {
    (*(*this).i_put_first, *(*this).i_put_next, *(*this).i_put_count) = (first, next, distance(next, end));
}
//= ?gbump@{buf}IEAAXH@Z
pub unsafe extern "system" fn gbump<K: Kind>(this: *mut Buf<K>, count: i32) {
    *(*this).i_get_count = (*(*this).i_get_count).wrapping_sub(count);
    *(*this).i_get_next = gptr(this).wrapping_offset(count as isize);
}
//= ?pbump@{buf}IEAAXH@Z
pub unsafe extern "system" fn pbump<K: Kind>(this: *mut Buf<K>, count: i32) {
    *(*this).i_put_count = (*(*this).i_put_count).wrapping_sub(count);
    *(*this).i_put_next = pptr(this).wrapping_offset(count as isize);
}
//= ?_Gndec@{buf}IEAAPEA~XZ
pub unsafe extern "system" fn back<K: Kind>(this: *mut Buf<K>) -> *mut K::Char {
    gbump(this, -1);
    gptr(this)
}
//= ?_Gninc@{buf}IEAAPEA~XZ
pub unsafe extern "system" fn forward<K: Kind>(this: *mut Buf<K>) -> *mut K::Char {
    let old = gptr(this);
    gbump(this, 1);
    old
}
//= ?_Gnpreinc@{buf}IEAAPEA~XZ
pub unsafe extern "system" fn forward_first<K: Kind>(this: *mut Buf<K>) -> *mut K::Char {
    gbump(this, 1);
    gptr(this)
}
//= ?_Pninc@{buf}IEAAPEA~XZ
pub unsafe extern "system" fn put_forward<K: Kind>(this: *mut Buf<K>) -> *mut K::Char {
    let old = pptr(this);
    pbump(this, 1);
    old
}
//= ?_Gnavail@{buf}IEBA_JXZ
pub unsafe extern "system" fn get_available<K: Kind>(this: *const Buf<K>) -> i64 {
    if gptr(this).is_null() { 0 } else { i64::from(*(*this).i_get_count).max(0) }
}
//= ?_Pnavail@{buf}IEBA_JXZ
pub unsafe extern "system" fn put_available<K: Kind>(this: *const Buf<K>) -> i64 {
    if pptr(this).is_null() { 0 } else { i64::from(*(*this).i_put_count).max(0) }
}

// ---- Was Programme aufrufen ----

pub type GetInt<K> = this_call!(fn(*mut Buf<K>) -> <K as Kind>::Int);
pub type GiveInt<K> = this_call!(fn(*mut Buf<K>, <K as Kind>::Int) -> <K as Kind>::Int);

//= ?sgetc@{buf}QEAA^XZ
pub unsafe extern "system" fn sgetc<K: Kind>(this: *mut Buf<K>) -> K::Int {
    match get_available(this) > 0 {
        true => K::int(*gptr(this)),
        false => method::<GetInt<K>>(this.cast(), UNDERFLOW)(this),
    }
}
//= ?sbumpc@{buf}QEAA^XZ
pub unsafe extern "system" fn sbumpc<K: Kind>(this: *mut Buf<K>) -> K::Int {
    match get_available(this) > 0 {
        true => K::int(*forward(this)),
        false => method::<GetInt<K>>(this.cast(), UFLOW)(this),
    }
}
//= ?snextc@{buf}QEAA^XZ
pub unsafe extern "system" fn snextc<K: Kind>(this: *mut Buf<K>) -> K::Int {
    if get_available(this) > 1 {
        return K::int(*forward_first(this));
    }
    if sbumpc(this) == K::EOF { K::EOF } else { sgetc(this) }
}
//= ?stossc@{buf}QEAAXXZ
pub unsafe extern "system" fn stossc<K: Kind>(this: *mut Buf<K>) {
    sbumpc(this);
}
//= ?sputbackc@{buf}QEAA^~@Z
pub unsafe extern "system" fn sputbackc<K: Kind>(this: *mut Buf<K>, c: K::Char) -> K::Int {
    let next = gptr(this);
    if !next.is_null() && eback(this) < next && *next.sub(1) == c {
        return K::int(*back(this));
    }
    method::<GiveInt<K>>(this.cast(), PBACKFAIL)(this, K::int(c))
}
//= ?sungetc@{buf}QEAA^XZ
pub unsafe extern "system" fn sungetc<K: Kind>(this: *mut Buf<K>) -> K::Int {
    let next = gptr(this);
    if !next.is_null() && eback(this) < next {
        return K::int(*back(this));
    }
    method::<GiveInt<K>>(this.cast(), PBACKFAIL)(this, K::EOF)
}
//= ?sputc@{buf}QEAA^~@Z
pub unsafe extern "system" fn sputc<K: Kind>(this: *mut Buf<K>, c: K::Char) -> K::Int {
    if put_available(this) > 0 {
        put_forward(this).write(c);
        return K::int(c);
    }
    method::<GiveInt<K>>(this.cast(), OVERFLOW)(this, K::int(c))
}
//= ?sgetn@{buf}QEAA_JPEA~_J@Z
pub unsafe extern "system" fn sgetn<K: Kind>(this: *mut Buf<K>, target: *mut K::Char, count: i64) -> i64 {
    method::<this_call!(fn(*mut Buf<K>, *mut K::Char, i64) -> i64)>(this.cast(), XSGETN)(this, target, count)
}
//= ?sputn@{buf}QEAA_JPEB~_J@Z
pub unsafe extern "system" fn sputn<K: Kind>(this: *mut Buf<K>, source: *const K::Char, count: i64) -> i64 {
    method::<this_call!(fn(*mut Buf<K>, *const K::Char, i64) -> i64)>(this.cast(), XSPUTN)(this, source, count)
}
//= ?in_avail@{buf}QEAA_JXZ
pub unsafe extern "system" fn in_avail<K: Kind>(this: *mut Buf<K>) -> i64 {
    match get_available(this) {
        0 => method::<this_call!(fn(*mut Buf<K>) -> i64)>(this.cast(), SHOWMANYC)(this),
        count => count,
    }
}
//= ?pubsync@{buf}QEAAHXZ
pub unsafe extern "system" fn pubsync<K: Kind>(this: *mut Buf<K>) -> i32 {
    method::<this_call!(fn(*mut Buf<K>) -> i32)>(this.cast(), SYNC)(this)
}
//= ?pubseekoff@{buf}QEAA?AV{pos}_JHH@Z
//= ?pubseekoff@{buf}QEAA?AV{pos}_JII@Z
pub unsafe extern "system" fn pubseekoff<K: Kind>(this: *mut Buf<K>, result: *mut Position, offset: i64, way: i32,
    mode: i32) -> *mut Position {
    type F<K> = this_call!(fn(*mut Buf<K>, *mut Position, i64, i32, i32) -> *mut Position);
    method::<F<K>>(this.cast(), SEEKOFF)(this, result, offset, way, mode)
}
//= ?pubseekpos@{buf}QEAA?AV{pos}V32@H@Z
//= ?pubseekpos@{buf}QEAA?AV{pos}V32@I@Z
pub unsafe extern "system" fn pubseekpos<K: Kind>(this: *mut Buf<K>, result: *mut Position, mut position: Position,
    mode: i32) -> *mut Position {
    let position = &raw mut position;
    type F<K> = this_call!(fn(*mut Buf<K>, *mut Position, Position, i32) -> *mut Position);
    method::<F<K>>(this.cast(), SEEKPOS)(this, result, *position, mode)
}
//= ?pubsetbuf@{buf}QEAAPEAV12@PEA~_J@Z
pub unsafe extern "system" fn pubsetbuf<K: Kind>(this: *mut Buf<K>, place: *mut K::Char, size: i64) -> *mut Buf<K> {
    method::<this_call!(fn(*mut Buf<K>, *mut K::Char, i64) -> *mut Buf<K>)>(this.cast(), SETBUF)(this, place, size)
}
//= ?pubimbue@{buf}QEAA?AVlocale@2@AEBV32@@Z
pub unsafe extern "system" fn pubimbue<K: Kind>(this: *mut Buf<K>, result: *mut Locale, locale: *const Locale) -> *mut Locale {
    result.write((*(*this).locale).share());
    method::<this_call!(fn(*mut Buf<K>, *const Locale))>(this.cast(), IMBUE_SLOT)(this, locale);
    core::mem::replace(&mut *(*this).locale, (*locale).share()).release();
    result
}
//= ?getloc@{buf}QEBA?AVlocale@2@XZ
pub unsafe extern "system" fn getloc<K: Kind>(this: *const Buf<K>, result: *mut Locale) -> *mut Locale {
    result.write((*(*this).locale).share());
    result
}

// ---- Was abgeleitete Klassen überschreiben ----

//= ?overflow@{buf}MEAA^^@Z
pub unsafe extern "system" fn overflow<K: Kind>(_this: *mut Buf<K>, _c: K::Int) -> K::Int {
    K::EOF
}
//= ?pbackfail@{buf}MEAA^^@Z
pub unsafe extern "system" fn pbackfail<K: Kind>(_this: *mut Buf<K>, _c: K::Int) -> K::Int {
    K::EOF
}
//= ?showmanyc@{buf}MEAA_JXZ
pub unsafe extern "system" fn showmanyc<K: Kind>(_this: *mut Buf<K>) -> i64 {
    0
}
//= ?underflow@{buf}MEAA^XZ
pub unsafe extern "system" fn underflow<K: Kind>(_this: *mut Buf<K>) -> K::Int {
    K::EOF
}
//= ?uflow@{buf}MEAA^XZ
pub unsafe extern "system" fn uflow<K: Kind>(this: *mut Buf<K>) -> K::Int {
    match method::<GetInt<K>>(this.cast(), UNDERFLOW)(this) == K::EOF {
        true => K::EOF,
        false => K::int(*forward(this)),
    }
}
//= ?xsgetn@{buf}MEAA_JPEA~_J@Z
pub unsafe extern "system" fn xsgetn<K: Kind>(this: *mut Buf<K>, mut target: *mut K::Char, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let ready = get_available(this).min(left);
        if ready > 0 {
            target.copy_from_nonoverlapping(gptr(this), ready as usize);
            gbump(this, ready as i32);
            (target, left) = (target.add(ready as usize), left - ready);
            continue;
        }
        let c = method::<GetInt<K>>(this.cast(), UFLOW)(this);
        if c == K::EOF {
            break;
        }
        target.write(K::char(c));
        (target, left) = (target.add(1), left - 1);
    }
    count.max(0) - left.max(0)
}
//= ?xsputn@{buf}MEAA_JPEB~_J@Z
pub unsafe extern "system" fn xsputn<K: Kind>(this: *mut Buf<K>, mut source: *const K::Char, count: i64) -> i64 {
    let mut left = count;
    while left > 0 {
        let room = put_available(this).min(left);
        if room > 0 {
            pptr(this).copy_from_nonoverlapping(source, room as usize);
            pbump(this, room as i32);
            (source, left) = (source.add(room as usize), left - room);
            continue;
        }
        if method::<GiveInt<K>>(this.cast(), OVERFLOW)(this, K::int(*source)) == K::EOF {
            break;
        }
        (source, left) = (source.add(1), left - 1);
    }
    count.max(0) - left.max(0)
}
//= ?seekoff@{buf}MEAA?AV{pos}_JHH@Z
pub unsafe extern "system" fn seekoff<K: Kind>(_this: *mut Buf<K>, result: *mut Position, _offset: i64, _way: i32,
    _mode: i32) -> *mut Position {
    result.write(BAD);
    result
}
//= ?seekpos@{buf}MEAA?AV{pos}V32@H@Z
pub unsafe extern "system" fn seekpos<K: Kind>(_this: *mut Buf<K>, result: *mut Position, _position: Position,
    _mode: i32) -> *mut Position {
    result.write(BAD);
    result
}
//= ?setbuf@{buf}MEAAPEAV12@PEA~_J@Z
pub unsafe extern "system" fn setbuf<K: Kind>(this: *mut Buf<K>, _place: *mut K::Char, _size: i64) -> *mut Buf<K> {
    this
}
//= ?sync@{buf}MEAAHXZ
pub unsafe extern "system" fn sync<K: Kind>(_this: *mut Buf<K>) -> i32 {
    0
}
//= ?imbue@{buf}MEAAXAEBVlocale@2@@Z
pub unsafe extern "system" fn imbue<K: Kind>(_this: *mut Buf<K>, _locale: *const Locale) {}
//= ?swap@{buf}IEAAXAEAV12@@Z
pub unsafe extern "system" fn swap<K: Kind>(this: *mut Buf<K>, other: *mut Buf<K>) {
    if this != other {
        let (get, put) = ([eback(this), gptr(this), egptr(this)], [pbase(this), pptr(this), epptr(this)]);
        copy_areas(this, other);
        setg(other, get[0], get[1], get[2]);
        setp3(other, put[0], put[1], put[2]);
        core::mem::swap(&mut (*this).locale, &mut (*other).locale);
    }
}
pub fn start() -> Position {
    BAD
}
/// Tauscht die Tabelle aus, für eigene abgeleitete Klassen.
pub unsafe fn set_table<K: Kind>(this: *mut Buf<K>, table: usize) {
    (*this).table = table;
}
