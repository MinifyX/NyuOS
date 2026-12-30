// SPDX-License-Identifier: GPL-2.0-or-later
//! AES-CMAC (RFC 4493) und AES-CCM (RFC 3610) mit einer Nonce von 11 Bytes. Beides verlangt SMB 3.
use crate::{aes::{Aes, Block}, same, wipe};

/// Prüfsumme mit einem Schlüssel über mehrere Teile, als stünden sie hintereinander
pub fn cmac(aes: &Aes, parts: &[&[u8]]) -> Block {
    let double = |block: u128| block << 1 ^ (block >> 127) * 0x87;
    let last = double(u128::from_be_bytes(aes.encrypt_one([0; 16])));
    let (mut sum, mut block, mut used) = (0u128, [0u8; 16], 0);
    for part in parts {
        let mut part = *part;
        while !part.is_empty() {
            // Der letzte Block bleibt liegen, der wird anders verrechnet.
            if used == 16 {
                sum = u128::from_be_bytes(aes.encrypt_one((sum ^ u128::from_be_bytes(block)).to_be_bytes()));
                used = 0;
            }
            let (now, later) = part.split_at(part.len().min(16 - used));
            block[used..used + now.len()].copy_from_slice(now);
            used += now.len();
            part = later;
        }
    }
    let end = if used == 16 { last } else {
        block[used..].fill(0);
        block[used] = 0x80;
        double(last)
    };
    aes.encrypt_one((sum ^ u128::from_be_bytes(block) ^ end).to_be_bytes())
}

pub const NONCE: usize = 11;
pub struct Ccm(Aes);
impl Ccm {
    pub fn new(key: &[u8]) -> Self {
        Ccm(Aes::new(key))
    }
    /// Kennzeichen, Nonce und eine Zahl
    fn block(kind: u8, nonce: &[u8; NONCE], number: u32) -> Block {
        let mut block = [kind; 16];
        block[1..12].copy_from_slice(nonce);
        block[12..].copy_from_slice(&number.to_be_bytes());
        block
    }
    fn tag(&self, nonce: &[u8; NONCE], extra: &[u8], data: &[u8]) -> Block {
        let step = |sum: Block, part: &[u8]| {
            let mut sum = sum;
            sum.iter_mut().zip(part).for_each(|(sum, byte)| *sum ^= byte);
            self.0.encrypt_one(sum)
        };
        // 16 Bytes Prüfsumme, 4 Bytes für die Länge
        let mut sum = self.0.encrypt_one(Self::block(0x3b | if extra.is_empty() { 0 } else { 0x40 }, nonce, data.len() as u32));
        if !extra.is_empty() {
            let (first, rest) = extra.split_at(extra.len().min(14));
            let mut block = [0; 16];
            block[..2].copy_from_slice(&(extra.len() as u16).to_be_bytes());
            block[2..2 + first.len()].copy_from_slice(first);
            sum = rest.chunks(16).fold(step(sum, &block), step);
        }
        sum = data.chunks(16).fold(sum, step);
        let mask = self.0.encrypt_one(Self::block(3, nonce, 0));
        core::array::from_fn(|i| sum[i] ^ mask[i])
    }
    fn cipher(&self, nonce: &[u8; NONCE], data: &mut [u8]) {
        let mut stream = [[0; 16]; 8];
        for (i, part) in data.chunks_mut(128).enumerate() {
            stream = core::array::from_fn(|j| Self::block(3, nonce, (8 * i + j) as u32 + 1));
            self.0.encrypt(&mut stream);
            part.iter_mut().zip(stream.as_flattened()).for_each(|(byte, stream)| *byte ^= stream);
        }
        wipe(&mut stream);
    }
    /// Mehr nimmt niemand auf einmal, und so passen alle Längen in ihre Felder.
    fn fits(extra: &[u8], data: &[u8]) -> bool {
        extra.len() < 0xff00 && data.len() < 1 << 30
    }
    /// Verschlüsselt an Ort und Stelle und liefert die Prüfsumme. Dieselbe Nonce darf es unter einem Schlüssel nie zweimal geben.
    pub fn seal(&self, nonce: &[u8; NONCE], extra: &[u8], data: &mut [u8]) -> Block {
        assert!(Self::fits(extra, data));
        let tag = self.tag(nonce, extra, data);
        self.cipher(nonce, data);
        tag
    }
    /// `false`: verändert oder falscher Schlüssel. Dann steht in `data` nichts mehr.
    #[must_use]
    pub fn open(&self, nonce: &[u8; NONCE], extra: &[u8], data: &mut [u8], given: &[u8]) -> bool {
        if !Self::fits(extra, data) {
            return false;
        }
        self.cipher(nonce, data);
        let fine = same(&self.tag(nonce, extra, data), given);
        if !fine {
            wipe(data);
        }
        fine
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn hex(text: &str) -> Vec<u8> {
        (0..text.len() / 2).map(|i| u8::from_str_radix(&text[2 * i..2 * i + 2], 16).unwrap()).collect()
    }
    /// RFC 4493, Abschnitt 4
    #[test]
    fn sums() {
        let aes = Aes::new(&hex("2b7e151628aed2a6abf7158809cf4f3c"));
        let text = hex("6bc1bee22e409f96e93d7e117393172aae2d8a571e03ac9c9eb76fac45af8e5130c81c46a35ce411e5fbc1191a0a52eff69f2445df4f9b17ad2b417be66c3710");
        for (length, wanted) in [(0, "bb1d6929e95937287fa37d129b756746"), (16, "070a16b46b4d4144f79bdd9dd04a287c"), (40, "dfa66747de9ae63030ca32611497c827"), (64, "51f0bebf7e3b9d92fc49741779363cfe")] {
            assert_eq!(cmac(&aes, &[&text[..length]]).to_vec(), hex(wanted));
            for cut in 0..=length {
                assert_eq!(cmac(&aes, &[&text[..cut], &[], &text[cut..length]]).to_vec(), hex(wanted), "{length} geteilt bei {cut}");
            }
        }
    }
    /// Verändertes fällt auf, egal wo. Gegen eine zweite Fassung prüft `gegensmb.py`.
    #[test]
    fn seals() {
        let (ccm, nonce) = (Ccm::new(&[7; 16]), [9; NONCE]);
        for length in [0, 1, 15, 16, 17, 127, 128, 129, 1000] {
            for extra in [&[][..], &[1; 14], &[2; 15], &[3; 32]] {
                let text: Vec<u8> = (0..length).map(|i| i as u8).collect();
                let mut data = text.clone();
                let tag = ccm.seal(&nonce, extra, &mut data);
                let mut open = data.clone();
                assert!(ccm.open(&nonce, extra, &mut open, &tag) && open == text);
                let mut bad = tag;
                bad[15] ^= 1;
                assert!(!ccm.open(&nonce, extra, &mut data.clone(), &bad) && !ccm.open(&[8; NONCE], extra, &mut data.clone(), &tag));
                if let Some(byte) = data.last_mut() {
                    *byte ^= 0x80;
                    assert!(!ccm.open(&nonce, extra, &mut data, &tag) && data.iter().all(|&byte| byte == 0));
                }
            }
        }
    }
}
