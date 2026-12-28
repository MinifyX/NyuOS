// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterschriften mit Ed25519 (RFC 8032)
use crate::{field::Fe, hash::{Hash, Sha512}, number::{equal, less, Modulus}, wipe};

const fn hex(text: &str) -> [u8; 32] {
    const fn digit(c: u8) -> u8 {
        if c >= b'a' { c - b'a' + 10 } else { c - b'0' }
    }
    // Das höchste Byte steht im Text vorn, in den Bytes hinten.
    let (text, mut out, mut i) = (text.as_bytes(), [0; 32], 0);
    while i < 32 {
        out[31 - i] = digit(text[2 * i]) << 4 | digit(text[2 * i + 1]);
        i += 1;
    }
    out
}
const D: Fe = Fe::from_bytes(&hex("52036cee2b6ffe738cc740797779e89800700a4d4141d8ab75eb4dca135978a3"));
const TWICE_D: Fe = Fe::from_bytes(&hex("2406d9dc56dffce7198e80f2eef3d13000e0149a8283b156ebd69b9426b2f159"));
/// Wurzel aus -1
const ROOT: Fe = Fe::from_bytes(&hex("2b8324804fc1df0b2b4d00993dfbd7a72f431806ad2fe478c4ee1b274a0ea0b0"));
const BASE: Point = {
    let x = Fe::from_bytes(&hex("216936d3cd6e53fec0a4e231fdd6dc5c692cc7609525a7b2c9562d608f25d51a"));
    let y = Fe::from_bytes(&hex("6666666666666666666666666666666666666666666666666666666666666658"));
    let t = Fe::from_bytes(&hex("67875f0fd78b766566ea4e8e64abe37d20f09f80775152f56dde8ab3a5b7dda3"));
    Point { x, y, z: Fe::ONE, t }
};
/// Ordnung der Gruppe: 2^252 + 27742317777372353535851937790883648493
const ORDER: [u64; 4] = [0x5812631a5cf5d3ed, 0x14def9dea2f79cd6, 0, 0x1000000000000000];

/// Punkt mit x = X/Z, y = Y/Z und T = XY/Z
#[derive(Clone, Copy)]
struct Point {
    x: Fe,
    y: Fe,
    z: Fe,
    t: Fe,
}
impl Point {
    const NEUTRAL: Point = Point { x: Fe::ZERO, y: Fe::ONE, z: Fe::ONE, t: Fe::ZERO };
    /// Gilt für alle Punkte, auch für gleiche.
    fn add(&self, other: &Point) -> Point {
        let a = self.y.sub(self.x).mul(other.y.sub(other.x));
        let b = self.y.add(self.x).mul(other.y.add(other.x));
        let c = self.t.mul(TWICE_D).mul(other.t);
        let d = self.z.mul(other.z);
        let d = d.add(d);
        let (e, f, g, h) = (b.sub(a), d.sub(c), d.add(c), b.add(a));
        Point { x: e.mul(f), y: g.mul(h), z: f.mul(g), t: e.mul(h) }
    }
    fn negate(&self) -> Point {
        Point { x: self.x.negate(), t: self.t.negate(), ..*self }
    }
    /// Aus der Tabelle wird jedes Mal alles gelesen.
    fn multiply(&self, factor: &[u64; 4]) -> Point {
        let mut table = [Point::NEUTRAL; 16];
        for i in 1..16 {
            table[i] = table[i - 1].add(self);
        }
        let mut sum = Point::NEUTRAL;
        for step in (0..64).rev() {
            for _ in 0..4 {
                sum = sum.add(&sum);
            }
            let digit = factor[step / 16] >> (4 * (step % 16)) & 15;
            let mut chosen = Point::NEUTRAL;
            for (i, entry) in table.iter().enumerate() {
                let mask = equal(i as u64, digit);
                for (part, entry) in [(&mut chosen.x, &entry.x), (&mut chosen.y, &entry.y), (&mut chosen.z, &entry.z), (&mut chosen.t, &entry.t)] {
                    part.pick(entry, mask);
                }
            }
            sum = sum.add(&chosen);
        }
        wipe(&mut table);
        sum
    }
    fn to_bytes(self) -> [u8; 32] {
        let inverse = self.z.invert();
        let mut out = self.y.mul(inverse).to_bytes();
        out[31] |= u8::from(self.x.mul(inverse).is_odd()) << 7;
        out
    }
    /// Nur die eine richtige Schreibweise. Alles andere ist kein Punkt.
    fn from_bytes(bytes: &[u8; 32]) -> Option<Point> {
        let y = Fe::from_bytes(bytes);
        let odd = bytes[31] >> 7 != 0;
        let mut plain = *bytes;
        plain[31] &= 127;
        if y.to_bytes() != plain {
            return None;
        }
        // x² = u/v
        let (u, v) = (y.square().sub(Fe::ONE), D.mul(y.square()).add(Fe::ONE));
        let v3 = v.square().mul(v);
        let mut x = u.mul(v3).mul(u.mul(v3.square()).mul(v).power_root());
        let wrong = v.mul(x.square());
        if !wrong.sub(u).is_zero() {
            if !wrong.add(u).is_zero() {
                return None;
            }
            x = x.mul(ROOT);
        }
        if x.is_zero() && odd {
            return None;
        }
        if x.is_odd() != odd {
            x = x.negate();
        }
        Some(Point { x, y, z: Fe::ONE, t: x.mul(y) })
    }
    fn is_small(&self) -> bool {
        let eight = (0..3).fold(*self, |sum, _| sum.add(&sum));
        eight.x.is_zero() && eight.y.sub(eight.z).is_zero()
    }
}

