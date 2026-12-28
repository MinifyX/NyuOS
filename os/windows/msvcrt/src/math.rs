// SPDX-License-Identifier: GPL-2.0-or-later
//! Mathematik. Die schwierigen Funktionen rechnet das alte Rechenwerk der CPU mit 64 Bit
//! Genauigkeit statt 53, dadurch stimmt das gerundete Ergebnis fast immer bis zur letzten
//! Stelle.
use crate::*;
use core::{arch::asm, f64::consts};

const EDOM: i32 = 33;
/// 64 Bit Genauigkeit, keine Ausnahmen. Üblich sind bei Windows nur 53 Bit.
const EXACT: u16 = 0x37f;

/// Rechnet auf dem Stapel des Rechenwerks. Erst kommen die Werte darauf, der letzte zuoberst,
/// am Ende steht dort das Ergebnis.
macro_rules! x87 {
    ([$($value:expr),*] $($code:literal),* $(; $name:ident = $constant:expr)*) => {{
        // Hinter den Werten: das Ergebnis, die alte und die genaue Einstellung. Alles über ein Register, mit 32 Bit sind sie knapp.
        const PLACE: usize = 8 * [$(stringify!($value)),*].len();
        let mut all = Packed { values: [$($value as f64),*], work: Work { result: 0.0, old: 0, exact: EXACT } };
        #[allow(unused_unsafe)]
        unsafe {
            asm!("fnstcw [{v} + {place} + 8]", "fldcw [{v} + {place} + 10]", $($code,)* "fstp qword ptr [{v} + {place}]",
                "fldcw [{v} + {place} + 8]", v = in(reg) &mut all, place = const PLACE,
                $($name = in(reg) $constant,)*
                out("ax") _, out("st(0)") _, out("st(1)") _, out("st(2)") _, out("st(3)") _, out("st(4)") _,
                out("st(5)") _, out("st(6)") _, out("st(7)") _, options(nostack));
        }
        all.work.result
    }};
}
#[repr(C)]
struct Packed<const N: usize> {
    values: [f64; N],
    work: Work,
}
#[repr(C)]
struct Work {
    result: f64,
    old: u16,
    exact: u16,
}
#[repr(C, align(16))]
struct Extended([u64; 2]);
// ln 2 und pi/2 in Teilen: Alle außer dem letzten haben hinten so viele Nullen, dass ein
// Vielfaches davon genau bleibt.
static LN2: [Extended; 2] = [Extended([0xb172_17f7_0000_0000, 0x3ffe]), Extended([0xd1cf_79ab_c9e3_b398, 0x3fde])];
static HALF_PI: [Extended; 3] = [Extended([0xc90f_daa2_0000_0000, 0x3fff]), Extended([0x85a3_08d0_0000_0000, 0x3fdd]),
    Extended([0xc4c6_628b_80dc_1cd1, 0x3fbf])];
/// 2/pi: 64 Nullen vor dem Komma und die ersten 1344 Stellen dahinter
static TWO_BY_PI: [u64; 22] = [
    0, 0xa2f9_836e_4e44_1529, 0xfc27_57d1_f534_ddc0, 0xdb62_9599_3c43_9041, 0xfe51_63ab_debb_c561,
    0xb724_6e3a_424d_d2e0, 0x0649_2eea_09d1_921c, 0xfe1d_eb1c_b129_a73e, 0xe882_35f5_2ebb_4484,
    0xe99c_7026_b45f_7e41, 0x3991_d639_8353_39f4, 0x9c84_5f8b_bdf9_283b, 0x1ff8_97ff_de05_980f,
    0xef2f_118b_5a0a_6d1f, 0x6d36_7ecf_27cb_09b7, 0x4f46_3f66_9e5f_ea2d, 0x7527_bac7_ebe5_f17b,
    0x3d07_39f7_8a52_92ea, 0x6bfb_5fb1_1f8d_5d08, 0x5603_3046_fc7b_6bab, 0xf0cf_bc20_9af4_361d,
    0xa9e3_9161_5ee6_1b08,
];

fn domain() -> f64 {
    set_errno(EDOM);
    f64::NAN
}
fn range(value: f64) -> f64 {
    set_errno(code::ERANGE);
    value
}
/// Zu groß oder zu klein für das Ergebnis
fn checked(value: f64) -> f64 {
    if value.is_infinite() || value == 0.0 { range(value) } else { value }
}

