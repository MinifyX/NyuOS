// SPDX-License-Identifier: GPL-2.0-or-later
//! Gemeinsames Geheimnis über Curve25519 (RFC 7748)
use crate::{field::Fe, wipe};

/// Rechnet auch mit Punkten kleiner Ordnung. Wer den Punkt von außen bekommt, nimmt `agree`.
pub fn multiply(secret: &[u8; 32], point: &[u8; 32]) -> [u8; 32] {
    let mut k = *secret;
    k[0] &= 248;
    k[31] = k[31] & 127 | 64;
    let x1 = Fe::from_bytes(point);
    let (mut x2, mut z2, mut x3, mut z3) = (Fe::ONE, Fe::ZERO, x1, Fe::ONE);
    let mut before = 0;
    for bit in (0..255).rev() {
        let now = u64::from(k[bit / 8] >> (bit % 8) & 1);
        Fe::swap(&mut x2, &mut x3, before ^ now);
        Fe::swap(&mut z2, &mut z3, before ^ now);
        before = now;
        let (a, b, c, d) = (x2.add(z2), x2.sub(z2), x3.add(z3), x3.sub(z3));
        let (aa, bb, da, cb) = (a.square(), b.square(), d.mul(a), c.mul(b));
        let e = aa.sub(bb);
        x3 = da.add(cb).square();
        z3 = x1.mul(da.sub(cb).square());
        x2 = aa.mul(bb);
        z2 = e.mul(aa.add(Fe::small(121665).mul(e)));
    }
    Fe::swap(&mut x2, &mut x3, before);
    Fe::swap(&mut z2, &mut z3, before);
    wipe(&mut k);
    x2.mul(z2.invert()).to_bytes()
}
pub fn public(secret: &[u8; 32]) -> [u8; 32] {
    let mut nine = [0; 32];
    nine[0] = 9;
    multiply(secret, &nine)
}
/// `None`, wenn die Gegenseite einen Punkt schickt, mit dem das Ergebnis schon feststeht.
pub fn agree(secret: &[u8; 32], point: &[u8; 32]) -> Option<[u8; 32]> {
    Some(multiply(secret, point)).filter(|shared| !crate::same(shared, &[0; 32]))
}
