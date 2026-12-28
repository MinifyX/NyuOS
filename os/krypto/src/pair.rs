// SPDX-License-Identifier: GPL-2.0-or-later
//! RSA mit eigenem Schlüssel, für Programme, die das vom System verlangen: erzeugen, unterschreiben, entschlüsseln.
//! Prüfsummen kommen hier schon fertig herein. Beim Erzeugen hängt die Dauer davon ab, wie schnell sich Primzahlen finden.
use crate::{hash::Hash, number::{is_zero, less, read, write, Modulus}, rsa::{self, fill, is_exponent, modulus_from, power, raise_with, trim}, same, wipe, Secret};
use alloc::{vec, vec::Vec};

/// Windows nimmt noch 512 Bit. Verbindungen und Zertifikate prüfen strenger.
pub const LEAST: usize = 512;
pub const MOST: usize = 16384;
type Random = fn(&mut [u8]);

/// Alle Zahlen mit dem höchsten Byte zuerst
#[derive(Clone)]
pub struct Pair {
    pub n: Vec<u8>,
    pub e: Vec<u8>,
    pub d: Secret,
    pub p: Secret,
    pub q: Secret,
}
/// Eine geheime Zahl in Stücken
struct Number(Vec<u64>);
impl Drop for Number {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl Number {
    fn read(bytes: &[u8], length: usize) -> Option<Number> {
        let mut out = Number(vec![0; length]);
        read(bytes, &mut out.0).then_some(out)
    }
    fn bytes(&self, length: usize) -> Secret {
        let mut out = Secret::zeros(length);
        write(&self.0, &mut out);
        out
    }
    fn times(&self, other: &Number) -> Number {
        let mut out = Number(vec![0; self.0.len() + other.0.len()]);
        for (i, &a) in self.0.iter().enumerate() {
            let mut carry = 0;
            for (j, &b) in other.0.iter().enumerate() {
                (out.0[i + j], carry) = a.carrying_mul_add(b, out.0[i + j], carry);
            }
            out.0[i + other.0.len()] = carry;
        }
        out
    }
    /// Nur für ungerade Zahlen
    fn minus_one(&self) -> Number {
        let mut out = Number(self.0.clone());
        out.0[0] &= !1;
        out
    }
    /// Teilt und gibt den Rest zurück.
    fn divide(&mut self, by: u64) -> u64 {
        self.0.iter_mut().rev().fold(0, |rest, word| {
            let all = u128::from(rest) << 64 | u128::from(*word);
            *word = (all / u128::from(by)) as u64;
            (all % u128::from(by)) as u64
        })
    }
    fn modulo(&self, by: u64) -> u64 {
        self.0.iter().rev().fold(0, |rest, &word| ((u128::from(rest) << 64 | u128::from(word)) % u128::from(by)) as u64)
    }
    /// Kehrwert von `e` modulo dieser Zahl, in derselben Länge
    fn inverse_of(&self, e: u64) -> Option<Number> {
        // e · d = 1 + k · m, also ist k = -1/m modulo e.
        let k = e - inverse(self.modulo(e), e)?;
        let mut out = Number(vec![0; self.0.len() + 1]);
        let mut carry = 1;
        for (out, &word) in out.0.iter_mut().zip(&self.0) {
            (*out, carry) = k.carrying_mul(word, carry);
        }
        out.0[self.0.len()] = carry;
        (out.divide(e) == 0).then_some(out)
    }
}
fn inverse(a: u64, m: u64) -> Option<u64> {
    let (mut old, mut now) = ((i128::from(m), 0i128), (i128::from(a), 1i128));
    while now.0 != 0 {
        let times = old.0 / now.0;
        (old, now) = (now, (old.0 - times * now.0, old.1 - times * now.1));
    }
    (old.0 == 1).then(|| old.1.rem_euclid(m.into()) as u64)
}
fn small(e: &[u8]) -> Option<u64> {
    is_exponent(e).then(|| trim(e).iter().fold(0, |all, &byte| all << 8 | u64::from(byte)))
}
/// Miller-Rabin mit 16 zufälligen Zahlen. Davor kommt die 2 dran: Sie rechnet sich schneller und sortiert fast alles aus.
fn is_prime(number: &Number, random: Random) -> bool {
    let modulus = Modulus::new(&number.0);
    let words = number.0.len();
    let (mut one, mut start) = (Number(vec![0; words]), Number(vec![0; words]));
    start.0[0] = 1;
    modulus.enter(&start.0, &mut one.0);
    let mut last = Number(vec![0; words]);
    modulus.sub(&vec![0; words], &one.0, &mut last.0);
    let mut odd = number.minus_one();
    let twos = odd.0.iter().position(|&word| word != 0).map_or(0, |at| 64 * at + odd.0[at].trailing_zeros() as usize);
    for _ in 0..twos {
        odd.0.iter_mut().rev().fold(0, |carry, word| {
            let low = *word << 63;
            *word = *word >> 1 | carry;
            low
        });
    }
    'rounds: for round in 0..17 {
        let (mut now, mut next) = (Number(vec![0; words]), Number(vec![0; words]));
        if round == 0 {
            modulus.power_of_two(&odd.0, &mut now.0);
        } else {
            let mut bytes = Secret::zeros(8 * words);
            random(&mut bytes);
            let Some(base) = Number::read(&bytes, words) else { return false };
            modulus.enter(&base.0, &mut next.0);
            if is_zero(&next.0) {
                continue;
            }
            modulus.power(&next.0, &odd.0, &mut now.0);
        }
        if now.0 == one.0 || now.0 == last.0 {
            continue;
        }
        for _ in 1..twos {
            modulus.mul(&now.0, &now.0, &mut next.0);
            core::mem::swap(&mut now, &mut next);
            if now.0 == last.0 {
                continue 'rounds;
            }
        }
        return false;
    }
    true
}
/// Alle ungeraden Primzahlen unter 4096. Wer durch eine davon teilbar ist, braucht die teure Prüfung nicht.
const SMALL: [u16; 563] = {
    let (mut out, mut count, mut number) = ([0; 563], 0, 3);
    while number < 4096 {
        let mut by = 3;
        while by * by <= number && number % by != 0 {
            by += 2;
        }
        if by * by > number {
            out[count] = number;
            count += 1;
        }
        number += 2;
    }
    assert!(count == out.len());
    out
};
/// Ist die Zahl durch eine kleine Primzahl teilbar? Immer zwei zusammen, denn das Teilen der langen Zahl kostet am meisten.
fn has_small_factor(number: &Number) -> bool {
    SMALL.chunks(2).any(|primes| {
        let product = primes.iter().map(|&prime| u32::from(prime)).product::<u32>();
        let rest = number.0.iter().rev().flat_map(|&word| [(word >> 32) as u32, word as u32])
            .fold(0, |rest: u32, half| ((u64::from(rest) << 32 | u64::from(half)) % u64::from(product)) as u32);
        primes.iter().any(|&prime| rest % u32::from(prime) == 0)
    })
}
/// Eine Primzahl mit genau so vielen Bits, die oberen beiden sind gesetzt. Dann hat das Produkt aus zweien doppelt so viele.
fn prime(bits: usize, e: u64, random: Random) -> Number {
    let mut bytes = Secret::zeros(bits.div_ceil(8));
    let (last, top) = (bytes.len() - 1, (bits - 1) % 8);
    loop {
        random(&mut bytes);
        // Das höchste Bit kommt hierher, das zweite daneben oder ins nächste Byte.
        bytes[0] = bytes[0] & ((2u32 << top) - 1) as u8 | 1 << top;
        if top > 0 {
            bytes[0] |= 1 << (top - 1);
        } else {
            bytes[1] |= 0x80;
        }
        bytes[last] |= 1;
        let Some(number) = Number::read(&bytes, bits.div_ceil(64)) else { continue };
        if has_small_factor(&number) || inverse(number.minus_one().modulo(e), e).is_none() {
            continue;
        }
        if is_prime(&number, random) {
            return number;
        }
    }
}

