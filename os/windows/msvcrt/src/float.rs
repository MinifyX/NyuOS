// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechenwerk einstellen, Besselfunktionen, komplexe Zahlen und Zahlen als Ziffernfolge.
use crate::*;
use alloc::{format, string::String, vec::Vec};
use base::text;
use format::Digits;
use core::{arch::asm, f64::consts::PI, ptr::null_mut};

// Rundung und aufgelaufene Fehler stehen im MXCSR. Die Nummern sind die von Microsoft.

fn control() -> u32 {
    let mut value = 0u32;
    unsafe { asm!("stmxcsr [{}]", in(reg) &mut value, options(nostack)) };
    value
}
fn set_control(value: u32) {
    unsafe { asm!("ldmxcsr [{}]", in(reg) &value, options(nostack)) };
}
/// Das alte Rechenwerk. 32-Bit-Programme benutzen beide, dort gelten Rundung und Genauigkeit für beide.
#[cfg(target_arch = "x86")]
mod unit {
    use core::arch::asm;
    pub fn control() -> u16 {
        let mut value = 0u16;
        unsafe { asm!("fnstcw [{}]", in(reg) &mut value, options(nostack)) };
        value
    }
    pub fn set_control(value: u16) {
        unsafe { asm!("fldcw [{}]", in(reg) &value, options(nostack)) };
    }
    /// Aufgelaufene Fehler, an denselben Stellen wie im MXCSR
    pub fn flags() -> u32 {
        let mut value = 0u16;
        unsafe { asm!("fnstsw [{}]", in(reg) &mut value, options(nostack)) };
        u32::from(value & 0x3f)
    }
    pub fn clear() {
        unsafe { asm!("fnclex", options(nostack)) };
    }
}
/// Genauigkeit: 0x20000 = 24 Bit, 0x10000 = 53, 0 = 64
#[cfg(target_arch = "x86")]
const PRECISION: u32 = 0x3_0000;
/// ungültig, winzig, durch 0, zu groß, zu klein, gerundet: Stelle im MXCSR ist die im Feld
const FLAGS: [u32; 6] = [0x10, 0x8_0000, 8, 4, 2, 1];
fn to_flags(simd: u32) -> u32 {
    (0..6).filter(|i| simd >> i & 1 != 0).map(|i| FLAGS[i]).sum()
}
fn from_flags(flags: u32) -> u32 {
    (0..6).filter(|&i| flags & FLAGS[i] != 0).map(|i| 1 << i).sum()
}
const MASKED: u32 = 0x8_001f;
const ROUNDING: u32 = 0x300;
/// Winzige Zahlen werden zu 0: DAZ und FTZ
const TINY: u32 = 0x300_0000;
const BOTH_TINY: u32 = 0x8040;

