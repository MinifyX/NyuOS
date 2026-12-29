// SPDX-License-Identifier: GPL-2.0-or-later
//! Das wenige an höherer Mathematik, das Ton braucht
use core::f64::consts::{LN_2, PI, TAU};

pub fn sin(x: f64) -> f64 {
    // In den Bereich von -π/2 bis π/2 holen, dort reichen wenige Glieder der Reihe.
    let turns = x / TAU;
    let mut x = x - (turns + if turns < 0.0 { -0.5 } else { 0.5 }) as i64 as f64 * TAU;
    if x > PI / 2.0 {
        x = PI - x;
    } else if x < -PI / 2.0 {
        x = -PI - x;
    }
    let square = x * x;
    (1..12).rev().fold(1.0, |sum, n| 1.0 - sum * square / f64::from(2 * n * (2 * n + 1))) * x
}
/// Nur für Werte über 0
pub fn ln(x: f64) -> f64 {
    let bits = x.to_bits();
    let power = (bits >> 52 & 0x7ff) as i32 - 1023;
    let x = f64::from_bits(bits & !(0x7ff << 52) | 1023 << 52);
    let part = (x - 1.0) / (x + 1.0);
    let square = part * part;
    2.0 * part * (0..24).rev().fold(0.0, |sum, n| sum * square + 1.0 / f64::from(2 * n + 1)) + f64::from(power) * LN_2
}
/// Für die kleinen Werte hier reicht die Reihe nach dem Halbieren.
pub fn exp(x: f64) -> f64 {
    let small = (1..16).rev().fold(1.0, |sum, n| 1.0 + sum * (x / 1024.0) / f64::from(n));
    (0..10).fold(small, |value, _| value * value)
}
/// Newton
pub fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    (0..40).fold(if x < 1.0 { 1.0 } else { x }, |guess, _| (guess + x / guess) / 2.0)
}
