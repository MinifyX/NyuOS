// SPDX-License-Identifier: GPL-2.0-or-later
//! `std::locale`: eine Sammlung von Facetten, von denen jede eine Eigenheit einer Region kennt. NyuOS kennt bisher nur
//! die Region „C“, eigene Facetten eines Programms wirken aber überall.
//!
//! Eine neue `locale` ist fast leer. Fehlt ihr eine Facette, wird sie bei der ersten Benutzung erzeugt, das machen
//! auch die Programme selbst so (`_Getcat`).
use crate::{facet::Facet, *};
use core::sync::atomic::{AtomicUsize, Ordering::*};

#[repr(C)]
pub struct Locale {
    #[cfg(not(old))]
    unused: usize,
    set: *mut Set,
}
/// `locale::_Locimp`
#[repr(C)]
pub struct Set {
    base: Facet,
    facets: *mut *mut Facet,
    count: usize,
    categories: i32,
    /// Was fehlt, kommt aus der aktuellen Region des Programms.
    open: bool,
    name: Yarn<u8>,
}
/// `_Yarn`: ein eigener Text. `nothing` ist der leere, falls es keinen gibt.
#[repr(C)]
pub struct Yarn<C> {
    text: *mut C,
    nothing: C,
}
const ALL_CATEGORIES: i32 = 0x3f;

static GLOBAL: AtomicUsize = AtomicUsize::new(0);

/// `_Lockit`: vier rekursive Sperren, die auch Programme benutzen. Die für Regionen ist die erste.
const LOCKS: usize = 8;
static mut SECTIONS: [[u64; 5]; LOCKS] = [[0; 5]; LOCKS];
pub unsafe fn enter(kind: i32) {
    if (0..LOCKS as i32).contains(&kind) {
        client::ntdll::RtlEnterCriticalSection((&raw mut SECTIONS[kind as usize]).cast());
    }
}
pub unsafe fn leave(kind: i32) {
    if (0..LOCKS as i32).contains(&kind) {
        client::ntdll::RtlLeaveCriticalSection((&raw mut SECTIONS[kind as usize]).cast());
    }
}
pub fn prepare() {
    unsafe {
        for i in 0..LOCKS {
            client::ntdll::RtlInitializeCriticalSectionEx((&raw mut SECTIONS[i]).cast(), 0, 0);
        }
        init(false);
    }
}

/// `_Mutex`: eine rekursive Sperre, wie sie bis 2010 in jedem Strompuffer lag
#[cfg(v2010)]
pub type Lock = *mut [u64; 5];
//= 2010: ??0_Mutex@std@@QEAA@XZ
//= 2010: ?_Mutex_ctor@_Mutex@std@@CAXPEAV12@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn lock_new(this: *mut Lock) -> *mut Lock {
    let lock = calloc(1, size_of::<[u64; 5]>());
    if lock.is_null() {
        throw::bad_alloc();
    }
    this.write(lock.cast());
    client::ntdll::RtlInitializeCriticalSectionEx((*this).cast(), 0, 0);
    this
}
//= 2010: ??1_Mutex@std@@QEAA@XZ
//= 2010: ?_Mutex_dtor@_Mutex@std@@CAXPEAV12@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn lock_drop(this: *mut Lock) {
    client::ntdll::RtlDeleteCriticalSection((*this).cast());
    free((*this).cast());
}
//= 2010: ?_Lock@_Mutex@std@@QEAAXXZ
//= 2010: ?_Mutex_Lock@_Mutex@std@@CAXPEAV12@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn lock_enter(this: *mut Lock) {
    client::ntdll::RtlEnterCriticalSection((*this).cast());
}
//= 2010: ?_Unlock@_Mutex@std@@QEAAXXZ
//= 2010: ?_Mutex_Unlock@_Mutex@std@@CAXPEAV12@@Z
#[cfg(v2010)]
pub unsafe extern "system" fn lock_leave(this: *mut Lock) {
    client::ntdll::RtlLeaveCriticalSection((*this).cast());
}

