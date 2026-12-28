// SPDX-License-Identifier: GPL-2.0-or-later
//! AES-GCM (SP 800-38D) mit 96 Bit langer Nonce und voller Prüfsumme
use crate::{aes::{Aes, Block}, same, wipe};

/// Malnehmen ohne Übertrag. Zwischen den Bits bleiben je drei Stellen frei, dort landen die Überträge.
fn low(x: u64, y: u64) -> u64 {
    const HOLES: u64 = 0x1111111111111111;
    let (x, y): ([u64; 4], [u64; 4]) = (core::array::from_fn(|i| x & HOLES << i), core::array::from_fn(|i| y & HOLES << i));
    (0..4).fold(0, |sum, i| sum | (0..4).fold(0, |part, j| part ^ x[j].wrapping_mul(y[(4 + i - j) % 4])) & HOLES << i)
}
fn multiply(x: u64, y: u64) -> u128 {
    // Die obere Hälfte ist rückwärts gelesen auch eine untere.
    let high = low(x.reverse_bits(), y.reverse_bits()).reverse_bits() >> 1;
    u128::from(high) << 64 | u128::from(low(x, y))
}
/// Rechnet ganze Blöcke in die Summe. Das höchste Bit steht für x^0, deshalb schiebt ein Malnehmen mit x nach rechts.
#[inline(always)]
fn absorb(key: u128, sum: &mut u128, blocks: &[Block], multiply: impl Fn(u64, u64) -> u128) {
    let half = |x: u128| (x as u64, (x >> 64) as u64);
    let (b0, b1) = half(key);
    for block in blocks {
        let (a0, a1) = half(*sum ^ u128::from_be_bytes(*block));
        let (l, h) = (multiply(a0, b0), multiply(a1, b1));
        let m = multiply(a0 ^ a1, b0 ^ b1) ^ l ^ h;
        let (l, h) = (l ^ m << 64, h ^ m >> 64);
        let (l, h) = (l << 1, h << 1 | l >> 127);
        // x^128 = x^7 + x^2 + x + 1, zweimal, denn beim ersten Mal läuft etwas über.
        let again = l << 127 ^ l << 126 ^ l << 121;
        let fold = |x: u128| x ^ x >> 1 ^ x >> 2 ^ x >> 7;
        *sum = h ^ fold(l) ^ fold(again);
    }
}
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
#[target_feature(enable = "pclmulqdq")]
fn absorb_fast(key: u128, sum: &mut u128, blocks: &[Block]) {
    use core::arch::x86_64::*;
    absorb(key, sum, blocks, |x, y| {
        let product = _mm_clmulepi64_si128::<0>(_mm_cvtsi64_si128(x as i64), _mm_cvtsi64_si128(y as i64));
        // SAFETY: gleich groß, beides nur Bits
        unsafe { core::mem::transmute::<__m128i, u128>(product) }
    });
}

