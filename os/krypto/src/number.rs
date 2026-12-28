// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnen mit großen Zahlen modulo einer ungeraden Zahl, nach Montgomery. Die Dauer hängt nur von den Längen ab, außer es steht
//! etwas anderes dabei. Stücke zu 64 Bit, das niedrigste zuerst.
use crate::wipe;
use alloc::{vec, vec::Vec};

/// Zieht `m` ab, wenn die Zahl samt Übertrag mindestens so groß ist.
fn reduce(out: &mut [u64], over: u64, m: &[u64]) {
    let borrow = out.iter().zip(m).fold(false, |borrow, (&x, &m)| x.borrowing_sub(m, borrow).1);
    let take = core::hint::black_box(0u64.wrapping_sub(over | u64::from(!borrow)));
    out.iter_mut().zip(m).fold(false, |borrow, (x, &m)| {
        let (new, borrow) = x.borrowing_sub(m & take, borrow);
        *x = new;
        borrow
    });
}
/// Ist a kleiner als b? Sagt nichts darüber, wo sie sich unterscheiden.
pub fn less(a: &[u64], b: &[u64]) -> bool {
    a.iter().zip(b).fold(false, |borrow, (&a, &b)| a.borrowing_sub(b, borrow).1)
}
pub fn is_zero(a: &[u64]) -> bool {
    core::hint::black_box(a.iter().fold(0, |sum, a| sum | a)) == 0
}
/// Füllt `out` aus Bytes, das höchste zuerst. `false`, wenn die Zahl nicht passt.
#[must_use]
pub fn read(bytes: &[u8], out: &mut [u64]) -> bool {
    out.fill(0);
    let mut rest = 0;
    for (at, &byte) in bytes.iter().rev().enumerate() {
        match out.get_mut(at / 8) {
            Some(word) => *word |= u64::from(byte) << (8 * (at % 8)),
            None => rest |= byte,
        }
    }
    rest == 0
}
/// Schreibt die höchsten Bytes zuerst. Was nicht hineinpasst, fällt weg.
pub fn write(number: &[u64], out: &mut [u8]) {
    for (at, byte) in out.iter_mut().rev().enumerate() {
        *byte = number.get(at / 8).map_or(0, |word| (word >> (8 * (at % 8))) as u8);
    }
}

