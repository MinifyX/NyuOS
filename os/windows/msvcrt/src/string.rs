// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte und Speicherbereiche vergleichen, kopieren, durchsuchen, in Zahlen umwandeln.
use crate::*;
use base::text::{length, slice};
use core::ptr::{null, null_mut};

pub unsafe fn put<T: Copy>(to: *mut T, text: &[T], end: Option<T>) {
    core::ptr::copy(text.as_ptr(), to, text.len());
    if let Some(end) = end {
        to.add(text.len()).write(end);
    }
}
unsafe fn compare<T: Copy + Default + PartialEq + Into<i32>>(a: *const T, b: *const T, limit: usize,
    change: impl Fn(i32) -> i32) -> i32 {
    for i in 0..limit {
        let (x, y) = (a.add(i).read(), b.add(i).read());
        let difference = change(x.into()) - change(y.into());
        if difference != 0 {
            return difference.signum();
        }
        if x == T::default() {
            break;
        }
    }
    0
}
unsafe fn find<T: Copy>(text: &[T], wanted: impl Fn(T) -> bool) -> *const T {
    text.iter().position(|&c| wanted(c)).map_or(null(), |at| text.as_ptr().add(at))
}
unsafe fn with_end<'a, T: Copy + Default + PartialEq>(text: *const T) -> &'a [T] {
    core::slice::from_raw_parts(text, length(text) + 1)
}

