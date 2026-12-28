// SPDX-License-Identifier: GPL-2.0-or-later
//! SHA-384 und SHA-512 (FIPS 180-4), HMAC (RFC 2104) und HKDF (RFC 5869). SHA-256 gibt es schon in `netz`.
use crate::{same, wipe};
pub use netz::sha256::Sha256;

pub trait Hash: Clone + Default {
    /// So viele Bytes verrechnet es auf einmal.
    const BLOCK: usize;
    const SIZE: usize;
    type Out: AsRef<[u8]> + AsMut<[u8]> + Copy;
    fn add(&mut self, bytes: &[u8]);
    fn finish(self) -> Self::Out;
    /// Zwischenstand nach lauter ganzen Blöcken, ohne den Abschluss. Den braucht nur die Prüfung alter TLS-Pakete.
    fn state(&self) -> Self::Out;
    fn of(parts: &[&[u8]]) -> Self::Out {
        let mut hash = Self::default();
        parts.iter().for_each(|part| hash.add(part));
        hash.finish()
    }
}
impl Hash for Sha256 {
    const BLOCK: usize = 64;
    const SIZE: usize = 32;
    type Out = [u8; 32];
    fn add(&mut self, bytes: &[u8]) {
        Sha256::add(self, bytes)
    }
    fn finish(self) -> [u8; 32] {
        Sha256::finish(self)
    }
    fn state(&self) -> [u8; 32] {
        Sha256::state(self)
    }
}

const K: [u64; 80] = [
    0x428a2f98d728ae22, 0x7137449123ef65cd, 0xb5c0fbcfec4d3b2f, 0xe9b5dba58189dbbc, 0x3956c25bf348b538, 0x59f111f1b605d019, 0x923f82a4af194f9b,
    0xab1c5ed5da6d8118, 0xd807aa98a3030242, 0x12835b0145706fbe, 0x243185be4ee4b28c, 0x550c7dc3d5ffb4e2, 0x72be5d74f27b896f, 0x80deb1fe3b1696b1,
    0x9bdc06a725c71235, 0xc19bf174cf692694, 0xe49b69c19ef14ad2, 0xefbe4786384f25e3, 0x0fc19dc68b8cd5b5, 0x240ca1cc77ac9c65, 0x2de92c6f592b0275,
    0x4a7484aa6ea6e483, 0x5cb0a9dcbd41fbd4, 0x76f988da831153b5, 0x983e5152ee66dfab, 0xa831c66d2db43210, 0xb00327c898fb213f, 0xbf597fc7beef0ee4,
    0xc6e00bf33da88fc2, 0xd5a79147930aa725, 0x06ca6351e003826f, 0x142929670a0e6e70, 0x27b70a8546d22ffc, 0x2e1b21385c26c926, 0x4d2c6dfc5ac42aed,
    0x53380d139d95b3df, 0x650a73548baf63de, 0x766a0abb3c77b2a8, 0x81c2c92e47edaee6, 0x92722c851482353b, 0xa2bfe8a14cf10364, 0xa81a664bbc423001,
    0xc24b8b70d0f89791, 0xc76c51a30654be30, 0xd192e819d6ef5218, 0xd69906245565a910, 0xf40e35855771202a, 0x106aa07032bbd1b8, 0x19a4c116b8d2d0c8,
    0x1e376c085141ab53, 0x2748774cdf8eeb99, 0x34b0bcb5e19b48a8, 0x391c0cb3c5c95a63, 0x4ed8aa4ae3418acb, 0x5b9cca4f7763e373, 0x682e6ff3d6b2b8a3,
    0x748f82ee5defb2fc, 0x78a5636f43172f60, 0x84c87814a1f0ab72, 0x8cc702081a6439ec, 0x90befffa23631e28, 0xa4506cebde82bde9, 0xbef9a3f7b2c67915,
    0xc67178f2e372532b, 0xca273eceea26619c, 0xd186b8c721c0c207, 0xeada7dd6cde0eb1e, 0xf57d4f7fee6ed178, 0x06f067aa72176fba, 0x0a637dc5a2c898a6,
    0x113f9804bef90dae, 0x1b710b35131c471b, 0x28db77f523047d84, 0x32caab7b40c72493, 0x3c9ebe0a15c9bebc, 0x431d67c49c100d4c, 0x4cc5d4becb3e42b6,
    0x597f299cfc657e2a, 0x5fcb6fab3ad6faec, 0x6c44198c4a475817];

