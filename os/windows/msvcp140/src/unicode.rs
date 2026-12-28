// SPDX-License-Identifier: GPL-2.0-or-later
//! `codecvt` für `char16_t` und `char32_t`, die in Dateien immer als UTF-8 stehen. Erst seit Visual C++ 2015.
use crate::{codecvt::*, facet::Facet, locale::{Info, Locale}, *};

const EAT_HEADER: i32 = 4;
const WRITE_HEADER: i32 = 2;
#[repr(C)]
pub struct Utf {
    base: Facet,
    /// Größtes erlaubtes Zeichen
    limit: u32,
    /// Kennzeichen am Anfang der Datei überspringen oder schreiben
    mode: i32,
}
macro_rules! utf {
    ($table:ident, $category:ident: $all:ident $info:ident $users:ident $usual:ident $make:ident) => {
        pub unsafe extern "system" fn $all(this: *mut Utf, _info: *const Info, limit: u32, mode: i32, users: usize) -> *mut Utf {
            this.write(Utf { base: Facet::new(place::$table(), users as u32), limit, mode });
            this
        }
        pub unsafe extern "system" fn $info(this: *mut Utf, info: *const Info, users: usize) -> *mut Utf {
            $all(this, info, 0x10_ffff, EAT_HEADER, users)
        }
        pub unsafe extern "system" fn $users(this: *mut Utf, users: usize) -> *mut Utf {
            $all(this, null_mut(), 0x10_ffff, EAT_HEADER, users)
        }
        pub unsafe extern "system" fn $usual(this: *mut Utf) {
            $all(this, null_mut(), 0x10_ffff, EAT_HEADER, 0);
        }
        unsafe fn $make() -> *mut Facet {
            $users(allocate(size_of::<Utf>()).cast(), 0).cast()
        }
        pub unsafe extern "C" fn $category(result: *mut *mut Facet, _locale: *const Locale) -> usize {
            facet::give(result, $make, 2)
        }
    };
}
utf!(vt_codecvt_16, category_16: new_16 info_16 users_16 usual_16 make_16);
utf!(vt_codecvt_32, category_32: new_32 info_32 users_32 usual_32 make_32);
//= 2015: ??0?$codecvt@_SDU_Mbstatet@@@std@@QEAA@AEBV_Locinfo@1@KW4_Codecvt_mode@1@_K@Z => unicode::new_16
//= 2015: ??0?$codecvt@_SDU_Mbstatet@@@std@@QEAA@AEBV_Locinfo@1@_K@Z => unicode::info_16
//= 2015: ??0?$codecvt@_SDU_Mbstatet@@@std@@QEAA@_K@Z => unicode::users_16
//= 2015: ??_F?$codecvt@_SDU_Mbstatet@@@std@@QEAAXXZ => unicode::usual_16
//= 2015: ?_Getcat@?$codecvt@_SDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z => unicode::category_16
//= 2015: ??0?$codecvt@_UDU_Mbstatet@@@std@@QEAA@AEBV_Locinfo@1@KW4_Codecvt_mode@1@_K@Z => unicode::new_32
//= 2015: ??0?$codecvt@_UDU_Mbstatet@@@std@@QEAA@AEBV_Locinfo@1@_K@Z => unicode::info_32
//= 2015: ??0?$codecvt@_UDU_Mbstatet@@@std@@QEAA@_K@Z => unicode::users_32
//= 2015: ??_F?$codecvt@_UDU_Mbstatet@@@std@@QEAAXXZ => unicode::usual_32
//= 2015: ?_Getcat@?$codecvt@_UDU_Mbstatet@@@std@@SA_KPEAPEBVfacet@locale@2@PEBV42@@Z => unicode::category_32
//= 2015: ?_Init@?$codecvt@_SDU_Mbstatet@@@std@@IEAAXAEBV_Locinfo@2@@Z
//= 2015: ?_Init@?$codecvt@_UDU_Mbstatet@@@std@@IEAAXAEBV_Locinfo@2@@Z
pub extern "system" fn init_utf(_this: *mut Utf, _info: *const Info) {}
//= 2015: ?do_encoding@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHXZ
pub unsafe extern "system" fn varies_32(this: *const Utf) -> i32 {
    if (*this).mode & (EAT_HEADER | WRITE_HEADER) != 0 { -1 } else { 0 }
}
//= 2015: ?do_max_length@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHXZ
//= 2015: ?do_max_length@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHXZ
pub unsafe extern "system" fn longest_utf(this: *const Utf) -> i32 {
    if (*this).mode & (EAT_HEADER | WRITE_HEADER) != 0 { 9 } else { 6 }
}
//= 2015: ?do_unshift@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z
pub unsafe extern "system" fn unshift_16(_this: *const Utf, state: *mut u16, to: *mut u8, _to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    *to_next = to;
    if *state > STARTED { BROKEN } else { DONE } // die zweite Hälfte eines Paars fehlt noch
}
//= 2015: ?do_unshift@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEAD1AEAPEAD@Z
pub unsafe extern "system" fn unshift_32(_this: *const Utf, _state: *mut u16, to: *mut u8, _to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    *to_next = to;
    SAME
}

