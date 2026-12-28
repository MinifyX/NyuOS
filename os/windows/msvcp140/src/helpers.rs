// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Helfer der C++-Bibliothek: Zahlen aus Text, Rechnen, Zufall, Vergleichen von Text, Fehlernummern.
use crate::*;

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn strtoll(text: *const u8, end: *mut *const u8, base: i32) -> nt::FullSigned;
    fn strtoull(text: *const u8, end: *mut *const u8, base: i32) -> nt::Full;
    fn strtol(text: *const u8, end: *mut *const u8, base: i32) -> i32;
    fn strtoul(text: *const u8, end: *mut *const u8, base: i32) -> u32;
    fn exp(x: f64) -> f64;
    fn cosh(x: f64) -> f64;
    fn sinh(x: f64) -> f64;
    fn lgamma(x: f64) -> f64;
    fn ldexp(x: f64, exponent: i32) -> f64;
    fn _wfsopen(name: *const u16, mode: *const u16, share: i32) -> *mut u8;
    fn _fsopen(name: *const u8, mode: *const u8, share: i32) -> *mut u8;
    fn fseek(file: *mut u8, offset: i32, way: i32) -> i32;
    fn fclose(file: *mut u8) -> i32;
    fn _crt_atexit(function: usize) -> i32;
    fn _set_new_handler(handler: usize) -> usize;
}
#[cfg(not(old))]
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FormatMessageA(flags: u32, source: u64, id: u32, language: u32, buffer: *mut u8, size: u32, values: u64) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    /// `RtlGenRandom`
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
}

// ---- Zahlen aus Text, wahlweise mit einer Fehlernummer daneben und mal 10^`power` ----

/// Führt `work` mit `errno = 0` aus und legt das neue in `error`. `errno` selbst bleibt, wie es war.
unsafe fn watched<R>(error: *mut i32, work: impl FnOnce() -> R) -> R {
    let place = _errno();
    let old = place.replace(0);
    let result = work();
    let new = place.replace(old);
    if !error.is_null() {
        error.write(new);
    }
    result
}
/// Mal oder durch 10^`power`. Ganze Potenzen sind bis 10^22 genau.
fn scaled(value: f64, power: i32) -> f64 {
    let factor = |power: u32| (0..power.min(700)).fold(1.0, |factor: f64, _| factor * 10.0);
    match power {
        0 => value,
        1.. => value * factor(power as u32),
        _ => value / factor(power.unsigned_abs()),
    }
}
#[bridge::export]
pub unsafe extern "C" fn _Stodx(text: *const u8, end: *mut *const u8, power: i32, error: *mut i32) -> f64 {
    watched(error, || scaled(strtod(text, end), power))
}
#[bridge::export]
pub unsafe extern "C" fn _Stod(text: *const u8, end: *mut *const u8, power: i32) -> f64 {
    scaled(strtod(text, end), power)
}
#[bridge::export]
pub unsafe extern "C" fn _Stoldx(text: *const u8, end: *mut *const u8, power: i32, error: *mut i32) -> f64 {
    _Stodx(text, end, power, error)
}
#[bridge::export]
pub unsafe extern "C" fn _Stold(text: *const u8, end: *mut *const u8, power: i32) -> f64 {
    _Stod(text, end, power)
}
#[bridge::export]
pub unsafe extern "C" fn _Stofx(text: *const u8, end: *mut *const u8, power: i32, error: *mut i32) -> f32 {
    watched(error, || _Stof(text, end, power))
}
#[bridge::export]
pub unsafe extern "C" fn _Stof(text: *const u8, end: *mut *const u8, power: i32) -> f32 {
    if power == 0 { strtof(text, end) } else { _Stod(text, end, power) as f32 }
}
#[bridge::export]
pub unsafe extern "C" fn _Stollx(text: *const u8, end: *mut *const u8, base: i32, error: *mut i32) -> nt::FullSigned {
    watched(error, || strtoll(text, end, base))
}
#[bridge::export]
pub unsafe extern "C" fn _Stoll(text: *const u8, end: *mut *const u8, base: i32) -> nt::FullSigned {
    strtoll(text, end, base)
}
#[bridge::export]
pub unsafe extern "C" fn _Stoullx(text: *const u8, end: *mut *const u8, base: i32, error: *mut i32) -> nt::Full {
    watched(error, || strtoull(text, end, base))
}
#[bridge::export]
pub unsafe extern "C" fn _Stoull(text: *const u8, end: *mut *const u8, base: i32) -> nt::Full {
    strtoull(text, end, base)
}
#[bridge::export]
pub unsafe extern "C" fn _Stolx(text: *const u8, end: *mut *const u8, base: i32, error: *mut i32) -> i32 {
    watched(error, || strtol(text, end, base))
}
#[bridge::export]
pub unsafe extern "C" fn _Stoulx(text: *const u8, end: *mut *const u8, base: i32, error: *mut i32) -> u32 {
    watched(error, || strtoul(text, end, base))
}
#[bridge::export]
pub unsafe extern "C" fn _Stoul(text: *const u8, end: *mut *const u8, base: i32) -> u32 {
    strtoul(text, end, base)
}