impl Locale {
    const fn with(set: *mut Set) -> Locale {
        Locale {
            #[cfg(not(old))]
            unused: 0,
            set,
        }
    }
    /// Eine weitere Fassung der aktuellen Region des Programms
    pub fn global() -> Locale {
        Locale::with(unsafe { init(true) })
    }
    /// Nichts, auch keine Facetten. Nur als Platz für ein Ergebnis.
    pub fn empty() -> Locale {
        Locale::with(null_mut())
    }
    pub unsafe fn share(&self) -> Locale {
        if !self.set.is_null() {
            facet::share(self.set.cast());
        }
        Locale::with(self.set)
    }
    pub unsafe fn release(&self) {
        facet::release(self.set.cast());
    }
    unsafe fn find(&self, id: usize) -> *mut Facet {
        let look = |set: *mut Set| match !set.is_null() && id < (*set).count {
            true => *(*set).facets.add(id),
            false => null_mut(),
        };
        match look(self.set) {
            found if !found.is_null() => found,
            _ if !self.set.is_null() && (*self.set).open => look(GLOBAL.load(Acquire) as *mut Set),
            _ => null_mut(),
        }
    }
    /// `use_facet`: die Facette dieser Region, sonst die übliche. `id` ist die Variable mit ihrer Nummer.
    pub unsafe fn facet(&self, id: usize, make: unsafe fn() -> *mut Facet) -> *const u8 {
        enter(0);
        let id = number(id as *mut usize);
        let mut found = self.find(id);
        if found.is_null() {
            static mut USUAL: [*mut Facet; 64] = [null_mut(); 64];
            let place = &raw mut USUAL[id % 64];
            if (*place).is_null() {
                *place = make();
                facet::share(*place);
            }
            found = *place;
        }
        leave(0);
        found.cast()
    }
}

/// Nummer einer Facettenart, vergeben bei der ersten Benutzung
//= ??Bid@locale@std@@QEAA_KXZ
pub unsafe extern "system" fn number(id: *mut usize) -> usize {
    if *id == 0 {
        enter(0);
        if *id == 0 {
            let count = place::id_count() as *mut i32;
            *count += 1;
            *id = *count as usize;
        }
        leave(0);
    }
    *id
}
//= ??0id@locale@std@@QEAA@_K@Z
pub unsafe extern "system" fn new_id(id: *mut usize, value: usize) -> *mut usize {
    id.write(value);
    id
}
//= ??_Fid@locale@std@@QEAAXXZ
pub unsafe extern "system" fn new_id_usual(id: *mut usize) {
    id.write(0);
}

