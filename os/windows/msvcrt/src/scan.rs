// SPDX-License-Identifier: GPL-2.0-or-later
//! `scanf` und Verwandte.
use crate::*;
use alloc::vec::Vec;
use base::text;
use format::{variadic, Values};

/// Zeichenquelle, die ein gelesenes Zeichen zurücknehmen kann.
struct Input<'a> {
    more: &'a mut dyn FnMut() -> Option<u8>,
    held: Option<u8>,
    used: usize,
    ended: bool,
}
impl Input<'_> {
    fn peek(&mut self) -> Option<u8> {
        if self.held.is_none() && !self.ended {
            self.held = (self.more)();
            self.ended = self.held.is_none();
        }
        self.held
    }
    fn take(&mut self) {
        self.held = None;
        self.used += 1;
    }
    fn skip_blanks(&mut self) {
        while self.peek().is_some_and(|c| matches!(c, 9..=13 | 32)) {
            self.take();
        }
    }
    /// Sammelt Zeichen, solange `wanted` das Bisherige und das nächste mag.
    fn collect(&mut self, width: usize, mut wanted: impl FnMut(&[u8], u8) -> bool) -> Vec<u8> {
        let mut found = Vec::new();
        while found.len() < width {
            match self.peek() {
                Some(c) if wanted(&found, c) => found.push(c),
                _ => break,
            }
            self.take();
        }
        found
    }
}

#[derive(Clone, Copy, Default)]
struct Style {
    /// Hinter jedem Ziel für Text steht dessen Größe (`scanf_s`).
    sized: bool,
    /// `%s` ohne Angabe liest breiten Text.
    wide: bool,
}

