// SPDX-License-Identifier: GPL-2.0-or-later
//! Datum und Uhrzeit lesen und schreiben: `time_get` und `time_put`. Namen gibt es wie überall in der Region „C“ auf
//! Englisch.
use crate::{ctype::Conversion, facet::{give, Facet}, ios::{self, IosBase}, locale::{Info, Locale},
    numbers::{match_name, InIter, OutIter}, *};
use alloc::vec::Vec;
use core::ffi::CStr;

/// So steht ein Datum in der Region „C“: Monat, Tag, Jahr
pub const DATE_ORDER: i32 = if cfg!(old) { DAY_FIRST } else { MONTH_FIRST };
const DAY_FIRST: i32 = 1;
const MONTH_FIRST: i32 = 2;
/// Größer wird eine gelesene Zahl nicht, mit einer Ziffer mehr passt sie noch.
const MOST: i32 = i32::MAX / 10 - 1;
const YEAR_FIRST: i32 = 3;
const YEAR_DAY_FIRST: i32 = 4;
/// Jeder Name kurz und lang, vor jedem ein Doppelpunkt
pub const DAYS: &CStr = c":Sun:Sunday:Mon:Monday:Tue:Tuesday:Wed:Wednesday:Thu:Thursday:Fri:Friday:Sat:Saturday";
pub const MONTHS: &CStr = c":Jan:January:Feb:February:Mar:March:Apr:April:May:May:Jun:June:Jul:July:Aug:August:Sep:September:Oct:October:Nov:November:Dec:December";
const HALVES: &CStr = c":AM:am:PM:pm";
const CATEGORY: usize = 5;

/// `struct tm`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Parts {
    second: i32,
    minute: i32,
    hour: i32,
    day: i32,
    month: i32,
    year: i32,
    weekday: i32,
    yearday: i32,
    summer: i32,
}
#[repr(C)]
pub struct Getter<K: Kind> {
    base: Facet,
    days: *mut K::Char,
    months: *mut K::Char,
    #[cfg(not(v2010))]
    halves: *mut K::Char,
    order: i32,
    conversion: Conversion,
}
#[repr(C)]
pub struct Putter {
    base: Facet,
    names: *mut u8,
    #[cfg(v2010)]
    conversion: Conversion,
}
const _: () = assert!(size_of::<Getter<Narrow>>() == match (cfg!(v2010), cfg!(target_arch = "x86")) { (true, true) => 28, (true, _) => 48, (_, true) => 68, _ => 88 });
const _: () = assert!(size_of::<Putter>() == match (cfg!(v2010), cfg!(target_arch = "x86")) { (true, true) => 20, (true, _) => 32, (_, true) => 12, _ => 24 });

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn strftime(to: *mut u8, room: usize, format: *const u8, parts: *const Parts) -> usize;
}
#[bridge::export]
pub extern "C" fn _Getdateorder() -> i32 {
    DATE_ORDER
}

