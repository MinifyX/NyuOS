// SPDX-License-Identifier: GPL-2.0-or-later
//! Was `core` an Rechnen mit Kommazahlen nicht hat, genau genug für Bilder
pub use truetype::paint::{ceil, floor};

pub const PI: f32 = core::f32::consts::PI;

pub fn sqrt(x: f32) -> f32 {
    if x <= 0.0 || !x.is_finite() {
        return 0.0;
    }
    // Ein guter Anfang aus dem Exponenten, dann viermal besser machen.
    let mut y = f32::from_bits((x.to_bits() >> 1) + 0x1fbd_1df5);
    for _ in 0..4 {
        y = (y + x / y) / 2.0;
    }
    y
}
/// Was nach dem Teilen übrig bleibt, mit dem Vorzeichen von `x`. `%` ruft bei Kommazahlen `fmodf`, und das gibt es hier nicht.
pub fn rest(x: f32, of: f32) -> f32 {
    let (x, of) = (f64::from(x), f64::from(of));
    let left = x - (x / of) as i64 as f64 * of;
    if left.abs() < of.abs() { left as f32 } else { 0.0 }
}
pub fn sin(x: f32) -> f32 {
    let x = rest(x, 2.0 * PI);
    let x = if x > PI { x - 2.0 * PI } else if x < -PI { x + 2.0 * PI } else { x };
    let x = if x > PI / 2.0 { PI - x } else if x < -PI / 2.0 { -PI - x } else { x };
    let q = x * x;
    x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0 * (1.0 - q / 72.0))))
}
pub fn cos(x: f32) -> f32 {
    sin(rest(x, 2.0 * PI) + PI / 2.0)
}
pub fn atan(x: f32) -> f32 {
    if x.abs() > 1.0 {
        return if x > 0.0 { PI / 2.0 } else { -PI / 2.0 } - atan(1.0 / x);
    }
    // Halber Winkel, damit die Reihe schnell genug wird
    let half = x / (1.0 + sqrt(1.0 + x * x));
    let q = half * half;
    2.0 * half * (1.0 - q * (1.0 / 3.0 - q * (0.2 - q * (1.0 / 7.0 - q / 9.0))))
}
pub fn ln(x: f32) -> f32 {
    if x <= 0.0 {
        return -87.0;
    }
    let bits = x.to_bits();
    let (power, part) = ((bits >> 23) as i32 - 127, f32::from_bits(bits & 0x7f_ffff | 0x3f80_0000));
    let y = (part - 1.0) / (part + 1.0);
    let q = y * y;
    power as f32 * core::f32::consts::LN_2 + 2.0 * y * (1.0 + q * (1.0 / 3.0 + q * (0.2 + q * (1.0 / 7.0 + q / 9.0))))
}
pub fn exp(x: f32) -> f32 {
    let x = x.clamp(-87.0, 88.0);
    let whole = floor(x / core::f32::consts::LN_2 + 0.5);
    let rest = x - whole * core::f32::consts::LN_2;
    let part = 1.0 + rest * (1.0 + rest / 2.0 * (1.0 + rest / 3.0 * (1.0 + rest / 4.0 * (1.0 + rest / 5.0))));
    part * f32::from_bits(((whole as i32 + 127).clamp(1, 254) as u32) << 23)
}
pub fn pow(x: f32, y: f32) -> f32 {
    match () {
        _ if y == 1.0 => x,
        _ if y == 0.0 => 1.0,
        _ if x <= 0.0 => 0.0,
        _ => exp(y * ln(x)),
    }
}

/// `[a b c d e f]` wie in der Datei: x' = a·x + c·y + e, y' = b·x + d·y + f
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Matrix(pub [f32; 6]);
impl Matrix {
    pub const ONE: Matrix = Matrix([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn of(all: &[f32]) -> Option<Matrix> {
        Some(Matrix(*all.first_chunk()?)).filter(|matrix| matrix.0.iter().all(|value| value.is_finite()))
    }
    /// Erst `self`, dann `next`
    pub fn then(self, next: Matrix) -> Matrix {
        let ([a, b, c, d, e, f], [g, h, i, j, k, l]) = (self.0, next.0);
        Matrix([a * g + b * i, a * h + b * j, c * g + d * i, c * h + d * j, e * g + f * i + k, e * h + f * j + l])
    }
    pub fn to(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.0;
        (a * x + c * y + e, b * x + d * y + f)
    }
    pub fn back(&self) -> Option<Matrix> {
        let [a, b, c, d, e, f] = self.0.map(f64::from);
        let whole = a * d - b * c;
        if whole.abs() < 1e-18 {
            return None;
        }
        let all = [d / whole, -b / whole, -c / whole, a / whole, (c * f - d * e) / whole, (b * e - a * f) / whole];
        Some(Matrix(all.map(|value| value as f32))).filter(|matrix| matrix.0.iter().all(|value| value.is_finite()))
    }
    /// Um wie viel es im Mittel größer wird
    pub fn size(&self) -> f32 {
        let [a, b, c, d, ..] = self.0;
        sqrt((a * d - b * c).abs())
    }
}
/// Links, oben, rechts, unten um vier gedrehte Ecken
pub fn around(points: &[(f32, f32)]) -> [f32; 4] {
    points.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |all, &(x, y)| [all[0].min(x), all[1].min(y), all[2].max(x), all[3].max(y)])
}