pub struct Gcm {
    aes: Aes,
    key: u128,
    #[cfg_attr(not(all(target_arch = "x86_64", target_feature = "sse2")), allow(dead_code))]
    fast: bool,
}
impl Gcm {
    pub fn new(key: &[u8]) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
        let fast = crate::aes::has(1);
        #[cfg(not(all(target_arch = "x86_64", target_feature = "sse2")))]
        let fast = false;
        Self::with(Aes::new(key), fast)
    }
    pub(crate) fn with(aes: Aes, fast: bool) -> Self {
        let key = u128::from_be_bytes(aes.encrypt_one([0; 16]));
        Gcm { aes, key, fast }
    }
    fn add(&self, sum: &mut u128, bytes: &[u8]) {
        let absorb = |sum: &mut u128, blocks: &[Block]| {
            #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
            if self.fast {
                // SAFETY: `fast` gilt nur, wenn der Prozessor es kann.
                return unsafe { absorb_fast(self.key, sum, blocks) };
            }
            absorb(self.key, sum, blocks, multiply)
        };
        let (blocks, rest) = bytes.as_chunks();
        absorb(sum, blocks);
        if !rest.is_empty() {
            let mut last = [0; 16];
            last[..rest.len()].copy_from_slice(rest);
            absorb(sum, &[last]);
        }
    }
    fn counter(nonce: &[u8; 12], number: u32) -> Block {
        let mut block = [0; 16];
        block[..12].copy_from_slice(nonce);
        block[12..].copy_from_slice(&number.to_be_bytes());
        block
    }
    fn cipher(&self, nonce: &[u8; 12], data: &mut [u8]) {
        let mut stream = [[0; 16]; 8];
        for (i, part) in data.chunks_mut(128).enumerate() {
            stream = core::array::from_fn(|j| Self::counter(nonce, (8 * i + j) as u32 + 2));
            self.aes.encrypt(&mut stream);
            part.iter_mut().zip(stream.as_flattened()).for_each(|(byte, stream)| *byte ^= stream);
        }
        wipe(&mut stream);
    }
    fn tag(&self, nonce: &[u8; 12], extra: &[u8], data: &[u8]) -> [u8; 16] {
        let mut sum = 0;
        self.add(&mut sum, extra);
        self.add(&mut sum, data);
        self.add(&mut sum, &((extra.len() as u128 * 8) << 64 | data.len() as u128 * 8).to_be_bytes());
        (sum ^ u128::from_be_bytes(self.aes.encrypt_one(Self::counter(nonce, 1)))).to_be_bytes()
    }
    /// Danach liefe der Zähler über.
    const MOST: u64 = ((1 << 32) - 16) * 16;
    /// Verschlüsselt an Ort und Stelle und liefert die Prüfsumme. Dieselbe Nonce darf es unter einem Schlüssel nie zweimal geben.
    pub fn seal(&self, nonce: &[u8; 12], extra: &[u8], data: &mut [u8]) -> [u8; 16] {
        assert!(data.len() as u64 <= Self::MOST);
        self.cipher(nonce, data);
        self.tag(nonce, extra, data)
    }
    /// Entschlüsselt nur, wenn die Prüfsumme stimmt. Sonst bleibt alles, wie es ist.
    #[must_use]
    pub fn open(&self, nonce: &[u8; 12], extra: &[u8], data: &mut [u8], given: &[u8]) -> bool {
        let fine = data.len() as u64 <= Self::MOST && same(&self.tag(nonce, extra, data), given);
        if fine {
            self.cipher(nonce, data);
        }
        fine
    }
}
/// Für Programme, die ihre Daten in Stücken bringen oder eine andere Länge der Nonce wollen. Auch beim Entschlüsseln kommen sie heraus, bevor
/// die Prüfsumme feststeht. Wer das benutzt, muss selbst darauf warten.
#[derive(Clone, Copy, Default)]
pub struct Parts {
    pub sum: u128,
    /// So viele Bytes sind schon verrechnet.
    pub extra: u64,
    pub data: u64,
}
impl Gcm {
    /// Damit beginnt das Zählen. Wer in Stücken rechnet, hebt es auf und gibt es jedes Mal mit.
    pub fn start(&self, nonce: &[u8]) -> Block {
        if let Ok(nonce) = nonce.try_into() {
            return Self::counter(nonce, 1);
        }
        let mut sum = 0;
        self.add(&mut sum, nonce);
        self.add(&mut sum, &(nonce.len() as u128 * 8).to_be_bytes());
        sum.to_be_bytes()
    }
    /// Alle Stücke bis auf das letzte sind ganze Blöcke, hier und bei `step`.
    pub fn extra(&self, parts: &mut Parts, extra: &[u8]) {
        self.add(&mut parts.sum, extra);
        parts.extra += extra.len() as u64;
    }
    /// `false`, wenn es unter diesem Anfang zu viel wird. Dann ist nichts passiert.
    #[must_use]
    pub fn step(&self, start: &Block, parts: &mut Parts, data: &mut [u8], seals: bool) -> bool {
        if parts.data.saturating_add(data.len() as u64) > Self::MOST {
            return false;
        }
        if !seals {
            self.add(&mut parts.sum, data);
        }
        // Es zählen nur die letzten vier Bytes hoch.
        let first = u32::from_be_bytes(*start.last_chunk().unwrap()).wrapping_add(1).wrapping_add((parts.data / 16) as u32);
        let mut stream = [[0; 16]; 8];
        for (i, part) in data.chunks_mut(128).enumerate() {
            stream = core::array::from_fn(|j| Self::counter(start.first_chunk().unwrap(), first.wrapping_add((8 * i + j) as u32)));
            self.aes.encrypt(&mut stream);
            part.iter_mut().zip(stream.as_flattened()).for_each(|(byte, stream)| *byte ^= stream);
        }
        wipe(&mut stream);
        if seals {
            self.add(&mut parts.sum, data);
        }
        parts.data += data.len() as u64;
        true
    }
    pub fn end(&self, start: &Block, parts: &Parts) -> [u8; 16] {
        let mut sum = parts.sum;
        self.add(&mut sum, &(u128::from(parts.extra * 8) << 64 | u128::from(parts.data * 8)).to_be_bytes());
        (sum ^ u128::from_be_bytes(self.aes.encrypt_one(*start))).to_be_bytes()
    }
}
impl Drop for Gcm {
    fn drop(&mut self) {
        wipe(core::slice::from_mut(&mut self.key));
    }
}
