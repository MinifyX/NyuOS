// SPDX-License-Identifier: GPL-2.0-or-later
//! `ctype`: Arten von Zeichen, Groß und Klein, Umwandeln zwischen `char` und `wchar_t`. In der Region „C“ gelten nur
//! die Zeichen von ASCII als Buchstaben, und breite Zeichen über 255 haben keine schmale Form.
use crate::{facet::Facet, locale::{Info, Locale}, *};

/// `_Ctypevec`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Table {
    #[cfg(v2010)]
    region: u32,
    page: u32,
    kinds: *const u16,
    /// Wem die Tabelle gehört: 1 `malloc`, -1 `new[]`, 0 niemandem
    owned: i32,
    #[cfg(not(v2010))]
    name: *mut u16,
}
/// `_Cvtvec`. Bis 2010 nur die Nummern von Region und Codeseite.
#[cfg(v2010)]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Conversion(u32, u32);
#[cfg(not(v2010))]
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Conversion {
    page: u32,
    longest: u32,
    plain: i32,
    lead: [u8; 32],
}
#[repr(C)]
pub struct Ctype {
    base: Facet,
    table: Table,
    /// Nur bei breiten Zeichen
    conversion: Conversion,
}

const UPPER: u16 = 1;
const LOWER: u16 = 2;
const DIGIT: u16 = 4;
const SPACE: u16 = 8;
const PUNCT: u16 = 0x10;
const CONTROL: u16 = 0x20;
const BLANK: u16 = 0x40;
const HEX: u16 = 0x80;
const LETTER: u16 = 0x100;
static KINDS: [u16; 256] = {
    let mut kinds = [0; 256];
    let mut c = 0;
    while c < 128 {
        kinds[c] = match c as u8 {
            b'\t'..=b'\r' => CONTROL | SPACE,
            0..=31 | 127 => CONTROL,
            b' ' => SPACE | BLANK,
            b'0'..=b'9' => DIGIT | HEX,
            b'A'..=b'F' => UPPER | HEX | LETTER,
            b'G'..=b'Z' => UPPER | LETTER,
            b'a'..=b'f' => LOWER | HEX | LETTER,
            b'g'..=b'z' => LOWER | LETTER,
            _ => PUNCT,
        };
        c += 1;
    }
    kinds
};
const PLAIN: Table = Table {
    #[cfg(v2010)]
    region: 0,
    page: 0,
    kinds: &raw const KINDS as *const u16,
    owned: 0,
    #[cfg(not(v2010))]
    name: null_mut(),
};
#[cfg(v2010)]
pub const CONVERSION: Conversion = Conversion(0, 0);
#[cfg(not(v2010))]
const CONVERSION: Conversion = Conversion { page: 0, longest: 1, plain: 1, lead: [0; 32] };

#[bridge::export]
pub unsafe extern "C" fn _Getctype(result: *mut Table) -> *mut Table {
    result.write(PLAIN);
    result
}
/// So klein passte es noch in ein Register.
#[cfg(v2010)]
#[bridge::export]
pub extern "C" fn _Getcvt() -> Conversion {
    CONVERSION
}
#[cfg(not(v2010))]
#[bridge::export]
pub unsafe extern "C" fn _Getcvt(result: *mut Conversion) -> *mut Conversion {
    get_conversion(result)
}
pub unsafe fn get_conversion(result: *mut Conversion) -> *mut Conversion {
    result.write(CONVERSION);
    result
}