/// Gehört gleich dem, der sie anlegt.
unsafe fn new_set(open: bool) -> *mut Set {
    let set = new(Set { base: Facet::new(place::vt_locimp(), 1), facets: null_mut(), count: 0, categories: 0, open,
        name: Yarn { text: null_mut(), nothing: 0 } });
    set
}
//= 2010: ?_Init@locale@std@@CAPEAV_Locimp@12@XZ
#[cfg(v2010)]
pub unsafe extern "C" fn init_only() -> *mut Set {
    init(false)
}
//= 2012: ?_Init@locale@std@@CAPEAV_Locimp@12@_N@Z
pub unsafe extern "C" fn init(share: bool) -> *mut Set {
    enter(0);
    if GLOBAL.load(Acquire) == 0 {
        let set = new_set(false);
        (*set).categories = ALL_CATEGORIES;
        (*set).name.set(c"C".as_ptr().cast());
        // Auch noch als klassische
        facet::share(set.cast());
        *(place::classic() as *mut *mut Set) = set;
        GLOBAL.store(set as usize, Release);
    }
    let set = GLOBAL.load(Acquire) as *mut Set;
    if share {
        facet::share(set.cast());
    }
    leave(0);
    set
}
//= ?_Getgloballocale@locale@std@@CAPEAV_Locimp@12@XZ
pub unsafe extern "C" fn global_set() -> *mut Set {
    GLOBAL.load(Acquire) as *mut Set
}
//= ?_Setgloballocale@locale@std@@CAXPEAX@Z
pub unsafe extern "C" fn set_global(set: *mut Set) {
    GLOBAL.store(set as usize, Release);
}
//= ?classic@locale@std@@SAAEBV12@XZ
pub unsafe extern "C" fn classic() -> *const Locale {
    static mut CLASSIC: Locale = Locale::with(null_mut());
    init(false);
    CLASSIC.set = *(place::classic() as *mut *mut Set);
    &raw const CLASSIC
}
//= ?empty@locale@std@@SA?AV12@XZ
pub unsafe extern "C" fn empty(result: *mut Locale) -> *mut Locale {
    init(false);
    let set = new_set(true);
    result.write(Locale::with(set));
    result
}
//= ?global@locale@std@@SA?AV12@AEBV12@@Z
pub unsafe extern "C" fn change_global(result: *mut Locale, locale: *const Locale) -> *mut Locale {
    result.write(Locale::global());
    enter(0);
    let (old, new) = (global_set(), (*locale).set);
    if old != new {
        facet::share(new.cast());
        set_global(new);
        facet::release(old.cast());
        // Auch die C-Bibliothek soll es wissen, wenn die Region einen Namen hat.
        if !(*new).name.text.is_null() && *(*new).name.text != b'*' {
            setlocale(0, (*new).name.text);
        }
    }
    leave(0);
    result
}

//= ??0_Locimp@locale@std@@AEAA@_N@Z
pub unsafe extern "system" fn set_new(this: *mut Set, open: bool) -> *mut Set {
    this.write(Set { base: Facet::new(place::vt_locimp(), 1), facets: null_mut(), count: 0, categories: 0, open,
        name: Yarn { text: null_mut(), nothing: 0 } });
    this
}
//= 2010: ??_F_Locimp@locale@std@@QEAAXXZ
#[cfg(v2010)]
pub unsafe extern "system" fn set_new_usual(this: *mut Set) {
    set_new(this, false);
}
//= ??0_Locimp@locale@std@@AEAA@AEBV012@@Z
pub unsafe extern "system" fn set_copy(this: *mut Set, from: *const Set) -> *mut Set {
    set_new(this, (*from).open);
    fill_copy(this, from);
    this
}
//= ?_Locimp_ctor@_Locimp@locale@std@@CAXPEAV123@AEBV123@@Z
pub unsafe extern "C" fn fill_copy(this: *mut Set, from: *const Set) {
    enter(0);
    ((*this).categories, (*this).count) = ((*from).categories, (*from).count);
    (*this).name.set((*from).name.text);
    if (*from).count > 0 {
        (*this).facets = allocate((*from).count * size_of::<*mut Facet>()).cast();
        for i in 0..(*from).count {
            let facet = *(*from).facets.add(i);
            (*this).facets.add(i).write(facet);
            if !facet.is_null() {
                facet::share(facet);
            }
        }
    }
    leave(0);
}
//= ??1_Locimp@locale@std@@MEAA@XZ
//= ?_Locimp_dtor@_Locimp@locale@std@@CAXPEAV123@@Z
pub unsafe extern "system" fn set_drop(this: *mut Set) {
    enter(0);
    for i in (0..(*this).count).rev() {
        facet::release(*(*this).facets.add(i));
    }
    free((*this).facets.cast());
    ((*this).facets, (*this).count) = (null_mut(), 0);
    (*this).name.set(null_mut());
    leave(0);
}
pub unsafe extern "system" fn delete(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Set>(), flags, |this| set_drop(this.cast()))
}
//= ?_New_Locimp@_Locimp@locale@std@@CAPEAV123@_N@Z
pub unsafe extern "C" fn allocate_set(open: bool) -> *mut Set {
    new_set(open)
}
//= ?_New_Locimp@_Locimp@locale@std@@CAPEAV123@AEBV123@@Z
pub unsafe extern "C" fn allocate_copy(from: *const Set) -> *mut Set {
    set_copy(allocate(size_of::<Set>()).cast(), from)
}
//= ?_Addfac@_Locimp@locale@std@@AEAAXPEAVfacet@23@_K@Z
//= ?_Locimp_Addfac@_Locimp@locale@std@@CAXPEAV123@PEAVfacet@23@_K@Z
pub unsafe extern "system" fn add(this: *mut Set, facet: *mut Facet, id: usize) {
    enter(0);
    if id >= (*this).count {
        let count = (id + 1).max(40);
        let place = allocate(count * size_of::<*mut Facet>()).cast::<*mut Facet>();
        place.write_bytes(0, count);
        if (*this).count > 0 {
            place.copy_from_nonoverlapping((*this).facets, (*this).count);
        }
        free((*this).facets.cast());
        ((*this).facets, (*this).count) = (place, count);
    }
    facet::share(facet);
    let old = core::mem::replace(&mut *(*this).facets.add(id), facet);
    facet::release(old);
    leave(0);
}