#[derive(Clone)]
pub struct Sha512 {
    state: [u64; 8],
    block: [u8; 128],
    length: u128,
}
impl Default for Sha512 {
    fn default() -> Self {
        let state = [0x6a09e667f3bcc908, 0xbb67ae8584caa73b, 0x3c6ef372fe94f82b, 0xa54ff53a5f1d36f1, 0x510e527fade682d1, 0x9b05688c2b3e6c1f,
            0x1f83d9abfb41bd6b, 0x5be0cd19137e2179];
        Sha512 { state, block: [0; 128], length: 0 }
    }
}
impl Sha512 {
    fn mix(&mut self) {
        let mut w = [0u64; 80];
        for (word, bytes) in w.iter_mut().zip(self.block.as_chunks().0) {
            *word = u64::from_be_bytes(*bytes);
        }
        for i in 16..80 {
            let (a, b) = (w[i - 15], w[i - 2]);
            let s0 = a.rotate_right(1) ^ a.rotate_right(8) ^ a >> 7;
            let s1 = b.rotate_right(19) ^ b.rotate_right(61) ^ b >> 6;
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..80 {
            let s1 = e.rotate_right(14) ^ e.rotate_right(18) ^ e.rotate_right(41);
            let one = h.wrapping_add(s1).wrapping_add(e & f ^ !e & g).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(28) ^ a.rotate_right(34) ^ a.rotate_right(39);
            let two = s0.wrapping_add(a & b ^ a & c ^ b & c);
            (h, g, f, e, d, c, b, a) = (g, f, e, d.wrapping_add(one), c, b, a, one.wrapping_add(two));
        }
        for (state, value) in self.state.iter_mut().zip([a, b, c, d, e, f, g, h]) {
            *state = state.wrapping_add(value);
        }
    }
}
impl Hash for Sha512 {
    const BLOCK: usize = 128;
    const SIZE: usize = 64;
    type Out = [u8; 64];
    fn add(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let used = (self.length % 128) as usize;
            let count = bytes.len().min(128 - used);
            self.block[used..used + count].copy_from_slice(&bytes[..count]);
            self.length += count as u128;
            bytes = &bytes[count..];
            if used + count == 128 {
                self.mix();
            }
        }
    }
    fn finish(mut self) -> [u8; 64] {
        let bits = self.length * 8;
        self.add(&[0x80]);
        while self.length % 128 != 112 {
            self.add(&[0]);
        }
        self.add(&bits.to_be_bytes());
        self.state()
    }
    fn state(&self) -> [u8; 64] {
        let mut out = [0; 64];
        for (bytes, word) in out.as_chunks_mut().0.iter_mut().zip(self.state) {
            *bytes = word.to_be_bytes();
        }
        out
    }
}
/// Wie SHA-512 mit anderem Anfang, gekürzt
#[derive(Clone)]
pub struct Sha384(Sha512);
impl Default for Sha384 {
    fn default() -> Self {
        let state = [0xcbbb9d5dc1059ed8, 0x629a292a367cd507, 0x9159015a3070dd17, 0x152fecd8f70e5939, 0x67332667ffc00b31, 0x8eb44a8768581511,
            0xdb0c2e0d64f98fa7, 0x47b5481dbefa4fa4];
        Sha384(Sha512 { state, ..Default::default() })
    }
}
impl Hash for Sha384 {
    const BLOCK: usize = 128;
    const SIZE: usize = 48;
    type Out = [u8; 48];
    fn add(&mut self, bytes: &[u8]) {
        self.0.add(bytes)
    }
    fn finish(self) -> [u8; 48] {
        *self.0.finish().first_chunk().unwrap()
    }
    fn state(&self) -> [u8; 48] {
        *self.0.state().first_chunk().unwrap()
    }
}

/// Überschreibt den Zustand einer Prüfsumme.
fn clear<H>(hash: &mut H) {
    debug_assert!(!core::mem::needs_drop::<H>());
    // SAFETY: Die Zustände oben sind nur Zahlen.
    wipe(unsafe { core::slice::from_raw_parts_mut((hash as *mut H).cast::<u8>(), size_of::<H>()) });
}
#[derive(Clone)]
pub struct Hmac<H: Hash> {
    inner: H,
    outer: H,
}
impl<H: Hash> Hmac<H> {
    pub fn new(key: &[u8]) -> Self {
        let mut block = [0u8; 128];
        if key.len() > H::BLOCK {
            block[..H::SIZE].copy_from_slice(H::of(&[key]).as_ref());
        } else {
            block[..key.len()].copy_from_slice(key);
        }
        let (mut inner, mut outer) = (H::default(), H::default());
        block.iter_mut().for_each(|byte| *byte ^= 0x36);
        inner.add(&block[..H::BLOCK]);
        block.iter_mut().for_each(|byte| *byte ^= 0x36 ^ 0x5c);
        outer.add(&block[..H::BLOCK]);
        wipe(&mut block);
        Hmac { inner, outer }
    }
    pub fn add(&mut self, bytes: &[u8]) {
        self.inner.add(bytes);
    }
    pub fn finish(self) -> H::Out {
        let mut outer = self.outer.clone();
        outer.add(self.inner.clone().finish().as_ref());
        outer.finish()
    }
    pub fn of(key: &[u8], parts: &[&[u8]]) -> H::Out {
        let mut mac = Self::new(key);
        parts.iter().for_each(|part| mac.add(part));
        mac.finish()
    }
    pub fn fits(self, tag: &[u8]) -> bool {
        same(self.finish().as_ref(), tag)
    }
}
impl<H: Hash> Drop for Hmac<H> {
    fn drop(&mut self) {
        clear(&mut self.inner);
        clear(&mut self.outer);
    }
}

/// Der erste Schritt: aus einem Geheimnis ein gleichmäßiger Schlüssel
pub fn extract<H: Hash>(salt: &[u8], secret: &[u8]) -> H::Out {
    Hmac::<H>::of(salt, &[secret])
}
/// Der zweite: daraus beliebig viele, höchstens 255-mal die Länge der Prüfsumme. Mehr gibt es nicht, dann `false`.
#[must_use]
pub fn expand<H: Hash>(key: &[u8], info: &[u8], out: &mut [u8]) -> bool {
    if out.len() > 255 * H::SIZE {
        return false;
    }
    let mut last: Option<H::Out> = None;
    for (i, target) in out.chunks_mut(H::SIZE).enumerate() {
        let new = Hmac::<H>::of(key, &[last.as_ref().map_or(&[], |last| last.as_ref()), info, &[i as u8 + 1]]);
        target.copy_from_slice(&new.as_ref()[..target.len()]);
        last = Some(new);
    }
    if let Some(last) = &mut last {
        wipe(last.as_mut());
    }
    true
}