/// Art eines breiten Zeichens
#[bridge::export]
pub unsafe extern "C" fn _Getwctype(c: u16, _table: *const Table) -> i16 {
    let mut kind = 0;
    GetStringTypeW(1, &c, 1, &mut kind);
    kind as i16
}
#[bridge::export]
pub unsafe extern "C" fn _Getwctypes(first: *const u16, last: *const u16, mut target: *mut i16, table: *const Table) -> *const u16 {
    let mut at = first;
    while at != last {
        target.write(_Getwctype(*at, table));
        (at, target) = (at.add(1), target.add(1));
    }
    last
}
#[bridge::export]
pub extern "C" fn _Tolower(c: i32, _table: *const Table) -> i32 {
    if (b'A' as i32..=b'Z' as i32).contains(&c) { c + 32 } else { c }
}
#[bridge::export]
pub extern "C" fn _Toupper(c: i32, _table: *const Table) -> i32 {
    if (b'a' as i32..=b'z' as i32).contains(&c) { c - 32 } else { c }
}
#[bridge::export]
pub extern "C" fn _Towlower(c: u16, table: *const Table) -> u16 {
    _Tolower(c.into(), table) as u16
}
#[bridge::export]
pub extern "C" fn _Towupper(c: u16, table: *const Table) -> u16 {
    _Toupper(c.into(), table) as u16
}
/// Ein Zeichen aus einem Text lesen. Liefert, wie viele Bytes es hatte.
#[bridge::export]
pub unsafe extern "C" fn _Mbrtowc(target: *mut u16, text: *const u8, count: usize, _state: *mut nt::Full, _table: *const Conversion) -> i32 {
    if text.is_null() || count == 0 {
        return 0;
    }
    if !target.is_null() {
        target.write((*text).into());
    }
    i32::from(*text != 0)
}
/// Ein Zeichen als Text schreiben. Liefert die Anzahl der Bytes oder -1.
#[bridge::export]
pub unsafe extern "C" fn _Wcrtomb(target: *mut u8, c: u16, _state: *mut nt::Full, _table: *const Conversion) -> i32 {
    match u8::try_from(c) {
        Ok(c) => {
            target.write(c);
            1
        }
        Err(_) => {
            _errno().write(42); // EILSEQ
            -1
        }
    }
}

// ---- Anlegen und Aufräumen ----

unsafe fn create(this: *mut Ctype, table: usize, users: usize, wide: bool) -> *mut Ctype {
    (&raw mut (*this).base).write(Facet::new(table, users as u32));
    (&raw mut (*this).table).write(PLAIN);
    if wide {
        (&raw mut (*this).conversion).write(CONVERSION);
    }
    this
}
unsafe fn table_of<K: Kind>() -> usize {
    if K::INDEX == 0 { place::vt_ctype_char() } else { place::vt_ctype_wide::<K>() }
}
pub unsafe fn make<K: Kind>() -> *mut Facet {
    create(allocate(size_of::<Ctype>()).cast(), table_of::<K>(), 0, K::INDEX != 0).cast()
}
//= ??0?$ctype@~@std@@QEAA@AEBV_Locinfo@1@_K@Z
pub unsafe extern "system" fn new_info<K: Kind>(this: *mut Ctype, _info: *const Info, users: usize) -> *mut Ctype {
    create(this, table_of::<K>(), users, K::INDEX != 0)
}
//= [WG] ??0?$ctype@~@std@@QEAA@_K@Z
pub unsafe extern "system" fn new_users<K: Kind>(this: *mut Ctype, users: usize) -> *mut Ctype {
    create(this, table_of::<K>(), users, true)
}
//= ??0?$ctype@D@std@@QEAA@PEBF_N_K@Z
pub unsafe extern "system" fn new_table(this: *mut Ctype, kinds: *const u16, owned: bool, users: usize) -> *mut Ctype {
    create(this, place::vt_ctype_char(), users, false);
    if !kinds.is_null() {
        ((*this).table.kinds, (*this).table.owned) = (kinds, if owned { -1 } else { 0 });
    }
    this
}
//= ??_F?$ctype@~@std@@QEAAXXZ
pub unsafe extern "system" fn new_usual<K: Kind>(this: *mut Ctype) {
    create(this, table_of::<K>(), 0, K::INDEX != 0);
}
//= ?_Init@?$ctype@~@std@@IEAAXAEBV_Locinfo@2@@Z
pub unsafe extern "system" fn init<K: Kind>(this: *mut Ctype, _info: *const Info) {
    (&raw mut (*this).table).write(PLAIN);
    if K::INDEX != 0 {
        (&raw mut (*this).conversion).write(CONVERSION);
    }
}
//= ??1?$ctype@~@std@@MEAA@XZ
pub unsafe extern "system" fn drop<K: Kind>(this: *mut Ctype) {
    tidy(this);
}
//= ?_Tidy@?$ctype@D@std@@IEAAXXZ
pub unsafe extern "system" fn tidy(this: *mut Ctype) {
    if (*this).table.owned != 0 {
        free((*this).table.kinds.cast_mut().cast());
    }
    (*this).table.owned = 0;
    #[cfg(not(v2010))]
    free(core::mem::replace(&mut (*this).table.name, null_mut()).cast());
}
pub unsafe extern "system" fn delete_narrow(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Facet>() + size_of::<Table>(), flags, |this| tidy(this.cast()))
}
pub unsafe extern "system" fn delete_wide(this: *mut u8, flags: u32) -> *mut u8 {
    delete_object(this, 0, size_of::<Ctype>(), flags, |this| tidy(this.cast()))
}
//= ?_Getcat@?$ctype@~@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z
pub unsafe extern "C" fn category<K: Kind>(result: *mut *mut Facet, _locale: *const Locale) -> usize {
    facet::give(result, make::<K>, 2)
}
//= ?table@?$ctype@D@std@@QEBAPEBFXZ
pub unsafe extern "system" fn kinds(this: *const Ctype) -> *const u16 {
    (*this).table.kinds
}
//= ?classic_table@?$ctype@D@std@@SAPEBFXZ
pub extern "C" fn classic_kinds() -> *const u16 {
    PLAIN.kinds
}