fn current() -> u32 {
    let simd = control();
    let tiny = match simd & BOTH_TINY {
        BOTH_TINY => 0x100_0000,
        0x40 => 0x200_0000,
        0x8000 => 0x300_0000,
        _ => 0,
    };
    #[cfg(target_arch = "x86")]
    let tiny = tiny | match unit::control() >> 8 & 3 {
        0 => 0x2_0000,
        2 => 0x1_0000,
        _ => 0,
    };
    MASKED | simd >> 5 & ROUNDING | tiny
}
/// Einstellen lassen sich Rundung und winzige Zahlen. Rechenfehler lösen nie eine Ausnahme aus, und die Genauigkeit
/// steht bei x64 fest, nur 32-Bit-Programme können sie ändern. Das Ergebnis sagt, was wirklich gilt.
#[bridge::export]
pub extern "C" fn _controlfp(new: u32, mask: u32) -> u32 {
    let wanted = current() & !mask | new & mask;
    let tiny = match wanted & TINY {
        0x100_0000 => BOTH_TINY,
        0x200_0000 => 0x40,
        0x300_0000 => 0x8000,
        _ => 0,
    };
    if mask != 0 {
        set_control(control() & !(BOTH_TINY | ROUNDING << 5) | (wanted & ROUNDING) << 5 | tiny);
        #[cfg(target_arch = "x86")]
        {
            let precision = match wanted & PRECISION {
                0x2_0000 => 0,
                0x1_0000 => 0x200,
                _ => 0x300,
            };
            unit::set_control(unit::control() & !0xf00 | precision | (wanted & ROUNDING) as u16 * 4);
        }
    }
    current()
}
#[bridge::export]
pub unsafe extern "C" fn _controlfp_s(to: *mut u32, new: u32, mask: u32) -> i32 {
    let value = _controlfp(new, mask);
    if !to.is_null() {
        to.write(value);
    }
    0
}
#[bridge::export]
pub extern "C" fn _set_controlfp(new: u32, mask: u32) {
    _controlfp(new, mask);
}
#[bridge::export]
pub extern "C" fn _statusfp() -> u32 {
    #[cfg(target_arch = "x86")]
    return to_flags(control() | unit::flags());
    #[cfg(not(target_arch = "x86"))]
    to_flags(control())
}
#[bridge::export]
pub extern "C" fn _clearfp() -> u32 {
    let old = _statusfp();
    set_control(control() & !0x3f);
    #[cfg(target_arch = "x86")]
    unit::clear();
    old
}
#[bridge::export]
pub extern "C" fn _fpreset() {
    let control = 0x27fu16;
    unsafe { asm!("fninit", "fldcw [{}]", in(reg) &control) };
    set_control(0x1f80);
}
#[bridge::export]
pub extern "C" fn fegetround() -> i32 {
    (current() & ROUNDING) as i32
}
#[bridge::export]
pub extern "C" fn fesetround(mode: i32) -> i32 {
    if mode as u32 & !ROUNDING != 0 {
        return 1;
    }
    _controlfp(mode as u32, ROUNDING);
    0
}
/// `fenv_t`: Einstellung und Fehler
#[repr(C)]
pub struct Environment {
    control: u32,
    status: u32,
}
const ALL: u32 = 0x1f;
#[bridge::export]
pub extern "C" fn fetestexcept(flags: i32) -> i32 {
    (_statusfp() & flags as u32 & ALL) as i32
}
#[bridge::export]
pub extern "C" fn feclearexcept(flags: i32) -> i32 {
    set_control(control() & !from_flags(flags as u32 & ALL));
    // Einzelne Fehler lassen sich im alten Rechenwerk nicht löschen: Die übrigen kommen ins andere.
    #[cfg(target_arch = "x86")]
    {
        set_control(control() | unit::flags() & !from_flags(flags as u32 & ALL));
        unit::clear();
    }
    0
}
#[bridge::export]
pub extern "C" fn feraiseexcept(flags: i32) -> i32 {
    set_control(control() | from_flags(flags as u32 & ALL));
    0
}
#[bridge::export]
pub unsafe extern "C" fn fegetexceptflag(to: *mut u32, flags: i32) -> i32 {
    to.write(fetestexcept(flags) as u32);
    0
}
#[bridge::export]
pub unsafe extern "C" fn fesetexceptflag(from: *const u32, flags: i32) -> i32 {
    feclearexcept(flags);
    feraiseexcept(from.read() as i32 & flags)
}
#[bridge::export]
pub unsafe extern "C" fn fegetenv(to: *mut Environment) -> i32 {
    to.write(Environment { control: current(), status: _statusfp() });
    0
}
#[bridge::export]
pub unsafe extern "C" fn fesetenv(from: *const Environment) -> i32 {
    _controlfp((*from).control, ROUNDING | TINY);
    feclearexcept(ALL as i32);
    feraiseexcept((*from).status as i32)
}
#[bridge::export]
pub unsafe extern "C" fn feholdexcept(to: *mut Environment) -> i32 {
    fegetenv(to);
    _clearfp();
    0
}
#[bridge::export]
pub unsafe extern "C" fn feupdateenv(from: *const Environment) -> i32 {
    let raised = _statusfp();
    fesetenv(from);
    feraiseexcept(raised as i32)
}
#[bridge::export]
pub extern "C" fn __fpecode() -> *mut i32 {
    &mut own().float_error
}
#[bridge::export]
pub extern "C" fn __pxcptinfoptrs() -> *mut nt::Word {
    &mut own().signal_details
}

// Vergleiche und Kleinigkeiten

