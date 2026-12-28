// SPDX-License-Identifier: GPL-2.0-or-later
//! RSA (RFC 8017): Unterschriften nach PKCS #1 v1.5 und PSS, Verschlüsseln nur für den alten Schlüsseltausch von TLS
use crate::{hash::{Hash, Sha256, Sha384, Sha512}, number::{is_zero, less, read, write, Modulus}, old::{Md5, Sha1}, wipe, Secret};
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Sha256,
    Sha384,
    Sha512,
    /// Nur noch für Handschläge bis TLS 1.2. In Zertifikaten gilt es nicht mehr.
    Sha1,
    /// Handschläge von TLS 1.0 und 1.1: MD5 und SHA-1 hintereinander, ohne Namen davor
    Md5Sha1,
}
/// Kürzere Schlüssel gelten als gebrochen, längere halten nur auf.
const BITS: core::ops::RangeInclusive<usize> = 2048..=16384;

pub(crate) fn trim(mut bytes: &[u8]) -> &[u8] {
    while let [0, rest @ ..] = bytes {
        bytes = rest;
    }
    bytes
}
fn numbers(bytes: &[u8], length: usize) -> Option<Vec<u64>> {
    let mut out = vec![0; length];
    read(bytes, &mut out).then_some(out)
}
/// Teiler und seine Länge in Bytes
fn modulus(n: &[u8]) -> Option<(Modulus, usize)> {
    modulus_from(n, *BITS.start())
}
pub(crate) fn modulus_from(n: &[u8], least: usize) -> Option<(Modulus, usize)> {
    let n = trim(n);
    let bits = 8 * n.len() - n.first()?.leading_zeros() as usize;
    if !(least..=*BITS.end()).contains(&bits) || n[n.len() - 1] & 1 == 0 {
        return None;
    }
    Some((Modulus::new(&numbers(n, n.len().div_ceil(8))?), n.len()))
}
pub(crate) fn is_exponent(e: &[u8]) -> bool {
    let e = trim(e);
    (1..=8).contains(&e.len()) && e[e.len() - 1] & 1 != 0 && e != [1]
}
/// Der Schlüssel ist brauchbar: Länge in Ordnung, beide Zahlen ungerade.
pub fn is_fine(n: &[u8], e: &[u8]) -> bool {
    modulus(n).is_some() && is_exponent(e)
}
/// Was unterschrieben wird: 0, 1, lauter 255, 0, Name des Verfahrens, Prüfsumme
fn padded(kind: Kind, message: &[u8], length: usize) -> Vec<u8> {
    // Der kürzeste erlaubte Schlüssel hat 256 Bytes, das hier höchstens 83.
    fill(&named(kind, message), length)
}
pub(crate) fn fill(tail: &[u8], length: usize) -> Vec<u8> {
    let mut out = vec![255; length];
    (out[0], out[1], out[length - tail.len() - 1]) = (0, 1, 0);
    out[length - tail.len()..].copy_from_slice(tail);
    out
}
fn named(kind: Kind, message: &[u8]) -> Vec<u8> {
    let head = |code: u8, size: u8| [0x30, 17 + size, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, code, 5, 0, 4, size];
    let mut tail = Vec::new();
    match kind {
        Kind::Sha256 => {
            tail.extend(head(1, 32));
            tail.extend(<Sha256 as Hash>::of(&[message]));
        }
        Kind::Sha384 => {
            tail.extend(head(2, 48));
            tail.extend(Sha384::of(&[message]));
        }
        Kind::Sha512 => {
            tail.extend(head(3, 64));
            tail.extend(Sha512::of(&[message]));
        }
        Kind::Sha1 => {
            tail.extend([0x30, 33, 0x30, 9, 6, 5, 0x2b, 14, 3, 2, 26, 5, 0, 4, 20]);
            tail.extend(Sha1::of(&[message]));
        }
        Kind::Md5Sha1 => {
            tail.extend(Md5::of(&[message]));
            tail.extend(Sha1::of(&[message]));
        }
    }
    tail
}
pub(crate) fn power(modulus: &Modulus, base: &[u64], exponent: &[u64]) -> Vec<u64> {
    let mut parts = [vec![0; base.len()], vec![0; base.len()]];
    let [start, out] = &mut parts;
    modulus.enter(base, start);
    modulus.power(start, exponent, out);
    modulus.leave(out, start);
    let [start, mut out] = parts;
    wipe(&mut out);
    start
}
/// Rechnet mit dem öffentlichen Schlüssel. Das Ergebnis ist so lang wie der Teiler.
fn raise(n: &[u8], e: &[u8], input: &[u8]) -> Option<Vec<u8>> {
    raise_with(modulus(n)?, e, input)
}
pub(crate) fn raise_with((modulus, length): (Modulus, usize), e: &[u8], input: &[u8]) -> Option<Vec<u8>> {
    if !is_exponent(e) {
        return None;
    }
    // Manche Server lassen Nullen vorn weg.
    let mut number = numbers(input, modulus.m.len()).filter(|number| input.len() <= length && less(number, &modulus.m))?;
    let mut found = vec![0; length];
    write(&power(&modulus, &number, &numbers(trim(e), 1)?), &mut found);
    wipe(&mut number);
    Some(found)
}
#[must_use]
pub fn verify(n: &[u8], e: &[u8], kind: Kind, message: &[u8], signature: &[u8]) -> bool {
    // Verglichen wird alles, nicht nur die Prüfsumme darin.
    raise(n, e, signature).is_some_and(|found| found == padded(kind, message, found.len()))
}
/// Für Programme, die mit dem alten CryptoAPI ihre eigenen Unterschriften prüfen: `named` ist die Prüfsumme mit dem Namen des Verfahrens davor.
/// Wie bei Windows gehen dort auch noch Schlüssel ab 512 Bit. Verbindungen und Zertifikate prüft damit niemand.
#[must_use]
pub fn verify_old(n: &[u8], e: &[u8], named: &[u8], signature: &[u8]) -> bool {
    let Some(key) = modulus_from(n, 512).filter(|key| named.len() + 11 <= key.1 && signature.len() == key.1) else { return false };
    raise_with(key, e, signature).is_some_and(|found| found == fill(named, found.len()))
}
/// Prüft eine Unterschrift nach PSS. Prüfsumme und Maske benutzen dasselbe Verfahren, das Salz ist so lang wie die Prüfsumme.
/// So verlangt es TLS 1.3, und anders kommt es in Zertifikaten praktisch nicht vor.
#[must_use]
pub fn verify_pss<H: Hash>(n: &[u8], e: &[u8], message: &[u8], signature: &[u8]) -> bool {
    modulus(n).is_some_and(|key| pss_fits::<H>(key, n, e, H::of(&[message]).as_ref(), H::SIZE, signature))
}
/// Dasselbe für Programme: mit fertiger Prüfsumme, anderer Länge des Salzes und auch noch mit Schlüsseln ab 512 Bit
#[must_use]
pub fn verify_pss_old<H: Hash>(n: &[u8], e: &[u8], hash: &[u8], salt: usize, signature: &[u8]) -> bool {
    modulus_from(n, 512).is_some_and(|key| pss_fits::<H>(key, n, e, hash, salt, signature))
}
/// Verrechnet `data` mit einer Maske, die aus `seed` entsteht.
pub(crate) fn mask<H: Hash>(seed: &[u8], data: &mut [u8]) {
    for (counter, part) in data.chunks_mut(H::SIZE).enumerate() {
        let mask = H::of(&[seed, &(counter as u32).to_be_bytes()]);
        part.iter_mut().zip(mask.as_ref()).for_each(|(byte, mask)| *byte ^= mask);
    }
}
fn pss_fits<H: Hash>(key: (Modulus, usize), n: &[u8], e: &[u8], sum: &[u8], salt: usize, signature: &[u8]) -> bool {
    let Some(found) = raise_with(key, e, signature) else { return false };
    let n = trim(n);
    // Die Nachricht ist ein Bit kürzer als der Teiler. Hat der oben nur ein Bit, bleibt ein ganzes Byte leer.
    let free = n[0].leading_zeros() + 1;
    let found = if free == 8 {
        if found[0] != 0 {
            return false;
        }
        &found[1..]
    } else {
        &found[..]
    };
    let top = if free == 8 { 255 } else { 255 >> free };
    let [masked @ .., 0xbc] = found else { return false };
    if masked.len() < H::SIZE + salt.saturating_add(1) {
        return false;
    }
    let (masked, hash) = masked.split_at(masked.len() - H::SIZE);
    if masked[0] & !top != 0 {
        return false;
    }
    let mut data = masked.to_vec();
    mask::<H>(hash, &mut data);
    data[0] &= top;
    let (padding, salt) = data.split_at(data.len() - salt);
    let [zeros @ .., 1] = padding else { return false };
    zeros.iter().all(|&byte| byte == 0) && H::of(&[&[0; 8], sum, salt]).as_ref() == hash
}
/// Nur die Rechnung mit dem öffentlichen Schlüssel, für Programme, die alles andere selbst machen
pub fn raise_old(n: &[u8], e: &[u8], input: &[u8]) -> Option<Vec<u8>> {
    raise_with(modulus_from(n, 512).filter(|key| input.len() == key.1)?, e, input)
}
/// Verschlüsselt nach PKCS #1 v1.5. `random` füllt mit Zufall. `None`, wenn der Schlüssel nicht taugt oder die Nachricht nicht hineinpasst.
pub fn encrypt(n: &[u8], e: &[u8], message: &[u8], random: fn(&mut [u8])) -> Option<Vec<u8>> {
    modulus(n).and_then(|_| encrypt_old(n, e, message, random))
}
/// Für Programme, auch noch mit Schlüsseln ab 512 Bit
pub fn encrypt_old(n: &[u8], e: &[u8], message: &[u8], random: fn(&mut [u8])) -> Option<Vec<u8>> {
    let (_, length) = modulus_from(n, 512)?;
    let filling = length.checked_sub(message.len() + 3).filter(|&filling| filling >= 8)?;
    let mut block = Secret::zeros(length);
    block[1] = 2;
    random(&mut block[2..2 + filling]);
    for byte in &mut block[2..2 + filling] {
        while *byte == 0 {
            random(core::slice::from_mut(byte));
        }
    }
    block[3 + filling..].copy_from_slice(message);
    raise_with(modulus_from(n, 512)?, e, &block)
}
/// `None`, wenn die Zahlen nicht zusammengehören. Das Ergebnis wird geprüft, bevor es jemand sieht.
pub fn sign(n: &[u8], e: &[u8], d: &[u8], kind: Kind, message: &[u8]) -> Option<Vec<u8>> {
    let (modulus, length) = modulus(n).filter(|_| is_fine(n, e))?;
    let mut secret = numbers(d, modulus.m.len())?;
    if is_zero(&secret) {
        return None;
    }
    let number = numbers(&padded(kind, message, length), modulus.m.len())?;
    let mut out = vec![0; length];
    write(&power(&modulus, &number, &secret), &mut out);
    wipe(&mut secret);
    verify(n, e, kind, message, &out).then_some(out)
}