pub struct Modulus {
    pub m: Vec<u64>,
    /// -1/m modulo 2^64
    inverse: u64,
    /// R² mod m, mit R = 2^(64 · Länge)
    square: Vec<u64>,
}
impl Modulus {
    /// `m` ist ungerade, größer als 1, und ganz oben steht keine 0.
    pub fn new(m: &[u64]) -> Self {
        assert!(m.first().is_some_and(|low| low & 1 != 0) && m.last().is_some_and(|&high| high != 0) && m != [1]);
        let inverse = (0..6).fold(1u64, |x, _| x.wrapping_mul(2u64.wrapping_sub(m[0].wrapping_mul(x)))).wrapping_neg();
        let mut square = vec![0; m.len()];
        square[0] = 1;
        for _ in 0..128 * m.len() {
            let over = square.iter_mut().fold(0, |carry, x| {
                let high = *x >> 63;
                *x = *x << 1 | carry;
                high
            });
            reduce(&mut square, over, m);
        }
        Modulus { m: m.to_vec(), inverse, square }
    }
    /// a · b / R. Eine der beiden Zahlen darf auch größer als `m` sein.
    pub fn mul(&self, a: &[u64], b: &[u64], out: &mut [u64]) {
        let n = self.m.len();
        let (m, b, out) = (&self.m[..n], &b[..n], &mut out[..n]);
        out.fill(0);
        let mut top = 0u64;
        for &a in &a[..n] {
            let mut carry = 0;
            for (out, &b) in out.iter_mut().zip(b) {
                (*out, carry) = a.carrying_mul_add(b, *out, carry);
            }
            let (sum, over) = top.overflowing_add(carry);
            let q = out[0].wrapping_mul(self.inverse);
            let mut carry = q.carrying_mul_add(m[0], out[0], 0).1;
            for i in 1..n {
                (out[i - 1], carry) = q.carrying_mul_add(m[i], out[i], carry);
            }
            let (sum, more) = sum.overflowing_add(carry);
            out[n - 1] = sum;
            top = u64::from(over) + u64::from(more);
        }
        reduce(out, top, m);
    }
    /// Beide kleiner als `m`
    pub fn add(&self, a: &[u64], b: &[u64], out: &mut [u64]) {
        let mut carry = false;
        for (out, (&a, &b)) in out.iter_mut().zip(a.iter().zip(b)) {
            (*out, carry) = a.carrying_add(b, carry);
        }
        reduce(out, carry.into(), &self.m);
    }
    pub fn sub(&self, a: &[u64], b: &[u64], out: &mut [u64]) {
        let mut borrow = false;
        for (out, (&a, &b)) in out.iter_mut().zip(a.iter().zip(b)) {
            (*out, borrow) = a.borrowing_sub(b, borrow);
        }
        let take = core::hint::black_box(0u64.wrapping_sub(borrow.into()));
        let mut carry = false;
        for (out, m) in out.iter_mut().zip(&self.m) {
            (*out, carry) = out.carrying_add(m & take, carry);
        }
    }
    /// Zur Rechenform a · R. Auch Zahlen ab `m` sind erlaubt.
    pub fn enter(&self, a: &[u64], out: &mut [u64]) {
        self.mul(a, &self.square, out);
    }
    pub fn leave(&self, a: &[u64], out: &mut [u64]) {
        let mut one = vec![0; self.m.len()];
        one[0] = 1;
        self.mul(&one, a, out);
    }
    /// Alles in Rechenform. Immer vier Bits auf einmal, und aus der Tabelle wird jeder Eintrag gelesen. Nur die Länge des Exponenten zeigt sich.
    pub fn power(&self, base: &[u64], exponent: &[u64], out: &mut [u64]) {
        let n = self.m.len();
        let mut table = vec![0; 16 * n];
        let (mut spare, mut chosen) = (vec![0; n], vec![0; n]);
        spare[0] = 1;
        self.enter(&spare, &mut table[..n]);
        for i in 1..16 {
            let (before, now) = table.split_at_mut(i * n);
            self.mul(&before[(i - 1) * n..], base, &mut now[..n]);
        }
        out.copy_from_slice(&table[..n]);
        for step in (0..16 * exponent.len()).rev() {
            for _ in 0..2 {
                self.mul(out, out, &mut spare);
                self.mul(&spare, &spare, out);
            }
            let digit = exponent[step / 16] >> (4 * (step % 16)) & 15;
            chosen.fill(0);
            for (i, entry) in table.chunks_exact(n).enumerate() {
                let mask = equal(i as u64, digit);
                chosen.iter_mut().zip(entry).for_each(|(x, entry)| *x |= entry & mask);
            }
            spare.copy_from_slice(out);
            self.mul(&spare, &chosen, out);
        }
        for values in [&mut table, &mut spare, &mut chosen] {
            wipe(values);
        }
    }
    /// 2 hoch `exponent`, das Ergebnis in Rechenform. Statt malzunehmen wird verdoppelt, und zwar immer. Nur die Länge des Exponenten zeigt sich.
    pub fn power_of_two(&self, exponent: &[u64], out: &mut [u64]) {
        let mut spare = vec![0; self.m.len()];
        spare[0] = 1;
        self.enter(&spare, out);
        for step in (0..64 * exponent.len()).rev() {
            self.mul(out, out, &mut spare);
            self.add(&spare, &spare, out);
            let keep = equal(exponent[step / 64] >> (step % 64) & 1, 0);
            out.iter_mut().zip(&spare).for_each(|(double, &single)| *double ^= (*double ^ single) & keep);
        }
        wipe(&mut spare);
    }
    /// Kehrwert in Rechenform. Nur, wenn `m` eine Primzahl ist. Von 0 kommt 0.
    pub fn invert(&self, a: &[u64], out: &mut [u64]) {
        let mut exponent = self.m.clone();
        exponent[0] -= 2; // Alle Primzahlen hier enden auf mehr als 1.
        self.power(a, &exponent, out);
    }
}
/// Lauter Einsen, wenn beide gleich sind, sonst 0
pub fn equal(a: u64, b: u64) -> u64 {
    let x = a ^ b;
    core::hint::black_box(((x | x.wrapping_neg()) >> 63).wrapping_sub(1))
}