unsafe fn widen<K: Kind>(text: &CStr) -> *mut K::Char {
    let wide: Vec<K::Char> = text.to_bytes_with_nul().iter().map(|&c| K::ascii(c)).collect();
    copy_text(wide.as_ptr())
}
unsafe fn create<K: Kind>(this: *mut Getter<K>, users: usize) -> *mut Getter<K> {
    (&raw mut (*this).base).write(Facet::new(place::vt_time_get::<K>(), users as u32));
    ctype::get_conversion(&raw mut (*this).conversion);
    fill(this);
    (*this).order = DATE_ORDER;
    this
}
unsafe fn fill<K: Kind>(this: *mut Getter<K>) {
    ((*this).days, (*this).months) = (widen::<K>(DAYS), widen::<K>(MONTHS));
    #[cfg(not(v2010))]
    {
        (*this).halves = widen::<K>(HALVES);
    }
}
pub unsafe fn make_get<K: Kind>() -> *mut Facet {
    create::<K>(allocate(size_of::<Getter<K>>()).cast(), 0).cast()
}
pub unsafe fn make_put<K: Kind>() -> *mut Facet {
    new_put::<K>(allocate(size_of::<Putter>()).cast(), 0).cast()
}
//= ??0{tg}QEAA@_K@Z
pub unsafe extern "system" fn new_get<K: Kind>(this: *mut Getter<K>, users: usize) -> *mut Getter<K> {
    create(this, users)
}
//= ??0{tg}QEAA@AEBV_Locinfo@1@_K@Z
//= ??0{tg}IEAA@PEBD_K@Z
pub unsafe extern "system" fn new_get_info<K: Kind>(this: *mut Getter<K>, _info: *const Info, users: usize) -> *mut Getter<K> {
    create(this, users)
}
//= ??_F{tg}QEAAXXZ
pub unsafe extern "system" fn new_get_usual<K: Kind>(this: *mut Getter<K>) {
    create(this, 0);
}
//= ?_Init@{tg}IEAAXAEBV_Locinfo@2@@Z
pub unsafe extern "system" fn init_get<K: Kind>(this: *mut Getter<K>, _info: *const Info) {
    ctype::get_conversion(&raw mut (*this).conversion);
    fill(this);
}
//= ??$_Getvals@_W@{tg}IEAAX_WAEBV_Locinfo@1@@Z
pub unsafe extern "system" fn init_values<K: Kind>(this: *mut Getter<K>, _kind: u16, _info: *const Info) {
    fill(this);
}
//= ?_Tidy@{tg}AEAAXXZ
pub unsafe extern "system" fn tidy<K: Kind>(this: *mut Getter<K>) {
    for text in [&mut (*this).days, &mut (*this).months] {
        free(core::mem::replace(text, null_mut()).cast());
    }
    #[cfg(not(v2010))]
    free(core::mem::replace(&mut (*this).halves, null_mut()).cast());
}
//= ??1{tg}MEAA@XZ
pub unsafe extern "system" fn drop_get<K: Kind>(this: *mut Getter<K>) {
    tidy(this);
}
pub unsafe extern "system" fn delete_get<K: Kind>(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Getter<K>>(), flags, |this| tidy(this.cast::<Getter<K>>()))
}
//= ?_Getcat@{tg}SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn get_category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    give(result, make_get::<K>, CATEGORY)
}

//= ??0{tp}QEAA@_K@Z
pub unsafe extern "system" fn new_put<K: Kind>(this: *mut Putter, users: usize) -> *mut Putter {
    this.write(Putter {
        base: Facet::new(place::vt_time_put::<K>(), users as u32),
        names: null_mut(),
        #[cfg(v2010)]
        conversion: ctype::CONVERSION,
    });
    this
}
//= ??0{tp}QEAA@AEBV_Locinfo@1@_K@Z
//= ??0{tp}IEAA@PEBD_K@Z
pub unsafe extern "system" fn new_put_info<K: Kind>(this: *mut Putter, _info: *const Info, users: usize) -> *mut Putter {
    new_put::<K>(this, users)
}
//= ??_F{tp}QEAAXXZ
pub unsafe extern "system" fn new_put_usual<K: Kind>(this: *mut Putter) {
    new_put::<K>(this, 0);
}
//= ?_Init@{tp}IEAAXAEBV_Locinfo@2@@Z
pub extern "system" fn init_put(_this: *mut Putter, _info: *const Info) {}
//= ??1{tp}MEAA@XZ
pub unsafe extern "system" fn drop_put(this: *mut Putter) {
    names_drop(&raw mut (*this).names);
}
pub unsafe extern "system" fn delete_put(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Putter>(), flags, |this| drop_put(this.cast()))
}
//= ?_Getcat@{tp}SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn put_category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    give(result, make_put::<K>, CATEGORY)
}