/// Viertel des Kreises und der Rest davon, zwischen -pi/4 und pi/4, in zwei Zahlen
fn quarter(x: f64) -> (u8, f64, f64) {
    if x.abs() > 2_147_483_648.0 {
        return far_quarter(x);
    }
    let turns = rint(x * consts::FRAC_2_PI);
    // Der zweite Durchgang findet, was in der ersten Zahl keinen Platz hatte.
    let reduce = |known: f64| x87!([x, turns, known] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]",
        "fld tbyte ptr [{pi}]", "fmul st(0), st(1)", "fsubp st(2), st(0)",
        "fld tbyte ptr [{pi} + 16]", "fmul st(0), st(1)", "fsubp st(2), st(0)", "fxch st(1)", "fsub qword ptr [{v} + 16]",
        "fxch st(1)", "fld tbyte ptr [{pi} + 32]", "fmulp st(1), st(0)", "fsubp st(1), st(0)"; pi = HALF_PI.as_ptr());
    let rest = reduce(0.0);
    ((turns as i64 & 3) as u8, rest, reduce(rest))
}
/// Dasselbe für große Zahlen. Von `x * 2/pi` zählen nur die letzten zwei Stellen vor dem Komma
/// und die dahinter, alles davor sind ganze Umdrehungen.
fn far_quarter(x: f64) -> (u8, f64, f64) {
    let bits = x.to_bits();
    let (value, exponent) = (bits & (1 << 52) - 1 | 1 << 52, (bits >> 52 & 0x7ff) as usize);
    let first = exponent + 64 - 2 - 1075;
    let word = |i: usize| {
        let (at, shift) = (first / 64 + i, first % 64);
        if shift == 0 { TWO_BY_PI[at] } else { TWO_BY_PI[at] << shift | TWO_BY_PI[at + 1] >> (64 - shift) }
    };
    let (mut product, mut carry) = ([0u64; 4], 0u128);
    for i in (0..4).rev() {
        carry += u128::from(word(i)) * u128::from(value);
        product[i] = carry as u64;
        carry >>= 64;
    }
    let mut turns = (product[0] >> 62) as u8;
    let mut rest = (u128::from(product[0]) << 64 | u128::from(product[1])) << 2 | u128::from(product[2] >> 62);
    let up = rest >> 127 != 0;
    if up {
        turns += 1;
        rest = rest.wrapping_neg();
    }
    // Zwei Zahlen zu 53 Stellen, der Anfang ohne führende Nullen
    let zeros = rest.leading_zeros();
    let shifted = rest << zeros;
    let scale = |part: u128, below: u32| math_scale((part >> 75) as f64, 75i32 - 128 - (zeros + below) as i32);
    let (high, low) = (scale(shifted, 0), scale(shifted << 53, 53));
    let sign = if up { -1.0 } else { 1.0 };
    let turn = |known: f64| x87!([high, low, known] "fld qword ptr [{v} + 8]", "fadd qword ptr [{v}]", "fld tbyte ptr [{pi} + 32]",
        "fld tbyte ptr [{pi} + 16]", "faddp st(1), st(0)", "fld tbyte ptr [{pi}]", "faddp st(1), st(0)", "fmulp st(1), st(0)",
        "fsub qword ptr [{v} + 16]"; pi = HALF_PI.as_ptr());
    let angle = turn(0.0);
    let (angle, small) = (sign * angle, sign * turn(angle));
    if x > 0.0 { (turns & 3, angle, small) } else { (turns.wrapping_neg() & 3, -angle, -small) }
}
fn math_scale(x: f64, exponent: i32) -> f64 {
    x87!([f64::from(exponent), x] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "fscale", "fstp st(1)")
}
/// Sinus oder Cosinus von `rest + small`, beide zusammen sind genauer als eine Zahl.
fn wave(quarter: u8, rest: f64, small: f64) -> f64 {
    let value = if quarter & 1 == 0 {
        x87!([rest, small] "fld qword ptr [{v}]", "fadd qword ptr [{v} + 8]", "fsin")
    } else {
        x87!([rest, small] "fld qword ptr [{v}]", "fadd qword ptr [{v} + 8]", "fcos")
    };
    if quarter & 2 == 0 { value } else { -value }
}
#[bridge::export]
pub extern "C" fn sin(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() { x } else { domain() };
    }
    if x == 0.0 {
        return x;
    }
    let (at, rest, small) = quarter(x);
    wave(at, rest, small)
}
#[bridge::export]
pub extern "C" fn cos(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() { x } else { domain() };
    }
    let (at, rest, small) = quarter(x);
    wave(at + 1, rest, small)
}
#[bridge::export]
pub extern "C" fn tan(x: f64) -> f64 {
    if !x.is_finite() {
        return if x.is_nan() { x } else { domain() };
    }
    if x == 0.0 {
        return x;
    }
    let (at, rest, small) = quarter(x);
    if at & 1 == 0 {
        x87!([rest, small] "fld qword ptr [{v}]", "fadd qword ptr [{v} + 8]", "fptan", "fstp st(0)")
    } else {
        x87!([rest, small] "fld qword ptr [{v}]", "fadd qword ptr [{v} + 8]", "fptan", "fdivrp st(1), st(0)", "fchs")
    }
}
#[bridge::export]
pub extern "C" fn atan2(y: f64, x: f64) -> f64 {
    x87!([y, x] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "fpatan")
}
#[bridge::export]
pub extern "C" fn atan(x: f64) -> f64 {
    atan2(x, 1.0)
}
#[bridge::export]
pub extern "C" fn asin(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return domain();
    }
    x87!([x] "fld qword ptr [{v}]", "fld1", "fadd st(0), st(1)", "fld1", "fsub st(0), st(2)", "fmulp st(1), st(0)",
        "fsqrt", "fpatan")
}
#[bridge::export]
pub extern "C" fn acos(x: f64) -> f64 {
    if x.abs() > 1.0 {
        return domain();
    }
    x87!([x] "fld qword ptr [{v}]", "fld1", "fadd st(0), st(1)", "fld1", "fsub st(0), st(2)", "fmulp st(1), st(0)",
        "fsqrt", "fxch st(1)", "fpatan")
}
#[bridge::export]
pub extern "C" fn sqrt(x: f64) -> f64 {
    if x < 0.0 {
        return domain();
    }
    #[cfg(target_arch = "x86")]
    use core::arch::x86::*;
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::*;
    unsafe { _mm_cvtsd_f64(_mm_sqrt_sd(_mm_setzero_pd(), _mm_set_sd(x))) }
}