// ---- Was die Ströme brauchen. Es läuft über die Tabelle, ein Programm kann die Facette ersetzt haben. ----

pub unsafe fn facet_of<K: Kind>(locale: &Locale) -> *const u8 {
    locale.facet(place::id_ctype::<K>(), make::<K>)
}
/// Erste Stellen der Tabelle: schmal ab 3 `tolower`, breit davor noch `is` und `scan`
const fn slot<K: Kind>(narrow: usize) -> usize {
    if K::INDEX == 0 { narrow } else { narrow + 4 }
}
pub unsafe fn widen_one<K: Kind>(facet: *const u8, c: u8) -> K::Char {
    facet::method::<this_call!(fn(*const u8, u8) -> K::Char)>(facet, slot::<K>(8))(facet, c)
}
pub unsafe fn widen_with<K: Kind>(locale: &Locale, c: u8) -> K::Char {
    widen_one::<K>(facet_of::<K>(locale), c)
}
pub unsafe fn narrow_one<K: Kind>(facet: *const u8, c: K::Char, default: u8) -> u8 {
    facet::method::<this_call!(fn(*const u8, K::Char, u8) -> u8)>(facet, slot::<K>(10))(facet, c, default)
}
pub unsafe fn narrow_with<K: Kind>(locale: &Locale, c: K::Char, default: u8) -> u8 {
    narrow_one::<K>(facet_of::<K>(locale), c, default)
}
unsafe fn has_kind<K: Kind>(facet: *const u8, kind: u16, c: K::Char) -> bool {
    match K::INDEX {
        0 => *(*facet.cast::<Ctype>()).table.kinds.add(K::code(c) as usize) & kind != 0,
        _ => facet::method::<this_call!(fn(*const u8, u16, K::Char) -> bool)>(facet, 4)(facet, kind, c),
    }
}
pub unsafe fn is_space<K: Kind>(facet: *const u8, c: K::Char) -> bool {
    has_kind::<K>(facet, SPACE | BLANK, c)
}
pub unsafe fn lower<K: Kind>(facet: *const u8, c: K::Char) -> K::Char {
    facet::method::<this_call!(fn(*const u8, K::Char) -> K::Char)>(facet, slot::<K>(4))(facet, c)
}

// ---- Arten ----