/// Alle Facetten von hier: Kategorie, ihre Nummer, wie sie entsteht
pub type Known = (i32, fn() -> usize, unsafe fn() -> *mut Facet);
unsafe fn fill<const N: usize>(known: [Known; N], categories: i32, set: *mut Set, from: *const Locale) {
    for (category, id, make) in known {
        if categories & 1 << (category - 1) != 0 {
            let id = id();
            let facet = if from.is_null() { make() } else { (*from).facet(id, make).cast::<Facet>().cast_mut() };
            add(set, facet, number(id as *mut usize));
        }
    }
}
unsafe fn fill_common<K: Kind>(categories: i32, set: *mut Set, from: *const Locale) {
    fill([(2, place::id_ctype::<K>, ctype::make::<K>), (2, place::id_codecvt::<K>, codecvt::make::<K>),
        (4, place::id_num_get::<K>, numbers::make_get::<K>), (4, place::id_num_put::<K>, numbers::make_put::<K>),
        (4, place::id_numpunct::<K>, numbers::make_punct::<K>), (5, place::id_time_get::<K>, times::make_get::<K>),
        (5, place::id_time_put::<K>, times::make_put::<K>)], categories, set, from);
}
//= ?_Makeloc@_Locimp@locale@std@@CAPEAV123@AEBV_Locinfo@3@HPEAV123@PEBV23@@Z
pub unsafe extern "C" fn make_all(info: *const Info, categories: i32, set: *mut Set, from: *const Locale) -> *mut Set {
    fill_common::<Narrow>(categories, set, from);
    make_wide(info, categories, set, from);
    make_short(info, categories, set, from);
    (*set).categories |= categories;
    (*set).name.set((*info).new.text);
    set
}
//= ?_Makexloc@_Locimp@locale@std@@CAXAEBV_Locinfo@3@HPEAV123@PEBV23@@Z
pub unsafe extern "C" fn make_more(_info: *const Info, _categories: i32, _set: *mut Set, _from: *const Locale) {
    // Geld, Meldungen und Sortieren sind Vorlagen und liegen in den Programmen.
}
//= ?_Makewloc@_Locimp@locale@std@@CAXAEBV_Locinfo@3@HPEAV123@PEBV23@@Z
pub unsafe extern "C" fn make_wide(_info: *const Info, categories: i32, set: *mut Set, from: *const Locale) {
    fill_common::<Wide>(categories, set, from);
}
//= ?_Makeushloc@_Locimp@locale@std@@CAXAEBV_Locinfo@3@HPEAV123@PEBV23@@Z
pub unsafe extern "C" fn make_short(_info: *const Info, categories: i32, set: *mut Set, from: *const Locale) {
    fill_common::<Short>(categories, set, from);
}

// ---- _Lockit ----

