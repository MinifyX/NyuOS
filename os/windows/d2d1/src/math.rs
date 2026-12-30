// SPDX-License-Identifier: GPL-2.0-or-later
//! Punkte und Matrizen. Gerechnet wird mit doppelter Genauigkeit, nach außen geht einfache.
use core::ops::{Add, Mul, Neg, Sub};

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    pub fn sin(x: f64) -> f64;
    pub fn cos(x: f64) -> f64;
    pub fn tan(x: f64) -> f64;
    pub fn atan2(y: f64, x: f64) -> f64;
}
#[cfg(target_arch = "x86")]
use core::arch::x86 as cpu;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as cpu;
pub const PI: f64 = core::f64::consts::PI;

pub fn root(x: f64) -> f64 {
    unsafe { cpu::_mm_cvtsd_f64(cpu::_mm_sqrt_sd(cpu::_mm_setzero_pd(), cpu::_mm_set_sd(x.max(0.0)))) }
}
/// Abrunden auf ganze Zahlen. Zu große Werte enden am Rand.
pub fn down(x: f64) -> i32 {
    let whole = x as i32;
    if f64::from(whole) > x { whole.saturating_sub(1) } else { whole }
}
pub fn up(x: f64) -> i32 {
    -down(-x)
}
/// Abrunden ohne Grenze. Zahlen, die nicht mehr in 64 Bit passen, haben ohnehin keine Stellen hinter dem Komma.
pub fn below(x: f64) -> f64 {
    let whole = x as i64 as f64;
    match () {
        _ if x.is_nan() || x.abs() >= 9e18 => x,
        _ if whole > x => whole - 1.0,
        _ => whole,
    }
}

/// D2D1_POINT_2F
#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Spot {
    pub x: f32,
    pub y: f32,
}
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct V {
    pub x: f64,
    pub y: f64,
}
pub const fn v(x: f64, y: f64) -> V {
    V { x, y }
}
impl From<Spot> for V {
    fn from(spot: Spot) -> V {
        v(spot.x.into(), spot.y.into())
    }
}
impl V {
    pub fn spot(self) -> Spot {
        Spot { x: self.x as f32, y: self.y as f32 }
    }
    pub fn cross(self, other: V) -> f64 {
        self.x * other.y - self.y * other.x
    }
    pub fn dot(self, other: V) -> f64 {
        self.x * other.x + self.y * other.y
    }
    pub fn length(self) -> f64 {
        root(self.dot(self))
    }
    pub fn unit(self) -> V {
        let length = self.length();
        if length > 0.0 { self * (1.0 / length) } else { self }
    }
    /// Um 90 Grad im Uhrzeigersinn, y zeigt nach unten.
    pub fn turned(self) -> V {
        v(-self.y, self.x)
    }
}
impl Add for V {
    type Output = V;
    fn add(self, other: V) -> V {
        v(self.x + other.x, self.y + other.y)
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, other: V) -> V {
        v(self.x - other.x, self.y - other.y)
    }
}
impl Mul<f64> for V {
    type Output = V;
    fn mul(self, by: f64) -> V {
        v(self.x * by, self.y * by)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        v(-self.x, -self.y)
    }
}

/// D2D1_MATRIX_3X2_F: x' = x·m0 + y·m2 + m4, y' = x·m1 + y·m3 + m5
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct M(pub [f64; 6]);
impl M {
    pub const SAME: M = M([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    /// Ohne Zeiger ändert sich nichts.
    pub unsafe fn read(from: *const [f32; 6]) -> M {
        if from.is_null() { M::SAME } else { M((*from).map(f64::from)) }
    }
    pub fn scale(x: f64, y: f64) -> M {
        M([x, 0.0, 0.0, y, 0.0, 0.0])
    }
    pub fn small(&self) -> [f32; 6] {
        self.0.map(|value| value as f32)
    }
    pub fn apply(&self, p: V) -> V {
        self.way(p) + v(self.0[4], self.0[5])
    }
    /// Eine Richtung, die Verschiebung zählt nicht.
    pub fn way(&self, p: V) -> V {
        let m = &self.0;
        v(p.x * m[0] + p.y * m[2], p.x * m[1] + p.y * m[3])
    }
    /// Erst `self`, dann `next`
    pub fn then(&self, next: &M) -> M {
        let (a, b, c) = (next.way(v(self.0[0], self.0[1])), next.way(v(self.0[2], self.0[3])), next.apply(v(self.0[4], self.0[5])));
        M([a.x, a.y, b.x, b.y, c.x, c.y])
    }
    pub fn size(&self) -> f64 {
        self.0[0] * self.0[3] - self.0[1] * self.0[2]
    }
    pub fn inverse(&self) -> Option<M> {
        let size = self.size();
        if size == 0.0 || !size.is_finite() {
            return None;
        }
        let m = &self.0;
        let turn = M([m[3] / size, -m[1] / size, -m[2] / size, m[0] / size, 0.0, 0.0]);
        let back = turn.way(v(-m[4], -m[5]));
        Some(M([turn.0[0], turn.0[1], turn.0[2], turn.0[3], back.x, back.y]))
    }
    /// Bleiben Rechtecke Rechtecke?
    pub fn is_upright(&self) -> bool {
        self.0[1] == 0.0 && self.0[2] == 0.0 || self.0[0] == 0.0 && self.0[3] == 0.0
    }
    /// So viel länger wird eine Strecke höchstens.
    pub fn stretch(&self) -> f64 {
        let m = &self.0;
        let (sum, size) = (m[..4].iter().map(|value| value * value).sum::<f64>(), self.size());
        root((sum + root(sum * sum - 4.0 * size * size)) / 2.0)
    }
    /// Das Rechteck um ein verzerrtes Rechteck
    pub fn around(&self, [left, top, right, bottom]: [f64; 4]) -> [f64; 4] {
        let corners = [v(left, top), v(right, top), v(right, bottom), v(left, bottom)].map(|corner| self.apply(corner));
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        corners.iter().for_each(|&corner| widen(&mut area, corner));
        area
    }
}
pub fn widen(area: &mut [f64; 4], spot: V) {
    *area = [area[0].min(spot.x), area[1].min(spot.y), area[2].max(spot.x), area[3].max(spot.y)];
}

/// Ganze Bildpunkte: links, oben, rechts, unten (D2D1_RECT_U)
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Block {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Block {
    pub fn new(left: i32, top: i32, right: i32, bottom: i32) -> Block {
        Block { left, top, right, bottom }
    }
    /// Alle Punkte, die `area` berührt
    pub fn around(area: [f64; 4]) -> Block {
        const FAR: f64 = 16_777_216.0;
        let [left, top, right, bottom] = area.map(|value| value.clamp(-FAR, FAR));
        Block::new(down(left), down(top), up(right), up(bottom))
    }
    pub fn both(self, other: Block) -> Block {
        Block::new(self.left.max(other.left), self.top.max(other.top), self.right.min(other.right), self.bottom.min(other.bottom))
    }
    pub fn with(self, other: Block) -> Block {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Block::new(self.left.min(other.left), self.top.min(other.top), self.right.max(other.right), self.bottom.max(other.bottom))
    }
    pub fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub fn width(self) -> usize {
        self.right.saturating_sub(self.left).max(0) as usize
    }
    pub fn height(self) -> usize {
        self.bottom.saturating_sub(self.top).max(0) as usize
    }
}