//= ?is@?$ctype@~@std@@QEBA_NF~@Z
pub unsafe extern "system" fn is<K: Kind>(this: *const u8, kind: u16, c: K::Char) -> bool {
    has_kind::<K>(this, kind, c)
}
//= [WG] ?do_is@?$ctype@~@std@@MEBA_NF~@Z
pub unsafe extern "system" fn do_is<K: Kind>(this: *const Ctype, kind: u16, c: K::Char) -> bool {
    _Getwctype(K::code(c) as u16, &(*this).table) as u16 & kind != 0
}
//= [D] ?is@?$ctype@~@std@@QEBAPEB~PEB~0PEAF@Z
pub unsafe extern "system" fn is_all_narrow<K: Kind>(this: *const Ctype, mut first: *const K::Char, last: *const K::Char, mut target: *mut u16) -> *const K::Char {
    while first != last {
        target.write(*(*this).table.kinds.add(K::code(*first) as usize));
        (first, target) = (first.add(1), target.add(1));
    }
    last
}
pub type IsAll<K> = this_call!(fn(*const u8, *const <K as Kind>::Char, *const <K as Kind>::Char, *mut u16) -> *const <K as Kind>::Char);
//= [WG] ?is@?$ctype@~@std@@QEBAPEB~PEB~0PEAF@Z
pub unsafe extern "system" fn is_all<K: Kind>(this: *const u8, first: *const K::Char, last: *const K::Char, target: *mut u16) -> *const K::Char {
    facet::method::<IsAll<K>>(this, 3)(this, first, last, target)
}
//= [WG] ?do_is@?$ctype@~@std@@MEBAPEB~PEB~0PEAF@Z
pub unsafe extern "system" fn do_is_all<K: Kind>(this: *const Ctype, first: *const K::Char, last: *const K::Char, target: *mut u16) -> *const K::Char {
    _Getwctypes(first.cast(), last.cast(), target.cast(), &(*this).table).cast()
}
/// Das erste Zeichen, das `kind` hat oder, mit `wanted` falsch, nicht hat
unsafe fn scan<K: Kind>(this: *const u8, kind: u16, mut first: *const K::Char, last: *const K::Char, wanted: bool) -> *const K::Char {
    while first != last && has_kind::<K>(this, kind, *first) != wanted {
        first = first.add(1);
    }
    first
}
pub type Scan<K> = this_call!(fn(*const u8, u16, *const <K as Kind>::Char, *const <K as Kind>::Char) -> *const <K as Kind>::Char);
//= ?scan_is@?$ctype@~@std@@QEBAPEB~FPEB~0@Z
pub unsafe extern "system" fn scan_is<K: Kind>(this: *const u8, kind: u16, first: *const K::Char, last: *const K::Char) -> *const K::Char {
    match K::INDEX {
        0 => scan::<K>(this, kind, first, last, true),
        _ => facet::method::<Scan<K>>(this, 5)(this, kind, first, last),
    }
}
//= ?scan_not@?$ctype@~@std@@QEBAPEB~FPEB~0@Z
pub unsafe extern "system" fn scan_not<K: Kind>(this: *const u8, kind: u16, first: *const K::Char, last: *const K::Char) -> *const K::Char {
    match K::INDEX {
        0 => scan::<K>(this, kind, first, last, false),
        _ => facet::method::<Scan<K>>(this, 6)(this, kind, first, last),
    }
}
//= [WG] ?do_scan_is@?$ctype@~@std@@MEBAPEB~FPEB~0@Z
pub unsafe extern "system" fn do_scan_is<K: Kind>(this: *const u8, kind: u16, first: *const K::Char, last: *const K::Char) -> *const K::Char {
    scan::<K>(this, kind, first, last, true)
}
//= [WG] ?do_scan_not@?$ctype@~@std@@MEBAPEB~FPEB~0@Z
pub unsafe extern "system" fn do_scan_not<K: Kind>(this: *const u8, kind: u16, first: *const K::Char, last: *const K::Char) -> *const K::Char {
    scan::<K>(this, kind, first, last, false)
}

// ---- Groß und klein ----

fn change<K: Kind>(c: K::Char, upper: bool) -> K::Char {
    match u8::try_from(K::code(c)) {
        Ok(c) if c.is_ascii() => K::ascii(if upper { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }),
        _ => c,
    }
}
pub type Change<K> = this_call!(fn(*const u8, <K as Kind>::Char) -> <K as Kind>::Char);
pub type ChangeAll<K> = this_call!(fn(*const u8, *mut <K as Kind>::Char, *const <K as Kind>::Char) -> *const <K as Kind>::Char);
unsafe fn change_all<K: Kind>(mut first: *mut K::Char, last: *const K::Char, upper: bool) -> *const K::Char {
    while first.cast_const() != last {
        first.write(change::<K>(*first, upper));
        first = first.add(1);
    }
    last
}
//= ?tolower@?$ctype@~@std@@QEBA~~@Z
pub unsafe extern "system" fn tolower<K: Kind>(this: *const u8, c: K::Char) -> K::Char {
    lower::<K>(this, c)
}
//= ?tolower@?$ctype@~@std@@QEBAPEB~PEA~PEB~@Z
pub unsafe extern "system" fn tolower_all<K: Kind>(this: *const u8, first: *mut K::Char, last: *const K::Char) -> *const K::Char {
    facet::method::<ChangeAll<K>>(this, slot::<K>(3))(this, first, last)
}
//= ?toupper@?$ctype@~@std@@QEBA~~@Z
pub unsafe extern "system" fn toupper<K: Kind>(this: *const u8, c: K::Char) -> K::Char {
    facet::method::<Change<K>>(this, slot::<K>(6))(this, c)
}
//= ?toupper@?$ctype@~@std@@QEBAPEB~PEA~PEB~@Z
pub unsafe extern "system" fn toupper_all<K: Kind>(this: *const u8, first: *mut K::Char, last: *const K::Char) -> *const K::Char {
    facet::method::<ChangeAll<K>>(this, slot::<K>(5))(this, first, last)
}
//= ?do_tolower@?$ctype@~@std@@MEBA~~@Z
pub unsafe extern "system" fn do_tolower<K: Kind>(_this: *const u8, c: K::Char) -> K::Char {
    change::<K>(c, false)
}
//= ?do_tolower@?$ctype@~@std@@MEBAPEB~PEA~PEB~@Z
pub unsafe extern "system" fn do_tolower_all<K: Kind>(_this: *const u8, first: *mut K::Char, last: *const K::Char) -> *const K::Char {
    change_all::<K>(first, last, false)
}
//= ?do_toupper@?$ctype@~@std@@MEBA~~@Z
pub unsafe extern "system" fn do_toupper<K: Kind>(_this: *const u8, c: K::Char) -> K::Char {
    change::<K>(c, true)
}
//= ?do_toupper@?$ctype@~@std@@MEBAPEB~PEA~PEB~@Z
pub unsafe extern "system" fn do_toupper_all<K: Kind>(_this: *const u8, first: *mut K::Char, last: *const K::Char) -> *const K::Char {
    change_all::<K>(first, last, true)
}

