// SPDX-License-Identifier: GPL-2.0-or-later
//! SHA-1 (FIPS 180-4) und MD5 (RFC 1321). Beide sind gebrochen und nur für alte TLS-Fassungen da, wo sie in einem HMAC noch halten.
//! Für Unterschriften in Zertifikaten gelten sie nicht.
use crate::hash::Hash;

/// Sammelt Bytes zu Blöcken. Beide Verfahren unterscheiden sich danach nur in der Reihenfolge der Bytes.
#[derive(Clone)]
struct Blocks<const N: usize> {
    state: [u32; N],
    block: [u8; 64],
    length: u64,
}
impl<const N: usize> Blocks<N> {
    fn new(state: [u32; N]) -> Self {
        Blocks { state, block: [0; 64], length: 0 }
    }
    fn add(&mut self, mut bytes: &[u8], mix: fn(&mut [u32; N], &[u8; 64])) {
        while !bytes.is_empty() {
            let used = (self.length % 64) as usize;
            let (now, later) = bytes.split_at(bytes.len().min(64 - used));
            self.block[used..used + now.len()].copy_from_slice(now);
            self.length += now.len() as u64;
            if used + now.len() == 64 {
                mix(&mut self.state, &self.block);
            }
            bytes = later;
        }
    }
    fn end(&mut self, bits: [u8; 8], mix: fn(&mut [u32; N], &[u8; 64])) {
        let zeros = (119 - self.length % 64) % 64;
        self.add(&[0x80], mix);
        self.add(&[0; 64][..zeros as usize], mix);
        self.add(&bits, mix);
    }
}

#[derive(Clone)]
pub struct Sha1(Blocks<5>);
impl Default for Sha1 {
    fn default() -> Self {
        Sha1(Blocks::new([0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476, 0xc3d2e1f0]))
    }
}
fn mix_sha1(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut w = [0u32; 80];
    for (word, bytes) in w.iter_mut().zip(block.as_chunks().0) {
        *word = u32::from_be_bytes(*bytes);
    }
    for i in 16..80 {
        w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (i, w) in w.into_iter().enumerate() {
        let (f, k) = match i / 20 {
            0 => (b & c | !b & d, 0x5a827999),
            1 => (b ^ c ^ d, 0x6ed9eba1),
            2 => (b & c | b & d | c & d, 0x8f1bbcdc),
            _ => (b ^ c ^ d, 0xca62c1d6),
        };
        let new = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(w);
        (e, d, c, b, a) = (d, c, b.rotate_left(30), a, new);
    }
    state.iter_mut().zip([a, b, c, d, e]).for_each(|(state, value)| *state = state.wrapping_add(value));
}
impl Hash for Sha1 {
    const BLOCK: usize = 64;
    const SIZE: usize = 20;
    type Out = [u8; 20];
    fn add(&mut self, bytes: &[u8]) {
        self.0.add(bytes, mix_sha1)
    }
    fn finish(mut self) -> [u8; 20] {
        self.0.end((self.0.length * 8).to_be_bytes(), mix_sha1);
        self.state()
    }
    fn state(&self) -> [u8; 20] {
        let mut out = [0; 20];
        out.as_chunks_mut().0.iter_mut().zip(self.0.state).for_each(|(bytes, word)| *bytes = word.to_be_bytes());
        out
    }
}

#[derive(Clone)]
pub struct Md5(Blocks<4>);
impl Default for Md5 {
    fn default() -> Self {
        Md5(Blocks::new([0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476]))
    }
}
/// Ganzer Teil von 2^32 · |sin(i + 1)|
const SINES: [u32; 64] = [
    0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613, 0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1,
    0x895cd7be, 0x6b901122, 0xfd987193, 0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d, 0x02441453,
    0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed, 0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942,
    0x8771f681, 0x6d9d6122, 0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa, 0xd4ef3085, 0x04881d05,
    0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244, 0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d,
    0x85845dd1, 0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb, 0xeb86d391];
fn mix_md5(state: &mut [u32; 4], block: &[u8; 64]) {
    const TURNS: [[u32; 4]; 4] = [[7, 12, 17, 22], [5, 9, 14, 20], [4, 11, 16, 23], [6, 10, 15, 21]];
    let words = block.as_chunks().0;
    let [mut a, mut b, mut c, mut d] = *state;
    for i in 0..64 {
        let (f, at) = match i / 16 {
            0 => (b & c | !b & d, i),
            1 => (d & b | !d & c, 5 * i + 1),
            2 => (b ^ c ^ d, 3 * i + 5),
            _ => (c ^ (b | !d), 7 * i),
        };
        let sum = a.wrapping_add(f).wrapping_add(SINES[i]).wrapping_add(u32::from_le_bytes(words[at % 16]));
        (a, d, c, b) = (d, c, b, b.wrapping_add(sum.rotate_left(TURNS[i / 16][i % 4])));
    }
    state.iter_mut().zip([a, b, c, d]).for_each(|(state, value)| *state = state.wrapping_add(value));
}
impl Hash for Md5 {
    const BLOCK: usize = 64;
    const SIZE: usize = 16;
    type Out = [u8; 16];
    fn add(&mut self, bytes: &[u8]) {
        self.0.add(bytes, mix_md5)
    }
    fn finish(mut self) -> [u8; 16] {
        self.0.end((self.0.length * 8).to_le_bytes(), mix_md5);
        self.state()
    }
    fn state(&self) -> [u8; 16] {
        let mut out = [0; 16];
        out.as_chunks_mut().0.iter_mut().zip(self.0.state).for_each(|(bytes, word)| *bytes = word.to_le_bytes());
        out
    }
}