/// `e^x - less` für `less` gleich 0 oder 1
fn exponential(x: f64, less: f64) -> f64 {
    let whole = rint(x * consts::LOG2_E);
    x87!([x, whole, less] "fld qword ptr [{v} + 8]", "fld qword ptr [{v}]", "fld tbyte ptr [{ln}]", "fmul st(0), st(2)",
        "fsubp st(1), st(0)", "fld tbyte ptr [{ln} + 16]", "fmul st(0), st(2)", "fsubp st(1), st(0)",
        "fldl2e", "fmulp st(1), st(0)", "f2xm1", "fld1", "faddp st(1), st(0)", "fscale", "fstp st(1)",
        "fsub qword ptr [{v} + 16]"; ln = LN2.as_ptr())
}
#[bridge::export]
pub extern "C" fn exp(x: f64) -> f64 {
    match x {
        _ if x.is_nan() || x == f64::INFINITY => x,
        f64::NEG_INFINITY => 0.0,
        _ => checked(exponential(x.clamp(-2000.0, 2000.0), 0.0)),
    }
}
#[bridge::export]
pub extern "C" fn expm1(x: f64) -> f64 {
    match x {
        _ if x.is_nan() || x == f64::INFINITY || x == 0.0 => x,
        _ if x.abs() < 0.34 => x87!([x] "fldl2e", "fmul qword ptr [{v}]", "f2xm1"),
        _ if x < -80.0 => -1.0,
        _ if x > 2000.0 => range(f64::INFINITY),
        _ => {
            let value = exponential(x, 1.0);
            if value.is_infinite() { range(value) } else { value }
        }
    }
}
#[bridge::export]
pub extern "C" fn exp2(x: f64) -> f64 {
    power(2.0, x)
}

/// `factor * log2(x)`, der Faktor kommt vom Rechenwerk
macro_rules! logarithm {
    ($name:ident $factor:literal) => {
        #[bridge::export]
        pub extern "C" fn $name(x: f64) -> f64 {
            match x {
                _ if x.is_nan() || x == f64::INFINITY => x,
                0.0 => range(f64::NEG_INFINITY),
                _ if x < 0.0 => domain(),
                _ => x87!([x] $factor, "fld qword ptr [{v}]", "fyl2x"),
            }
        }
    };
}
logarithm!(log "fldln2");
logarithm!(log10 "fldlg2");
logarithm!(log2 "fld1");
#[bridge::export]
pub extern "C" fn log1p(x: f64) -> f64 {
    match x {
        _ if x.is_nan() || x == f64::INFINITY || x == 0.0 => x,
        -1.0 => range(f64::NEG_INFINITY),
        _ if x < -1.0 => domain(),
        _ if x.abs() < 0.29 => x87!([x] "fldln2", "fld qword ptr [{v}]", "fyl2xp1"),
        _ => x87!([x] "fldln2", "fld1", "fadd qword ptr [{v}]", "fyl2x"),
    }
}