// `_Timevec` besitzt die Namen einer Region. Beim Kopieren wechselt der Besitzer.
//= ??0_Timevec@std@@QEAA@PEAX@Z
pub unsafe extern "system" fn names_new(this: *mut *mut u8, names: *mut u8) -> *mut *mut u8 {
    this.write(names);
    this
}
//= ??0_Timevec@std@@QEAA@AEBV01@@Z
pub unsafe extern "system" fn names_copy(this: *mut *mut u8, from: *mut *mut u8) -> *mut *mut u8 {
    this.write(core::mem::replace(&mut *from, null_mut()));
    this
}
//= ??4_Timevec@std@@QEAAAEAV01@AEBV01@@Z
pub unsafe extern "system" fn names_assign(this: *mut *mut u8, from: *mut *mut u8) -> *mut *mut u8 {
    if this != from {
        free(*this);
        names_copy(this, from);
    }
    this
}
//= ??_F_Timevec@std@@QEAAXXZ
pub unsafe extern "system" fn names_new_usual(this: *mut *mut u8) {
    this.write(null_mut());
}
//= ??1_Timevec@std@@QEAA@XZ
pub unsafe extern "system" fn names_drop(this: *mut *mut u8) {
    free(core::mem::replace(&mut *this, null_mut()));
}
//= ?_Getptr@_Timevec@std@@QEBAPEAXXZ
pub unsafe extern "system" fn names_get(this: *const *mut u8) -> *mut u8 {
    *this
}
//= ??0time_base@std@@QEAA@_K@Z
pub unsafe extern "system" fn new_base(this: *mut Facet, users: usize) -> *mut Facet {
    this.write(Facet::new(place::vt_time_base(), users as u32));
    this
}
//= ??_Ftime_base@std@@QEAAXXZ
pub unsafe extern "system" fn new_base_usual(this: *mut Facet) {
    new_base(this, 0);
}
//= ??1time_base@std@@UEAA@XZ
pub extern "system" fn drop_base(_this: *mut Facet) {}

// ---- Schreiben ----

const DO_PUT: usize = 3;
pub type DoPut<K> = this_call!(fn(*const u8, *mut OutIter<K>, OutIter<K>, *mut IosBase, <K as Kind>::Char, *const Parts, u8, u8)
    -> *mut OutIter<K>);

//= ?do_put@{tp}MEBA?AV{out}V32@AEAVios_base@2@~PEBUtm@@DD@Z
pub unsafe extern "system" fn do_put<K: Kind>(_this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    _fill: K::Char, parts: *const Parts, kind: u8, change: u8) -> *mut OutIter<K> {
    let target = &raw mut target;
    // In Strömen gelten kürzere Fassungen als in `strftime`.
    let (kind, change) = match (kind, change) {
        (b'r', _) => (b'X', 0),
        change => change,
    };
    // Das Zeichen davor unterscheidet einen leeren Text (etwa `%p`) von einem Fehler.
    let format = match (kind, change) {
        (b'c', b'#') => *b"!%#c\0\0",
        (b'c', _) => *b"!%x %X",
        (b'%', b'#') if !cfg!(old) => *b"!%%#%%",
        (_, b'#') => [b'!', b'%', b'#', kind, 0, 0],
        _ => [b'!', b'%', kind, 0, 0, 0],
    };
    let format: Vec<u8> = format.into_iter().chain([0]).collect();
    let mut text = [0; 256];
    let count = strftime(text.as_mut_ptr(), text.len(), format.as_ptr(), parts);
    let facet = ctype::facet_of::<K>(&*(*ios).locale);
    for &c in text[..count].iter().skip(1) {
        (*target).put(ctype::widen_one::<K>(facet, c));
    }
    result.write(*target);
    result
}
//= ?put@{tp}QEBA?AV{out}V32@AEAVios_base@2@~PEBUtm@@DD@Z
pub unsafe extern "system" fn put_one<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, parts: *const Parts, kind: u8, change: u8) -> *mut OutIter<K> {
    let target = &raw mut target;
    facet::method::<DoPut<K>>(this, DO_PUT)(this, result, *target, ios, fill, parts, kind, change)
}
//= [DG] ?put@{tp}QEBA?AV{out}V32@AEAVios_base@2@~PEBUtm@@PEB~3@Z
//= [W] ?put@{tp}QEBA?AV{out}V32@AEAVios_base@2@~PEBUtm@@PEB~4@Z
pub unsafe extern "system" fn put_format<K: Kind>(this: *const u8, result: *mut OutIter<K>, mut target: OutIter<K>, ios: *mut IosBase,
    fill: K::Char, parts: *const Parts, format: *const K::Char, end: *const K::Char) -> *mut OutIter<K> {
    let target = &raw mut target;
    let facet = ctype::facet_of::<K>(&*(*ios).locale);
    let mut format = between::<K>(format, end).iter().copied();
    while let Some(c) = format.next() {
        if ctype::narrow_one::<K>(facet, c, 0) != b'%' {
            (*target).put(c);
            continue;
        }
        let Some(first) = format.next() else {
            (*target).put(c);
            break;
        };
        let (mut kind, mut change) = (ctype::narrow_one::<K>(facet, first, 0), 0);
        if matches!(kind, b'E' | b'O' | b'Q' | b'#') {
            let Some(next) = format.next() else {
                (*target).put(c);
                (*target).put(first);
                break;
            };
            (kind, change) = (ctype::narrow_one::<K>(facet, next, 0), kind);
        }
        let from = *target;
        put_one(this, target, from, ios, fill, parts, kind, change);
    }
    result.write(*target);
    result
}
unsafe fn between<'a, K: Kind>(first: *const K::Char, end: *const K::Char) -> &'a [K::Char] {
    core::slice::from_raw_parts(first, end.offset_from(first).max(0) as usize)
}