//= ??0_Lockit@std@@QEAA@H@Z
pub unsafe extern "system" fn lockit_new(this: *mut i32, kind: i32) -> *mut i32 {
    this.write(kind);
    enter(kind);
    this
}
//= ??0_Lockit@std@@QEAA@XZ
pub unsafe extern "system" fn lockit_new_usual(this: *mut i32) -> *mut i32 {
    lockit_new(this, 0)
}
//= ??1_Lockit@std@@QEAA@XZ
//= ?_Lockit_dtor@_Lockit@std@@CAXPEAV12@@Z
pub unsafe extern "system" fn lockit_drop(this: *mut i32) {
    leave(*this);
}
//= ?_Lockit_ctor@_Lockit@std@@CAXPEAV12@@Z
pub unsafe extern "C" fn lockit_enter_usual(this: *mut i32) {
    lockit_new(this, 0);
}
//= ?_Lockit_ctor@_Lockit@std@@CAXPEAV12@H@Z
pub unsafe extern "C" fn lockit_enter(this: *mut i32, kind: i32) {
    lockit_new(this, kind);
}
//= ?_Lockit_ctor@_Lockit@std@@SAXH@Z
pub unsafe extern "C" fn lockit_enter_kind(kind: i32) {
    enter(kind);
}
//= ?_Lockit_dtor@_Lockit@std@@SAXH@Z
pub unsafe extern "C" fn lockit_leave_kind(kind: i32) {
    leave(kind);
}
// Die Sperren gibt es, solange die Bibliothek geladen ist.
//= ??0_Init_locks@std@@QEAA@XZ
pub extern "system" fn locks_new(this: *mut u8) -> *mut u8 {
    this
}
//= ??1_Init_locks@std@@QEAA@XZ
//= ?_Init_locks_ctor@_Init_locks@std@@CAXPEAV12@@Z
//= ?_Init_locks_dtor@_Init_locks@std@@CAXPEAV12@@Z
pub extern "system" fn locks_nothing(_this: *mut u8) {}

// ---- _Yarn ----

impl<C: Copy + Default + PartialEq> Yarn<C> {
    /// Ersetzt den Text durch eine Kopie.
    unsafe fn set(&mut self, text: *const C) {
        if self.text.cast_const() == text {
            return;
        }
        free(self.text.cast());
        self.text = if text.is_null() { null_mut() } else { copy_text(text) };
    }
    fn get(&self) -> *const C {
        if self.text.is_null() { &self.nothing } else { self.text }
    }
}
//= ??0?$_Yarn@~@std@@QEAA@XZ
pub unsafe extern "system" fn yarn_new<K: Kind>(this: *mut Yarn<K::Char>) -> *mut Yarn<K::Char> {
    this.write(Yarn { text: null_mut(), nothing: K::Char::default() });
    this
}
//= ??0?$_Yarn@~@std@@QEAA@PEB~@Z
pub unsafe extern "system" fn yarn_from<K: Kind>(this: *mut Yarn<K::Char>, text: *const K::Char) -> *mut Yarn<K::Char> {
    (*yarn_new::<K>(this)).set(text);
    this
}
//= ??0?$_Yarn@~@std@@QEAA@AEBV01@@Z
pub unsafe extern "system" fn yarn_copy<K: Kind>(this: *mut Yarn<K::Char>, from: *const Yarn<K::Char>) -> *mut Yarn<K::Char> {
    yarn_from::<K>(this, (*from).text)
}
//= ??1?$_Yarn@~@std@@QEAA@XZ
//= ?_Tidy@?$_Yarn@~@std@@AEAAXXZ
pub unsafe extern "system" fn yarn_drop<K: Kind>(this: *mut Yarn<K::Char>) {
    (*this).set(null_mut());
}
//= ??4?$_Yarn@~@std@@QEAAAEAV01@PEB~@Z
pub unsafe extern "system" fn yarn_assign<K: Kind>(this: *mut Yarn<K::Char>, text: *const K::Char) -> *mut Yarn<K::Char> {
    (*this).set(text);
    this
}
//= ??4?$_Yarn@~@std@@QEAAAEAV01@AEBV01@@Z
pub unsafe extern "system" fn yarn_assign_yarn<K: Kind>(this: *mut Yarn<K::Char>, from: *const Yarn<K::Char>) -> *mut Yarn<K::Char> {
    yarn_assign::<K>(this, (*from).text)
}
//= ?c_str@?$_Yarn@~@std@@QEBAPEB~XZ
//= ?_C_str@?$_Yarn@~@std@@QEBAPEB~XZ
pub unsafe extern "system" fn yarn_text<K: Kind>(this: *const Yarn<K::Char>) -> *const K::Char {
    (*this).get()
}
//= ?empty@?$_Yarn@~@std@@QEBA_NXZ
//= ?_Empty@?$_Yarn@~@std@@QEBA_NXZ
pub unsafe extern "system" fn yarn_empty<K: Kind>(this: *const Yarn<K::Char>) -> bool {
    (*this).text.is_null()
}

