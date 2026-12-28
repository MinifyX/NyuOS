// SPDX-License-Identifier: GPL-2.0-or-later
//! ChaCha20 und Poly1305 (RFC 8439), auch so zusammengesetzt wie bei `chacha20-poly1305@openssh.com`
use crate::{same, wipe};

fn quarter(x: &mut [u32; 16], a: usize, b: usize, c: usize, d: usize) {
    x[a] = x[a].wrapping_add(x[b]);
    x[d] = (x[d] ^ x[a]).rotate_left(16);
    x[c] = x[c].wrapping_add(x[d]);
    x[b] = (x[b] ^ x[c]).rotate_left(12);
    x[a] = x[a].wrapping_add(x[b]);
    x[d] = (x[d] ^ x[a]).rotate_left(8);
    x[c] = x[c].wrapping_add(x[d]);
    x[b] = (x[b] ^ x[c]).rotate_left(7);
}
/// Verschlüsselt oder entschlüsselt. `start` sind die letzten vier Wörter des Zustands, vorn der Zähler.
fn cipher(key: &[u8; 32], start: [u32; 4], data: &mut [u8]) {
    let mut state = [0u32; 16];
    state[..4].copy_from_slice(&[0x61707865, 0x3320646e, 0x79622d32, 0x6b206574]);
    for (word, bytes) in state[4..12].iter_mut().zip(key.as_chunks().0) {
        *word = u32::from_le_bytes(*bytes);
    }
    state[12..].copy_from_slice(&start);
    let (mut x, mut stream) = (state, [0u8; 64]);
    for part in data.chunks_mut(64) {
        x = state;
        for _ in 0..10 {
            for (a, b, c, d) in [(0, 4, 8, 12), (1, 5, 9, 13), (2, 6, 10, 14), (3, 7, 11, 15), (0, 5, 10, 15), (1, 6, 11, 12), (2, 7, 8, 13), (3, 4, 9, 14)] {
                quarter(&mut x, a, b, c, d);
            }
        }
        for ((bytes, x), state) in stream.as_chunks_mut().0.iter_mut().zip(&x).zip(&state) {
            *bytes = x.wrapping_add(*state).to_le_bytes();
        }
        part.iter_mut().zip(&stream).for_each(|(byte, stream)| *byte ^= stream);
        state[12] = state[12].wrapping_add(1);
    }
    wipe(&mut stream);
    wipe(&mut state);
    wipe(&mut x);
}

/// Der Rest bei 2^130 - 5, in Stücken zu 44, 44 und 42 Bit
pub struct Poly1305 {
    r: [u64; 3],
    pad: [u64; 2],
    sum: [u64; 3],
    block: [u8; 16],
    used: usize,
}
const M44: u64 = (1 << 44) - 1;
const M42: u64 = (1 << 42) - 1;
fn halves(bytes: &[u8; 16]) -> [u64; 2] {
    let number = u128::from_le_bytes(*bytes);
    [number as u64, (number >> 64) as u64]
}
impl Poly1305 {
    pub fn new(key: &[u8; 32]) -> Self {
        let [r, pad] = [0, 16].map(|at| halves(key[at..].first_chunk().unwrap()));
        let r = [r[0] & 0xffc0fffffff, (r[0] >> 44 | r[1] << 20) & 0xfffffc0ffff, r[1] >> 24 & 0x00ffffffc0f];
        Poly1305 { r, pad, sum: [0; 3], block: [0; 16], used: 0 }
    }
    /// `full`: Hinter dem Block steht noch eine 1.
    fn mix(&mut self, full: bool) {
        let [low, high] = halves(&self.block);
        let h = [self.sum[0] + (low & M44), self.sum[1] + ((low >> 44 | high << 20) & M44), self.sum[2] + (high >> 24 | u64::from(full) << 40)];
        let (r, s) = (self.r, [self.r[1] * 20, self.r[2] * 20]);
        let mul = |a: u64, b: u64| u128::from(a) * u128::from(b);
        let d = [mul(h[0], r[0]) + mul(h[1], s[1]) + mul(h[2], s[0]), mul(h[0], r[1]) + mul(h[1], r[0]) + mul(h[2], s[1]),
            mul(h[0], r[2]) + mul(h[1], r[1]) + mul(h[2], r[0])];
        let d1 = d[1] + (d[0] >> 44);
        let d2 = d[2] + (d1 >> 44);
        let low = (d[0] as u64 & M44) + (d2 >> 42) as u64 * 5;
        self.sum = [low & M44, (d1 as u64 & M44) + (low >> 44), d2 as u64 & M42];
    }
    pub fn add(&mut self, mut bytes: &[u8]) {
        while !bytes.is_empty() {
            let count = bytes.len().min(16 - self.used);
            self.block[self.used..self.used + count].copy_from_slice(&bytes[..count]);
            self.used += count;
            bytes = &bytes[count..];
            if self.used == 16 {
                self.mix(true);
                self.used = 0;
            }
        }
    }
    /// Füllt bis zum nächsten Block mit Nullen auf.
    fn pad(&mut self) {
        if self.used > 0 {
            self.add(&[0; 16][self.used..]);
        }
    }
    pub fn finish(mut self) -> [u8; 16] {
        if self.used > 0 {
            self.block[self.used] = 1;
            self.block[self.used + 1..].fill(0);
            self.mix(false);
        }
        let mut h = self.sum;
        for _ in 0..2 {
            h[1] += h[0] >> 44;
            h[2] += h[1] >> 44;
            h[0] = (h[0] & M44) + (h[2] >> 42) * 5;
            h[1] &= M44;
            h[2] &= M42;
        }
        h[1] += h[0] >> 44;
        h[0] &= M44;
        // Ist es noch mindestens 2^130 - 5? Dann abziehen, ohne zu verzweigen.
        let g0 = h[0] + 5;
        let g1 = h[1] + (g0 >> 44);
        let g2 = h[2] + (g1 >> 44);
        let take = 0u64.wrapping_sub(g2 >> 42);
        let pick = |h: u64, g: u64| h & !take | g & take;
        let (h0, h1, h2) = (pick(h[0], g0 & M44), pick(h[1], g1 & M44), pick(h[2], g2 & M42));
        // Bei der Reihenfolge fallen nur Stellen ab 2^128 weg.
        let number = u128::from(h0) | u128::from(h1) << 44 | u128::from(h2) << 88;
        number.wrapping_add(u128::from(self.pad[0]) | u128::from(self.pad[1]) << 64).to_le_bytes()
    }
}
impl Drop for Poly1305 {
    fn drop(&mut self) {
        wipe(&mut self.r);
        wipe(&mut self.pad);
        wipe(&mut self.sum);
        wipe(&mut self.block);
    }
}

