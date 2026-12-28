// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte mit mehreren Byte je Zeichen (`_mbs…`). Gemeint sind damit die alten ostasiatischen Zeichensätze, die es hier
//! nicht gibt: Jedes Byte ist ein Zeichen, wie unter Windows in Westeuropa. Das meiste sind deshalb nur weitere Namen,
//! siehe `aliases.txt`.
use crate::*;
use base::text;
use core::ptr::null;

macro_rules! never {
    ($($name:ident)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name(_c: u32) -> i32 {
            0
        }
    )* };
}
never! { _ismbbkana _ismbbtrail _ismbclegal _ismbcsymbol _ismbchira _ismbckata _ismbcl0 _ismbcl1 _ismbcl2 isleadbyte }
macro_rules! unchanged {
    ($($name:ident)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name(c: u32) -> u32 {
            c
        }
    )* };
}
unchanged! { _mbbtombc _mbctombb _mbcjistojms _mbcjmstojis _mbctohira _mbctokata }
/// Ob die Stelle mitten in einem Zeichen liegt
#[bridge::export]
pub extern "C" fn _ismbslead(_text: *const u8, _at: *const u8) -> i32 {
    0
}
#[bridge::export]
pub extern "C" fn _ismbstrail(_text: *const u8, _at: *const u8) -> i32 {
    0
}
/// 0 = ganzes Zeichen, -1 = ungültig
#[bridge::export]
pub extern "C" fn _mbbtype(c: u8, _before: i32) -> i32 {
    if chars::isprint(c.into()) != 0 { 0 } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn _mbsbtype(text: *const u8, at: usize) -> i32 {
    _mbbtype(text.add(at).read(), 0)
}
#[bridge::export]
pub unsafe extern "C" fn _mbclen(_text: *const u8) -> usize {
    1
}
#[bridge::export]
pub unsafe extern "C" fn _mbccpy(to: *mut u8, from: *const u8) {
    to.write(from.read());
}
#[bridge::export]
pub unsafe extern "C" fn _mbccpy_s(to: *mut u8, room: usize, copied: *mut i32, from: *const u8) -> i32 {
    if !copied.is_null() {
        copied.write(0);
    }
    if to.is_null() || room == 0 || from.is_null() {
        if !to.is_null() && room > 0 {
            to.write(0);
        }
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    to.write(from.read());
    if !copied.is_null() {
        copied.write(1);
    }
    0
}
#[bridge::export]
pub unsafe extern "C" fn _mbsinc(text: *const u8) -> *const u8 {
    text.add(1)
}
#[bridge::export]
pub unsafe extern "C" fn _mbsdec(start: *const u8, at: *const u8) -> *const u8 {
    if at <= start { null() } else { at.sub(1) }
}
#[bridge::export]
pub unsafe extern "C" fn _mbsninc(text: *const u8, count: usize) -> *const u8 {
    if text.is_null() { null() } else { text.add(string::strnlen(text, count)) }
}
#[bridge::export]
pub unsafe extern "C" fn _mbsnextc(text: *const u8) -> u32 {
    text.read().into()
}
#[bridge::export]
pub unsafe extern "C" fn _mbsspnp(text: *const u8, set: *const u8) -> *const u8 {
    let (all, set) = (text::slice(text), text::slice(set));
    all.iter().position(|c| !set.contains(c)).map_or(null(), |at| text.add(at))
}

/// Merkmale der Zeichen, eines weiter hinten: Stelle 0 gehört zu -1, dem Dateiende.
const fn kinds(wide: bool) -> [u16; 257] {
    let mut table = [0; 257];
    let mut c = 0;
    while c < 128 {
        let byte = c as u8;
        table[c + 1] = match byte {
            b'0'..=b'9' => 0x84,
            b'A'..=b'F' => 0x181,
            b'A'..=b'Z' => 0x101,
            b'a'..=b'f' => 0x182,
            b'a'..=b'z' => 0x102,
            b' ' => 0x48,
            9..=13 => 0x28,
            0..32 | 127 => 0x20,
            _ => 0x10,
        };
        // „Buchstabe“ allein kennt nur die breite Fassung, bei der schmalen genügen groß und klein.
        if !wide {
            table[c + 1] &= !0x100;
        }
        c += 1;
    }
    if wide {
        // Latein-1: C1-Steuerzeichen, Satzzeichen, Buchstaben. 0x200 heißt „definiert“ und steht hier nicht.
        table[0x86] = 0x28;
    }
    table
}
#[export_name = "_ctype"]
pub static KINDS: [u16; 257] = kinds(false);
static WIDE_KINDS: [u16; 257] = kinds(true);
pub struct Place(*const u16);
unsafe impl Sync for Place {}
#[export_name = "_pctype"]
pub static PLACE: Place = Place(unsafe { (&raw const KINDS).cast::<u16>().add(1) });
#[export_name = "_pwctype"]
pub static WIDE_PLACE: Place = Place(unsafe { (&raw const WIDE_KINDS).cast::<u16>().add(1) });
#[export_name = "_wctype"]
pub static WIDE_TABLE: [u16; 257] = kinds(true);
#[no_mangle]
pub static _mbctype: [u8; 257] = [0; 257];
#[no_mangle]
pub static __mb_cur_max: i32 = 4;
#[bridge::export]
pub extern "C" fn __pctype_func() -> *const u16 {
    PLACE.0
}
#[bridge::export]
pub extern "C" fn __pwctype_func() -> *const u16 {
    WIDE_PLACE.0
}
#[bridge::export]
pub extern "C" fn __p__pctype() -> *const Place {
    &PLACE
}
#[bridge::export]
pub extern "C" fn __p__pwctype() -> *const Place {
    &WIDE_PLACE
}
#[bridge::export]
pub extern "C" fn __p__mbctype() -> *const u8 {
    _mbctype.as_ptr()
}
#[bridge::export]
pub extern "C" fn __p___mb_cur_max() -> *const i32 {
    &__mb_cur_max
}
#[bridge::export]
pub extern "C" fn _isctype(c: i32, kinds: i32) -> i32 {
    KINDS.get((c + 1) as usize).map_or(0, |&kind| i32::from(kind) & kinds)
}

/// Welcher Zeichensatz gilt. 0 heißt: ein Byte je Zeichen.
#[bridge::export]
pub extern "C" fn _getmbcp() -> i32 {
    0
}
/// -2 bis -4 meinen den Zeichensatz des Systems. Die ostasiatischen gibt es nicht.
#[bridge::export]
pub extern "C" fn _setmbcp(page: i32) -> i32 {
    if matches!(page, -4..=0) {
        return 0;
    }
    set_errno(code::EINVAL);
    -1
}

// Einzelne Zeichen

const fn word(c: u32) -> bool {
    c < 128 && ((c as u8).is_ascii_alphanumeric() || c == b'_' as u32)
}
#[bridge::export]
pub extern "C" fn __iscsym(c: u32) -> i32 {
    word(c).into()
}
#[bridge::export]
pub extern "C" fn __iscsymf(c: u32) -> i32 {
    (word(c) && !(48..58).contains(&c)).into()
}
#[bridge::export]
pub extern "C" fn __iswcsym(c: u16) -> i32 {
    __iscsym(c.into())
}
#[bridge::export]
pub extern "C" fn __iswcsymf(c: u16) -> i32 {
    __iscsymf(c.into())
}
#[bridge::export]
pub extern "C" fn iswascii(c: u16) -> i32 {
    (c < 128).into()
}
#[bridge::export]
pub extern "C" fn __toascii(c: i32) -> i32 {
    c & 0x7f
}
/// Ohne Prüfung, ob es überhaupt ein großer Buchstabe ist. So steht es in der Doku.
#[bridge::export]
pub extern "C" fn _tolower(c: i32) -> i32 {
    c.wrapping_add(32)
}
#[bridge::export]
pub extern "C" fn _toupper(c: i32) -> i32 {
    c.wrapping_sub(32)
}
#[bridge::export]
pub unsafe extern "C" fn wctrans(name: *const u8) -> u16 {
    match text::slice(name) {
        b"tolower" => 1,
        b"toupper" => 2,
        _ => 0,
    }
}
#[bridge::export]
pub extern "C" fn towctrans(c: u16, kind: u16) -> u16 {
    if kind == 1 { chars::towlower(c) } else { chars::towupper(c) }
}
macro_rules! filled {
    ($($name:ident $kind:ty;)*) => { $(
        /// Überschreibt höchstens `count` Zeichen. Fehlt das Ende, ist der Text danach leer.
        #[bridge::export]
        pub unsafe extern "C" fn $name(text: *mut $kind, room: usize, c: i32, count: usize) -> i32 {
            if text.is_null() || room == 0 {
                set_errno(code::EINVAL);
                return code::EINVAL;
            }
            let Some(length) = (0..room).find(|&i| text.add(i).read() == 0) else {
                text.write(0);
                set_errno(code::EINVAL);
                return code::EINVAL;
            };
            (0..length.min(count)).for_each(|i| text.add(i).write(c as $kind));
            0
        }
    )* };
}
filled! { _strnset_s u8; _wcsnset_s u16; }
#[bridge::export]
pub unsafe extern "C" fn _wcsset_s(text: *mut u16, room: usize, c: i32) -> i32 {
    _wcsnset_s(text, room, c, usize::MAX)
}