#[bridge::export]
pub extern "C" fn pow(x: f64, y: f64) -> f64 {
    power(x, y)
}
/// Der eigene Name muss sein: Aus `pow(2, x)` macht der Übersetzer sonst `exp2(x)`, das wieder
/// hier landet.
fn power(x: f64, y: f64) -> f64 {
    let whole = y == trunc(y);
    let odd = whole && y.abs() < 9_007_199_254_740_992.0 && y as i64 & 1 == 1;
    if y == 0.0 || x == 1.0 {
        return 1.0;
    }
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    let sign = if odd && x.is_sign_negative() { -1.0 } else { 1.0 };
    if y.is_infinite() {
        return match (x.abs(), y > 0.0) {
            (1.0, _) => 1.0,
            (size, up) => if (size > 1.0) == up { f64::INFINITY } else { 0.0 },
        };
    }
    if x == 0.0 || x.is_infinite() {
        if x == 0.0 && y < 0.0 {
            return range(sign * f64::INFINITY);
        }
        return sign * if (x == 0.0) == (y > 0.0) { 0.0 } else { f64::INFINITY };
    }
    if x < 0.0 && !whole {
        return domain();
    }
    let size = x.abs();
    if whole && y.abs() <= 64.0 {
        // Malnehmen ist genauer, und ganze Zahlen kommen genau heraus.
        let count = y.abs() as usize;
        let product = if y > 0.0 {
            x87!([size] "fld qword ptr [{v}]", "fld1", "mov eax, {n:e}", "2:", "fmul st(0), st(1)", "dec eax", "jnz 2b", "fstp st(1)";
                n = count)
        } else {
            x87!([size] "fld qword ptr [{v}]", "fld1", "mov eax, {n:e}", "2:", "fmul st(0), st(1)", "dec eax", "jnz 2b", "fstp st(1)",
                "fld1", "fdivrp st(1), st(0)"; n = count)
        };
        return checked(sign * product);
    }
    // log2 wird in Exponent und Rest geteilt, sonst fehlten bei großen Ergebnissen hinten Stellen.
    let (part, exponent) = split(size);
    let (part, exponent) = if part < consts::FRAC_1_SQRT_2 { (part * 2.0, exponent - 1) } else { (part, exponent) };
    let near = y * (f64::from(exponent) + log2(part));
    if near.abs() > 1100.0 {
        return range(if near > 0.0 { sign * f64::INFINITY } else { sign * 0.0 });
    }
    let whole = rint(near);
    // `y * exponent` stimmt genau: 53 und 11 Bit passen in 64.
    let value = x87!([y, part, f64::from(exponent), whole] "fld qword ptr [{v} + 24]",
        "fld qword ptr [{v}]", "fmul qword ptr [{v} + 16]", "fsub st(0), st(1)",
        "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "fyl2x", "faddp st(1), st(0)",
        "f2xm1", "fld1", "faddp st(1), st(0)", "fscale", "fstp st(1)");
    checked(sign * value)
}
#[bridge::export]
pub extern "C" fn cbrt(x: f64) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    let guess = power(x.abs(), 1.0 / 3.0);
    let better = x87!([x.abs(), guess, 3.0] "fld qword ptr [{v}]", "fdiv qword ptr [{v} + 8]", "fdiv qword ptr [{v} + 8]",
        "fsub qword ptr [{v} + 8]", "fdiv qword ptr [{v} + 16]", "fadd qword ptr [{v} + 8]");
    better.copysign(x)
}
#[bridge::export]
pub extern "C" fn hypot(x: f64, y: f64) -> f64 {
    if x.is_infinite() || y.is_infinite() {
        return f64::INFINITY;
    }
    let value = x87!([x, y] "fld qword ptr [{v}]", "fmul st(0), st(0)", "fld qword ptr [{v} + 8]", "fmul st(0), st(0)",
        "faddp st(1), st(0)", "fsqrt");
    if value.is_infinite() { range(value) } else { value }
}

#[bridge::export]
pub extern "C" fn sinh(x: f64) -> f64 {
    let size = x.abs();
    let value = if size < 1.0 {
        let e = expm1(size);
        (e + e / (e + 1.0)) / 2.0
    } else {
        cosh_of(size, -0.5)
    };
    value.copysign(x)
}
/// `e^x / 2 + part * e^-x`
fn cosh_of(size: f64, part: f64) -> f64 {
    if size > 709.0 {
        let half = exp(size / 2.0);
        let value = half / 2.0 * half;
        return if value.is_infinite() && size.is_finite() { range(value) } else { value };
    }
    let e = exponential(size, 0.0);
    e / 2.0 + part / e
}
#[bridge::export]
pub extern "C" fn cosh(x: f64) -> f64 {
    cosh_of(x.abs(), 0.5)
}
#[bridge::export]
pub extern "C" fn tanh(x: f64) -> f64 {
    let size = x.abs();
    if x.is_nan() || x == 0.0 {
        return x;
    }
    let value = if size > 22.0 {
        1.0
    } else {
        let e = expm1(2.0 * size);
        e / (e + 2.0)
    };
    value.copysign(x)
}
#[bridge::export]
pub extern "C" fn asinh(x: f64) -> f64 {
    let size = x.abs();
    let value = match size {
        _ if !x.is_finite() || x == 0.0 => return x,
        _ if size > 1e9 => log(size) + consts::LN_2,
        _ => log1p(size + size * size / (1.0 + sqrt(1.0 + size * size))),
    };
    value.copysign(x)
}
#[bridge::export]
pub extern "C" fn acosh(x: f64) -> f64 {
    match x {
        _ if x < 1.0 => domain(),
        _ if x > 1e9 => log(x) + consts::LN_2,
        _ => log1p(x - 1.0 + sqrt((x - 1.0) * (x + 1.0))),
    }
}
#[bridge::export]
pub extern "C" fn atanh(x: f64) -> f64 {
    let size = x.abs();
    match size {
        _ if x == 0.0 => x,
        1.0 => range(f64::INFINITY.copysign(x)),
        _ if size > 1.0 => domain(),
        _ => (log1p(2.0 * size / (1.0 - size)) / 2.0).copysign(x),
    }
}