impl Pair {
    /// `bits` ist ein Vielfaches von 8 zwischen `LEAST` und `MOST`.
    pub fn generate(bits: usize, random: Random) -> Option<Pair> {
        const E: [u8; 3] = [1, 0, 1];
        if !(LEAST..=MOST).contains(&bits) || bits % 8 != 0 {
            return None;
        }
        loop {
            let [p, q] = [prime(bits / 2, 65537, random), prime(bits / 2, 65537, random)];
            // Zu nah beieinander liegen sie nur, wenn der Zufall kaputt ist. Die größere kommt zuerst.
            if p.0.last() == q.0.last() {
                continue;
            }
            let (p, q) = if less(&p.0, &q.0) { (q, p) } else { (p, q) };
            return Pair::new(&E, &p.bytes(bits.div_ceil(16)), &q.bytes(bits.div_ceil(16)));
        }
    }
    /// Rechnet den Rest aus. `None`, wenn es mit diesen Zahlen nicht aufgeht.
    pub fn new(e: &[u8], p: &[u8], q: &[u8]) -> Option<Pair> {
        let small = small(e)?;
        let words = p.len().max(q.len()).div_ceil(8);
        let [p, q] = [p, q].map(|one| Number::read(one, words).filter(|one| one.0.first().is_some_and(|low| low & 1 != 0)));
        let (p, q) = (p?, q?);
        let n = p.times(&q).bytes(16 * words);
        let n = trim(&n).to_vec();
        modulus_from(&n, LEAST)?;
        let d = p.minus_one().times(&q.minus_one()).inverse_of(small)?;
        let half = n.len().div_ceil(2);
        let pair = Pair { e: trim(e).to_vec(), d: d.bytes(n.len()), p: p.bytes(half), q: q.bytes(half), n };
        // Passen sie nicht zusammen, geht diese Probe nicht auf.
        let mut probe = vec![0; pair.n.len()];
        probe[pair.n.len() - 1] = 2;
        pair.calculate(&probe).map(|_| pair)
    }
    /// Reste für schnelleres Rechnen: d modulo p-1, d modulo q-1 und der Kehrwert von q modulo p
    pub fn parts(&self) -> Option<[Secret; 3]> {
        let (e, words) = (small(&self.e)?, self.p.len().div_ceil(8));
        let [p, q] = [&self.p, &self.q].map(|one| Number::read(one, words));
        let (p, q) = (p?, q?);
        let modulus = Modulus::new(&Number::read(&self.p, trim(&self.p).len().div_ceil(8))?.0);
        let length = modulus.m.len();
        if !is_zero(&q.0[length..]) {
            return None;
        }
        let [mut start, mut out] = [(); 2].map(|_| Number(vec![0; length]));
        // `enter` rechnet auch gleich modulo p, falls q größer ist.
        modulus.enter(&q.0[..length], &mut start.0);
        modulus.invert(&start.0, &mut out.0);
        modulus.leave(&out.0, &mut start.0);
        Some([p.minus_one().inverse_of(e)?.bytes(self.p.len()), q.minus_one().inverse_of(e)?.bytes(self.q.len()), start.bytes(self.p.len())])
    }
    /// Mit dem geheimen Schlüssel. Das Ergebnis wird zurückgerechnet, bevor es jemand sieht, denn ein einziger Rechenfehler verriete ihn.
    pub fn calculate(&self, input: &[u8]) -> Option<Secret> {
        let (modulus, length) = modulus_from(&self.n, LEAST)?;
        let words = modulus.m.len();
        let number = Number::read(input, words).filter(|number| input.len() == length && less(&number.0, &modulus.m))?;
        let secret = Number::read(&self.d, words)?;
        let out = Number(power(&modulus, &number.0, &secret.0)).bytes(length);
        let back = Secret::from(raise_with((modulus, length), &self.e, &out)?);
        same(&back, input).then_some(out)
    }
    /// PKCS #1 v1.5. `named` ist die Prüfsumme mit dem Namen des Verfahrens davor, oder ganz ohne.
    pub fn sign(&self, named: &[u8]) -> Option<Vec<u8>> {
        (named.len() + 11 <= self.n.len()).then(|| fill(named, self.n.len())).and_then(|block| self.calculate(&block)).map(|out| out.to_vec())
    }
    pub fn sign_pss<H: Hash>(&self, hash: &[u8], salt: usize, random: Random) -> Option<Vec<u8>> {
        let bits = 8 * self.n.len() - self.n[0].leading_zeros() as usize - 1;
        let length = bits.div_ceil(8);
        let filling = length.checked_sub(H::SIZE + salt + 2)?;
        let mut own = vec![0; salt];
        random(&mut own);
        let sum = H::of(&[&[0; 8], hash, &own]);
        let mut block = vec![0; self.n.len()];
        let part = &mut block[self.n.len() - length..];
        part[filling] = 1;
        part[filling + 1..][..salt].copy_from_slice(&own);
        let (data, tail) = part.split_at_mut(length - H::SIZE - 1);
        rsa::mask::<H>(sum.as_ref(), data);
        data[0] &= (255u32 >> (8 * length - bits)) as u8;
        tail[..H::SIZE].copy_from_slice(sum.as_ref());
        tail[H::SIZE] = 0xbc;
        self.calculate(&block).map(|out| out.to_vec())
    }
    /// PKCS #1 v1.5. Ob es nicht aufging, soll niemand an der Dauer sehen: Jedes Byte wird angesehen, erst dann entschieden.
    pub fn decrypt(&self, input: &[u8]) -> Option<Secret> {
        let block = self.calculate(input)?;
        let (mut found, mut start, mut bad) = (0usize, 0usize, block[0] | block[1] ^ 2);
        for (at, &byte) in block.iter().enumerate().skip(2) {
            let is_end = usize::from(core::hint::black_box(byte) == 0) & (1 - found);
            start |= at * is_end;
            found |= is_end;
        }
        bad |= u8::from(found == 0) | u8::from(start < 10);
        (core::hint::black_box(bad) == 0).then(|| Secret::new(&block[start + 1..]))
    }
    pub fn decrypt_oaep<H: Hash>(&self, input: &[u8], label: &[u8]) -> Option<Secret> {
        if self.n.len() < 2 * H::SIZE + 2 {
            return None;
        }
        let mut block = self.calculate(input)?;
        let first = block[0];
        let (seed, data) = block[1..].split_at_mut(H::SIZE);
        rsa::mask::<H>(data, seed);
        rsa::mask::<H>(seed, data);
        let (sum, rest) = data.split_at(H::SIZE);
        let mut bad = first | u8::from(!same(sum, H::of(&[label]).as_ref()));
        let (mut found, mut start) = (0usize, 0usize);
        for (at, &byte) in rest.iter().enumerate() {
            let is_one = usize::from(core::hint::black_box(byte) == 1) & (1 - found);
            bad |= u8::from(byte > 1) & (1 - found as u8);
            start |= at * is_one;
            found |= is_one;
        }
        bad |= 1 - found as u8;
        (core::hint::black_box(bad) == 0).then(|| Secret::new(&rest[start + 1..]))
    }
}
/// Verschlüsselt für den, der den geheimen Schlüssel hat. `None`, wenn es nicht hineinpasst.
pub fn encrypt_oaep<H: Hash>(n: &[u8], e: &[u8], message: &[u8], label: &[u8], random: Random) -> Option<Vec<u8>> {
    let key = modulus_from(n, LEAST)?;
    let length = key.1;
    let filling = length.checked_sub(2 * H::SIZE + 2 + message.len())?;
    let mut block = Secret::zeros(length);
    let (seed, data) = block[1..].split_at_mut(H::SIZE);
    random(seed);
    data[..H::SIZE].copy_from_slice(H::of(&[label]).as_ref());
    data[H::SIZE + filling] = 1;
    data[H::SIZE + filling + 1..].copy_from_slice(message);
    rsa::mask::<H>(seed, data);
    rsa::mask::<H>(data, seed);
    raise_with(key, e, &block)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verdoppeln und Malnehmen kommen zum selben Ergebnis, und Vielfache kleiner Primzahlen fallen alle auf.
    #[test]
    fn faster_prime_search_agrees() {
        let mut state = 1u64;
        let mut next = || {
            state = state.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
            state ^ state >> 29
        };
        for words in [1, 2, 4, 16, 33] {
            for _ in 0..20 {
                let mut m: Vec<u64> = (0..words).map(|_| next()).collect();
                m[0] |= 1;
                m[words - 1] |= 1 << 63;
                let modulus = Modulus::new(&m);
                let (mut two, mut start, mut fast, mut slow) = (vec![0; words], vec![0; words], vec![0; words], vec![0; words]);
                two[0] = 2;
                modulus.enter(&two, &mut start);
                let exponent: Vec<u64> = (0..words).map(|_| next()).collect();
                modulus.power_of_two(&exponent, &mut fast);
                modulus.power(&start, &exponent, &mut slow);
                assert_eq!(fast, slow);
                let number = Number(m);
                assert_eq!(has_small_factor(&number), SMALL.iter().any(|&prime| number.modulo(prime.into()) == 0));
            }
        }
        assert_eq!((SMALL[0], SMALL[562]), (3, 4093));
        for prime in SMALL {
            assert!(has_small_factor(&Number(vec![1 << 63 | 1, 1 << 63]).times(&Number(vec![prime.into()]))), "{prime}");
        }
        // 2047 = 23 · 89 und 3215031751 bestehen die Prüfung mit der 2, die zufälligen Zahlen erkennen sie trotzdem.
        fn noise(out: &mut [u8]) {
            use std::hash::{BuildHasher, Hasher};
            out.iter_mut().for_each(|byte| *byte = std::collections::hash_map::RandomState::new().build_hasher().finish() as u8);
        }
        for (number, prime) in [(2047, false), (3_215_031_751, false), (3_825_123_056_546_413_051, false), (4099, true), (18_446_744_073_709_551_557, true)] {
            assert_eq!(is_prime(&Number(vec![number]), noise), prime, "{number}");
        }
    }
}