/// Kann `c` in einer Kommazahl auf `before` folgen?
fn continues_number(before: &[u8], c: u8) -> bool {
    let c = c.to_ascii_lowercase();
    let before: Vec<u8> = before.iter().map(u8::to_ascii_lowercase).collect();
    let digits = before.strip_prefix(b"-").or(before.strip_prefix(b"+")).unwrap_or(&before);
    let hex = digits.starts_with(b"0x");
    let mark = if hex { b'p' } else { b'e' };
    let exponent = digits.contains(&mark);
    match c {
        b'+' | b'-' => before.is_empty() || exponent && digits.last() == Some(&mark),
        b'0'..=b'9' => !digits.first().is_some_and(u8::is_ascii_alphabetic),
        b'.' => !digits.contains(&b'.') && !exponent && !digits.first().is_some_and(u8::is_ascii_alphabetic),
        b'x' => digits == b"0",
        _ if c == mark && digits.iter().any(u8::is_ascii_digit) => !exponent,
        b'a'..=b'f' if hex => !exponent,
        _ => [&b"infinity"[..], b"nan"].iter().any(|word| word.strip_prefix(digits).is_some_and(|rest| rest.first() == Some(&c))),
    }
}
unsafe fn scan(input: &mut Input, format: &[u8], values: *const nt::Word, style: Style) -> i32 {
    let mut values = Values::new(values);
    let mut next = || values.next();
    let (mut i, mut stored, mut started) = (0, 0, false);
    while let Some(&c) = format.get(i) {
        i += 1;
        if matches!(c, 9..=13 | 32) {
            input.skip_blanks();
            continue;
        }
        if c != b'%' || format.get(i) == Some(&b'%') {
            if c == b'%' {
                input.skip_blanks();
                i += 1;
            }
            match input.peek() {
                Some(found) if found == c => input.take(),
                Some(_) => return stored,
                None => return if started { stored } else { -1 },
            }
            continue;
        }
        let quiet = format.get(i) == Some(&b'*');
        i += usize::from(quiet);
        let mut width = 0usize;
        while let Some(digit) = format.get(i).filter(|c| c.is_ascii_digit()) {
            width = width.saturating_mul(10).saturating_add((digit - b'0').into());
            i += 1;
        }
        let limit = if width == 0 { usize::MAX } else { width };
        let (mut size, mut long, mut short) = (4, false, false);
        loop {
            let (step, new) = match format.get(i..) {
                Some([b'I', b'6', b'4', ..]) => (3, 8),
                Some([b'I', b'3', b'2', ..]) => (3, 4),
                Some([b'l', b'l', ..]) => (2, 8),
                Some([b'h', b'h', ..]) => (2, 1),
                Some([b'h', ..]) => {
                    short = true;
                    (1, 2)
                }
                Some([b'l' | b'w', ..]) => {
                    long = true;
                    (1, 4)
                }
                Some([b'L', ..]) => {
                    long = true;
                    (1, 8)
                }
                Some([b'j', ..]) => (1, 8),
                Some([b'I' | b'z' | b't', ..]) => (1, size_of::<usize>()),
                _ => break,
            };
            i += step;
            size = new;
        }
        let Some(&kind) = format.get(i) else { return stored };
        i += 1;
        if kind == b'n' {
            if !quiet {
                store(next(), input.used as u64, size);
            }
            continue;
        }
        if !matches!(kind, b'c' | b'C' | b'[') {
            input.skip_blanks();
        }
        if input.peek().is_none() {
            return if started { stored } else { -1 };
        }
        started = true;
        match kind {
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                let base = match kind {
                    b'i' => 0,
                    b'o' => 8,
                    b'd' | b'u' => 10,
                    _ => 16,
                };
                let found = input.collect(limit, |before, c| {
                    let sign = usize::from(matches!(before.first(), Some(b'+' | b'-')));
                    let hex = matches!(before.get(sign + 1), Some(b'x' | b'X'));
                    match c {
                        b'+' | b'-' => before.is_empty(),
                        b'x' | b'X' => (base == 0 || base == 16) && before[sign..] == *b"0",
                        _ => {
                            let base = match base {
                                0 if hex => 16,
                                0 if before.get(sign) == Some(&b'0') => 8,
                                0 => 10,
                                base => base as u32,
                            };
                            char::from(c).is_digit(base)
                        }
                    }
                });
                let Some((minus, value, ..)) = string::integer(&found, base) else { return stored };
                if quiet {
                    continue;
                }
                let value = if minus { value.wrapping_neg() } else { value };
                store(next(), value, if kind == b'p' { size_of::<usize>() } else { size });
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                let mut found = input.collect(limit, continues_number);
                found.push(0);
                let mut end = core::ptr::null();
                let value = string::strtod(found.as_ptr(), &mut end);
                if end == found.as_ptr() {
                    return stored;
                }
                if quiet {
                    continue;
                }
                match long {
                    true => (next() as *mut f64).write_unaligned(value),
                    false => (next() as *mut f32).write_unaligned(value as f32),
                }
            }
            b's' | b'S' | b'c' | b'C' | b'[' => {
                let single = matches!(kind, b'c' | b'C');
                let found = if kind == b'[' {
                    let not = format.get(i) == Some(&b'^');
                    i += usize::from(not);
                    let Some(end) = format.get(i + 1..).and_then(|rest| rest.iter().position(|&c| c == b']')) else {
                        return stored;
                    };
                    let set = &format[i..i + 1 + end];
                    i += end + 2;
                    let inside = |c: u8| {
                        let range = set.windows(3).any(|part| part[1] == b'-' && (part[0]..=part[2]).contains(&c));
                        range || set.contains(&c)
                    };
                    input.collect(limit, |_, c| inside(c) != not)
                } else if single {
                    input.collect(width.max(1), |_, _| true)
                } else {
                    input.collect(limit, |_, c| !matches!(c, 9..=13 | 32))
                };
                if found.is_empty() || single && found.len() < width.max(1) {
                    return stored;
                }
                if quiet {
                    continue;
                }
                let wide = long || !short && style.wide != matches!(kind, b'S' | b'C');
                let target = next();
                let room = if style.sized { next() as u32 as usize } else { usize::MAX };
                let units: Vec<u16> = if wide { text::utf16(text::from_utf8(&found)).collect() } else { Vec::new() };
                let needed = if wide { units.len() } else { found.len() } + usize::from(!single);
                if needed > room {
                    if room > 0 {
                        store(target, 0, if wide { 2 } else { 1 });
                    }
                    set_errno(code::ENOMEM);
                    return stored;
                }
                if wide {
                    string::put(target as *mut u16, &units, (!single).then_some(0));
                } else {
                    string::put(target as *mut u8, &found, (!single).then_some(0));
                }
            }
            _ => return stored,
        }
        stored += 1;
    }
    stored
}
unsafe fn store(target: u64, value: u64, size: usize) {
    core::ptr::copy_nonoverlapping((&raw const value).cast::<u8>(), target as *mut u8, size);
}