// ---- Rechnen ----

/// Art einer Zahl: 0 null, -1 gewöhnlich, -2 fast null, 1 unendlich, 2 keine
fn kind(class: core::num::FpCategory) -> i16 {
    use core::num::FpCategory::*;
    match class {
        Zero => 0,
        Normal => -1,
        Subnormal => -2,
        Infinite => 1,
        Nan => 2,
    }
}
#[bridge::export]
pub unsafe extern "C" fn _Dtest(x: *const f64) -> i16 {
    kind((*x).classify())
}
#[bridge::export]
pub unsafe extern "C" fn _LDtest(x: *const f64) -> i16 {
    _Dtest(x)
}
#[bridge::export]
pub unsafe extern "C" fn _FDtest(x: *const f32) -> i16 {
    kind((*x).classify())
}
/// `y` mal cosh oder sinh. Ist `y` 0, bleibt es 0, auch wenn das andere unendlich wäre.
unsafe fn times(function: unsafe extern "C" fn(f64) -> f64, x: f64, y: f64) -> f64 {
    if y == 0.0 && !x.is_nan() { y } else { y * function(x) }
}
#[bridge::export]
pub unsafe extern "C" fn _Cosh(x: f64, y: f64) -> f64 {
    times(cosh, x, y)
}
#[bridge::export]
pub unsafe extern "C" fn _LCosh(x: f64, y: f64) -> f64 {
    times(cosh, x, y)
}
#[bridge::export]
pub unsafe extern "C" fn _FCosh(x: f32, y: f32) -> f32 {
    times(cosh, x.into(), y.into()) as f32
}
#[bridge::export]
pub unsafe extern "C" fn _Sinh(x: f64, y: f64) -> f64 {
    times(sinh, x, y)
}
#[bridge::export]
pub unsafe extern "C" fn _LSinh(x: f64, y: f64) -> f64 {
    times(sinh, x, y)
}
#[bridge::export]
pub unsafe extern "C" fn _FSinh(x: f32, y: f32) -> f32 {
    times(sinh, x.into(), y.into()) as f32
}
/// `*x = y * e^*x * 2^exponent`
#[bridge::export]
pub unsafe extern "C" fn _Exp(x: *mut f64, y: f64, exponent: i16) -> i16 {
    *x = if y == 0.0 { y } else { ldexp(y * exp(*x), exponent.into()) };
    _Dtest(x)
}
#[bridge::export]
pub unsafe extern "C" fn _FExp(x: *mut f32, y: f32, exponent: i16) -> i16 {
    let mut wide = f64::from(*x);
    _Exp(&mut wide, y.into(), exponent);
    *x = wide as f32;
    _FDtest(x)
}
//= ?_XLgamma@std@@YANN@Z
//= ?_XLgamma@std@@YAOO@Z
//= 2010: ?_XLgamma@tr1@std@@YANN@Z
//= 2010: ?_XLgamma@tr1@std@@YAOO@Z
pub unsafe extern "C" fn log_gamma(x: f64) -> f64 {
    lgamma(x)
}
//= ?_XLgamma@std@@YAMM@Z
//= 2010: ?_XLgamma@tr1@std@@YAMM@Z
pub unsafe extern "C" fn log_gamma_small(x: f32) -> f32 {
    lgamma(x.into()) as f32
}