/// 1 = kleiner, 2 = gleich, 4 = größer, 0 = nicht vergleichbar
#[bridge::export]
pub extern "C" fn _dpcomp(x: f64, y: f64) -> i32 {
    match x.partial_cmp(&y) {
        None => 0,
        Some(order) => 1 << (order as i32 + 1),
    }
}
#[bridge::export]
pub extern "C" fn _fdpcomp(x: f32, y: f32) -> i32 {
    _dpcomp(x.into(), y.into())
}
#[bridge::export]
pub extern "C" fn _fpclassf(x: f32) -> i32 {
    let small = x.is_subnormal();
    let kind = math::_fpclass(x.into());
    match kind {
        8 if small => 0x10,
        0x100 if small => 0x80,
        _ => kind,
    }
}
#[bridge::export]
pub extern "C" fn _chgsignf(x: f32) -> f32 {
    -x
}
#[bridge::export]
pub extern "C" fn nanf(_text: *const u8) -> f32 {
    f32::NAN
}
#[bridge::export]
pub extern "C" fn ilogbf(x: f32) -> i32 {
    math::ilogb(x.into())
}
#[bridge::export]
pub extern "C" fn nexttowardf(x: f32, y: f64) -> f32 {
    let wide = f64::from(x);
    if wide == y || x.is_nan() || y.is_nan() {
        return if wide == y { y as f32 } else { f32::NAN };
    }
    math::nextafterf(x, if y > wide { f32::INFINITY } else { f32::NEG_INFINITY })
}
/// Rest wie bei `remainder`, dazu die letzten Stellen des Quotienten mit seinem Vorzeichen
#[bridge::export]
pub unsafe extern "C" fn remquo(x: f64, y: f64, quotient: *mut i32) -> f64 {
    let rest = math::remainder(x, y);
    quotient.write(0);
    if rest.is_finite() && y.is_finite() {
        // Rest bei 8y: zwischen 0 und 8 passt der Quotient genau.
        let part = if y.abs() < f64::MAX / 8.0 { math::fmod(x.abs(), 8.0 * y.abs()) } else { x.abs() };
        let other = if x.is_sign_negative() { -rest } else { rest };
        let count = math::rint((part - other) / y.abs()) as i32 & 7;
        quotient.write(if x.is_sign_negative() != y.is_sign_negative() { -count } else { count });
    }
    rest
}
#[bridge::export]
pub unsafe extern "C" fn remquof(x: f32, y: f32, quotient: *mut i32) -> f32 {
    remquo(x.into(), y.into(), quotient) as f32
}

// Besselfunktionen