/// Rest mit dem Vorzeichen von `x` oder, bei `remainder`, der betragsmäßig kleinste. Beide genau.
#[bridge::export]
pub extern "C" fn fmod(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() || y == 0.0 {
        return domain();
    }
    if y.is_infinite() {
        return x;
    }
    x87!([y, x] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "2:", "fprem", "fnstsw ax", "test ah, 4", "jnz 2b",
        "fstp st(1)")
}
#[bridge::export]
pub extern "C" fn remainder(x: f64, y: f64) -> f64 {
    if x.is_nan() || y.is_nan() {
        return f64::NAN;
    }
    if x.is_infinite() || y == 0.0 {
        return domain();
    }
    if y.is_infinite() {
        return x;
    }
    x87!([y, x] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "2:", "fprem1", "fnstsw ax", "test ah, 4", "jnz 2b",
        "fstp st(1)")
}
#[bridge::export]
pub extern "C" fn trunc(x: f64) -> f64 {
    let bits = x.to_bits();
    match (bits >> 52 & 0x7ff) as i32 - 1023 {
        ..0 => 0f64.copysign(x),
        exponent @ 0..52 => f64::from_bits(bits & !((1 << (52 - exponent)) - 1)),
        _ => x,
    }
}
#[bridge::export]
pub extern "C" fn floor(x: f64) -> f64 {
    let whole = trunc(x);
    if whole > x { whole - 1.0 } else { whole }
}
#[bridge::export]
pub extern "C" fn ceil(x: f64) -> f64 {
    let whole = trunc(x);
    if whole < x { (whole + 1.0).copysign(x) } else { whole }
}
#[bridge::export]
pub extern "C" fn round(x: f64) -> f64 {
    let whole = trunc(x);
    if (x - whole).abs() >= 0.5 { whole + 1f64.copysign(x) } else { whole }
}
/// Rundet so, wie es mit `_controlfp` eingestellt ist, sonst halbe zur geraden Zahl. Ab 2^52 hat keine Zahl Nachkommastellen, das
/// Addieren wirft sie also weg.
#[bridge::export]
pub extern "C" fn rint(x: f64) -> f64 {
    const WHOLE: f64 = 4_503_599_627_370_496.0;
    if x.abs() < WHOLE { (x + WHOLE.copysign(x) - WHOLE.copysign(x)).copysign(x) } else { x + 0.0 }
}
#[bridge::export]
pub extern "C" fn nearbyint(x: f64) -> f64 {
    rint(x)
}
fn split(x: f64) -> (f64, i32) {
    let (x, shift) = if x.abs() < f64::MIN_POSITIVE { (x * 18_014_398_509_481_984.0, 54) } else { (x, 0) };
    let bits = x.to_bits();
    (f64::from_bits(bits & !(0x7ff << 52) | 1022 << 52), (bits >> 52 & 0x7ff) as i32 - 1022 - shift)
}
#[bridge::export]
pub unsafe extern "C" fn frexp(x: f64, exponent: *mut i32) -> f64 {
    let (part, e) = if x == 0.0 || !x.is_finite() { (x, 0) } else { split(x) };
    exponent.write(e);
    part
}
#[bridge::export]
pub extern "C" fn ldexp(x: f64, exponent: i32) -> f64 {
    if x == 0.0 || !x.is_finite() {
        return x;
    }
    checked(x87!([f64::from(exponent.clamp(-5000, 5000)), x] "fld qword ptr [{v}]", "fld qword ptr [{v} + 8]", "fscale",
        "fstp st(1)"))
}
/// `value * 2^exponent` mit nur einer Rundung
pub fn ldexp_whole(value: u64, exponent: i32) -> f64 {
    if value == 0 {
        return 0.0;
    }
    let parts = [(value >> 32) as f64, (value & 0xffff_ffff) as f64];
    checked(x87!([f64::from(exponent.clamp(-5000, 5000)), parts[0], parts[1], 4_294_967_296.0] "fld qword ptr [{v}]",
        "fld qword ptr [{v} + 8]", "fmul qword ptr [{v} + 24]", "fadd qword ptr [{v} + 16]", "fscale", "fstp st(1)"))
}
#[bridge::export]
pub extern "C" fn scalbn(x: f64, exponent: i32) -> f64 {
    ldexp(x, exponent)
}
#[bridge::export]
pub extern "C" fn scalbln(x: f64, exponent: i32) -> f64 {
    ldexp(x, exponent)
}
#[bridge::export]
pub unsafe extern "C" fn modf(x: f64, whole: *mut f64) -> f64 {
    whole.write(trunc(x));
    if x.is_infinite() { 0f64.copysign(x) } else { (x - trunc(x)).copysign(x) }
}
#[bridge::export]
pub extern "C" fn logb(x: f64) -> f64 {
    match x {
        0.0 => range(f64::NEG_INFINITY),
        _ if !x.is_finite() => x * x,
        _ => f64::from(split(x).1 - 1),
    }
}
#[bridge::export]
pub extern "C" fn ilogb(x: f64) -> i32 {
    match x {
        0.0 => i32::MIN,
        _ if !x.is_finite() => i32::MAX,
        _ => split(x).1 - 1,
    }
}
#[bridge::export]
pub extern "C" fn fabs(x: f64) -> f64 {
    x.abs()
}
#[bridge::export]
pub extern "C" fn copysign(x: f64, sign: f64) -> f64 {
    x.copysign(sign)
}
#[bridge::export]
pub extern "C" fn fmax(x: f64, y: f64) -> f64 {
    if x > y || y.is_nan() { x } else { y }
}
#[bridge::export]
pub extern "C" fn fmin(x: f64, y: f64) -> f64 {
    if x < y || y.is_nan() { x } else { y }
}
#[bridge::export]
pub extern "C" fn fdim(x: f64, y: f64) -> f64 {
    if x <= y { 0.0 } else { x - y }
}
/// `x * y + z` mit nur einer Rundung am Ende
#[bridge::export]
pub extern "C" fn fma(x: f64, y: f64, z: f64) -> f64 {
    let plain = x * y + z;
    if !plain.is_finite() || x * y == 0.0 || z == 0.0 && (x * y).abs() > f64::MIN_POSITIVE {
        return plain;
    }
    let sum = |a: f64, b: f64| {
        let s = a + b;
        let t = s - a;
        (s, (a - (s - t)) + (b - t))
    };
    let halves = |a: f64| {
        let high = f64::from_bits(a.to_bits() & !0x7ff_ffff);
        (high, a - high)
    };
    let ((xh, xl), (yh, yl), product) = (halves(x), halves(y), x * y);
    let rest = ((xh * yh - product) + xh * yl + xl * yh) + xl * yl;
    let (low, lowest) = sum(z, rest);
    let (high, middle) = sum(product, low);
    let (tail, lost) = sum(lowest, middle);
    // Fällt noch etwas weg, wird die letzte Stelle ungerade, damit nicht zweimal gerundet wird.
    let tail = match lost {
        0.0 => tail,
        _ if tail.to_bits() & 1 == 1 => tail,
        _ if (lost > 0.0) == (tail > 0.0) => f64::from_bits(tail.to_bits() + 1),
        _ => f64::from_bits(tail.to_bits() - 1),
    };
    high + tail
}
#[bridge::export]
pub extern "C" fn nextafter(x: f64, to: f64) -> f64 {
    match () {
        _ if x.is_nan() || to.is_nan() => f64::NAN,
        _ if x == to => to,
        _ if x == 0.0 => f64::from_bits(1).copysign(to),
        _ if (to > x) == (x > 0.0) => f64::from_bits(x.to_bits() + 1),
        _ => f64::from_bits(x.to_bits() - 1),
    }
}