// ---- Lesen ----

const DATE_ORDER_SLOT: usize = 3;
const TIME: usize = 4;
const DATE: usize = 5;
const WEEKDAY: usize = 6;
const MONTH: usize = 7;
const YEAR: usize = 8;
const ONE: usize = 9;

/// Was gerade gelesen wird und was dabei schiefging
pub struct Reader<'a, K: Kind> {
    first: &'a mut InIter<K>,
    last: &'a mut InIter<K>,
    facet: *const u8,
    state: i32,
}
impl<K: Kind> Reader<'_, K> {
    unsafe fn new(first: *mut InIter<K>, last: *mut InIter<K>, ios: *const IosBase) -> Self {
        Reader { first: &mut *first, last: &mut *last, facet: ctype::facet_of::<K>(&*(*ios).locale), state: 0 }
    }
    unsafe fn peek(&mut self) -> Option<K::Char> {
        self.first.peek(self.last)
    }
    unsafe fn peek_narrow(&mut self) -> Option<u8> {
        let c = self.peek()?;
        Some(ctype::narrow_one::<K>(self.facet, c, 0))
    }
    unsafe fn skip_space(&mut self) {
        while let Some(c) = self.peek() {
            if !ctype::is_space::<K>(self.facet, c) {
                break;
            }
            self.first.next();
        }
    }
    unsafe fn separator(&mut self, any: &[u8]) -> bool {
        let found = self.peek_narrow().is_some_and(|c| any.contains(&c));
        if found {
            self.first.next();
        }
        found
    }
    /// Zahl zwischen `low` und `high`, nicht länger als `high`. Leerzeichen davor zählen dabei mit.
    /// Liefert, wie viele Zeichen das waren.
    unsafe fn number(&mut self, low: i32, high: i32, value: &mut i32) -> i32 {
        // Bis 2013 durfte kein Leerzeichen davor stehen, dafür zählten beliebig viele Ziffern.
        let longest = if cfg!(old) { i32::MAX } else { high.max(1).ilog10() as i32 + 1 };
        let mut room = longest;
        while room > 0 && !cfg!(old) {
            match self.peek() {
                Some(c) if ctype::is_space::<K>(self.facet, c) => self.first.next(),
                _ => break,
            }
            room -= 1;
        }
        let negative = match self.peek_narrow() {
            Some(sign @ (b'+' | b'-')) if room > 0 => {
                self.first.next();
                sign == b'-'
            }
            _ => false,
        };
        let (mut any, mut found) = (false, 0);
        while room > 0 {
            let Some(digit) = self.peek_narrow().filter(u8::is_ascii_digit) else { break };
            (any, found, room) = (true, (found * 10 + i32::from(digit - b'0')).min(MOST), room - 1);
            self.first.next();
        }
        if self.peek().is_none() {
            self.state |= ios::EOF;
        }
        let found = if negative { -found } else { found };
        if any && (low..=high).contains(&found) {
            *value = found;
        } else {
            self.state |= ios::FAIL;
        }
        longest - room
    }
    /// Jahr. Höchstens zwei Stellen meinen 1969 bis 2068. Bis 2013 zählten Zahlen bis 135 ab 1900, und nach 2035 war Schluss.
    #[cfg(old)]
    unsafe fn year(&mut self, parts: &mut Parts) {
        let mut year = 0;
        self.number(0, 2035, &mut year);
        if self.state & ios::FAIL != 0 {
            return;
        }
        parts.year = match year {
            1900.. => year - 1900,
            _ => year,
        };
        if (136..1900).contains(&year) {
            self.state |= ios::FAIL;
        }
    }
    /// Jahr. Höchstens zwei Stellen meinen 1969 bis 2068.
    #[cfg(not(old))]
    unsafe fn year(&mut self, parts: &mut Parts) {
        let (mut year, before) = (0, core::mem::take(&mut self.state));
        let digits = self.number(0, 9999, &mut year);
        if self.state & ios::FAIL == 0 {
            parts.year = if digits <= 2 { since_1900(year) } else { year - 1900 };
        }
        self.state |= before;
    }
    unsafe fn at_digit(&mut self) -> bool {
        self.peek_narrow().is_some_and(|c| c.is_ascii_digit())
    }
    /// Einer aus der Liste `:kurz:lang:kurz:lang…`
    unsafe fn name(&mut self, names: *const K::Char, value: &mut i32, each: bool) {
        let list = base::text::slice(names);
        let names: Vec<Vec<K::Char>> = list.split(|&c| c == K::ascii(b':')).skip(1).map(<[_]>::to_vec).collect();
        let facet = self.facet;
        // Große und kleine Buchstaben waren bis 2013 verschieden.
        match match_name::<K>(self.first, self.last, &names, |c| if cfg!(old) { c } else { ctype::lower::<K>(facet, c) }) {
            Some(found) => *value = found as i32 / if each { 1 } else { 2 },
            None => self.state |= ios::FAIL,
        }
    }
    unsafe fn finish(self, result: *mut InIter<K>, state: *mut i32) -> *mut InIter<K> {
        *state |= self.state | if self.first.peek(self.last).is_none() { ios::EOF } else { 0 };
        result.write(*self.first);
        result
    }
}
/// Aus einer zweistelligen Jahreszahl wird 1969 bis 2068. Gezählt wird ab 1900.
fn since_1900(year: i32) -> i32 {
    if year < 69 { year + 100 } else { year }
}