unsafe fn scan_bytes(mut bytes: &[u8], format: &[u8], values: *const nt::Word, style: Style) -> i32 {
    let mut more = || {
        let (&first, rest) = bytes.split_first()?;
        bytes = rest;
        Some(first)
    };
    scan(&mut Input { more: &mut more, held: None, used: 0, ended: false }, format, values, style)
}
unsafe fn scan_file(from: *mut file::File, format: &[u8], values: *const nt::Word, style: Style) -> i32 {
    let mut more = || u8::try_from(file::fgetc(from)).ok();
    let mut input = Input { more: &mut more, held: None, used: 0, ended: false };
    let result = scan(&mut input, format, values, style);
    if let Some(c) = input.held {
        file::ungetc(c.into(), from);
    }
    result
}
unsafe fn narrow(text: *const u16) -> Vec<u8> {
    text::utf8(text::from_utf16(text::slice(text))).collect()
}

const SIZED: u64 = 1;
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vsscanf(options: nt::Full, from: *const u8, count: usize, format: *const u8,
    _locale: u64, values: *const nt::Word) -> i32 {
    let bytes = core::slice::from_raw_parts(from, string::strnlen(from, count));
    scan_bytes(bytes, text::slice(format), values, Style { sized: options & SIZED != 0, wide: false })
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vswscanf(options: nt::Full, from: *const u16, count: usize, format: *const u16,
    _locale: u64, values: *const nt::Word) -> i32 {
    let units = core::slice::from_raw_parts(from, string::wcsnlen(from, count));
    let bytes: Vec<u8> = text::utf8(text::from_utf16(units)).collect();
    // Merkmal 4: wie früher, `%s` meint breiten Text.
    scan_bytes(&bytes, &narrow(format), values, Style { sized: options & SIZED != 0, wide: options & 4 != 0 })
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfscanf(options: nt::Full, from: *mut file::File, format: *const u8,
    _locale: u64, values: *const nt::Word) -> i32 {
    scan_file(from, text::slice(format), values, Style { sized: options & SIZED != 0, wide: false })
}
#[bridge::export]
pub unsafe extern "C" fn __stdio_common_vfwscanf(options: nt::Full, from: *mut file::File, format: *const u16,
    _locale: u64, values: *const nt::Word) -> i32 {
    scan_file(from, &narrow(format), values, Style { sized: options & SIZED != 0, wide: options & 4 != 0 })
}
#[bridge::export]
pub unsafe extern "C" fn vsscanf(from: *const u8, format: *const u8, values: *const nt::Word) -> i32 {
    __stdio_common_vsscanf(0, from, usize::MAX, format, 0, values)
}
#[bridge::export]
pub unsafe extern "C" fn vfscanf(from: *mut file::File, format: *const u8, values: *const nt::Word) -> i32 {
    __stdio_common_vfscanf(0, from, format, 0, values)
}
#[bridge::export]
pub unsafe extern "C" fn vscanf(format: *const u8, values: *const nt::Word) -> i32 {
    vfscanf(file::__iob_func(), format, values)
}
#[bridge::export]
pub unsafe extern "C" fn vswscanf(from: *const u16, format: *const u16, values: *const nt::Word) -> i32 {
    __stdio_common_vswscanf(4, from, usize::MAX, format, 0, values)
}
#[bridge::export]
pub unsafe extern "C" fn vfwscanf(from: *mut file::File, format: *const u16, values: *const nt::Word) -> i32 {
    __stdio_common_vfwscanf(4, from, format, 0, values)
}
variadic! {
    "scanf" vscanf "rdx" 16;
    "sscanf" vsscanf "r8" 24;
    "fscanf" vfscanf "r8" 24;
    "swscanf" vswscanf "r8" 24;
    "fwscanf" vfwscanf "r8" 24;
}

// Mit Längenprüfung, begrenzter Eingabe und von der Konsole

macro_rules! variants {
    ($($name:ident($($value:ident: $kind:ty),*) $target:ident($($given:expr),*);)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name($($value: $kind),*, values: *const nt::Word) -> i32 {
            $target($($given),*, 0, values)
        }
    )* };
}
variants! {
    vsscanf_s(from: *const u8, format: *const u8) __stdio_common_vsscanf(SIZED, from, usize::MAX, format);
    vswscanf_s(from: *const u16, format: *const u16) __stdio_common_vswscanf(4 | SIZED, from, usize::MAX, format);
    vfscanf_s(from: *mut file::File, format: *const u8) __stdio_common_vfscanf(SIZED, from, format);
    vfwscanf_s(from: *mut file::File, format: *const u16) __stdio_common_vfwscanf(4 | SIZED, from, format);
    vscanf_s(format: *const u8) __stdio_common_vfscanf(SIZED, file::__iob_func(), format);
    vwscanf_s(format: *const u16) __stdio_common_vfwscanf(4 | SIZED, file::__iob_func(), format);
    vwscanf(format: *const u16) __stdio_common_vfwscanf(4, file::__iob_func(), format);
    _vsnscanf(from: *const u8, count: usize, format: *const u8) __stdio_common_vsscanf(0, from, count, format);
    _vsnscanf_s(from: *const u8, count: usize, format: *const u8) __stdio_common_vsscanf(SIZED, from, count, format);
    _vsnwscanf(from: *const u16, count: usize, format: *const u16) __stdio_common_vswscanf(4, from, count, format);
    _vsnwscanf_s(from: *const u16, count: usize, format: *const u16) __stdio_common_vswscanf(4 | SIZED, from, count, format);
}
unsafe fn scan_console(format: &[u8], values: *const nt::Word, style: Style) -> i32 {
    let mut more = || u8::try_from(keys::_getche()).ok();
    let mut input = Input { more: &mut more, held: None, used: 0, ended: false };
    let result = scan(&mut input, format, values, style);
    if let Some(c) = input.held {
        keys::_ungetch(c.into());
    }
    result
}
macro_rules! console {
    ($($name:ident $kind:ty: $narrow:expr, $wide:literal $sized:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $name(format: *const $kind, values: *const nt::Word) -> i32 {
            let read: unsafe fn(*const $kind) -> Vec<u8> = $narrow;
            scan_console(&read(format), values, Style { sized: $sized, wide: $wide })
        }
    )* };
}
unsafe fn plain(text: *const u8) -> Vec<u8> {
    text::slice(text).to_vec()
}
console! {
    _vcscanf u8: plain, false false; _vcscanf_s u8: plain, false true;
    _vcwscanf u16: narrow, true false; _vcwscanf_s u16: narrow, true true;
}
variadic! {
    "scanf_s" vscanf_s "rdx" 16;
    "sscanf_s" vsscanf_s "r8" 24;
    "fscanf_s" vfscanf_s "r8" 24;
    "swscanf_s" vswscanf_s "r8" 24;
    "fwscanf_s" vfwscanf_s "r8" 24;
    "wscanf" vwscanf "rdx" 16;
    "wscanf_s" vwscanf_s "rdx" 16;
    "_scanf_l" vscanf "rdx" 24;
    "_sscanf_l" vsscanf "r8" 32;
    "_fscanf_l" vfscanf "r8" 32;
    "_swscanf_l" vswscanf "r8" 32;
    "_fwscanf_l" vfwscanf "r8" 32;
    "_scanf_s_l" vscanf_s "rdx" 24;
    "_sscanf_s_l" vsscanf_s "r8" 32;
    "_fscanf_s_l" vfscanf_s "r8" 32;
    "_swscanf_s_l" vswscanf_s "r8" 32;
    "_fwscanf_s_l" vfwscanf_s "r8" 32;
    "_wscanf_l" vwscanf "rdx" 24;
    "_wscanf_s_l" vwscanf_s "rdx" 24;
    "_snscanf" _vsnscanf "r9" 32;
    "_snscanf_l" _vsnscanf "r9" 40;
    "_snscanf_s" _vsnscanf_s "r9" 32;
    "_snscanf_s_l" _vsnscanf_s "r9" 40;
    "_snwscanf" _vsnwscanf "r9" 32;
    "_snwscanf_l" _vsnwscanf "r9" 40;
    "_snwscanf_s" _vsnwscanf_s "r9" 32;
    "_snwscanf_s_l" _vsnwscanf_s "r9" 40;
    "_cscanf" _vcscanf "rdx" 16;
    "_cscanf_l" _vcscanf "rdx" 24;
    "_cscanf_s" _vcscanf_s "rdx" 16;
    "_cscanf_s_l" _vcscanf_s "rdx" 24;
    "_cwscanf" _vcwscanf "rdx" 16;
    "_cwscanf_l" _vcwscanf "rdx" 24;
    "_cwscanf_s" _vcwscanf_s "rdx" 16;
    "_cwscanf_s_l" _vcwscanf_s "rdx" 24;
}