/// J0, J1, … bis mindestens `most`. Von oben herab gerechnet, da wachsen Fehler nicht. Den Maßstab liefert
/// J0 + 2·J2 + 2·J4 + … = 1.
fn all_orders(x: f64, most: usize) -> Vec<f64> {
    let start = ((x as usize).max(most) + 40 + math::sqrt(40.0 * x.max(most as f64)) as usize) & !1;
    let mut values = alloc::vec![0.0; start + 2];
    values[start] = 1e-300;
    let mut sum = 0.0;
    for n in (1..=start).rev() {
        values[n - 1] = 2.0 * n as f64 / x * values[n] - values[n + 1];
        if values[n - 1].abs() > 1e250 {
            values[n - 1..].iter_mut().for_each(|value| *value *= 1e-250);
            sum *= 1e-250;
        }
        if n % 2 == 1 {
            sum += if n == 1 { values[0] } else { 2.0 * values[n - 1] };
        }
    }
    // Der Anfangswert selbst ist bedeutungslos klein und fehlt in der Summe.
    values.iter_mut().for_each(|value| *value /= sum);
    values
}
/// J und Y der Ordnung 0 oder 1 für große x: Schwingung mit einer Reihe in 1/x
fn far(x: f64, order: f64) -> (f64, f64) {
    let (mut p, mut q, mut term) = (0.0, 0.0, 1.0f64);
    for k in 0..40 {
        match k % 4 {
            0 => p += term,
            1 => q += term,
            2 => p -= term,
            _ => q -= term,
        }
        let odd = 2.0 * k as f64 + 1.0;
        let next = term * (4.0 * order * order - odd * odd) / (8.0 * (k + 1) as f64 * x);
        if next.abs() >= term.abs() || next.abs() < 1e-18 {
            break;
        }
        term = next;
    }
    // cos und sin von x - (2n+1)·pi/4, ohne x vorher zu runden
    let (s, c) = (math::sin(x), math::cos(x));
    let (cosine, sine) = if order == 0.0 { (c + s, s - c) } else { (s - c, -s - c) };
    let scale = 1.0 / math::sqrt(PI * x);
    (scale * (p * cosine - q * sine), scale * (p * sine + q * cosine))
}
const FAR: f64 = 25.0;
fn first_kind(order: usize, x: f64) -> f64 {
    if x == 0.0 {
        return if order == 0 { 1.0 } else { 0.0 };
    }
    if x < FAR || order as f64 > x {
        return all_orders(x, order)[order];
    }
    if order < 2 {
        return far(x, order as f64).0;
    }
    let (mut before, mut value) = (far(x, 0.0).0, far(x, 1.0).0);
    for n in 1..order {
        (before, value) = (value, 2.0 * n as f64 / x * value - before);
    }
    value
}
fn second_kind(order: usize, x: f64) -> f64 {
    let (zero, one) = if x >= FAR {
        (far(x, 0.0).1, far(x, 1.0).1)
    } else {
        // Neumanns Reihen über die J, mit der Eulerschen Konstante
        let j = all_orders(x, 2);
        let base = math::log(x / 2.0) + 0.577_215_664_901_532_9;
        let (mut zero, mut one) = (0.0, 0.0);
        for k in (1..(j.len() - 1) / 2).rev() {
            let (n, sign) = (k as f64, if k % 2 == 0 { 1.0 } else { -1.0 });
            zero += sign * j[2 * k] / n;
            one += sign * (2.0 * n + 1.0) / (n * (n + 1.0)) * j[2 * k + 1];
        }
        (2.0 / PI * (base * j[0] - 2.0 * zero), 2.0 / PI * ((base - 1.0) * j[1] - j[0] / x - one))
    };
    if order == 0 {
        return zero;
    }
    let (mut before, mut value) = (zero, one);
    for n in 1..order {
        (before, value) = (value, 2.0 * n as f64 / x * value - before);
        if value.is_infinite() {
            break;
        }
    }
    value
}
/// Für noch größere Zahlen ist vom Ergebnis keine Stelle mehr sicher.
const TOO_FAR: f64 = 1e15;
const MOST_ORDERS: i32 = 1 << 20;
#[bridge::export]
pub extern "C" fn _jn(order: i32, x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x.abs() > TOO_FAR || order.unsigned_abs() > MOST_ORDERS as u32 {
        return 0.0;
    }
    let value = first_kind(order.unsigned_abs() as usize, x.abs());
    if order % 2 != 0 && (order < 0) != (x < 0.0) { -value } else { value }
}
#[bridge::export]
pub extern "C" fn _yn(order: i32, x: f64) -> f64 {
    if x.is_nan() {
        return x;
    }
    if x <= 0.0 {
        set_errno(if x == 0.0 { code::ERANGE } else { 33 });
        return if x == 0.0 { f64::NEG_INFINITY } else { f64::NAN };
    }
    if x > TOO_FAR {
        return 0.0;
    }
    let value = second_kind(order.unsigned_abs().min(MOST_ORDERS as u32) as usize, x);
    if order < 0 && order % 2 != 0 { -value } else { value }
}
macro_rules! orders {
    ($($name:ident $of:ident $order:literal;)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name(x: f64) -> f64 {
            $of($order, x)
        }
    )* };
}
orders! { _j0 _jn 0; _j1 _jn 1; _y0 _yn 0; _y1 _yn 1; }

// Komplexe Zahlen

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Complex<T>(T, T);
#[bridge::export]
pub extern "C" fn _Cbuild(real: f64, imaginary: f64) -> Complex<f64> {
    Complex(real, imaginary)
}
#[bridge::export]
pub extern "C" fn _FCbuild(real: f32, imaginary: f32) -> Complex<f32> {
    Complex(real, imaginary)
}
macro_rules! parts {
    ($($real:ident $imaginary:ident $angle:ident $kind:ty: $atan2:ident;)*) => { $(
        #[bridge::export]
        pub extern "C" fn $real(z: Complex<$kind>) -> $kind {
            z.0
        }
        #[bridge::export]
        pub extern "C" fn $imaginary(z: Complex<$kind>) -> $kind {
            z.1
        }
        #[bridge::export]
        pub extern "C" fn $angle(z: Complex<$kind>) -> $kind {
            math::$atan2(z.1, z.0)
        }
    )* };
}
parts! { creal cimag carg f64: atan2; crealf cimagf cargf f32: atan2f; }
#[bridge::export]
pub extern "C" fn cexp(z: Complex<f64>) -> Complex<f64> {
    let size = math::exp(z.0);
    if z.1 == 0.0 {
        return Complex(size, z.1);
    }
    Complex(size * math::cos(z.1), size * math::sin(z.1))
}
#[bridge::export]
pub extern "C" fn _cabs(z: Complex<f64>) -> f64 {
    math::hypot(z.0, z.1)
}

// Zahlen als Ziffern ohne Komma, dazu wo es hingehört

