// SPDX-License-Identifier: GPL-2.0-or-later
//! AES-SIV (RFC 5297) mit zwei Schlüsseln zu 128 Bit, wie ihn der gesicherte Zeitabgleich verlangt. Kommt eine Nonce doppelt vor, verrät es
//! nur, dass zweimal dasselbe verschlüsselt wurde.
use crate::{aes::{Aes, Block, Ctr}, same, wipe, Secret};

/// Mal x im Körper mit x^128 + x^7 + x^2 + x + 1
fn double(block: u128) -> u128 {
    block << 1 ^ (block >> 127) * 0x87
}
/// Der Rest eines Blocks, dahinter ein gesetztes Bit
fn pad(rest: &[u8]) -> u128 {
    let mut block = [0; 16];
    block[..rest.len()].copy_from_slice(rest);
    block[rest.len()] = 0x80;
    u128::from_be_bytes(block)
}

pub struct Siv {
    mac: Aes,
    /// Kommt auf den letzten Block, wenn er voll ist. Das Doppelte davon auf jeden anderen.
    last: u128,
    stream: Secret,
}
impl Siv {
    pub fn new(key: &[u8; 32]) -> Self {
        let mac = Aes::new(&key[..16]);
        let last = double(u128::from_be_bytes(mac.encrypt_one([0; 16])));
        Siv { mac, last, stream: Secret::new(&key[16..]) }
    }
    /// CMAC (RFC 4493) über `data`, die letzten 16 Bytes vorher mit `end` verknüpft
    fn sum(&self, data: &[u8], end: u128) -> u128 {
        let body = data.len().saturating_sub(1) / 16 * 16;
        // `end` reicht vielleicht in den vorletzten Block hinein.
        let shift = 8 * (data.len() - body) as u32;
        let part = |at: usize| u128::from_be_bytes(core::array::from_fn(|i| data[at + i]));
        let step = |sum: u128| u128::from_be_bytes(self.mac.encrypt_one(sum.to_be_bytes()));
        let mut sum = 0;
        for at in (0..body).step_by(16) {
            let over = if at + 16 == body { end.checked_shr(shift).unwrap_or(0) } else { 0 };
            sum = step(sum ^ part(at) ^ over);
        }
        let rest = &data[body..];
        step(sum ^ if rest.len() == 16 { part(body) ^ end ^ self.last } else { pad(rest) ^ end.checked_shl(128 - shift).unwrap_or(0) ^ double(self.last) })
    }
    /// S2V: eine Prüfsumme über alle Teile einzeln, der letzte ist der Text.
    fn all(&self, parts: &[&[u8]], text: &[u8]) -> Block {
        let start = self.sum(&[0; 16], 0);
        let state = parts.iter().fold(start, |state, part| double(state) ^ self.sum(part, 0));
        if text.len() >= 16 { self.sum(text, state) } else { self.sum(&(double(state) ^ pad(text)).to_be_bytes(), 0) }.to_be_bytes()
    }
    fn cipher(&self, sum: &Block, data: &mut [u8]) {
        let start = u128::from_be_bytes(*sum) & !(1 << 31 | 1 << 63);
        Ctr::new(&self.stream, start.to_be_bytes()).apply(data);
    }
    /// Verschlüsselt `data` und liefert die Prüfsumme. `parts` gehen lesbar mit, eine Nonce ist der letzte davon.
    pub fn seal(&self, parts: &[&[u8]], data: &mut [u8]) -> Block {
        let sum = self.all(parts, data);
        self.cipher(&sum, data);
        sum
    }
    /// `false`: verändert oder falscher Schlüssel. Dann steht in `data` nichts mehr.
    pub fn open(&self, parts: &[&[u8]], data: &mut [u8], given: &Block) -> bool {
        self.cipher(given, data);
        let fine = same(&self.all(parts, data), given);
        if !fine {
            wipe(data);
        }
        fine
    }
}
impl Drop for Siv {
    fn drop(&mut self) {
        wipe(core::slice::from_mut(&mut self.last));
    }
}
