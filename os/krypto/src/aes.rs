// SPDX-License-Identifier: GPL-2.0-or-later
//! AES mit 128, 192 und 256 Bit (FIPS 197), für CTR, GCM und das alte CBC. Nur CBC braucht auch den Rückweg.
//!
//! Kann es der Prozessor selbst, rechnet er. Sonst laufen acht Blöcke zugleich in Scheiben: Eine Zahl enthält von allen 128 Bytes
//! dasselbe Bit. So braucht es keine Tabelle, deren Stelle etwas verraten könnte.
use crate::wipe;

pub type Block = [u8; 16];
type Slices = [u128; 8];

pub struct Aes {
    keys: [Block; 15],
    slices: [Slices; 15],
    rounds: usize,
    #[cfg_attr(not(all(target_arch = "x86_64", target_feature = "sse2")), allow(dead_code))]
    fast: bool,
}

/// Tauscht Zeilen und Spalten eines Quadrats aus 8 x 8 Bit.
fn turn(mut x: u64) -> u64 {
    for (shift, mask) in [(7, 0x00aa00aa00aa00aa), (14, 0x0000cccc0000cccc), (28, 0x00000000f0f0f0f0)] {
        let t = (x ^ x >> shift) & mask;
        x ^= t ^ t << shift;
    }
    x
}
fn slice(blocks: &[Block; 8]) -> Slices {
    let mut out = [0; 8];
    for (at, bytes) in blocks.as_flattened().as_chunks().0.iter().enumerate() {
        for (slice, part) in out.iter_mut().zip(turn(u64::from_le_bytes(*bytes)).to_le_bytes()) {
            *slice |= u128::from(part) << (8 * at);
        }
    }
    out
}
fn join(slices: &Slices, blocks: &mut [Block; 8]) {
    for (at, bytes) in blocks.as_flattened_mut().as_chunks_mut().0.iter_mut().enumerate() {
        *bytes = turn(u64::from_le_bytes(slices.map(|slice| (slice >> (8 * at)) as u8))).to_le_bytes();
    }
}
/// Die S-Box als Schaltung aus 113 Gattern nach Boyar und Peralta
fn substitute(q: &mut Slices) {
    let [x7, x6, x5, x4, x3, x2, x1, x0] = *q;
    let (y14, y13, y9, y8, t0) = (x3 ^ x5, x0 ^ x6, x0 ^ x3, x0 ^ x5, x1 ^ x2);
    let y1 = t0 ^ x7;
    let (y4, y12, y2, y5) = (y1 ^ x3, y13 ^ y14, y1 ^ x0, y1 ^ x6);
    let (y3, t1) = (y5 ^ y8, x4 ^ y12);
    let (y15, y20) = (t1 ^ x5, t1 ^ x1);
    let (y6, y10, y11) = (y15 ^ x7, y15 ^ t0, y20 ^ y9);
    let (y7, y17, y19, y16) = (x7 ^ y11, y10 ^ y11, y10 ^ y8, t0 ^ y11);
    let (y21, y18) = (y13 ^ y16, x0 ^ y16);
    let t2 = y12 & y15;
    let (t4, t6) = (y3 & y6 ^ t2, y4 & x7 ^ t2);
    let t7 = y13 & y16;
    let (t9, t11) = (y5 & y1 ^ t7, y2 & y7 ^ t7);
    let t12 = y9 & y11;
    let (t14, t16) = (y14 & y17 ^ t12, y8 & y10 ^ t12);
    let (t21, t22, t23, t24) = (t4 ^ t14 ^ y20, t6 ^ t16 ^ y19, t9 ^ t14 ^ y21, t11 ^ t16 ^ y18);
    let (t25, t26) = (t21 ^ t22, t21 & t23);
    let t27 = t24 ^ t26;
    let t29 = t25 & t27 ^ t22;
    let t33 = (t22 ^ t26) & (t23 ^ t24) ^ t24;
    let (t34, t35) = (t23 ^ t33, t27 ^ t33);
    let t36 = t24 & t35;
    let t37 = t36 ^ t34;
    let t40 = t25 ^ t29 & (t27 ^ t36);
    let (t41, t42, t43, t44) = (t40 ^ t37, t29 ^ t33, t29 ^ t40, t33 ^ t37);
    let t45 = t42 ^ t41;
    let [z0, z1, z2, z3, z4, z5, z6, z7, z8] = [t44 & y15, t37 & y6, t33 & x7, t43 & y16, t40 & y1, t29 & y7, t42 & y11, t45 & y17, t41 & y10];
    let [z9, z10, z11, z12, z13, z14, z15, z16, z17] = [t44 & y12, t37 & y3, t33 & y4, t43 & y13, t40 & y5, t29 & y2, t42 & y9, t45 & y14, t41 & y8];
    let (t46, t47, t48, t49, t50, t51) = (z15 ^ z16, z10 ^ z11, z5 ^ z13, z9 ^ z10, z2 ^ z12, z2 ^ z5);
    let (t52, t53, t54, t55, t56) = (z7 ^ z8, z0 ^ z3, z6 ^ z7, z16 ^ z17, z12 ^ t48);
    let (t57, t58, t59) = (t50 ^ t53, z4 ^ t46, z3 ^ t54);
    let (t60, t61, t62, t63, t64) = (t46 ^ t57, z14 ^ t57, t52 ^ t58, t49 ^ t58, z4 ^ t59);
    let (t65, t66) = (t61 ^ t62, z1 ^ t63);
    let (s0, s6, s7, t67) = (t59 ^ t63, t56 ^ !t62, t48 ^ !t60, t64 ^ t65);
    let (s3, s4, s5) = (t53 ^ t66, t51 ^ t66, t47 ^ t65);
    *q = [s7, s6, s5, s4, s3, t55 ^ !t67, t64 ^ !s3, s0];
}
const fn every(lane: u16) -> u128 {
    lane as u128 * 0x0001_0001_0001_0001_0001_0001_0001_0001
}
/// Zeile r rückt um r Spalten. In jedem Block steht Zeile r von Spalte c an Stelle 4c + r.
fn shift_rows(q: &mut Slices) {
    for x in q {
        *x = *x & every(0x1111) | (*x & every(0x2220)) >> 4 | (*x & every(0x0002)) << 12 | (*x & every(0x4400)) >> 8 | (*x & every(0x0044)) << 8
            | (*x & every(0x8000)) >> 12 | (*x & every(0x0888)) << 4;
    }
}
fn mix_columns(q: &mut Slices) {
    let next = |x: u128| (x & every(0xeeee)) >> 1 | (x & every(0x1111)) << 3;
    let a = *q;
    let b = a.map(next);
    let c: Slices = core::array::from_fn(|i| a[i] ^ b[i]);
    for i in 0..8 {
        let double = if i > 0 { c[i - 1] } else { 0 } ^ if [0, 1, 3, 4].contains(&i) { c[7] } else { 0 };
        q[i] = double ^ b[i] ^ next(next(c[i]));
    }
}
/// Rückweg der S-Box: Sie ist Kehrwert, dann eine feste Abbildung. Hebt man die vorher und nachher auf, bleibt der Kehrwert.
fn substitute_back(q: &mut Slices) {
    let undo = |q: &mut Slices| {
        let old = *q;
        *q = core::array::from_fn(|i| old[(i + 2) % 8] ^ old[(i + 5) % 8] ^ old[(i + 7) % 8] ^ if i == 0 || i == 2 { u128::MAX } else { 0 });
    };
    undo(q);
    substitute(q);
    undo(q);
}