// ---- Rechnen mit fünf Ziffern zu je 32 Bits, für Zufallszahlen mit großem Modul ----

pub type Long = [u64; 5];
const DIGIT: u64 = 0xffff_ffff;
//= ?_MP_Get@std@@YA_KQEA_K@Z
pub unsafe extern "C" fn long_get(this: *const Long) -> u64 {
    (*this)[1] << 32 | (*this)[0]
}
unsafe fn set(this: *mut Long, value: u128) {
    *this = core::array::from_fn(|i| if i < 4 { (value >> (32 * i)) as u64 & DIGIT } else { 0 });
}
//= ?_MP_Add@std@@YAXQEA_K_K@Z
pub unsafe extern "C" fn long_add(this: *mut Long, value: u64) {
    let mut carry = u128::from(value);
    for digit in (*this).iter_mut() {
        carry += u128::from(*digit);
        *digit = carry as u64 & DIGIT;
        carry >>= 32;
    }
}
//= ?_MP_Mul@std@@YAXQEA_K_K1@Z
pub unsafe extern "C" fn long_multiply(this: *mut Long, a: u64, b: u64) {
    set(this, u128::from(a) * u128::from(b));
}
//= ?_MP_Rem@std@@YAXQEA_K_K@Z
pub unsafe extern "C" fn long_rest(this: *mut Long, by: u64) {
    if by == 0 {
        abort();
    }
    let rest = (*this).iter().rev().fold(0, |rest: u128, &digit| (rest << 32 | u128::from(digit)) % u128::from(by));
    set(this, rest);
}
//= ?_Random_device@std@@YAIXZ
//= 2010: ?_Random_device@tr1@std@@YAIXZ
pub unsafe extern "C" fn random_device() -> u32 {
    let mut value = 0_u32;
    if SystemFunction036((&raw mut value).cast(), 4) == 0 {
        throw::runtime_error(c"invalid random_device value".as_ptr().cast());
    }
    value
}
//= ?_Rng_abort@std@@YAXPEBD@Z
pub unsafe extern "C" fn random_abort(_text: *const u8) {
    abort();
}

// ---- Text vergleichen. In der Region „C“ zählt der Wert der Zeichen. ----

/// `_Collvec`: Codeseite und Name der Region, bis 2010 die Nummern beider
#[repr(C)]
pub struct Order {
    page: u32,
    #[cfg(v2010)]
    region: u32,
    #[cfg(not(v2010))]
    name: usize,
}
pub unsafe fn get_order(result: *mut Order) -> *mut Order {
    result.write_bytes(0, 1);
    result
}
#[bridge::export]
pub extern "C" fn _Getcoll() -> Order {
    unsafe { core::mem::zeroed() }
}
unsafe fn between<'a, T>(first: *const T, end: *const T) -> &'a [T] {
    core::slice::from_raw_parts(first, end.offset_from(first).max(0) as usize)
}
#[bridge::export]
pub unsafe extern "C" fn _Strcoll(a: *const u8, a_end: *const u8, b: *const u8, b_end: *const u8, _region: *const u8) -> i32 {
    between(a, a_end).cmp(between(b, b_end)) as i32
}
#[bridge::export]
pub unsafe extern "C" fn _Wcscoll(a: *const u16, a_end: *const u16, b: *const u16, b_end: *const u16, _region: *const u8) -> i32 {
    between(a, a_end).cmp(between(b, b_end)) as i32
}
/// Kopiert, wenn der Platz reicht, und liefert immer die nötige Länge.
unsafe fn transform<T: Copy>(to: *mut T, to_end: *mut T, from: *const T, from_end: *const T) -> usize {
    let source = between(from, from_end);
    if source.len() <= to_end.offset_from(to).max(0) as usize {
        to.copy_from(source.as_ptr(), source.len());
    }
    source.len()
}
#[bridge::export]
pub unsafe extern "C" fn _Strxfrm(to: *mut u8, to_end: *mut u8, from: *const u8, from_end: *const u8, _region: *const u8) -> usize {
    transform(to, to_end, from, from_end)
}
#[bridge::export]
pub unsafe extern "C" fn _Wcsxfrm(to: *mut u16, to_end: *mut u16, from: *const u16, from_end: *const u16, _region: *const u8) -> usize {
    transform(to, to_end, from, from_end)
}

