// SPDX-License-Identifier: GPL-2.0-or-later
//! Ganze Zahlen beliebiger Größe ohne Vorzeichen, die kleinste Stelle zuerst
use alloc::{string::String, vec, vec::Vec};
use core::cmp::Ordering;

/// Ohne führende Nullen, null ist leer.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Big(Vec<u32>);

impl From<u128> for Big {
    fn from(value: u128) -> Self {
        Big((0..4).map(|at| (value >> (32 * at)) as u32).collect()).trimmed()
    }
}
impl PartialOrd for Big {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Big {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.len().cmp(&other.0.len()).then_with(|| self.0.iter().rev().cmp(other.0.iter().rev()))
    }
}
impl Big {
    pub const ZERO: Self = Big(Vec::new());
    pub fn one() -> Self {
        Big(vec![1])
    }
    /// Die größte Stelle zuerst
    pub fn of(parts: &[u32]) -> Self {
        Big(parts.iter().rev().copied().collect()).trimmed()
    }
    fn trimmed(mut self) -> Self {
        while self.0.last() == Some(&0) {
            self.0.pop();
        }
        self
    }
    pub fn is_zero(&self) -> bool {
        self.0.is_empty()
    }
    pub fn is_one(&self) -> bool {
        self.0 == [1]
    }
    pub fn is_odd(&self) -> bool {
        self.0.first().is_some_and(|low| low & 1 != 0)
    }
    pub fn bits(&self) -> usize {
        self.0.last().map_or(0, |top| self.0.len() * 32 - top.leading_zeros() as usize)
    }
    pub fn small(&self) -> Option<u128> {
        (self.0.len() <= 4).then(|| self.0.iter().rev().fold(0, |sum, &part| sum << 32 | u128::from(part)))
    }
    /// Die unteren 64 Bits
    pub fn low(&self) -> u64 {
        u64::from(*self.0.first().unwrap_or(&0)) | u64::from(*self.0.get(1).unwrap_or(&0)) << 32
    }
    pub fn add(&self, other: &Self) -> Self {
        let (long, short) = if self.0.len() < other.0.len() { (other, self) } else { (self, other) };
        let (mut out, mut carry) = (long.0.clone(), 0u64);
        for (at, part) in out.iter_mut().enumerate() {
            let sum = u64::from(*part) + u64::from(*short.0.get(at).unwrap_or(&0)) + carry;
            (*part, carry) = (sum as u32, sum >> 32);
            if carry == 0 && at >= short.0.len() {
                break;
            }
        }
        if carry != 0 {
            out.push(1);
        }
        Big(out)
    }
    /// `other` darf nicht größer sein.
    pub fn sub(&self, other: &Self) -> Self {
        debug_assert!(other <= self);
        let (mut out, mut borrow) = (self.0.clone(), 0i64);
        for (at, part) in out.iter_mut().enumerate() {
            let rest = i64::from(*part) - i64::from(*other.0.get(at).unwrap_or(&0)) + borrow;
            (*part, borrow) = (rest as u32, rest >> 32);
            if borrow == 0 && at >= other.0.len() {
                break;
            }
        }
        Big(out).trimmed()
    }
    pub fn mul(&self, other: &Self) -> Self {
        if self.is_zero() || other.is_zero() {
            return Big::ZERO;
        }
        let mut out = vec![0u32; self.0.len() + other.0.len()];
        for (at, &a) in self.0.iter().enumerate() {
            let mut carry = 0u64;
            for (to, &b) in out[at..].iter_mut().zip(&other.0) {
                let sum = u64::from(a) * u64::from(b) + u64::from(*to) + carry;
                (*to, carry) = (sum as u32, sum >> 32);
            }
            out[at + other.0.len()] = carry as u32;
        }
        Big(out).trimmed()
    }
    pub fn times(&self, by: u32) -> Self {
        self.mul(&Big::from(u128::from(by)))
    }
    pub fn left(&self, by: usize) -> Self {
        if self.is_zero() {
            return Big::ZERO;
        }
        let (whole, bits) = (by / 32, by % 32);
        let mut out = vec![0u32; whole];
        let mut carry = 0u64;
        for &part in &self.0 {
            let wide = u64::from(part) << bits | carry;
            out.push(wide as u32);
            carry = wide >> 32;
        }
        out.push(carry as u32);
        Big(out).trimmed()
    }
    pub fn right(&self, by: usize) -> Self {
        let (whole, bits) = (by / 32, by % 32);
        let rest = self.0.get(whole..).unwrap_or(&[]);
        Big(rest.iter().enumerate().map(|(at, &part)| ((u64::from(*rest.get(at + 1).unwrap_or(&0)) << 32 | u64::from(part)) >> bits) as u32).collect()).trimmed()
    }
    /// Teilt durch eine kleine Zahl, mit Rest.
    pub fn split(&self, by: u32) -> (Self, u32) {
        let (mut out, mut rest) = (self.0.clone(), 0u64);
        for part in out.iter_mut().rev() {
            let wide = rest << 32 | u64::from(*part);
            (*part, rest) = ((wide / u64::from(by)) as u32, wide % u64::from(by));
        }
        (Big(out).trimmed(), rest as u32)
    }
    /// Ergebnis und Rest, `None` beim Teilen durch null. Schriftlich nach Knuth, Band 2, Verfahren D.
    pub fn divide(&self, by: &Self) -> Option<(Self, Self)> {
        match by.0.len() {
            0 => return None,
            1 => {
                let (whole, rest) = self.split(by.0[0]);
                return Some((whole, Big::from(u128::from(rest))));
            }
            _ if self < by => return Some((Big::ZERO, self.clone())),
            _ => {}
        }
        // Die oberste Stelle des Teilers soll groß sein, dann ist jede Schätzung höchstens zwei zu hoch.
        let shift = by.0[by.0.len() - 1].leading_zeros() as usize;
        let (by, mut rest) = (by.left(shift), self.left(shift));
        rest.0.resize(self.0.len() + 1, 0);
        let count = by.0.len();
        let (top, next) = (u64::from(by.0[count - 1]), u64::from(by.0[count - 2]));
        let mut out = vec![0u32; rest.0.len() - count];
        for at in (0..out.len()).rev() {
            let head = u64::from(rest.0[at + count]) << 32 | u64::from(rest.0[at + count - 1]);
            let (mut guess, mut left) = (head / top, head % top);
            while guess >> 32 != 0 || guess * next > (left << 32 | u64::from(rest.0[at + count - 2])) {
                guess -= 1;
                left += top;
                if left >> 32 != 0 {
                    break;
                }
            }
            let (mut borrow, mut carry) = (0i64, 0u64);
            for (to, part) in rest.0[at..].iter_mut().zip(by.0.iter().copied().chain([0])) {
                let product = guess * u64::from(part) + carry;
                carry = product >> 32;
                let value = i64::from(*to) - i64::from(product as u32) + borrow;
                (*to, borrow) = (value as u32, value >> 32);
            }
            if borrow < 0 {
                guess -= 1;
                let mut carry = 0u64;
                for (to, part) in rest.0[at..].iter_mut().zip(by.0.iter().copied().chain([0])) {
                    let sum = u64::from(*to) + u64::from(part) + carry;
                    (*to, carry) = (sum as u32, sum >> 32);
                }
            }
            out[at] = guess as u32;
        }
        Some((Big(out).trimmed(), rest.trimmed().right(shift)))
    }
    pub fn shared(&self, other: &Self) -> Self {
        let (mut a, mut b) = (self.clone(), other.clone());
        while !b.is_zero() {
            if let (Some(mut a), Some(mut b)) = (a.small(), b.small()) {
                while b != 0 {
                    (a, b) = (b, a % b);
                }
                return Big::from(a);
            }
            let rest = a.divide(&b).map_or(Big::ZERO, |parts| parts.1);
            (a, b) = (b, rest);
        }
        a
    }
    pub fn power(&self, mut by: u32) -> Self {
        let (mut out, mut base) = (Big::one(), self.clone());
        while by != 0 {
            if by & 1 != 0 {
                out = out.mul(&base);
            }
            by >>= 1;
            if by != 0 {
                base = base.mul(&base);
            }
        }
        out
    }
    pub fn ten(power: u32) -> Self {
        Big::from(10).power(power)
    }
    /// Die Wurzel, abgerundet
    pub fn root(&self) -> Self {
        if self.is_zero() {
            return Big::ZERO;
        }
        // Newton von oben, das fällt, bis es stimmt.
        let mut guess = Big::one().left(self.bits().div_ceil(2));
        loop {
            let next = self.divide(&guess).map_or(Big::ZERO, |parts| parts.0).add(&guess).right(1);
            if next >= guess {
                return guess;
            }
            guess = next;
        }
    }
    pub fn read(digits: &str, base: u32) -> Option<Self> {
        let mut out = Big::ZERO;
        for digit in digits.chars() {
            out = out.times(base).add(&Big::from(u128::from(digit.to_digit(base)?)));
        }
        Some(out)
    }
    pub fn text(&self, base: u32) -> String {
        if self.is_zero() {
            return "0".into();
        }
        // Mehrere Stellen auf einmal, sonst dauern lange Zahlen.
        let (mut step, mut count) = (base, 1);
        while let Some(more) = step.checked_mul(base) {
            (step, count) = (more, count + 1);
        }
        let (mut rest, mut out) = (self.clone(), Vec::new());
        while !rest.is_zero() {
            let (whole, mut part) = rest.split(step);
            rest = whole;
            for _ in 0..count {
                out.push(char::from_digit(part % base, base).unwrap_or('0').to_ascii_uppercase());
                part /= base;
            }
        }
        while out.last() == Some(&'0') {
            out.pop();
        }
        out.into_iter().rev().collect()
    }
}
