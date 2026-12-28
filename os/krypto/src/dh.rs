// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüsseltausch nach Diffie und Hellman mit Zahlen vom Server (RFC 5246). Nur für alte Server, neue nehmen Kurven.
use crate::{number::{is_zero, less, read, write, Modulus}, wipe, Secret};
use alloc::{vec, vec::Vec};

/// So wenig nimmt auch Windows noch an. Mehr als 8192 Bit halten nur auf.
const BYTES: core::ops::RangeInclusive<usize> = 128..=1024;
const EXPONENT: usize = 4;

/// Aus der Primzahl, der Grundzahl und dem Punkt des Servers: der eigene Punkt und das gemeinsame Geheimnis, beide so lang wie die
/// Primzahl. `secret` ist frischer Zufall. `None`, wenn die Zahlen nicht taugen.
pub fn agree(prime: &[u8], base: &[u8], theirs: &[u8], secret: &[u8; 8 * EXPONENT]) -> Option<(Vec<u8>, Secret)> {
    let prime = &prime[prime.iter().position(|&byte| byte != 0)?..];
    if !BYTES.contains(&prime.len()) || prime[prime.len() - 1] & 1 == 0 {
        return None;
    }
    let words = prime.len().div_ceil(8);
    let number = |bytes: &[u8]| {
        let mut out = vec![0; words];
        read(bytes, &mut out).then_some(out)
    };
    let (mut last, m) = (number(prime)?, number(prime)?);
    last[0] -= 1;
    // 0, 1 und p - 1 ergäben ein Geheimnis, das jeder errät.
    let inside = |x: &[u64]| less(x, &last) && !is_zero(&x[1..]) || (less(x, &last) && x[0] > 1);
    let (base, theirs) = (number(base).filter(|x| inside(x))?, number(theirs).filter(|x| inside(x))?);
    let modulus = Modulus::new(&m);
    let mut exponent = [0; EXPONENT];
    let _ = read(secret, &mut exponent);
    exponent[EXPONENT - 1] |= 1 << 63;
    let power = |x: &[u64]| {
        let (mut start, mut result) = (vec![0; words], vec![0; words]);
        modulus.enter(x, &mut start);
        modulus.power(&start, &exponent, &mut result);
        modulus.leave(&result, &mut start);
        let mut out = Secret::zeros(prime.len());
        write(&start, &mut out);
        let fits = inside(&start);
        wipe(&mut start);
        wipe(&mut result);
        fits.then_some(out)
    };
    let result = power(&base).zip(power(&theirs));
    wipe(&mut exponent);
    result.map(|(own, shared)| (own.to_vec(), shared))
}
