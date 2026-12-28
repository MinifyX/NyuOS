// SPDX-License-Identifier: GPL-2.0-or-later
//! Breite Zeichen, Umwandlungen und die Fassungen mit Längenprüfung (`_s`).
use crate::*;
use alloc::{string::String, vec::Vec};
use base::text::{self, length, slice};
use core::ptr::{null, null_mut};

const STRUNCATE: i32 = 80;
const ALL_THAT_FITS: usize = usize::MAX;

/// Kopiert mit Prüfung. Passt es nicht, bleibt das Ziel leer.
unsafe fn copy_checked<T: Copy + Default>(to: *mut T, room: usize, text: &[T]) -> i32 {
    if to.is_null() || room == 0 {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    if text.len() >= room {
        to.write(T::default());
        set_errno(code::ERANGE);
        return code::ERANGE;
    }
    string::put(to, text, Some(T::default()));
    0
}
unsafe fn append_checked<T: Copy + Default + PartialEq>(to: *mut T, room: usize, from: *const T, most: usize) -> i32 {
    if to.is_null() || room == 0 || from.is_null() && most > 0 {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    let used = (0..room).find(|&i| to.add(i).read() == T::default());
    let Some(used) = used else { return copy_checked(to, room, core::slice::from_raw_parts(to, room)) };
    let left = room - used;
    // Nie weiter lesen, als das Ziel aufnehmen kann.
    let count = (0..most.min(left)).find(|&i| from.add(i).read() == T::default());
    match count {
        Some(count) => string::put(to.add(used), core::slice::from_raw_parts(from, count), Some(T::default())),
        None if most < left => string::put(to.add(used), core::slice::from_raw_parts(from, most), Some(T::default())),
        None if most == ALL_THAT_FITS => {
            string::put(to.add(used), core::slice::from_raw_parts(from, left - 1), Some(T::default()));
            return STRUNCATE;
        }
        None => {
            to.write(T::default());
            set_errno(code::ERANGE);
            return code::ERANGE;
        }
    }
    0
}
unsafe fn next_part<T: Copy + Default + PartialEq>(text: *mut T, separators: *const T, place: *mut *mut T) -> *mut T {
    let mut start = if text.is_null() { *place } else { text };
    if start.is_null() {
        return start;
    }
    let separators = slice(separators);
    while start.read() != T::default() && separators.contains(&start.read()) {
        start = start.add(1);
    }
    let mut end = start;
    while end.read() != T::default() && !separators.contains(&end.read()) {
        end = end.add(1);
    }
    *place = end;
    if start == end {
        return null_mut();
    }
    if end.read() != T::default() {
        end.write(T::default());
        *place = end.add(1);
    }
    start
}

macro_rules! both {
    ($($kind:ty: $copy:ident $copy_n:ident $cat:ident $cat_n:ident $tok:ident $lower:ident $upper:ident $lower_s:ident
        $upper_s:ident $reverse:ident $coll:ident $icoll:ident $set:ident $nset:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $copy(to: *mut $kind, room: usize, from: *const $kind) -> i32 {
            if from.is_null() {
                if !to.is_null() && room > 0 {
                    to.write(0);
                }
                set_errno(code::EINVAL);
                return code::EINVAL;
            }
            copy_checked(to, room, slice(from))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $copy_n(to: *mut $kind, room: usize, from: *const $kind, count: usize) -> i32 {
            if count == 0 && to.is_null() && room == 0 {
                return 0;
            }
            if !to.is_null() && room > 0 {
                to.write(0);
            }
            append_checked(to, room, from, count)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cat(to: *mut $kind, room: usize, from: *const $kind) -> i32 {
            append_checked(to, room, from, ALL_THAT_FITS - 1)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cat_n(to: *mut $kind, room: usize, from: *const $kind, count: usize) -> i32 {
            append_checked(to, room, from, count)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $tok(text: *mut $kind, separators: *const $kind, place: *mut *mut $kind) -> *mut $kind {
            next_part(text, separators, place)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $lower(text: *mut $kind) -> *mut $kind {
            (0..length(text)).for_each(|i| text.add(i).write(chars::tolower(text.add(i).read().into()) as $kind));
            text
        }
        #[bridge::export]
        pub unsafe extern "C" fn $upper(text: *mut $kind) -> *mut $kind {
            (0..length(text)).for_each(|i| text.add(i).write(chars::toupper(text.add(i).read().into()) as $kind));
            text
        }
        #[bridge::export]
        pub unsafe extern "C" fn $lower_s(text: *mut $kind, _room: usize) -> i32 {
            $lower(text);
            0
        }
        #[bridge::export]
        pub unsafe extern "C" fn $upper_s(text: *mut $kind, _room: usize) -> i32 {
            $upper(text);
            0
        }
        #[bridge::export]
        pub unsafe extern "C" fn $reverse(text: *mut $kind) -> *mut $kind {
            core::slice::from_raw_parts_mut(text, length(text)).reverse();
            text
        }
        #[bridge::export]
        pub unsafe extern "C" fn $icoll(a: *const $kind, b: *const $kind) -> i32 {
            string::$coll(a, b)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $set(text: *mut $kind, c: i32) -> *mut $kind {
            $nset(text, c, usize::MAX)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $nset(text: *mut $kind, c: i32, count: usize) -> *mut $kind {
            (0..length(text).min(count)).for_each(|i| text.add(i).write(c as $kind));
            text
        }
    )* };
}
both! {
    u8: strcpy_s strncpy_s strcat_s strncat_s strtok_s _strlwr _strupr _strlwr_s _strupr_s _strrev _stricmp _stricoll
        _strset _strnset;
    u16: wcscpy_s wcsncpy_s wcscat_s wcsncat_s wcstok_s _wcslwr _wcsupr _wcslwr_s _wcsupr_s _wcsrev _wcsicmp _wcsicoll
        _wcsset _wcsnset;
}
#[bridge::export]
pub unsafe extern "C" fn wcstok(text: *mut u16, separators: *const u16, place: *mut *mut u16) -> *mut u16 {
    // Früher gab es den dritten Wert nicht. Dann steht dort irgendetwas, deshalb der eigene Platz.
    let _ = place;
    next_part(text, separators, (&raw mut own().wide_token).cast())
}
#[bridge::export]
pub unsafe extern "C" fn wcscoll(a: *const u16, b: *const u16) -> i32 {
    string::wcscmp(a, b)
}
#[bridge::export]
pub unsafe extern "C" fn strxfrm(to: *mut u8, from: *const u8, room: usize) -> usize {
    let text = slice(from);
    if room > 0 {
        string::put(to, &text[..text.len().min(room - 1)], Some(0));
    }
    text.len()
}
#[bridge::export]
pub unsafe extern "C" fn wcsxfrm(to: *mut u16, from: *const u16, room: usize) -> usize {
    let text = slice(from);
    if room > 0 {
        string::put(to, &text[..text.len().min(room - 1)], Some(0));
    }
    text.len()
}
#[bridge::export]
pub unsafe extern "C" fn memcpy_s(to: *mut u8, room: usize, from: *const u8, count: usize) -> i32 {
    if count == 0 {
        return 0;
    }
    if to.is_null() || from.is_null() || count > room {
        if !to.is_null() {
            to.write_bytes(0, room);
        }
        let error = if count > room && !from.is_null() { code::ERANGE } else { code::EINVAL };
        set_errno(error);
        return error;
    }
    core::ptr::copy(from, to, count);
    0
}
#[bridge::export]
pub unsafe extern "C" fn memmove_s(to: *mut u8, room: usize, from: *const u8, count: usize) -> i32 {
    memcpy_s(to, room, from, count)
}
#[bridge::export]
pub unsafe extern "C" fn _memicmp(a: *const u8, b: *const u8, count: usize) -> i32 {
    let at = |p: *const u8, i: usize| p.add(i).read().to_ascii_lowercase();
    (0..count).map(|i| i32::from(at(a, i)) - i32::from(at(b, i))).find(|&d| d != 0).unwrap_or(0)
}

/// Zahlen stehen nur aus ASCII-Zeichen. Alles andere wird zu 1, dann passt jede Stelle.
unsafe fn ascii(text: *const u16) -> Vec<u8> {
    slice(text).iter().map(|&c| if c < 128 { c as u8 } else { 1 }).chain([0]).collect()
}
macro_rules! numbers {
    ($($name:ident $narrow:ident $result:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name(text: *const u16, end: *mut *const u16, base: i32) -> $result {
            let bytes = ascii(text);
            let mut stop = null();
            let value = string::$narrow(bytes.as_ptr(), &mut stop, base);
            if !end.is_null() {
                end.write(text.add(stop.offset_from(bytes.as_ptr()) as usize));
            }
            value
        }
    )* };
}
numbers! {
    wcstol strtol i32; wcstoul strtoul u32; _wcstoi64 _strtoi64 nt::FullSigned; _wcstoui64 _strtoui64 nt::Full;
    wcstoll _strtoi64 nt::FullSigned;
    wcstoull _strtoui64 nt::Full;
}
#[bridge::export]
pub unsafe extern "C" fn wcstold(text: *const u16, end: *mut *const u16) -> f64 {
    wcstod(text, end)
}
#[bridge::export]
pub unsafe extern "C" fn wcstod(text: *const u16, end: *mut *const u16) -> f64 {
    wide_decimal(text, end, string::strtod)
}
unsafe fn wide_decimal<T>(text: *const u16, end: *mut *const u16, read: unsafe extern "C" fn(*const u8, *mut *const u8) -> T) -> T {
    let bytes = ascii(text);
    let mut stop = null();
    let value = read(bytes.as_ptr(), &mut stop);
    if !end.is_null() {
        end.write(text.add(stop.offset_from(bytes.as_ptr()) as usize));
    }
    value
}
#[bridge::export]
pub unsafe extern "C" fn wcstof(text: *const u16, end: *mut *const u16) -> f32 {
    wide_decimal(text, end, strtof)
}
#[bridge::export]
pub unsafe extern "C" fn _wtoi(text: *const u16) -> i32 {
    wcstol(text, null_mut(), 10)
}
#[bridge::export]
pub unsafe extern "C" fn _wtol(text: *const u16) -> i32 {
    _wtoi(text)
}
#[bridge::export]
pub unsafe extern "C" fn _wtoi64(text: *const u16) -> nt::FullSigned {
    _wcstoi64(text, null_mut(), 10)
}
#[bridge::export]
pub unsafe extern "C" fn _wtof(text: *const u16) -> f64 {
    wcstod(text, null_mut())
}
#[bridge::export]
pub unsafe extern "C" fn strtof(text: *const u8, end: *mut *const u8) -> f32 {
    string::decimal(text, end, |value: &f32| value.is_infinite(), |value| value as f32)
}
#[bridge::export]
pub unsafe extern "C" fn strtoll(text: *const u8, end: *mut *const u8, base: i32) -> nt::FullSigned {
    string::_strtoi64(text, end, base)
}
#[bridge::export]
pub unsafe extern "C" fn strtoull(text: *const u8, end: *mut *const u8, base: i32) -> nt::Full {
    string::_strtoui64(text, end, base)
}
#[bridge::export]
pub unsafe extern "C" fn atoll(text: *const u8) -> nt::FullSigned {
    string::_atoi64(text)
}

fn digits(minus: bool, mut value: u64, base: i32) -> Option<String> {
    if !(2..=36).contains(&base) {
        set_errno(code::EINVAL);
        return None;
    }
    let base = base as u64;
    let mut text = Vec::new();
    loop {
        text.push(char::from_digit((value % base) as u32, 36)?);
        value /= base;
        if value == 0 {
            break;
        }
    }
    if minus {
        text.push('-');
    }
    Some(text.into_iter().rev().collect())
}
/// Zahl zu Text. Nur bei Basis 10 gibt es ein Minuszeichen.
macro_rules! texts {
    ($($kind:ty as $plain:ty: $name:ident $checked:ident $wide:ident $wide_checked:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name(value: $kind, to: *mut u8, base: i32) -> *mut u8 {
            $checked(value, to, usize::MAX, base);
            to
        }
        #[bridge::export]
        #[allow(unused_comparisons)]
        pub unsafe extern "C" fn $checked(value: $kind, to: *mut u8, room: usize, base: i32) -> i32 {
            let minus = base == 10 && value < 0;
            let size = if minus { (value as i64).unsigned_abs() } else { value as $plain as u64 };
            digits(minus, size, base).map_or(code::EINVAL, |text| copy_checked(to, room, text.as_bytes()))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $wide(value: $kind, to: *mut u16, base: i32) -> *mut u16 {
            $wide_checked(value, to, usize::MAX, base);
            to
        }
        #[bridge::export]
        #[allow(unused_comparisons)]
        pub unsafe extern "C" fn $wide_checked(value: $kind, to: *mut u16, room: usize, base: i32) -> i32 {
            let minus = base == 10 && value < 0;
            let size = if minus { (value as i64).unsigned_abs() } else { value as $plain as u64 };
            let Some(text) = digits(minus, size, base) else { return code::EINVAL };
            copy_checked(to, room, &text.encode_utf16().collect::<Vec<_>>())
        }
    )* };
}
texts! {
    i32 as u32: _itoa _itoa_s _itow _itow_s;
    i32 as u32: _ltoa _ltoa_s _ltow _ltow_s;
    u32 as u32: _ultoa _ultoa_s _ultow _ultow_s;
    nt::FullSigned as nt::Full: _i64toa _i64toa_s _i64tow _i64tow_s;
    nt::Full as nt::Full: _ui64toa _ui64toa_s _ui64tow _ui64tow_s;
}

// Umwandlung zwischen UTF-8 und UTF-16. Zeichen außerhalb der ersten 65536 brauchen zwei
// breite Einheiten, die zweite merkt sich `State`.
type State = u64;
/// Länge des Zeichens am Anfang: `Err(true)` = unvollständig, `Err(false)` = ungültig
fn first(bytes: &[u8]) -> Result<(char, usize), bool> {
    let bytes = &bytes[..bytes.len().min(4)];
    let (valid, error) = match core::str::from_utf8(bytes) {
        Ok(text) => (text, None),
        Err(error) => (core::str::from_utf8(&bytes[..error.valid_up_to()]).unwrap_or(""), Some(error)),
    };
    match valid.chars().next() {
        Some(c) => Ok((c, c.len_utf8())),
        None => Err(error.is_none_or(|error| error.error_len().is_none())),
    }
}
#[bridge::export]
pub unsafe extern "C" fn mbrtowc(to: *mut u16, from: *const u8, count: usize, state: *mut State) -> usize {
    let mut own_state = 0;
    let state = if state.is_null() { &mut own_state } else { &mut *state };
    if from.is_null() {
        *state = 0;
        return 0;
    }
    if *state >> 32 != 0 {
        // Die zweite Hälfte steht noch aus. Ihre Bytes sind schon gezählt.
        if !to.is_null() {
            to.write((*state >> 32) as u16);
        }
        *state = 0;
        return usize::MAX - 2;
    }
    // Der Anfang eines Zeichens kann aus früheren Aufrufen stammen: höchstens drei Bytes und ihre Zahl.
    let old = (*state >> 24 & 3) as usize;
    let mut bytes = [0; 7];
    bytes[..old].copy_from_slice(&state.to_le_bytes()[..old]);
    let new = count.min(4);
    let mut filled = old;
    for i in 0..new {
        bytes[filled] = from.add(i).read();
        filled += 1;
        match first(&bytes[..filled]) {
            Ok((c, _)) => {
                let mut units = [0; 2];
                let used = c.encode_utf16(&mut units).len();
                *state = if used == 2 { u64::from(units[1]) << 32 } else { 0 };
                if !to.is_null() {
                    to.write(units[0]);
                }
                return if c == '\0' { 0 } else { i + 1 };
            }
            Err(true) => {}
            Err(false) => {
                *state = 0;
                set_errno(code::EILSEQ);
                return usize::MAX;
            }
        }
    }
    let mut kept = [0; 8];
    kept[..filled].copy_from_slice(&bytes[..filled]);
    *state = u64::from_le_bytes(kept) | (filled as u64) << 24;
    usize::MAX - 1
}
#[bridge::export]
pub unsafe extern "C" fn mbrlen(from: *const u8, count: usize, state: *mut State) -> usize {
    mbrtowc(null_mut(), from, count, state)
}
#[bridge::export]
pub unsafe extern "C" fn mbtowc(to: *mut u16, from: *const u8, count: usize) -> i32 {
    if from.is_null() {
        return 0;
    }
    match mbrtowc(to, from, count, null_mut()) {
        used @ 0..=4 => used as i32,
        _ => -1,
    }
}
#[bridge::export]
pub unsafe extern "C" fn mblen(from: *const u8, count: usize) -> i32 {
    mbtowc(null_mut(), from, count)
}
#[bridge::export]
pub unsafe extern "C" fn wcrtomb(to: *mut u8, c: u16, state: *mut State) -> usize {
    let mut own_state = 0;
    let state = if state.is_null() { &mut own_state } else { &mut *state };
    if to.is_null() {
        *state = 0;
        return 1;
    }
    let before = core::mem::take(state) as u16;
    let units = [before, c];
    match char::decode_utf16(units[usize::from(before == 0)..].iter().copied()).next() {
        Some(Ok(found)) => found.encode_utf8(core::slice::from_raw_parts_mut(to, found.len_utf8())).len(),
        _ if before == 0 && (0xd800..0xdc00).contains(&c) => {
            *state = c.into();
            0
        }
        _ => {
            set_errno(code::EILSEQ);
            usize::MAX
        }
    }
}
#[bridge::export]
pub unsafe extern "C" fn wctomb(to: *mut u8, c: u16) -> i32 {
    if to.is_null() {
        return 0;
    }
    match wcrtomb(to, c, null_mut()) {
        used @ 1..=4 => used as i32,
        _ => -1,
    }
}
#[bridge::export]
pub unsafe extern "C" fn wcrtomb_s(used: *mut usize, to: *mut u8, _room: usize, c: u16, state: *mut State) -> i32 {
    let count = wcrtomb(to, c, state);
    if !used.is_null() {
        used.write(count);
    }
    if count == usize::MAX { code::EILSEQ } else { 0 }
}
#[bridge::export]
pub extern "C" fn btowc(c: i32) -> u16 {
    if (0..128).contains(&c) { c as u16 } else { 0xffff }
}
#[bridge::export]
pub extern "C" fn wctob(c: u16) -> i32 {
    if c < 128 { c.into() } else { -1 }
}
/// Kopiert ganze Zeichen, höchstens `room` Einheiten. Die 0 am Ende nur, wenn noch Platz ist.
unsafe fn fill<T: Copy + Default, const N: usize>(to: *mut T, room: usize, chars: impl Iterator<Item = ([T; N], usize)>)
    -> usize {
    let mut used = 0;
    for (units, count) in chars {
        if to.is_null() {
            used += count;
        } else if used + count <= room {
            string::put(to.add(used), &units[..count], None);
            used += count;
        } else {
            return used;
        }
    }
    if !to.is_null() && used < room {
        to.add(used).write(T::default());
    }
    used
}
#[bridge::export]
pub unsafe extern "C" fn mbstowcs(to: *mut u16, from: *const u8, room: usize) -> usize {
    if core::str::from_utf8(slice(from)).is_err() {
        set_errno(code::EILSEQ);
        return usize::MAX;
    }
    fill(to, room, text::from_utf8(slice(from)).map(|c| {
        let mut units = [0; 2];
        let used = c.encode_utf16(&mut units).len();
        (units, used)
    }))
}
#[bridge::export]
pub unsafe extern "C" fn wcstombs(to: *mut u8, from: *const u16, room: usize) -> usize {
    if char::decode_utf16(slice(from).iter().copied()).any(|c| c.is_err()) {
        set_errno(code::EILSEQ);
        return usize::MAX;
    }
    fill(to, room, text::from_utf16(slice(from)).map(|c| {
        let mut bytes = [0; 4];
        let used = c.encode_utf8(&mut bytes).len();
        (bytes, used)
    }))
}
/// Wandelt um und meldet, wo es weiterginge. Der Zustand bleibt leer, es sind immer ganze Zeichen.
#[bridge::export]
pub unsafe extern "C" fn mbsrtowcs(to: *mut u16, from: *mut *const u8, room: usize, _state: *mut State) -> usize {
    let used = mbstowcs(to, *from, room);
    if !to.is_null() && used != usize::MAX {
        let bytes: usize = text::from_utf16(core::slice::from_raw_parts(to, used)).map(char::len_utf8).sum();
        *from = if (*from).add(bytes).read() == 0 && used < room { null() } else { (*from).add(bytes) };
    }
    used
}
#[bridge::export]
pub unsafe extern "C" fn wcsrtombs(to: *mut u8, from: *mut *const u16, room: usize, _state: *mut State) -> usize {
    let used = wcstombs(to, *from, room);
    if !to.is_null() && used != usize::MAX {
        let units: usize = text::from_utf8(core::slice::from_raw_parts(to, used)).map(char::len_utf16).sum();
        *from = if (*from).add(units).read() == 0 && used < room { null() } else { (*from).add(units) };
    }
    used
}
macro_rules! checked_conversion {
    ($name:ident $plain:ident $to:ty, $from:ty) => {
        #[bridge::export]
        pub unsafe extern "C" fn $name(used: *mut usize, to: *mut $to, room: usize, from: *const $from, most: usize) -> i32 {
            let whole = $plain(null_mut(), from, 0);
            let done = |count: usize, result: i32| {
                if !used.is_null() {
                    used.write(count);
                }
                result
            };
            if whole == usize::MAX {
                if !to.is_null() && room > 0 {
                    to.write(0);
                }
                return done(0, code::EILSEQ);
            }
            if to.is_null() {
                return done(whole + 1, 0);
            }
            let wanted = whole.min(most);
            if wanted >= room && most != ALL_THAT_FITS {
                if room > 0 {
                    to.write(0);
                }
                set_errno(code::ERANGE);
                return done(0, code::ERANGE);
            }
            let count = $plain(to, from, wanted.min(room.saturating_sub(1)));
            to.add(count).write(0);
            done(count + 1, if wanted >= room { STRUNCATE } else { 0 })
        }
    };
}
checked_conversion!(mbstowcs_s mbstowcs u16, u8);
checked_conversion!(wcstombs_s wcstombs u8, u16);

#[bridge::export]
pub extern "C" fn iswctype(c: u16, kind: u16) -> i32 {
    // Dieselben Bits wie bei Windows (C1_UPPER und so weiter), dazu 0x100 für Buchstaben
    let tests: [(u16, extern "C" fn(u16) -> i32); 9] = [(1, chars::iswupper), (2, chars::iswlower), (4, chars::iswdigit),
        (8, chars::iswspace), (16, chars::iswpunct), (32, chars::iswcntrl), (0x80, chars::iswxdigit),
        (0x100, chars::iswalpha), (0x40, iswblank)];
    tests.iter().any(|&(bit, test)| kind & bit != 0 && test(c) != 0).into()
}
#[bridge::export]
pub unsafe extern "C" fn wctype(name: *const u8) -> u16 {
    match slice(name) {
        b"alnum" => 0x107,
        b"alpha" => 0x103,
        b"blank" => 0x40,
        b"cntrl" => 0x20,
        b"digit" => 4,
        b"graph" => 0x117,
        b"lower" => 2,
        b"print" => 0x157,
        b"punct" => 0x10,
        b"space" => 8,
        b"upper" => 1,
        b"xdigit" => 0x80,
        _ => 0,
    }
}
#[bridge::export]
pub extern "C" fn isblank(c: i32) -> i32 {
    (c == 32 || c == 9).into()
}
#[bridge::export]
pub extern "C" fn iswblank(c: u16) -> i32 {
    isblank(c.into())
}
#[bridge::export]
pub extern "C" fn __isascii(c: i32) -> i32 {
    (0..128).contains(&c).into()
}
/// `wmemcpy_s`: zählt Zeichen statt Byte
#[bridge::export]
pub unsafe extern "C" fn wide_copy_s(to: *mut u16, room: usize, from: *const u16, count: usize) -> i32 {
    memcpy_s(to.cast(), room.saturating_mul(2), from.cast(), count.saturating_mul(2))
}