/// Zustand zwischen zwei Aufrufen: 0 am Anfang, 1 mittendrin, darüber steht die zweite Hälfte eines Paars noch aus.
/// Beim Lesen ist es diese Hälfte ohne ihre letzten sechs Bits, beim Schreiben sind es die oberen Bits des Zeichens.
/// Programme können den Zustand mitnehmen, deshalb ist er wie bei Windows aufgebaut.
const STARTED: u16 = 1;
fn follows(byte: u8) -> bool {
    byte & 0xc0 == 0x80
}
/// Ging es noch nicht weiter, fehlen Bytes oder Platz.
fn progress(some: bool) -> i32 {
    if some { DONE } else { PART }
}
unsafe fn read<U: Copy>(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut U, to_end: *mut U, to_next: *mut *mut U, unit: impl Fn(u32) -> U) -> i32 {
    (*next, *to_next) = (first, to);
    let pairs = size_of::<U>() == 2;
    let mut some = false;
    while *next != last && *to_next != to_end {
        let byte = **next;
        if *state > STARTED {
            if !follows(byte) {
                return BROKEN;
            }
            (*to_next).write(unit(u32::from(*state | u16::from(byte & 0x3f))));
            (*next, *to_next, *state, some) = ((*next).add(1), (*to_next).add(1), STARTED, true);
            continue;
        }
        let (bits, length) = match byte {
            0..0x80 => (byte, 1),
            0x80..0xc0 => {
                *next = (*next).add(1);
                return BROKEN;
            }
            0xc0..0xe0 => (byte & 0x1f, 2),
            0xe0..0xf0 => (byte & 0x0f, 3),
            0xf0..0xf8 => (byte & 0x07, 4),
            0xf8..0xfc => (byte & 0x03, 5),
            _ => (byte & 0x03, 6),
        };
        // Für die erste Hälfte eines Paars reicht es ohne das letzte Byte.
        let split = pairs && length > 3;
        let needed = if split { length - 1 } else { length };
        let left = last as usize - *next as usize;
        if left < needed {
            return progress(some);
        }
        let start = *next;
        let mut code = u32::from(bits);
        for i in 1..needed {
            let byte = *start.add(i);
            if !follows(byte) {
                *next = start.add(i);
                return BROKEN;
            }
            code = code << 6 | u32::from(byte & 0x3f);
        }
        if split {
            code <<= 6;
        }
        *next = start.add(needed);
        if code > (*this).limit.min(if pairs { 0x10_ffff } else { u32::MAX }) {
            return BROKEN;
        }
        if pairs && code > 0xffff {
            (*to_next).write(unit(0xd800 + (code - 0x1_0000 >> 10)));
            (*to_next, *state, some) = ((*to_next).add(1), 0xdc00 | (code & 0x3ff) as u16, true);
            continue;
        }
        if split {
            // Umständlich geschrieben: Ein kleines Zeichen, das letzte Byte gehört noch dazu.
            if *next == last {
                *next = start;
                return progress(some);
            }
            if !follows(**next) {
                return BROKEN;
            }
            code |= u32::from(**next & 0x3f);
            *next = (*next).add(1);
        }
        if *state == 0 {
            *state = STARTED;
            if (*this).mode & EAT_HEADER != 0 && code == 0xfeff {
                if *next == last {
                    // Erst mit dem nächsten Zeichen steht fest, dass es weitergeht.
                    (*next, *state) = (start, 0);
                    return progress(some);
                }
                continue;
            }
        }
        (*to_next).write(unit(code));
        (*to_next, some) = ((*to_next).add(1), true);
    }
    progress(some)
}
unsafe fn write<U: Copy + Into<u32>>(this: *const Utf, state: *mut u16, first: *const U, last: *const U, next: *mut *const U,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    (*next, *to_next) = (first, to);
    let pairs = size_of::<U>() == 2;
    while *next != last && *to_next != to_end {
        let unit: u32 = (**next).into();
        // Von einem Paar bringt die erste Hälfte ein Byte, die zweite die anderen drei.
        let half = pairs && *state <= STARTED && (0xd800..0xdc00).contains(&unit);
        let rest = pairs && *state > STARTED;
        let code = match unit {
            _ if half => unit - 0xd800 + 0x40 << 10,
            0xdc00..0xe000 if rest => u32::from(*state) << 10 | unit - 0xdc00,
            _ if rest => return BROKEN,
            _ => unit,
        };
        if code > (*this).limit.min(0x7fff_ffff) {
            return BROKEN;
        }
        let (length, mark) = match code {
            0..0x80 => (1, 0),
            0x80..0x800 => (2, 0xc0),
            0x800..0x1_0000 => (3, 0xe0),
            0x1_0000..0x20_0000 => (4, 0xf0),
            0x20_0000..0x400_0000 => (5, 0xf8),
            _ => (6, 0xfc),
        };
        let bytes = if half { 0..1 } else if rest { 1..length } else { 0..length };
        let room = to_end as usize - *to_next as usize;
        let header = *state == 0 && (*this).mode & WRITE_HEADER != 0;
        if room < bytes.len() + if header { 3 } else { 0 } {
            break;
        }
        if header {
            (*to_next).copy_from_nonoverlapping([0xef, 0xbb, 0xbf].as_ptr(), 3);
            *to_next = (*to_next).add(3);
        }
        for i in bytes {
            let bits = code >> (6 * (length - 1 - i));
            (*to_next).write(if i == 0 { bits as u8 | mark } else { bits as u8 & 0x3f | 0x80 });
            *to_next = (*to_next).add(1);
        }
        *next = (*next).add(1);
        *state = if half { (code >> 10) as u16 } else { STARTED };
    }
    progress(*next != first)
}
//= 2015: ?do_in@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_S3AEAPEA_S@Z
pub unsafe extern "system" fn in_16(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut u16, to_end: *mut u16, to_next: *mut *mut u16) -> i32 {
    read(this, state, first, last, next, to, to_end, to_next, |code| code as u16)
}
//= 2015: ?do_in@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1AEAPEBDPEA_U3AEAPEA_U@Z
pub unsafe extern "system" fn in_32(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, next: *mut *const u8,
    to: *mut u32, to_end: *mut u32, to_next: *mut *mut u32) -> i32 {
    read(this, state, first, last, next, to, to_end, to_next, |code| code)
}
//= 2015: ?do_out@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEB_S1AEAPEB_SPEAD3AEAPEAD@Z
pub unsafe extern "system" fn out_16(this: *const Utf, state: *mut u16, first: *const u16, last: *const u16, next: *mut *const u16,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    write(this, state, first, last, next, to, to_end, to_next)
}
//= 2015: ?do_out@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEB_U1AEAPEB_UPEAD3AEAPEAD@Z
pub unsafe extern "system" fn out_32(this: *const Utf, state: *mut u16, first: *const u32, last: *const u32, next: *mut *const u32,
    to: *mut u8, to_end: *mut u8, to_next: *mut *mut u8) -> i32 {
    write(this, state, first, last, next, to, to_end, to_next)
}
/// Wie viele Bytes höchstens `count` Einheiten ergeben
unsafe fn measure<U: Copy + Default>(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, count: usize,
    unit: impl Fn(u32) -> U) -> i32 {
    let (mut at, mut left) = (first, count);
    while left > 0 && at != last {
        let (mut next, mut place, mut end) = (at, U::default(), null_mut());
        let room = &raw mut place;
        if read(this, state, at, last, &mut next, room, room.add(1), &mut end, &unit) != DONE {
            break;
        }
        (at, left) = (next, left - 1);
    }
    (at as usize - first as usize) as i32
}
//= 2015: ?do_length@?$codecvt@_SDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1_K@Z
pub unsafe extern "system" fn length_16(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, count: usize) -> i32 {
    measure(this, state, first, last, count, |code| code as u16)
}
//= 2015: ?do_length@?$codecvt@_UDU_Mbstatet@@@std@@MEBAHAEAU_Mbstatet@@PEBD1_K@Z
pub unsafe extern "system" fn length_32(this: *const Utf, state: *mut u16, first: *const u8, last: *const u8, count: usize) -> i32 {
    measure(this, state, first, last, count, |code| code)
}