// ---- Fehler des Systems ----

/// Fehler des Systems und die Nummer der C-Bibliothek, die dasselbe meint
#[cfg(not(old))]
const WINDOWS_ERRORS: [(i32, i32); 59] = [
    (5, 13), (183, 17), (170, 16), (133, 16), (108, 13), (111, 38), (110, 5), (1131, 16), (142, 16), (82, 13), (1011, 5),
    (1012, 5), (19, 13), (16, 13), (20, 19), (55, 19), (145, 41), (267, 20), (240, 22), (112, 28), (80, 17), (2, 2), (39, 28),
    (15, 19), (1, 40), (6, 22), (123, 22), (131, 22), (12, 13), (124, 22), (33, 39), (212, 39), (995, 105), (1816, 12),
    (87, 22), (8, 12), (14, 12), (3, 2), (21, 11), (25, 5), (30, 5), (1237, 11), (32, 13), (4, 24), (1784, 22), (29, 5),
    (19, 13), (50, 129), (1314, 1), (206, 38), (17, 18), (109, 32), (232, 32), (1460, 138), (1225, 107), (1236, 106), (1231, 118),
    (1232, 110), (258, 138),
];
#[cfg(old)]
const WINDOWS_ERRORS: [(i32, i32); 41] = [
    (1, 40), (2, 2), (3, 2), (4, 24), (5, 13), (6, 22), (8, 12), (12, 13), (14, 12), (15, 19), (16, 13), (17, 18),
    (19, 13), (20, 19), (21, 11), (25, 5), (29, 5), (30, 5), (32, 13), (33, 39), (39, 28), (55, 19), (80, 17), (82, 13),
    (110, 5), (111, 38), (112, 28), (123, 22), (131, 22), (142, 16), (145, 41), (170, 16), (183, 17), (212, 39), (267, 22),
    (995, 105), (998, 13), (1011, 5), (1012, 5), (1013, 5), (1237, 11),
];
//= 2015: ?_Winerror_map@std@@YAHH@Z
pub extern "C" fn errno_of(error: i32) -> i32 {
    WINDOWS_ERRORS.iter().find(|known| known.0 == error).map_or(0, |known| known.1)
}
//= 2015: ?_Winerror_message@std@@YAKKPEADK@Z
#[cfg(not(old))]
pub unsafe extern "C" fn windows_message(error: u32, buffer: *mut u8, size: u32) -> u32 {
    // Vom System, ohne Platzhalter zu füllen
    let count = FormatMessageA(0x1200, 0, error, 0, buffer, size, 0);
    // Ohne den Zeilenumbruch am Ende
    let text = core::slice::from_raw_parts(buffer, count as usize);
    text.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |last| last as u32 + 1)
}
//= 2015: ?_XGetLastError@std@@YAXXZ
#[cfg(not(old))]
pub unsafe extern "C" fn throw_last_error() -> ! {
    throw::windows_error(client::last_error())
}

// ---- Dateien öffnen, Ende des Programms, kein Speicher mehr ----