#[bridge::export]
pub extern "C" fn erf(x: f64) -> f64 {
    let size = x.abs();
    if size > 2.5 {
        return if x > 0.0 { 1.0 - erfc(x) } else { erfc(-x) - 1.0 };
    }
    let (mut term, mut sum) = (x, x);
    for n in 1..60 {
        term *= 2.0 * x * x / f64::from(2 * n + 1);
        sum += term;
    }
    sum * exp(-x * x) * consts::FRAC_2_SQRT_PI
}
#[bridge::export]
pub extern "C" fn erfc(x: f64) -> f64 {
    match x {
        _ if x.is_nan() => x,
        _ if x < 1.0 => 1.0 - erf(x),
        _ if x > 27.3 => 0.0,
        // Kettenbruch von hinten
        _ => exp(-x * x) / (x + (1..500).rev().fold(0.0, |rest, n| f64::from(n) / 2.0 / (x + rest))) * consts::FRAC_2_SQRT_PI
            / 2.0,
    }
}
/// Näherung von Lanczos für `x` ab 0,5: Summe und Basis der Potenz
fn lanczos(x: f64) -> (f64, f64) {
    const PARTS: [f64; 8] = [676.520_368_121_885_1, -1_259.139_216_722_402_8, 771.323_428_777_653_1,
        -176.615_029_162_140_6, 12.507_343_278_686_905, -0.138_571_095_265_720_12, 9.984_369_578_019_572e-6,
        1.505_632_735_149_311_6e-7];
    let x = x - 1.0;
    let sum = PARTS.iter().enumerate().fold(0.999_999_999_999_809_9, |sum, (i, part)| sum + part / (x + i as f64 + 1.0));
    (sum, x + 7.5)
}
const ROOT_TAU: f64 = 2.506_628_274_631_000_7;
#[bridge::export]
pub extern "C" fn tgamma(x: f64) -> f64 {
    match x {
        _ if x.is_nan() || x == f64::INFINITY => x,
        0.0 => range(f64::INFINITY.copysign(x)),
        _ if x < 0.0 && x == trunc(x) => domain(),
        _ if x > 171.7 => range(f64::INFINITY),
        _ if x < 0.5 => consts::PI / (sin(consts::PI * x) * tgamma(1.0 - x)),
        // Fakultäten kommen genau heraus.
        _ if x == trunc(x) && x < 24.0 => (2..x as u32).fold(1.0, |product, n| product * f64::from(n)),
        _ => {
            let (sum, base) = lanczos(x);
            let half = power(base, (x - 0.5) / 2.0);
            ROOT_TAU * half * exp(-base) * half * sum
        }
    }
}
#[bridge::export]
pub extern "C" fn lgamma(x: f64) -> f64 {
    match x {
        _ if x.is_nan() => x,
        _ if x.is_infinite() => f64::INFINITY,
        _ if x <= 0.0 && x == trunc(x) => range(f64::INFINITY),
        1.0 | 2.0 => 0.0,
        _ if x < 0.5 => log((consts::PI / sin(consts::PI * x)).abs()) - lgamma(1.0 - x),
        _ => {
            let (sum, base) = lanczos(x);
            log(ROOT_TAU * sum) + (x - 0.5) * log(base) - base
        }
    }
}