fn words(nonce: &[u8; 12]) -> [u32; 4] {
    let word = |at: usize| u32::from_le_bytes(*nonce[at..].first_chunk().unwrap());
    [0, word(0), word(4), word(8)]
}
fn one_time(key: &[u8; 32], start: [u32; 4]) -> Poly1305 {
    let mut once = [0; 32];
    cipher(key, start, &mut once);
    let poly = Poly1305::new(&once);
    wipe(&mut once);
    poly
}
fn tag(key: &[u8; 32], start: [u32; 4], extra: &[u8], data: &[u8]) -> [u8; 16] {
    let mut poly = one_time(key, start);
    for part in [extra, data] {
        poly.add(part);
        poly.pad();
    }
    poly.add(&(extra.len() as u64).to_le_bytes());
    poly.add(&(data.len() as u64).to_le_bytes());
    poly.finish()
}
/// Danach liefe der Zähler über, und der Schlüsselstrom würde sich wiederholen.
const MOST: u64 = 64 * (u32::MAX as u64 - 1);
/// ChaCha20 allein (RFC 8439, Abschnitt 2.4)
pub fn chacha20(key: &[u8; 32], counter: u32, nonce: &[u8; 12], data: &mut [u8]) {
    let mut start = words(nonce);
    start[0] = counter;
    cipher(key, start, data);
}
/// Verschlüsselt an Ort und Stelle und liefert die Prüfsumme (RFC 8439, Abschnitt 2.8).
pub fn seal(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &mut [u8]) -> [u8; 16] {
    assert!(data.len() as u64 <= MOST);
    chacha20(key, 1, nonce, data);
    tag(key, words(nonce), extra, data)
}
/// Entschlüsselt nur, wenn die Prüfsumme stimmt. Sonst bleibt alles, wie es ist.
#[must_use]
pub fn open(key: &[u8; 32], nonce: &[u8; 12], extra: &[u8], data: &mut [u8], given: &[u8; 16]) -> bool {
    let fine = data.len() as u64 <= MOST && same(&tag(key, words(nonce), extra, data), given);
    if fine {
        chacha20(key, 1, nonce, data);
    }
    fine
}

/// Die Fassung von OpenSSH: Ein zweiter Schlüssel verschlüsselt die Länge vorn, die Nummer des Pakets dient als Nonce.
pub struct Packets {
    main: [u8; 32],
    length: [u8; 32],
}
impl Packets {
    pub fn new(key: &[u8; 64]) -> Self {
        Packets { main: *key.first_chunk().unwrap(), length: *key.last_chunk().unwrap() }
    }
    fn start(number: u32, counter: u32) -> [u32; 4] {
        [counter, 0, 0, number.swap_bytes()]
    }
    /// Verschlüsselt oder entschlüsselt die vier Bytes vorn. Ihr Inhalt ist erst nach `open` sicher.
    pub fn length(&self, number: u32, bytes: &mut [u8; 4]) {
        cipher(&self.length, Self::start(number, 0), bytes);
    }
    fn tag(&self, number: u32, packet: &[u8]) -> [u8; 16] {
        let mut poly = one_time(&self.main, Self::start(number, 0));
        poly.add(packet);
        poly.finish()
    }
    /// `packet`: Länge und Inhalt, beides noch lesbar
    pub fn seal(&self, number: u32, packet: &mut [u8]) -> [u8; 16] {
        let (length, data) = packet.split_first_chunk_mut().expect("Paket ohne Länge");
        self.length(number, length);
        cipher(&self.main, Self::start(number, 1), data);
        self.tag(number, packet)
    }
    /// `packet`: Länge und Inhalt, beides noch verschlüsselt. Danach ist nur der Inhalt lesbar.
    #[must_use]
    pub fn open(&self, number: u32, packet: &mut [u8], given: &[u8]) -> bool {
        let fine = packet.len() >= 4 && same(&self.tag(number, packet), given);
        if fine {
            cipher(&self.main, Self::start(number, 1), &mut packet[4..]);
        }
        fine
    }
}
impl Drop for Packets {
    fn drop(&mut self) {
        wipe(&mut self.main);
        wipe(&mut self.length);
    }
}