fn words(bytes: &[u8; 32]) -> [u64; 4] {
    core::array::from_fn(|i| u64::from_le_bytes(*bytes[8 * i..].first_chunk().unwrap()))
}
/// 64 Bytes als Zahl modulo der Ordnung, in Rechenform
fn shrink(order: &Modulus, hash: &[u8; 64]) -> [u64; 4] {
    let [mut low, mut high, mut out, mut sum] = [[0; 4]; 4];
    order.enter(&words(hash.first_chunk().unwrap()), &mut low);
    order.enter(&words(hash.last_chunk().unwrap()), &mut out);
    order.enter(&out, &mut high);
    order.add(&low, &high, &mut sum);
    [low, high, out].iter_mut().for_each(|part| wipe(part));
    sum
}
fn plain(order: &Modulus, number: &[u64; 4]) -> [u64; 4] {
    let mut out = [0; 4];
    order.leave(number, &mut out);
    out
}
/// Aus den 32 geheimen Bytes werden Faktor und Vorsilbe.
fn unfold(seed: &[u8; 32]) -> ([u64; 4], [u8; 32]) {
    let mut hash = Sha512::of(&[seed]);
    hash[0] &= 248;
    hash[31] = hash[31] & 127 | 64;
    let out = (words(hash.first_chunk().unwrap()), *hash.last_chunk().unwrap());
    wipe(&mut hash);
    out
}
pub fn public(seed: &[u8; 32]) -> [u8; 32] {
    let (mut factor, mut prefix) = unfold(seed);
    let public = BASE.multiply(&factor).to_bytes();
    wipe(&mut factor);
    wipe(&mut prefix);
    public
}
pub fn sign(seed: &[u8; 32], message: &[u8]) -> [u8; 64] {
    let order = Modulus::new(&ORDER);
    let (mut factor, mut prefix) = unfold(seed);
    let public = BASE.multiply(&factor).to_bytes();
    let mut hash = Sha512::of(&[&prefix, message]);
    let mut once = shrink(&order, &hash);
    let point = BASE.multiply(&plain(&order, &once)).to_bytes();
    let challenge = shrink(&order, &Sha512::of(&[&point, &public, message]));
    let [mut own, mut product, mut sum] = [[0; 4]; 3];
    order.enter(&factor, &mut own);
    order.mul(&challenge, &own, &mut product);
    order.add(&once, &product, &mut sum);
    let mut out = [0; 64];
    out[..32].copy_from_slice(&point);
    for (bytes, word) in out[32..].as_chunks_mut().0.iter_mut().zip(plain(&order, &sum)) {
        *bytes = word.to_le_bytes();
    }
    [&mut factor, &mut once, &mut own, &mut product, &mut sum].into_iter().for_each(|part| wipe(part));
    wipe(&mut prefix);
    wipe(&mut hash);
    out
}
/// Streng: nur die eine Schreibweise jeder Zahl, und keine Schlüssel kleiner Ordnung. Mit denen würde eine Unterschrift für
/// viele Nachrichten gelten.
#[must_use]
pub fn verify(public: &[u8; 32], message: &[u8], signature: &[u8; 64]) -> bool {
    let (point, factor): (&[u8; 32], _) = (signature.first_chunk().unwrap(), words(signature.last_chunk().unwrap()));
    let Some(key) = Point::from_bytes(public) else { return false };
    if !less(&factor, &ORDER) || key.is_small() {
        return false;
    }
    let order = Modulus::new(&ORDER);
    let challenge = plain(&order, &shrink(&order, &Sha512::of(&[point, public, message])));
    BASE.multiply(&factor).add(&key.negate().multiply(&challenge)).to_bytes() == *point
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn constants() {
        assert!(D.mul(Fe::small(121666)).add(Fe::small(121665)).is_zero() && D.add(D).sub(TWICE_D).is_zero());
        assert!(ROOT.square().add(Fe::ONE).is_zero());
        assert!(BASE.y.mul(Fe::small(5)).sub(Fe::small(4)).is_zero() && BASE.x.mul(BASE.y).sub(BASE.t).is_zero() && !BASE.x.is_odd());
        assert!(Point::from_bytes(&BASE.to_bytes()).unwrap().x.sub(BASE.x).is_zero());
        // Die Ordnung mal ein Punkt ist nichts, eins weniger ist sein Gegenteil.
        assert_eq!(BASE.multiply(&ORDER).to_bytes(), Point::NEUTRAL.to_bytes());
        let mut less = ORDER;
        less[0] -= 1;
        assert_eq!(BASE.multiply(&less).to_bytes(), BASE.negate().to_bytes());
    }
}