// ---- Schmal und breit ----

//= ?widen@?$ctype@~@std@@QEBA~D@Z
pub unsafe extern "system" fn widen<K: Kind>(this: *const u8, c: u8) -> K::Char {
    widen_one::<K>(this, c)
}
pub type WidenAll<K> = this_call!(fn(*const u8, *const u8, *const u8, *mut <K as Kind>::Char) -> *const u8);
//= ?widen@?$ctype@~@std@@QEBAPEBDPEBD0PEA~@Z
pub unsafe extern "system" fn widen_all<K: Kind>(this: *const u8, first: *const u8, last: *const u8, target: *mut K::Char) -> *const u8 {
    facet::method::<WidenAll<K>>(this, slot::<K>(7))(this, first, last, target)
}
//= ?do_widen@?$ctype@~@std@@MEBA~D@Z
pub unsafe extern "system" fn do_widen<K: Kind>(_this: *const u8, c: u8) -> K::Char {
    K::ascii(c)
}
//= [WG] ?_Dowiden@?$ctype@~@std@@IEBA~D@Z
pub unsafe extern "system" fn plain_widen<K: Kind>(_this: *const u8, c: u8) -> K::Char {
    K::ascii(c)
}
//= ?do_widen@?$ctype@~@std@@MEBAPEBDPEBD0PEA~@Z
pub unsafe extern "system" fn do_widen_all<K: Kind>(_this: *const u8, mut first: *const u8, last: *const u8, mut target: *mut K::Char) -> *const u8 {
    while first != last {
        target.write(K::ascii(*first));
        (first, target) = (first.add(1), target.add(1));
    }
    last
}
//= ?narrow@?$ctype@~@std@@QEBAD~D@Z
pub unsafe extern "system" fn narrow<K: Kind>(this: *const u8, c: K::Char, default: u8) -> u8 {
    narrow_one::<K>(this, c, default)
}
pub type NarrowAll<K> = this_call!(fn(*const u8, *const <K as Kind>::Char, *const <K as Kind>::Char, u8, *mut u8) -> *const <K as Kind>::Char);
//= ?narrow@?$ctype@~@std@@QEBAPEB~PEB~0DPEAD@Z
pub unsafe extern "system" fn narrow_all<K: Kind>(this: *const u8, first: *const K::Char, last: *const K::Char, default: u8, target: *mut u8) -> *const K::Char {
    facet::method::<NarrowAll<K>>(this, slot::<K>(9))(this, first, last, default, target)
}
//= ?do_narrow@?$ctype@~@std@@MEBAD~D@Z
pub unsafe extern "system" fn do_narrow<K: Kind>(_this: *const u8, c: K::Char, default: u8) -> u8 {
    u8::try_from(K::code(c)).unwrap_or(default)
}
//= [WG] ?_Donarrow@?$ctype@~@std@@IEBAD~D@Z
pub unsafe extern "system" fn plain_narrow<K: Kind>(_this: *const u8, c: K::Char, default: u8) -> u8 {
    u8::try_from(K::code(c)).unwrap_or(default)
}
//= ?do_narrow@?$ctype@~@std@@MEBAPEB~PEB~0DPEAD@Z
pub unsafe extern "system" fn do_narrow_all<K: Kind>(this: *const u8, mut first: *const K::Char, last: *const K::Char, default: u8, mut target: *mut u8) -> *const K::Char {
    while first != last {
        target.write(do_narrow::<K>(this, *first, default));
        (first, target) = (first.add(1), target.add(1));
    }
    last
}
