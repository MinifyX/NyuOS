// SPDX-License-Identifier: GPL-2.0-or-later
//! Winkel und Potenzen, die `core` nicht hat. Damit entstehen nur Tabellen am Anfang, darum genau statt schnell.
pub const PI: f64 = core::f64::consts::PI;

pub fn floor(x: f64) -> f64 {
    let whole = x as i64 as f64;
    if whole > x { whole - 1.0 } else { whole }
}
pub fn sin(x: f64) -> f64 {
    let x = x - floor(x / (2.0 * PI) + 0.5) * 2.0 * PI;
    let x = if x > PI / 2.0 { PI - x } else if x < -PI / 2.0 { -PI - x } else { x };
    let (q, mut part, mut sum) = (x * x, x, x);
    for i in 1..12 {
        part *= -q / f64::from((2 * i) * (2 * i + 1));
        sum += part;
    }
    sum
}
pub fn cos(x: f64) -> f64 {
    sin(x + PI / 2.0)
}
pub fn exp(x: f64) -> f64 {
    let whole = floor(x / core::f64::consts::LN_2 + 0.5).clamp(-1000.0, 1000.0);
    let rest = x.clamp(-700.0, 700.0) - whole * core::f64::consts::LN_2;
    let (mut part, mut sum) = (1.0, 1.0);
    for i in 1..16 {
        part *= rest / f64::from(i);
        sum += part;
    }
    sum * f64::from_bits(((1023 + whole as i64) as u64) << 52)
}
pub fn ln(x: f64) -> f64 {
    if x <= 0.0 {
        return -700.0;
    }
    let bits = x.to_bits();
    let (power, part) = ((bits >> 52 & 0x7ff) as i64 - 1023, f64::from_bits(bits & 0xf_ffff_ffff_ffff | 1023 << 52));
    let y = (part - 1.0) / (part + 1.0);
    let (q, mut now, mut sum) = (y * y, y, 0.0);
    for i in 0..24 {
        sum += now / f64::from(2 * i + 1);
        now *= q;
    }
    power as f64 * core::f64::consts::LN_2 + 2.0 * sum
}
pub fn power(base: f64, by: f64) -> f64 {
    if base <= 0.0 { 0.0 } else { exp(ln(base) * by) }
}
/// Wurzel nach Heron, der Anfang kommt aus dem halbierten Exponenten.
pub fn root(x: f32) -> f32 {
    if x <= 0.0 {
        return 0.0;
    }
    let x = f64::from(x);
    let guess = f64::from_bits((x.to_bits() >> 1) + (1023 << 51));
    (0..4).fold(guess, |guess, _| 0.5 * (guess + x / guess)) as f32
}