//= ?_Getint@{tg}AEBAHAEAV{in}0HHAEAHAEBV?$ctype@~@2@@Z
pub unsafe extern "system" fn read_number<K: Kind>(_this: *const u8, first: *mut InIter<K>, last: *mut InIter<K>, low: i32, high: i32,
    value: *mut i32, facet: *const u8) -> i32 {
    let mut reader = Reader { first: &mut *first, last: &mut *last, facet, state: 0 };
    reader.number(low, high, &mut *value);
    reader.state
}
//= 2010: ?_Getint@{tg}AEBAHAEAV{in}0HHAEAH@Z
#[cfg(v2010)]
pub unsafe extern "system" fn read_number_usual<K: Kind>(this: *const u8, first: *mut InIter<K>, last: *mut InIter<K>, low: i32,
    high: i32, value: *mut i32) -> i32 {
    read_number(this, first, last, low, high, value, ctype::facet_of::<K>(&*locale::classic()))
}
//= ?do_date_order@{tg}MEBA?AW4dateorder@time_base@2@XZ
pub unsafe extern "system" fn do_date_order<K: Kind>(this: *const Getter<K>) -> i32 {
    (*this).order
}
//= ?date_order@{tg}QEBA?AW4dateorder@time_base@2@XZ
pub unsafe extern "system" fn date_order(this: *const u8) -> i32 {
    facet::method::<this_call!(fn(*const u8) -> i32)>(this, DATE_ORDER_SLOT)(this)
}
//= ?do_get_time@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z
pub unsafe extern "system" fn do_get_time<K: Kind>(this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    read_format::<K>(this, result, *first, *last, ios, state, parts, c"%H : %M : %S".as_ptr().cast())
}
//= ?do_get_date@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z
pub unsafe extern "system" fn do_get_date<K: Kind>(this: *const Getter<K>, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let mut reader = Reader::new(first, last, ios);
    let parts = &mut *parts;
    let mut order = date_order(this.cast());
    // Steht vorn ein Monatsname, folgen Tag und Jahr.
    if order == 0 || reader.peek().is_some() && !reader.at_digit() {
        order = MONTH_FIRST;
    }
    let steps = match order {
        DAY_FIRST => [DATE, MONTH, YEAR],
        YEAR_FIRST => [YEAR, MONTH, DATE],
        YEAR_DAY_FIRST => [YEAR, DATE, MONTH],
        _ => [MONTH, DATE, YEAR],
    };
    for (i, step) in steps.into_iter().enumerate() {
        if i > 0 {
            reader.skip_space();
            reader.separator(b":,/");
            reader.skip_space();
        }
        // Wie bei Windows geht es nach einem Fehler weiter, ein Teil des Datums kann also gelesen sein.
        match step {
            _ if i == 2 && reader.peek().is_none() => reader.state |= ios::FAIL,
            MONTH if !reader.at_digit() => reader.name((*this).months, &mut parts.month, false),
            _ if !reader.at_digit() => reader.state |= ios::FAIL,
            DATE => {
                reader.number(1, 31, &mut parts.day);
            }
            MONTH => {
                reader.number(1, 12, &mut parts.month);
                parts.month = parts.month.wrapping_sub(1);
            }
            _ => reader.year(parts),
        }
    }
    reader.finish(result, state)
}
//= ?do_get_weekday@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z
pub unsafe extern "system" fn do_get_weekday<K: Kind>(this: *const Getter<K>, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let mut reader = Reader::new(first, last, ios);
    reader.name((*this).days, &mut (*parts).weekday, false);
    *state |= reader.state;
    result.write(*first);
    result
}
//= ?do_get_monthname@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z
pub unsafe extern "system" fn do_get_month<K: Kind>(this: *const Getter<K>, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let mut reader = Reader::new(first, last, ios);
    reader.name((*this).months, &mut (*parts).month, false);
    *state |= reader.state;
    result.write(*first);
    result
}
//= ?do_get_year@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z
pub unsafe extern "system" fn do_get_year<K: Kind>(_this: *const Getter<K>, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let mut reader = Reader::new(first, last, ios);
    reader.year(&mut *parts);
    reader.finish(result, state)
}
//= ?do_get@{tg}MEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@DD@Z
pub unsafe extern "system" fn do_get<K: Kind>(this: *const Getter<K>, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts, kind: u8, _change: u8) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let whole = match kind {
        // Hier fehlte bis 2013 das Prozentzeichen, die Sekunden liest es also nicht.
        b'T' | b'X' if cfg!(old) => c"%H : %M : S",
        b'c' => c"%b %d %H : %M : %S %Y",
        b'D' => c"%m / %d / %y",
        b'r' => c"%I : %M : %S %p",
        b'R' => c"%H : %M",
        b'T' | b'X' => c"%H : %M : %S",
        b'x' => c"%d / %m / %y",
        b'n' | b't' => c" ",
        _ => c"",
    };
    if !whole.is_empty() {
        return read_format::<K>(this.cast(), result, *first, *last, ios, state, parts, whole.as_ptr().cast());
    }
    let target = result;
    match kind {
        b'a' | b'A' | b'b' | b'B' | b'h' => {
            let slot = if matches!(kind, b'a' | b'A') { WEEKDAY } else { MONTH };
            let from = *first;
            forward::<K>(slot, this.cast(), first, from, *last, ios, state, parts);
            return Reader::new(first, last, ios).finish(result, state);
        }
        _ => {}
    }
    let mut reader = Reader::new(first, last, ios);
    let parts = &mut *parts;
    let mut value = 0;
    let good = |reader: &Reader<K>| reader.state & ios::FAIL == 0;
    match kind {
        b'C' => {
            reader.number(0, 99, &mut value);
            if good(&reader) {
                parts.year = value * 100 - 1900;
            }
        }
        b'e' if cfg!(old) => reader.state |= ios::FAIL,
        b'd' | b'e' => {
            reader.number(1, 31, &mut parts.day);
        }
        b'H' => {
            reader.number(0, 23, &mut parts.hour);
        }
        b'I' if cfg!(old) => {
            reader.number(0, 11, &mut parts.hour);
        }
        b'I' => {
            reader.number(1, 12, &mut value);
            if good(&reader) {
                parts.hour = value % 12;
            }
        }
        // Ab 1, obwohl `tm_yday` ab 0 zählt. So macht es auch Windows.
        b'j' => {
            reader.number(1, 366, &mut parts.yearday);
        }
        b'm' => {
            reader.number(1, 12, &mut value);
            if good(&reader) {
                parts.month = value - 1;
            }
        }
        b'M' => {
            reader.number(0, 59, &mut parts.minute);
        }
        b'p' => {
            // Bis 2013 zählte jede Schreibweise einzeln: `AM` 0, `am` 12, `PM` 24 und `pm` 36 Stunden.
            #[cfg(not(v2010))]
            let halves = (*this).halves;
            #[cfg(v2010)]
            let halves = widen::<K>(HALVES);
            reader.name(halves, &mut value, cfg!(old));
            #[cfg(v2010)]
            free(halves.cast());
            if good(&reader) {
                parts.hour += value * 12;
            }
        }
        b'S' => {
            reader.number(0, if cfg!(old) { 59 } else { 60 }, &mut parts.second);
        }
        b'U' | b'W' => {
            reader.number(0, 53, &mut parts.yearday);
        }
        b'w' => {
            reader.number(0, 6, &mut parts.weekday);
        }
        b'y' => {
            reader.number(0, 99, &mut value);
            if good(&reader) {
                parts.year = since_1900(value);
            }
        }
        #[cfg(old)]
        b'Y' => reader.year(parts),
        #[cfg(not(old))]
        b'Y' => {
            reader.number(0, 9999, &mut value);
            if good(&reader) {
                parts.year = value - 1900;
            }
        }
        _ => reader.state |= ios::FAIL,
    }
    reader.finish(target, state)
}
/// Liest nach einer Vorlage. Ein Leerzeichen darin steht für beliebig viele, auch für keines.
//= ?_Getfmt@{tg}IEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@PEBD@Z
pub unsafe extern "system" fn read_format<K: Kind>(this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts, format: *const u8) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    let format: Vec<K::Char> = base::text::slice(format).iter().map(|&c| K::ascii(c)).collect();
    follow(this, first, last, ios, state, parts, &format);
    Reader::new(first, last, ios).finish(result, state)
}
//= [DG] ?get@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@PEB~4@Z
//= [W] ?get@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@PEB~4@Z
pub unsafe extern "system" fn get_format<K: Kind>(this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts, format: *const K::Char, end: *const K::Char) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    *state = 0;
    follow(this, first, last, ios, state, parts, between::<K>(format, end));
    result.write(*first);
    result
}
unsafe fn follow<K: Kind>(this: *const u8, first: *mut InIter<K>, last: *mut InIter<K>, ios: *mut IosBase,
    state: *mut i32, parts: *mut Parts, format: &[K::Char]) {
    let mut reader = Reader::new(first, last, ios);
    let facet = reader.facet;
    let mut at = 0;
    while at < format.len() && *state & ios::FAIL == 0 {
        if reader.peek().is_none() {
            *state |= ios::EOF | ios::FAIL;
            break;
        }
        let c = format[at];
        at += 1;
        if ctype::is_space::<K>(facet, c) {
            reader.skip_space();
        } else if ctype::narrow_one::<K>(facet, c, 0) != b'%' {
            match reader.peek() {
                Some(next) if ctype::lower::<K>(facet, next) == ctype::lower::<K>(facet, c) => reader.first.next(),
                _ => *state |= ios::FAIL,
            }
        } else {
            let narrow = |at: usize| format.get(at).map(|&c| ctype::narrow_one::<K>(facet, c, 0));
            let mut change = 0;
            if let Some(found @ (b'E' | b'O' | b'Q' | b'#')) = narrow(at) {
                (change, at) = (found, at + 1);
            }
            let Some(kind) = narrow(at) else {
                *state |= ios::FAIL;
                break;
            };
            at += 1;
            let from = *reader.first;
            type F<K> = this_call!(fn(*const u8, *mut InIter<K>, InIter<K>, InIter<K>, *mut IosBase, *mut i32,
                *mut Parts, u8, u8) -> *mut InIter<K>);
            let end = *reader.last;
            facet::method::<F<K>>(this, ONE)(this, reader.first, from, end, ios, state, parts, kind, change);
        }
    }
}
//= ?get@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@DD@Z
pub unsafe extern "system" fn get_one<K: Kind>(this: *const u8, result: *mut InIter<K>, mut first: InIter<K>, mut last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts, kind: u8, change: u8) -> *mut InIter<K> {
    let (first, last) = (&raw mut first, &raw mut last);
    type F<K> = this_call!(fn(*const u8, *mut InIter<K>, InIter<K>, InIter<K>, *mut IosBase, *mut i32, *mut Parts,
        u8, u8) -> *mut InIter<K>);
    *state = 0;
    facet::method::<F<K>>(this, ONE)(this, result, *first, *last, ios, state, parts, kind, change)
}
unsafe fn forward<K: Kind>(slot: usize, this: *const u8, result: *mut InIter<K>, first: InIter<K>, last: InIter<K>,
    ios: *mut IosBase, state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
    type F<K> = this_call!(fn(*const u8, *mut InIter<K>, InIter<K>, InIter<K>, *mut IosBase, *mut i32, *mut Parts)
        -> *mut InIter<K>);
    facet::method::<F<K>>(this, slot)(this, result, first, last, ios, state, parts)
}
macro_rules! getters {
    ($($name:ident $slot:ident)*) => { $(
        pub unsafe extern "system" fn $name<K: Kind>(this: *const u8, result: *mut InIter<K>, first: InIter<K>, last: InIter<K>, ios: *mut IosBase,
            state: *mut i32, parts: *mut Parts) -> *mut InIter<K> {
            forward::<K>($slot, this, result, first, last, ios, state, parts)
        }
    )* };
}
getters! {
    get_time TIME
    get_date DATE
    get_weekday WEEKDAY
    get_month MONTH
    get_year YEAR
}
//= ?get_time@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z => times::get_time::<{K}>
//= ?get_date@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z => times::get_date::<{K}>
//= ?get_weekday@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z => times::get_weekday::<{K}>
//= ?get_monthname@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z => times::get_month::<{K}>
//= ?get_year@{tg}QEBA?AV{in}V32@0AEAVios_base@2@AEAHPEAUtm@@@Z => times::get_year::<{K}>