// ---- _Locinfo: Eigenheiten einer Region der C-Bibliothek ----

#[repr(C)]
pub struct Info {
    lock: i32,
    days: Yarn<u8>,
    months: Yarn<u8>,
    #[cfg(not(v2010))]
    wide_days: Yarn<u16>,
    #[cfg(not(v2010))]
    wide_months: Yarn<u16>,
    old: Yarn<u8>,
    new: Yarn<u8>,
}
//= ??0_Locinfo@std@@QEAA@HPEBD@Z
pub unsafe extern "system" fn info_new_kinds(this: *mut Info, categories: i32, name: *const u8) -> *mut Info {
    this.write_bytes(0, 1);
    enter(0);
    info_open_kinds(this, categories, name);
    this
}
//= ??0_Locinfo@std@@QEAA@PEBD@Z
pub unsafe extern "system" fn info_new(this: *mut Info, name: *const u8) -> *mut Info {
    info_new_kinds(this, ALL_CATEGORIES, name)
}
//= ??_F_Locinfo@std@@QEAAXXZ
pub unsafe extern "system" fn info_new_usual(this: *mut Info) {
    info_new(this, c"C".as_ptr().cast());
}
//= ??1_Locinfo@std@@QEAA@XZ
pub unsafe extern "system" fn info_drop(this: *mut Info) {
    info_close(this);
    let info = &mut *this;
    [&mut info.days, &mut info.months, &mut info.old, &mut info.new].into_iter().for_each(|yarn| yarn.set(null_mut()));
    #[cfg(not(v2010))]
    [&mut info.wide_days, &mut info.wide_months].into_iter().for_each(|yarn| yarn.set(null_mut()));
    leave(0);
}
//= ?_Locinfo_ctor@_Locinfo@std@@SAXPEAV12@PEBD@Z
pub unsafe extern "C" fn info_open(this: *mut Info, name: *const u8) {
    info_open_kinds(this, ALL_CATEGORIES, name);
}
//= ?_Locinfo_ctor@_Locinfo@std@@SAXPEAV12@HPEBD@Z
pub unsafe extern "C" fn info_open_kinds(this: *mut Info, categories: i32, name: *const u8) {
    (*this).old.set(setlocale(0, null_mut()));
    // Ein Stern heißt: diese Region gibt es nicht.
    let known = name.is_null() || categories == 0 || !setlocale(0, name).is_null();
    (*this).new.set(if known { setlocale(0, null_mut()) } else { c"*".as_ptr().cast() });
}
//= ?_Locinfo_dtor@_Locinfo@std@@SAXPEAV12@@Z
pub unsafe extern "C" fn info_close(this: *mut Info) {
    if !(*this).old.text.is_null() {
        setlocale(0, (*this).old.text);
    }
}
//= ?_Addcats@_Locinfo@std@@QEAAAEAV12@HPEBD@Z
//= ?_Locinfo_Addcats@_Locinfo@std@@SAAEAV12@PEAV12@HPEBD@Z
pub unsafe extern "system" fn info_add(this: *mut Info, categories: i32, name: *const u8) -> *mut Info {
    if categories != 0 && setlocale(0, name).is_null() {
        (*this).new.set(c"*".as_ptr().cast());
    }
    this
}
//= ?_Getname@_Locinfo@std@@QEBAPEBDXZ
pub unsafe extern "system" fn info_name(this: *const Info) -> *const u8 {
    (*this).new.get()
}
//= ?_Getlconv@_Locinfo@std@@QEBAPEBUlconv@@XZ
pub unsafe extern "system" fn info_lconv(_this: *const Info) -> *const u8 {
    localeconv()
}
//= ?_Gettrue@_Locinfo@std@@QEBAPEBDXZ
pub extern "system" fn info_true(_this: *const Info) -> *const u8 {
    c"true".as_ptr().cast()
}
//= ?_Getfalse@_Locinfo@std@@QEBAPEBDXZ
pub extern "system" fn info_false(_this: *const Info) -> *const u8 {
    c"false".as_ptr().cast()
}
//= ?_Getdateorder@_Locinfo@std@@QEBAHXZ
pub extern "system" fn info_date_order(_this: *const Info) -> i32 {
    times::DATE_ORDER
}
//= ?_Getdays@_Locinfo@std@@QEBAPEBDXZ
pub unsafe extern "system" fn info_days(this: *mut Info) -> *const u8 {
    (*this).days.set(times::DAYS.as_ptr().cast());
    (*this).days.get()
}
//= ?_Getmonths@_Locinfo@std@@QEBAPEBDXZ
pub unsafe extern "system" fn info_months(this: *mut Info) -> *const u8 {
    (*this).months.set(times::MONTHS.as_ptr().cast());
    (*this).months.get()
}
#[cfg(not(v2010))]
unsafe fn widen(yarn: &mut Yarn<u16>, text: &core::ffi::CStr) -> *const u16 {
    let wide: alloc::vec::Vec<u16> = text.to_bytes_with_nul().iter().map(|&c| c.into()).collect();
    yarn.set(wide.as_ptr());
    yarn.get()
}
//= 2012: ?_W_Getdays@_Locinfo@std@@QEBAPEBGXZ
#[cfg(not(v2010))]
pub unsafe extern "system" fn info_wide_days(this: *mut Info) -> *const u16 {
    widen(&mut (*this).wide_days, times::DAYS)
}
//= 2012: ?_W_Getmonths@_Locinfo@std@@QEBAPEBGXZ
#[cfg(not(v2010))]
pub unsafe extern "system" fn info_wide_months(this: *mut Info) -> *const u16 {
    widen(&mut (*this).wide_months, times::MONTHS)
}
//= ?_Gettnames@_Locinfo@std@@QEBA?AV_Timevec@2@XZ
//= ?_W_Gettnames@_Locinfo@std@@QEBA?AV_Timevec@2@XZ
pub unsafe extern "system" fn info_time_names(_this: *const Info, result: *mut usize) -> *mut usize {
    result.write(0);
    result
}
//= ?_Getctype@_Locinfo@std@@QEBA?AU_Ctypevec@@XZ
pub unsafe extern "system" fn info_ctype(_this: *const Info, result: *mut ctype::Table) -> *mut ctype::Table {
    ctype::_Getctype(result)
}
//= ?_Getcvt@_Locinfo@std@@QEBA?AU_Cvtvec@@XZ
pub unsafe extern "system" fn info_cvt(_this: *const Info, result: *mut ctype::Conversion) -> *mut ctype::Conversion {
    ctype::get_conversion(result)
}
//= ?_Getcoll@_Locinfo@std@@QEBA?AU_Collvec@@XZ
pub unsafe extern "system" fn info_coll(_this: *const Info, result: *mut helpers::Order) -> *mut helpers::Order {
    helpers::get_order(result)
}