/// Dieselben Funktionen für schmale und breite Zeichen.
macro_rules! both {
    ($($kind:ty: $copy:ident $copy_n:ident $cat:ident $cat_n:ident $cmp:ident $cmp_n:ident $icmp:ident
        $icmp_n:ident $chr:ident $rchr:ident $str:ident $len_n:ident $dup:ident $spn:ident $cspn:ident
        $pbrk:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $copy(to: *mut $kind, from: *const $kind) -> *mut $kind {
            put(to, slice(from), Some(0));
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $copy_n(to: *mut $kind, from: *const $kind, count: usize) -> *mut $kind {
            let used = $len_n(from, count);
            put(to, core::slice::from_raw_parts(from, used), None);
            to.add(used).write_bytes(0, count - used);
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cat(to: *mut $kind, from: *const $kind) -> *mut $kind {
            put(to.add(length(to)), slice(from), Some(0));
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cat_n(to: *mut $kind, from: *const $kind, count: usize) -> *mut $kind {
            put(to.add(length(to)), core::slice::from_raw_parts(from, $len_n(from, count)), Some(0));
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cmp(a: *const $kind, b: *const $kind) -> i32 {
            compare(a, b, usize::MAX, |c| c)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cmp_n(a: *const $kind, b: *const $kind, count: usize) -> i32 {
            compare(a, b, count, |c| c)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $icmp(a: *const $kind, b: *const $kind) -> i32 {
            compare(a, b, usize::MAX, |c| chars::tolower(c))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $icmp_n(a: *const $kind, b: *const $kind, count: usize) -> i32 {
            compare(a, b, count, |c| chars::tolower(c))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $chr(text: *const $kind, wanted: i32) -> *const $kind {
            find(with_end(text), |c| c == wanted as $kind)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $rchr(text: *const $kind, wanted: i32) -> *const $kind {
            let found = with_end(text).iter().rposition(|&c| c == wanted as $kind);
            found.map_or(null(), |at| text.add(at))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $str(text: *const $kind, wanted: *const $kind) -> *const $kind {
            let (whole, wanted) = (slice(text), slice(wanted));
            if wanted.is_empty() {
                return text;
            }
            whole.windows(wanted.len()).position(|part| part == wanted).map_or(null(), |at| text.add(at))
        }
        #[bridge::export]
        pub unsafe extern "C" fn $len_n(text: *const $kind, limit: usize) -> usize {
            (0..limit).find(|&i| text.add(i).read() == 0).unwrap_or(limit)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $dup(text: *const $kind) -> *mut $kind {
            if text.is_null() {
                return null_mut();
            }
            let text = with_end(text);
            let new = memory::malloc(size_of_val(text)).cast::<$kind>();
            if !new.is_null() {
                put(new, text, None);
            }
            new
        }
        #[bridge::export]
        pub unsafe extern "C" fn $spn(text: *const $kind, allowed: *const $kind) -> usize {
            let allowed = slice(allowed);
            slice(text).iter().take_while(|&c| allowed.contains(c)).count()
        }
        #[bridge::export]
        pub unsafe extern "C" fn $cspn(text: *const $kind, unwanted: *const $kind) -> usize {
            let unwanted = slice(unwanted);
            slice(text).iter().take_while(|&c| !unwanted.contains(c)).count()
        }
        #[bridge::export]
        pub unsafe extern "C" fn $pbrk(text: *const $kind, wanted: *const $kind) -> *const $kind {
            let wanted = slice(wanted);
            find(slice(text), |c| wanted.contains(&c))
        }
    )* };
}
both! {
    u8: strcpy strncpy strcat strncat strcmp strncmp _stricmp _strnicmp strchr strrchr strstr strnlen _strdup
        strspn strcspn strpbrk;
    u16: wcscpy wcsncpy wcscat wcsncat wcscmp wcsncmp _wcsicmp _wcsnicmp wcschr wcsrchr wcsstr wcsnlen _wcsdup
        wcsspn wcscspn wcspbrk;
}
#[bridge::export]
pub unsafe extern "C" fn wcslen(text: *const u16) -> usize {
    length(text)
}
#[bridge::export]
pub unsafe extern "C" fn strcoll(a: *const u8, b: *const u8) -> i32 {
    strcmp(a, b)
}
#[bridge::export]
pub unsafe extern "C" fn memchr(from: *const u8, wanted: i32, count: usize) -> *const u8 {
    find(core::slice::from_raw_parts(from, count), |c| c == wanted as u8)
}
/// Zerlegt einen Text schrittweise. Ein Nullzeiger macht dort weiter, wo es aufhörte.
#[bridge::export]
pub unsafe extern "C" fn strtok(text: *mut u8, separators: *const u8) -> *mut u8 {
    let place = &mut own().token;
    let start = if text.is_null() { *place as *mut u8 } else { text };
    if start.is_null() {
        return start;
    }
    let start = start.add(strspn(start, separators));
    if start.read() == 0 {
        *place = 0;
        return null_mut();
    }
    let end = start.add(strcspn(start, separators));
    *place = if end.read() == 0 { 0 } else { end.add(1) as usize };
    end.write(0);
    start
}

/// Ganze Zahl am Anfang: Vorzeichen, Betrag, wo sie aufhört, ob der Betrag zu groß war.
pub fn integer(text: &[u8], base: i32) -> Option<(bool, u64, usize, bool)> {
    let mut at = text.iter().take_while(|c| matches!(c, 9..=13 | 32)).count();
    let minus = text.get(at) == Some(&b'-');
    at += usize::from(matches!(text.get(at), Some(b'+' | b'-')));
    let prefix = text.get(at) == Some(&b'0') && matches!(text.get(at + 1), Some(b'x' | b'X'))
        && text.get(at + 2).is_some_and(u8::is_ascii_hexdigit);
    let base = match base {
        0 if prefix => 16,
        0 if text.get(at) == Some(&b'0') => 8,
        0 => 10,
        base => base as u32,
    };
    if base == 16 && prefix {
        at += 2;
    }
    let (start, mut value, mut over) = (at, 0u64, false);
    while let Some(digit) = text.get(at).and_then(|&c| char::from(c).to_digit(base)) {
        match value.checked_mul(base.into()).and_then(|v| v.checked_add(digit.into())) {
            Some(new) => value = new,
            None => over = true,
        }
        at += 1;
    }
    (at > start).then_some((minus, value, at, over))
}
unsafe fn parse(text: *const u8, end: *mut *const u8, base: i32, low: i128, high: i128) -> i128 {
    let found = if base == 0 || (2..=36).contains(&base) { integer(slice(text), base) } else { None };
    let (minus, value, used, over) = found.unwrap_or((false, 0, 0, false));
    if !end.is_null() {
        end.write(text.add(used));
    }
    // Ohne Vorzeichen ist "-1" erlaubt und läuft über, zu groß ist nur der Betrag.
    let value = i128::from(value);
    if over || value > high + i128::from(minus && low < 0) {
        set_errno(code::ERANGE);
        return if minus && low < 0 { low } else { high };
    }
    if minus { -value } else { value }
}
#[bridge::export]
pub unsafe extern "C" fn strtol(text: *const u8, end: *mut *const u8, base: i32) -> i32 {
    parse(text, end, base, i32::MIN.into(), i32::MAX.into()) as i32
}
#[bridge::export]
pub unsafe extern "C" fn strtoul(text: *const u8, end: *mut *const u8, base: i32) -> u32 {
    parse(text, end, base, 0, u32::MAX.into()) as u32
}
#[bridge::export]
pub unsafe extern "C" fn _strtoi64(text: *const u8, end: *mut *const u8, base: i32) -> nt::FullSigned {
    parse(text, end, base, i64::MIN.into(), i64::MAX.into()) as i64
}
#[bridge::export]
pub unsafe extern "C" fn _strtoui64(text: *const u8, end: *mut *const u8, base: i32) -> nt::Full {
    parse(text, end, base, 0, u64::MAX.into()) as u64
}
#[bridge::export]
pub unsafe extern "C" fn atoi(text: *const u8) -> i32 {
    strtol(text, null_mut(), 10)
}
#[bridge::export]
pub unsafe extern "C" fn atol(text: *const u8) -> i32 {
    atoi(text)
}
#[bridge::export]
pub unsafe extern "C" fn _atoi64(text: *const u8) -> nt::FullSigned {
    _strtoi64(text, null_mut(), 10)
}
/// Unendlich, keine Zahl und Zahlen im Sechzehnersystem (`0x1.8p3`): Wert und Länge
fn special(text: &[u8]) -> Option<(f64, usize)> {
    let sign = usize::from(matches!(text.first(), Some(b'+' | b'-')));
    let factor = if text.first() == Some(&b'-') { -1.0 } else { 1.0 };
    let rest = &text[sign..];
    let starts = |word: &str| rest.get(..word.len()).is_some_and(|part| part.eq_ignore_ascii_case(word.as_bytes()));
    let words = [("infinity", f64::INFINITY), ("inf", f64::INFINITY), ("nan", f64::NAN)];
    if let Some((word, value)) = words.into_iter().find(|(word, _)| starts(word)) {
        return Some((factor * value, sign + word.len()));
    }
    if !starts("0x") {
        return None;
    }
    let (mut at, mut value, mut exponent, mut point, mut any) = (2, 0u64, 0i32, false, false);
    while let Some(&c) = rest.get(at) {
        match char::from(c).to_digit(16) {
            Some(digit) => {
                any = true;
                if value >> 59 == 0 {
                    value = value << 4 | u64::from(digit);
                    exponent -= if point { 4 } else { 0 };
                } else {
                    value |= u64::from(digit != 0); // zählt nur noch beim Runden
                    exponent = exponent.saturating_add(if point { 0 } else { 4 });
                }
            }
            None if c == b'.' && !point => point = true,
            None => break,
        }
        at += 1;
    }
    if !any {
        return Some((factor * 0.0, sign + 1)); // nur die 0 vor dem x
    }
    if matches!(rest.get(at), Some(b'p' | b'P')) {
        let minus = rest.get(at + 1) == Some(&b'-');
        let from = at + 1 + usize::from(matches!(rest.get(at + 1), Some(b'+' | b'-')));
        let digits = rest[from.min(rest.len())..].iter().take_while(|c| c.is_ascii_digit()).count();
        if digits > 0 {
            let power = rest[from..from + digits].iter().fold(0i32, |n, d| (n * 10 + i32::from(d - b'0')).min(99_999));
            exponent = exponent.saturating_add(if minus { -power } else { power });
            at = from + digits;
        }
    }
    let result = math::ldexp_whole(value, exponent);
    if value != 0 && (result == 0.0 || result.is_infinite()) {
        set_errno(code::ERANGE);
    }
    Some((factor * result, sign + at))
}
/// Eine Kommazahl am Anfang des Textes. `round` rundet, was nicht dezimal dasteht.
pub unsafe fn decimal<T: core::str::FromStr + Default + PartialEq>(text: *const u8, end: *mut *const u8, huge: fn(&T) -> bool,
    round: fn(f64) -> T) -> T {
    let whole = slice(text);
    let start = whole.iter().take_while(|c| matches!(c, 9..=13 | 32)).count();
    if let Some((value, used)) = special(&whole[start..]) {
        if !end.is_null() {
            end.write(text.add(start + used));
        }
        let rounded = round(value);
        if value.is_finite() && huge(&rounded) || value != 0.0 && rounded == T::default() {
            set_errno(code::ERANGE);
        }
        return rounded;
    }
    let digits = |from: usize| whole[from..].iter().take_while(|c| c.is_ascii_digit()).count();
    let mut at = start + usize::from(matches!(whole.get(start), Some(b'+' | b'-')));
    let mantissa = at;
    let before = digits(at);
    at += before;
    let mut after = 0;
    if whole.get(at) == Some(&b'.') {
        after = digits(at + 1);
        at += if before + after > 0 { 1 + after } else { 0 };
    }
    let nothing = whole[mantissa..at].iter().all(|c| matches!(c, b'0' | b'.'));
    if before + after == 0 {
        at = 0;
    } else if matches!(whole.get(at), Some(b'e' | b'E')) {
        let sign = usize::from(matches!(whole.get(at + 1), Some(b'+' | b'-')));
        if digits((at + 1 + sign).min(whole.len())) > 0 {
            at += 1 + sign + digits(at + 1 + sign);
        }
    }
    if !end.is_null() {
        end.write(text.add(at));
    }
    let value = whole.get(start..at).and_then(|part| core::str::from_utf8(part).ok()).and_then(|s| s.parse().ok());
    let value: T = value.unwrap_or_default();
    // Zu groß oder so klein, dass nichts übrig bleibt
    if huge(&value) || !nothing && value == T::default() {
        set_errno(code::ERANGE);
    }
    value
}
#[bridge::export]
pub unsafe extern "C" fn strtod(text: *const u8, end: *mut *const u8) -> f64 {
    decimal(text, end, |value: &f64| value.is_infinite(), |value| value)
}
#[bridge::export]
pub unsafe extern "C" fn atof(text: *const u8) -> f64 {
    strtod(text, null_mut())
}

#[bridge::export]
pub extern "C" fn abs(value: i32) -> i32 {
    value.wrapping_abs()
}
#[bridge::export]
pub extern "C" fn labs(value: i32) -> i32 {
    value.wrapping_abs()
}
#[bridge::export]
pub extern "C" fn srand(seed: u32) {
    own().random = seed;
}
/// Zahlen von 0 bis 32767 wie bei Microsoft. Für Geheimnisse ungeeignet.
#[bridge::export]
pub extern "C" fn rand() -> i32 {
    let state = &mut own().random;
    *state = state.wrapping_mul(214_013).wrapping_add(2_531_011);
    (*state >> 16 & 0x7fff) as i32
}

type Compare = unsafe extern "C" fn(*const u8, *const u8) -> i32;
#[bridge::export]
pub unsafe extern "C" fn qsort(start: *mut u8, count: usize, size: usize, order: Compare) {
    sort(start, count, size, |a, b| order(a, b));
}
pub unsafe fn sort(start: *mut u8, count: usize, size: usize, order: impl Fn(*const u8, *const u8) -> i32) {
    // Heapsort: braucht keinen Speicher und wird bei keiner Eingabe langsam.
    if size == 0 || count < 2 {
        return;
    }
    let at = |i: usize| start.add(i * size);
    let swap = |a: usize, b: usize| core::ptr::swap_nonoverlapping(at(a), at(b), size);
    let sink = |mut root: usize, end: usize| {
        while 2 * root + 1 < end {
            let mut child = 2 * root + 1;
            if child + 1 < end && order(at(child), at(child + 1)) < 0 {
                child += 1;
            }
            if order(at(root), at(child)) >= 0 {
                return;
            }
            swap(root, child);
            root = child;
        }
    };
    (0..count / 2).rev().for_each(|root| sink(root, count));
    for end in (1..count).rev() {
        swap(0, end);
        sink(0, end);
    }
}
#[bridge::export]
pub unsafe extern "C" fn bsearch(key: *const u8, start: *const u8, count: usize, size: usize, order: Compare)
    -> *const u8 {
    search(start, count, size, |at| order(key, at))
}
pub unsafe fn search(start: *const u8, count: usize, size: usize, order: impl Fn(*const u8) -> i32) -> *const u8 {
    let (mut low, mut high) = (0, count);
    while low < high {
        let middle = low + (high - low) / 2;
        let at = start.add(middle * size);
        match order(at) {
            0 => return at,
            1.. => low = middle + 1,
            _ => high = middle,
        }
    }
    null()
}