macro_rules! single {
    ($($name:ident $double:ident ($($value:ident),*);)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name($($value: f32),*) -> f32 {
            $double($($value.into()),*) as f32
        }
    )* };
}
single! {
    sinf sin(x); cosf cos(x); tanf tan(x); asinf asin(x); acosf acos(x); atanf atan(x); atan2f atan2(y, x);
    sinhf sinh(x); coshf cosh(x); tanhf tanh(x); asinhf asinh(x); acoshf acosh(x); atanhf atanh(x);
    expf exp(x); exp2f exp2(x); expm1f expm1(x); logf log(x); log2f log2(x); log10f log10(x); log1pf log1p(x);
    powf pow(x, y); sqrtf sqrt(x); cbrtf cbrt(x); hypotf hypot(x, y); _hypotf hypot(x, y); fmodf fmod(x, y);
    remainderf remainder(x, y);
    logbf logb(x); fmaxf fmax(x, y); fminf fmin(x, y); fdimf fdim(x, y); erff erf(x); erfcf erfc(x);
    tgammaf tgamma(x); lgammaf lgamma(x);
}
// Diese rechnen selbst mit f32: Aus `ceil(x as f64) as f32` macht der Übersetzer einen Aufruf von `ceilf`, und das wäre hier derselbe.
#[bridge::export]
pub extern "C" fn truncf(x: f32) -> f32 {
    let bits = x.to_bits();
    match (bits >> 23 & 0xff) as i32 - 127 {
        ..0 => 0f32.copysign(x),
        exponent @ 0..23 => f32::from_bits(bits & !((1 << (23 - exponent)) - 1)),
        _ => x,
    }
}
#[bridge::export]
pub extern "C" fn floorf(x: f32) -> f32 {
    let whole = truncf(x);
    if whole > x { whole - 1.0 } else { whole }
}
#[bridge::export]
pub extern "C" fn ceilf(x: f32) -> f32 {
    let whole = truncf(x);
    if whole < x { (whole + 1.0).copysign(x) } else { whole }
}
#[bridge::export]
pub extern "C" fn roundf(x: f32) -> f32 {
    let whole = truncf(x);
    if (x - whole).abs() >= 0.5 { whole + 1f32.copysign(x) } else { whole }
}
/// Wie `rint`, hier hat ab 2^23 keine Zahl mehr Nachkommastellen.
#[bridge::export]
pub extern "C" fn rintf(x: f32) -> f32 {
    const WHOLE: f32 = 8_388_608.0;
    if x.abs() < WHOLE { (x + WHOLE.copysign(x) - WHOLE.copysign(x)).copysign(x) } else { x + 0.0 }
}
#[bridge::export]
pub extern "C" fn nearbyintf(x: f32) -> f32 {
    rintf(x)
}
#[bridge::export]
pub extern "C" fn fabsf(x: f32) -> f32 {
    x.abs()
}
#[bridge::export]
pub extern "C" fn copysignf(x: f32, sign: f32) -> f32 {
    x.copysign(sign)
}
#[bridge::export]
pub extern "C" fn _copysignf(x: f32, sign: f32) -> f32 {
    x.copysign(sign)
}
#[bridge::export]
pub extern "C" fn fmaf(x: f32, y: f32, z: f32) -> f32 {
    fma(x.into(), y.into(), z.into()) as f32
}
#[bridge::export]
pub extern "C" fn ldexpf(x: f32, exponent: i32) -> f32 {
    ldexp(x.into(), exponent) as f32
}
#[bridge::export]
pub extern "C" fn scalbnf(x: f32, exponent: i32) -> f32 {
    ldexpf(x, exponent)
}
#[bridge::export]
pub unsafe extern "C" fn frexpf(x: f32, exponent: *mut i32) -> f32 {
    frexp(x.into(), exponent) as f32
}
#[bridge::export]
pub unsafe extern "C" fn modff(x: f32, whole: *mut f32) -> f32 {
    let mut double = 0.0;
    let rest = modf(x.into(), &mut double);
    whole.write(double as f32);
    rest as f32
}
#[bridge::export]
pub extern "C" fn nextafterf(x: f32, to: f32) -> f32 {
    match () {
        _ if x.is_nan() || to.is_nan() => f32::NAN,
        _ if x == to => to,
        _ if x == 0.0 => f32::from_bits(1).copysign(to),
        _ if (to > x) == (x > 0.0) => f32::from_bits(x.to_bits() + 1),
        _ => f32::from_bits(x.to_bits() - 1),
    }
}