const IN: i32 = 1;
const OUT: i32 = 2;
const AT_END: i32 = 4;
const APPEND: i32 = 8;
const EMPTY: i32 = 0x10;
const BINARY: i32 = 0x20;
const ONLY_OLD: i32 = 0x40;
const ONLY_NEW: i32 = 0x80;
/// Art der Öffnung für `fopen`. Unsinnige Mischungen gibt es nicht.
fn mode(flags: i32) -> Option<[u8; 4]> {
    let mut mode: [u8; 4] = match flags & (IN | OUT | APPEND | EMPTY) {
        IN => *b"r\0\0\0",
        OUT => *b"w\0\0\0",
        f if f == OUT | EMPTY => *b"w\0\0\0",
        f if f == APPEND || f == OUT | APPEND => *b"a\0\0\0",
        f if f == IN | OUT => *b"r+\0\0",
        f if f == IN | OUT | EMPTY => *b"w+\0\0",
        f if f == IN | APPEND || f == IN | OUT | APPEND => *b"a+\0\0",
        _ => return None,
    };
    if flags & BINARY != 0 {
        let at = mode.iter().position(|&c| c == 0)?;
        mode[at] = b'b';
    }
    Some(mode)
}
unsafe fn open(flags: i32, open: impl Fn([u8; 4]) -> *mut u8) -> *mut u8 {
    // `ate` allein heißt nur lesen, `nocreate` und `noreplace` prüfen vorher.
    let flags = if flags & ONLY_OLD != 0 { flags | IN } else { flags };
    let flags = if flags & APPEND != 0 { flags | OUT } else { flags };
    let Some(mode) = mode(flags) else { return null_mut() };
    if flags & ONLY_NEW != 0 && flags & (OUT | APPEND) != 0 {
        let old = open(*b"r\0\0\0");
        if !old.is_null() {
            fclose(old);
            return null_mut();
        }
    }
    let file = open(mode);
    if !file.is_null() && flags & AT_END != 0 && fseek(file, 0, 2) != 0 {
        fclose(file);
        return null_mut();
    }
    file
}
//= ?_Fiopen@std@@YAPEAU_iobuf@@PEBDHH@Z
pub unsafe extern "C" fn open_narrow(name: *const u8, flags: i32, share: i32) -> *mut u8 {
    open(flags, |mode| _fsopen(name, mode.as_ptr(), share))
}
//= ?_Fiopen@std@@YAPEAU_iobuf@@PEB_WHH@Z
//= ?_Fiopen@std@@YAPEAU_iobuf@@PEBGHH@Z
pub unsafe extern "C" fn open_wide(name: *const u16, flags: i32, share: i32) -> *mut u8 {
    open(flags, |mode| _wfsopen(name, mode.map(u16::from).as_ptr(), share))
}
//= ?_Atexit@@YAXP6AXXZ@Z
pub unsafe extern "C" fn at_exit(function: usize) {
    if _crt_atexit(function) != 0 {
        abort();
    }
}
/// Handler nach C++ haben kein Ergebnis. Die C-Bibliothek will eins ungleich 0: noch einmal versuchen.
static NEW_HANDLER: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
pub unsafe extern "C" fn call_new_handler(_size: usize) -> i32 {
    match NEW_HANDLER.load(core::sync::atomic::Ordering::Acquire) {
        0 => return 0,
        handler => core::mem::transmute::<usize, extern "C" fn()>(handler)(),
    }
    1
}
//= ?set_new_handler@std@@YAP6AXXZP6AXXZ@Z
pub unsafe extern "C" fn set_new_handler(handler: usize) -> usize {
    let old = NEW_HANDLER.swap(handler, core::sync::atomic::Ordering::AcqRel);
    _set_new_handler(if handler == 0 { 0 } else { call_new_handler as *const () as usize });
    old
}
/// `set_new_handler(0)`, geschrieben mit einer Zahl. Etwas anderes ging damit nie.
//= 2010: ?set_new_handler@std@@YAP6AXXZH@Z
#[cfg(v2010)]
pub unsafe extern "C" fn clear_new_handler(_none: i32) -> usize {
    set_new_handler(0)
}
//= ?get_new_handler@std@@YAP6AXXZXZ
pub extern "C" fn get_new_handler() -> usize {
    NEW_HANDLER.load(core::sync::atomic::Ordering::Acquire)
}
//= ?uncaught_exception@std@@YA_NXZ
pub unsafe extern "C" fn uncaught_exception() -> bool {
    __uncaught_exceptions() > 0
}
//= ?uncaught_exceptions@std@@YAHXZ
pub unsafe extern "C" fn uncaught_exceptions() -> i32 {
    __uncaught_exceptions()
}