#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
mod own {
    use super::{Aes, Block};
    use core::arch::x86_64::*;

    /// Bits aus CPUID 1: 1 PCLMULQDQ, 25 AES. SSE2 hat jeder Prozessor mit 64 Bit.
    pub fn has(bit: u32) -> bool {
        __cpuid(1).ecx >> bit & 1 != 0
    }
    #[target_feature(enable = "aes")]
    pub fn encrypt(aes: &Aes, blocks: &mut [Block; 8]) {
        // SAFETY: Jeder Block hat 16 Bytes, und diese Befehle verlangen keine Ausrichtung.
        unsafe {
            let load = |block: &Block| _mm_loadu_si128(block.as_ptr().cast());
            let mut x: [__m128i; 8] = core::array::from_fn(|i| _mm_xor_si128(load(&blocks[i]), load(&aes.keys[0])));
            for key in &aes.keys[1..aes.rounds] {
                let key = load(key);
                for x in &mut x {
                    *x = _mm_aesenc_si128(*x, key);
                }
            }
            let last = load(&aes.keys[aes.rounds]);
            for (block, x) in blocks.iter_mut().zip(x) {
                _mm_storeu_si128(block.as_mut_ptr().cast(), _mm_aesenclast_si128(x, last));
            }
        }
    }
    #[target_feature(enable = "aes")]
    pub fn decrypt(aes: &Aes, blocks: &mut [Block; 8]) {
        // SAFETY: wie oben
        unsafe {
            let load = |block: &Block| _mm_loadu_si128(block.as_ptr().cast());
            let mut x: [__m128i; 8] = core::array::from_fn(|i| _mm_xor_si128(load(&blocks[i]), load(&aes.keys[aes.rounds])));
            for key in aes.keys[1..aes.rounds].iter().rev() {
                let key = _mm_aesimc_si128(load(key));
                for x in &mut x {
                    *x = _mm_aesdec_si128(*x, key);
                }
            }
            let last = load(&aes.keys[0]);
            for (block, x) in blocks.iter_mut().zip(x) {
                _mm_storeu_si128(block.as_mut_ptr().cast(), _mm_aesdeclast_si128(x, last));
            }
        }
    }
}
#[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
pub(crate) use own::has;