/// `count` Ziffern ab der ersten, die nicht 0 ist, oder bei `after` so viele hinter dem Komma
fn digits(value: f64, count: i32, after: bool) -> (String, i32) {
    let count = count.clamp(-400, 1000);
    let digits = Digits::new(value);
    let point = digits.point;
    let mut digits = digits.round(if after { point + count } else { count });
    if !after {
        digits.text.truncate(count.max(0) as usize);
    }
    (String::from_utf8(digits.text).unwrap_or_default(), digits.point)
}
unsafe fn describe(value: f64, count: i32, after: bool, point: *mut i32, negative: *mut i32) -> String {
    let (text, at) = digits(value, count, after);
    point.write(at);
    negative.write((value.is_sign_negative() && !value.is_nan()).into());
    text
}
unsafe fn give(text: &str, to: *mut u8, room: usize) -> i32 {
    if to.is_null() || room == 0 {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    if text.len() >= room {
        to.write(0);
        set_errno(code::ERANGE);
        return code::ERANGE;
    }
    string::put(to, text.as_bytes(), Some(0));
    0
}
/// Der Text gilt bis zum nächsten Aufruf im selben Thread.
fn lend(text: String) -> *mut u8 {
    let place = &mut own().digits;
    *place = text.into_bytes();
    place.push(0);
    place.as_mut_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn _ecvt(value: f64, count: i32, point: *mut i32, negative: *mut i32) -> *mut u8 {
    lend(describe(value, count, false, point, negative))
}
#[bridge::export]
pub unsafe extern "C" fn _fcvt(value: f64, count: i32, point: *mut i32, negative: *mut i32) -> *mut u8 {
    lend(describe(value, count, true, point, negative))
}
#[bridge::export]
pub unsafe extern "C" fn _ecvt_s(to: *mut u8, room: usize, value: f64, count: i32, point: *mut i32, negative: *mut i32)
    -> i32 {
    give(&describe(value, count, false, point, negative), to, room)
}
#[bridge::export]
pub unsafe extern "C" fn _fcvt_s(to: *mut u8, room: usize, value: f64, count: i32, point: *mut i32, negative: *mut i32)
    -> i32 {
    give(&describe(value, count, true, point, negative), to, room)
}
fn general(value: f64, count: i32) -> String {
    let count = count.clamp(0, 1000);
    let digits = Digits::new(value);
    let place = digits.point - 1;
    let (mut number, tail) = if place < -1 || place > count - 1 {
        let (number, power) = digits.power((count - 1).max(0) as usize, false);
        (if count == 0 { String::new() } else { number }, format::exponent(power, 3))
    } else {
        (digits.fixed((count - 1 - place) as usize, false), String::new())
    };
    if number.contains('.') {
        // Nullen am Ende fallen weg, der Punkt bleibt.
        number.truncate(number.trim_end_matches('0').len());
    }
    format!("{}{number}{tail}", if value.is_sign_negative() { "-" } else { "" })
}
#[bridge::export]
pub unsafe extern "C" fn _gcvt(value: f64, count: i32, to: *mut u8) -> *mut u8 {
    string::put(to, general(value, count).as_bytes(), Some(0));
    to
}
#[bridge::export]
pub unsafe extern "C" fn _gcvt_s(to: *mut u8, room: usize, value: f64, count: i32) -> i32 {
    give(&general(value, count), to, room)
}
/// 0 = gelesen, 3 = zu groß, 4 = zu klein
unsafe fn read(text: *const u8, limit: f64) -> (f64, i32) {
    let old = core::mem::take(&mut own().errno);
    let value = string::strtod(text, null_mut());
    own().errno = old;
    let nothing = text::slice(text).iter().find(|c| c.is_ascii_digit() && **c != b'0').is_none();
    (value, if value.abs() > limit { 3 } else if value == 0.0 && !nothing { 4 } else { 0 })
}
#[bridge::export]
pub unsafe extern "C" fn _atodbl(to: *mut f64, text: *const u8) -> i32 {
    let (value, result) = read(text, f64::MAX);
    to.write(value);
    result
}
#[bridge::export]
pub unsafe extern "C" fn _atoflt(to: *mut f32, text: *const u8) -> i32 {
    let (value, result) = read(text, f32::MAX.into());
    to.write(value as f32);
    if result == 0 && value != 0.0 && value as f32 == 0.0 { 4 } else { result }
}
#[no_mangle]
pub static _HUGE: f64 = f64::INFINITY;