/// Auf ganze Zahlen runden. Passt es nicht, kommt 0 heraus.
macro_rules! whole {
    ($($name:ident $kind:ty: $round:ident $value:ty;)*) => { $(
        #[bridge::export]
        pub extern "C" fn $name(x: $value) -> $kind {
            let value = $round(x.into());
            if value >= <$kind>::MIN as f64 && value < -(<$kind>::MIN as f64) {
                return value as $kind;
            }
            set_errno(EDOM);
            0
        }
    )* };
}
whole! {
    lround i32: round f64; llround nt::FullSigned: round f64; lrint i32: rint f64; llrint nt::FullSigned: rint f64;
    lroundf i32: round f32; llroundf nt::FullSigned: round f32; lrintf i32: rint f32; llrintf nt::FullSigned: rint f32;
}

/// 0 = null, 1 = unendlich, 2 = keine Zahl, -1 = normal, -2 = sehr klein
#[bridge::export]
pub extern "C" fn _dclass(x: f64) -> i16 {
    use core::num::FpCategory::*;
    match x.classify() {
        Nan => 2,
        Infinite => 1,
        Zero => 0,
        Subnormal => -2,
        Normal => -1,
    }
}
#[bridge::export]
pub extern "C" fn _fdclass(x: f32) -> i16 {
    if x.is_subnormal() { -2 } else { _dclass(x.into()) }
}
#[bridge::export]
pub unsafe extern "C" fn _dtest(x: *const f64) -> i16 {
    _dclass(x.read())
}
#[bridge::export]
pub unsafe extern "C" fn _fdtest(x: *const f32) -> i16 {
    _fdclass(x.read())
}
#[bridge::export]
pub unsafe extern "C" fn _ldtest(x: *const f64) -> i16 {
    _dclass(x.read())
}
#[bridge::export]
pub extern "C" fn _ldsign(x: f64) -> i32 {
    _dsign(x)
}
#[bridge::export]
pub extern "C" fn _dsign(x: f64) -> i32 {
    i32::from(x.is_sign_negative()) << 15
}
#[bridge::export]
pub extern "C" fn _fdsign(x: f32) -> i32 {
    i32::from(x.is_sign_negative()) << 15
}
#[bridge::export]
pub extern "C" fn _finite(x: f64) -> i32 {
    x.is_finite().into()
}
#[bridge::export]
pub extern "C" fn _finitef(x: f32) -> i32 {
    x.is_finite().into()
}
#[bridge::export]
pub extern "C" fn _isnan(x: f64) -> i32 {
    x.is_nan().into()
}
#[bridge::export]
pub extern "C" fn _isnanf(x: f32) -> i32 {
    x.is_nan().into()
}
#[bridge::export]
pub extern "C" fn _fpclass(x: f64) -> i32 {
    let (below, above) = match _dclass(x) {
        2 => return 2,
        1 => (0x4, 0x200),
        0 => (0x20, 0x40),
        -2 => (0x10, 0x80),
        _ => (0x8, 0x100),
    };
    if x.is_sign_negative() { below } else { above }
}
#[bridge::export]
pub extern "C" fn _chgsign(x: f64) -> f64 {
    -x
}
#[bridge::export]
pub extern "C" fn nan(_text: *const u8) -> f64 {
    f64::NAN
}