impl Aes {
    /// Der Schlüssel hat 16, 24 oder 32 Bytes.
    pub fn new(key: &[u8]) -> Self {
        #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
        let fast = has(25);
        #[cfg(not(all(target_arch = "x86_64", target_feature = "sse2")))]
        let fast = false;
        Self::with(key, fast)
    }
    pub(crate) fn with(key: &[u8], fast: bool) -> Self {
        assert!(matches!(key.len(), 16 | 24 | 32), "Schlüssel mit {} Bytes", key.len());
        let (width, rounds) = (key.len() / 4, key.len() / 4 + 6);
        let mut aes = Aes { keys: [[0; 16]; 15], slices: [[0; 8]; 15], rounds, fast };
        let words = aes.keys.as_flattened_mut().as_chunks_mut::<4>().0;
        words.as_flattened_mut()[..key.len()].copy_from_slice(key);
        let mut constant = 1u8;
        for i in width..4 * (rounds + 1) {
            let mut word = words[i - 1];
            if i % width == 0 {
                word.rotate_left(1);
            }
            if i % width == 0 || width == 8 && i % 8 == 4 {
                let mut blocks = [[0; 16]; 8];
                blocks[0][..4].copy_from_slice(&word);
                let mut slices = slice(&blocks);
                substitute(&mut slices);
                join(&slices, &mut blocks);
                word.copy_from_slice(&blocks[0][..4]);
                wipe(&mut slices);
                wipe(&mut blocks);
            }
            if i % width == 0 {
                word[0] ^= constant;
                constant = constant << 1 ^ (constant >> 7) * 0x1b;
            }
            words[i] = core::array::from_fn(|at| words[i - width][at] ^ word[at]);
        }
        for (slices, key) in aes.slices.iter_mut().zip(&aes.keys) {
            *slices = slice(&[*key; 8]);
        }
        aes
    }
    #[cfg(test)]
    pub(crate) fn is_fast(&self) -> bool {
        self.fast
    }
    pub fn encrypt(&self, blocks: &mut [Block; 8]) {
        #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
        if self.fast {
            // SAFETY: `fast` gilt nur, wenn der Prozessor es kann.
            return unsafe { own::encrypt(self, blocks) };
        }
        let mut q = slice(blocks);
        let add = |q: &mut Slices, round: usize| q.iter_mut().zip(&self.slices[round]).for_each(|(q, key)| *q ^= key);
        add(&mut q, 0);
        for round in 1..=self.rounds {
            substitute(&mut q);
            shift_rows(&mut q);
            if round < self.rounds {
                mix_columns(&mut q);
            }
            add(&mut q, round);
        }
        join(&q, blocks);
    }
    pub fn decrypt(&self, blocks: &mut [Block; 8]) {
        #[cfg(all(target_arch = "x86_64", target_feature = "sse2"))]
        if self.fast {
            // SAFETY: `fast` gilt nur, wenn der Prozessor es kann.
            return unsafe { own::decrypt(self, blocks) };
        }
        let mut q = slice(blocks);
        let add = |q: &mut Slices, round: usize| q.iter_mut().zip(&self.slices[round]).for_each(|(q, key)| *q ^= key);
        add(&mut q, self.rounds);
        for round in (0..self.rounds).rev() {
            // Beide Schritte sind nach vier Malen wieder am Anfang, dreimal vorwärts ist also einmal zurück.
            (0..3).for_each(|_| shift_rows(&mut q));
            substitute_back(&mut q);
            add(&mut q, round);
            if round > 0 {
                (0..3).for_each(|_| mix_columns(&mut q));
            }
        }
        join(&q, blocks);
    }
    /// CBC (SP 800-38A). `data` besteht aus ganzen Blöcken, danach steht in `chain` der letzte verschlüsselte.
    pub fn cbc_encrypt(&self, chain: &mut Block, data: &mut [u8]) {
        let (blocks, rest) = data.as_chunks_mut::<16>();
        assert!(rest.is_empty());
        for block in blocks {
            block.iter_mut().zip(&*chain).for_each(|(byte, chain)| *byte ^= chain);
            *block = self.encrypt_one(*block);
            *chain = *block;
        }
    }
    pub fn cbc_decrypt(&self, chain: &mut Block, data: &mut [u8]) {
        let (blocks, rest) = data.as_chunks_mut::<16>();
        assert!(rest.is_empty());
        for part in blocks.chunks_mut(8) {
            let mut plain = [[0; 16]; 8];
            plain[..part.len()].copy_from_slice(part);
            self.decrypt(&mut plain);
            for (block, plain) in part.iter_mut().zip(&plain) {
                let before = core::mem::replace(chain, *block);
                *block = core::array::from_fn(|i| plain[i] ^ before[i]);
            }
            wipe(&mut plain);
        }
    }
    pub fn encrypt_one(&self, block: Block) -> Block {
        let mut blocks = [block; 8];
        self.encrypt(&mut blocks);
        blocks[0]
    }
}
impl Drop for Aes {
    fn drop(&mut self) {
        wipe(&mut self.keys);
        wipe(&mut self.slices);
    }
}

