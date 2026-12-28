// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnen modulo 2^255 - 19 für X25519 und Ed25519, in fünf Stücken zu 51 Bit
use crate::same;

/// Jedes Stück bleibt unter 2^52, nur wenig über 51 Bit.
#[derive(Clone, Copy)]
pub struct Fe([u64; 5]);
const M: u64 = (1 << 51) - 1;

impl Fe {
    pub const ZERO: Fe = Fe([0; 5]);
    pub const ONE: Fe = Fe::small(1);
    pub const fn small(value: u64) -> Fe {
        Fe([value, 0, 0, 0, 0])
    }
    /// Das oberste Bit zählt nicht. Werte ab 2^255 - 19 gelten als ihr Rest.
    pub const fn from_bytes(bytes: &[u8; 32]) -> Fe {
        let (mut words, mut i) = ([0u64; 4], 0);
        while i < 32 {
            words[i / 8] |= (bytes[i] as u64) << (8 * (i % 8));
            i += 1;
        }
        let [a, b, c, d] = words;
        Fe([a & M, (a >> 51 | b << 13) & M, (b >> 38 | c << 26) & M, (c >> 25 | d << 39) & M, d >> 12 & M])
    }
    fn carry(mut x: [u64; 5]) -> Fe {
        for i in 0..4 {
            x[i + 1] += x[i] >> 51;
            x[i] &= M;
        }
        x[0] += 19 * (x[4] >> 51);
        x[4] &= M;
        Fe(x)
    }
    pub fn to_bytes(self) -> [u8; 32] {
        let mut x = Self::carry(Self::carry(self.0).0).0;
        // Ist es mindestens 2^255 - 19, läuft es mit 19 mehr über.
        let over = x.iter().fold(19, |carry, x| (x + carry) >> 51);
        x[0] += 19 * over;
        for i in 0..4 {
            x[i + 1] += x[i] >> 51;
            x[i] &= M;
        }
        x[4] &= M;
        let [a, b, c, d, e] = x;
        let mut out = [0; 32];
        for (bytes, word) in out.as_chunks_mut().0.iter_mut().zip([a | b << 51, b >> 13 | c << 38, c >> 26 | d << 25, d >> 39 | e << 12]) {
            *bytes = word.to_le_bytes();
        }
        out
    }
    pub fn add(self, other: Fe) -> Fe {
        Self::carry(core::array::from_fn(|i| self.0[i] + other.0[i]))
    }
    pub fn sub(self, other: Fe) -> Fe {
        // Vorher 4 · (2^255 - 19) dazu, damit nichts unter null fällt
        Self::carry(core::array::from_fn(|i| self.0[i] + 4 * (if i == 0 { M - 18 } else { M }) - other.0[i]))
    }
    pub fn negate(self) -> Fe {
        Fe::ZERO.sub(self)
    }
    pub fn mul(self, other: Fe) -> Fe {
        let (a, b) = (self.0, other.0);
        let mul = |x: u64, y: u64| u128::from(x) * u128::from(y);
        // Was oben hinausläuft, kommt 19-fach unten wieder herein.
        let c: [u64; 5] = b.map(|b| 19 * b);
        let mut sum = [
            mul(a[0], b[0]) + mul(a[1], c[4]) + mul(a[2], c[3]) + mul(a[3], c[2]) + mul(a[4], c[1]),
            mul(a[0], b[1]) + mul(a[1], b[0]) + mul(a[2], c[4]) + mul(a[3], c[3]) + mul(a[4], c[2]),
            mul(a[0], b[2]) + mul(a[1], b[1]) + mul(a[2], b[0]) + mul(a[3], c[4]) + mul(a[4], c[3]),
            mul(a[0], b[3]) + mul(a[1], b[2]) + mul(a[2], b[1]) + mul(a[3], b[0]) + mul(a[4], c[4]),
            mul(a[0], b[4]) + mul(a[1], b[3]) + mul(a[2], b[2]) + mul(a[3], b[1]) + mul(a[4], b[0])];
        for i in 0..4 {
            sum[i + 1] += sum[i] >> 51;
        }
        let mut out = sum.map(|sum| sum as u64 & M);
        out[0] += 19 * (sum[4] >> 51) as u64;
        out[1] += out[0] >> 51;
        out[0] &= M;
        Fe(out)
    }
    pub fn square(self) -> Fe {
        self.mul(self)
    }
    /// Der Exponent ist 2^`bits` - `less` und nie geheim.
    fn power(self, bits: usize, less: u8) -> Fe {
        // 2^bits - less in Bits: oben lauter Einsen, unten die acht von 256 - less
        let low = 0u8.wrapping_sub(less);
        (0..bits).rev().fold(Fe::ONE, |x, bit| {
            let x = x.square();
            if bit >= 8 || low >> bit & 1 != 0 { x.mul(self) } else { x }
        })
    }
    /// Kehrwert, von 0 kommt 0.
    pub fn invert(self) -> Fe {
        self.power(255, 21)
    }
    /// Hoch (p - 5) / 8, für Wurzeln
    pub fn power_root(self) -> Fe {
        self.power(252, 3)
    }
    pub fn is_zero(self) -> bool {
        same(&self.to_bytes(), &[0; 32])
    }
    /// Das unterste Bit, bei Ed25519 das Vorzeichen
    pub fn is_odd(self) -> bool {
        self.to_bytes()[0] & 1 != 0
    }
    /// Tauscht, wenn `swap` 1 ist, ohne zu verzweigen.
    pub fn swap(a: &mut Fe, b: &mut Fe, swap: u64) {
        let mask = core::hint::black_box(0u64.wrapping_sub(swap));
        for (a, b) in a.0.iter_mut().zip(&mut b.0) {
            let t = (*a ^ *b) & mask;
            *a ^= t;
            *b ^= t;
        }
    }
    /// Übernimmt `other`, wenn `mask` lauter Einsen hat.
    pub fn pick(&mut self, other: &Fe, mask: u64) {
        self.0.iter_mut().zip(other.0).for_each(|(x, other)| *x = *x & !mask | other & mask);
    }
}