/// Verschlüsselt fortlaufend, die Länge der Stücke spielt keine Rolle (SP 800-38A).
pub struct Ctr {
    aes: Aes,
    counter: u128,
    stream: [Block; 8],
    used: usize,
}
impl Ctr {
    pub fn new(key: &[u8], start: Block) -> Self {
        Ctr { aes: Aes::new(key), counter: u128::from_be_bytes(start), stream: [[0; 16]; 8], used: 128 }
    }
    pub fn apply(&mut self, mut data: &mut [u8]) {
        while !data.is_empty() {
            if self.used == 128 {
                self.stream = core::array::from_fn(|i| self.counter.wrapping_add(i as u128).to_be_bytes());
                self.counter = self.counter.wrapping_add(8);
                self.aes.encrypt(&mut self.stream);
                self.used = 0;
            }
            let count = data.len().min(128 - self.used);
            let (now, later) = data.split_at_mut(count);
            now.iter_mut().zip(&self.stream.as_flattened()[self.used..]).for_each(|(byte, stream)| *byte ^= stream);
            self.used += count;
            data = later;
        }
    }
}
impl Drop for Ctr {
    fn drop(&mut self) {
        wipe(&mut self.stream);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Die Schaltung gegen die Definition: Kehrwert in GF(2^8), dann die feste Abbildung
    #[test]
    fn substitution() {
        let times = |mut a: u8, mut b: u8| {
            let mut sum = 0;
            while b > 0 {
                sum ^= if b & 1 > 0 { a } else { 0 };
                a = a << 1 ^ (a >> 7) * 0x1b;
                b >>= 1;
            }
            sum
        };
        for value in 0..=255u8 {
            let inverse = (0..=255).find(|&other| times(value, other) == 1).unwrap_or(0);
            let wanted = (0..5).fold(0x63, |sum, by| sum ^ inverse.rotate_left(by));
            let mut blocks = [[value; 16]; 8];
            let mut slices = slice(&blocks);
            substitute(&mut slices);
            join(&slices, &mut blocks);
            assert_eq!(blocks, [[wanted; 16]; 8]);
        }
    }
}
