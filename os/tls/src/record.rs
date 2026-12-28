// SPDX-License-Identifier: GPL-2.0-or-later
//! Einzelne Pakete verpacken und auspacken, je Richtung eines davon
use crate::{cbc, keys::with, suite::{Cipher, Sum}, Fault, HANDSHAKE, V10, V13};
use alloc::vec::Vec;
use krypto::{aes::Aes, chacha, gcm::Gcm, hash::{Sha256, Sha384}, old::Sha1, Secret};

/// Mehr Inhalt passt nicht in ein Paket.
pub const MOST: usize = 1 << 14;

enum Way {
    /// Vor dem ersten Schlüssel
    Open,
    Gcm(Gcm, Secret),
    ChaCha(Secret, Secret),
    Cbc { aes: Aes, mac: Secret, sum: Sum, chain: [u8; 16] },
}
pub struct Guard {
    way: Way,
    pub number: u64,
    pub version: u16,
}
impl Guard {
    pub fn open() -> Self {
        Guard { way: Way::Open, number: 0, version: V10 }
    }
    /// `start`: zwölf Bytes, bei GCM bis TLS 1.2 vier, bei CBC der erste Vorgänger
    pub fn new(version: u16, cipher: Cipher, key: &[u8], start: &[u8], mac: &[u8], sum: Sum) -> Self {
        let way = match cipher {
            Cipher::Gcm => Way::Gcm(Gcm::new(key), Secret::new(start)),
            Cipher::ChaCha => Way::ChaCha(Secret::new(key), Secret::new(start)),
            Cipher::Cbc => {
                let mut chain = [0; 16];
                chain[..start.len()].copy_from_slice(start);
                Way::Cbc { aes: Aes::new(key), mac: Secret::new(mac), sum, chain }
            }
        };
        Guard { way, number: 0, version }
    }
    pub fn is_open(&self) -> bool {
        matches!(self.way, Way::Open)
    }
    /// Vor dem Inhalt steht bei GCM bis TLS 1.2 ein Teil der Einmalzahl, sonst ergibt sie sich aus der laufenden Nummer.
    fn nonce(&self, start: &[u8], explicit: &[u8]) -> [u8; 12] {
        let mut nonce = [0; 12];
        nonce[..start.len()].copy_from_slice(start);
        if start.len() == 4 {
            nonce[4..].copy_from_slice(explicit);
        } else {
            nonce[4..].iter_mut().zip(self.number.to_be_bytes()).for_each(|(byte, number)| *byte ^= number);
        }
        nonce
    }
    fn head(&self, kind: u8) -> [u8; 11] {
        let mut head = [0; 11];
        head[..8].copy_from_slice(&self.number.to_be_bytes());
        (head[8], head[9], head[10]) = (kind, (self.version >> 8) as u8, self.version as u8);
        head
    }
    /// Was außer dem Inhalt mitgeprüft wird
    fn extra(&self, kind: u8, plain: usize, packed: usize) -> Vec<u8> {
        if self.version == V13 {
            return [&[kind, 3, 3][..], &(packed as u16).to_be_bytes()].concat();
        }
        [&self.head(kind)[..], &(plain as u16).to_be_bytes()].concat()
    }
    /// Verpackt höchstens [`MOST`] Bytes und hängt das fertige Paket an `out`.
    pub fn seal(&mut self, kind: u8, content: &[u8], out: &mut Vec<u8>, random: fn(&mut [u8])) {
        let mut data = Vec::with_capacity(content.len() + 128);
        data.extend_from_slice(content);
        let outer = if self.version == V13 && !self.is_open() {
            data.push(kind);
            23
        } else {
            kind
        };
        let version = if self.version == V13 { crate::V12 } else { self.version };
        let mut front = Vec::new();
        match &self.way {
            Way::Open => {}
            Way::Gcm(gcm, start) => {
                if start.len() == 4 {
                    front.extend(self.number.to_be_bytes());
                }
                let (nonce, extra) = (self.nonce(start, &front), self.extra(outer, data.len(), data.len() + 16));
                let tag = gcm.seal(&nonce, &extra, &mut data);
                data.extend(tag);
            }
            Way::ChaCha(key, start) => {
                let (nonce, extra) = (self.nonce(start, &[]), self.extra(outer, data.len(), data.len() + 16));
                let tag = chacha::seal(key[..].try_into().unwrap(), &nonce, &extra, &mut data);
                data.extend(tag);
            }
            Way::Cbc { .. } => {
                let head = self.head(kind);
                let Way::Cbc { aes, mac, sum, chain } = &mut self.way else { unreachable!() };
                with!(*sum, H => cbc::close::<H>(mac, &head, &mut data));
                if version > V10 {
                    random(chain);
                    front.extend(*chain);
                }
                aes.cbc_encrypt(chain, &mut data);
            }
        }
        out.push(outer);
        out.extend(version.to_be_bytes());
        out.extend(((front.len() + data.len()) as u16).to_be_bytes());
        out.extend(front);
        out.extend(data);
        self.number += 1;
    }
    /// Packt aus und prüft. Gibt die wahre Art zurück, der Inhalt steht danach in `data`.
    pub fn unseal(&mut self, kind: u8, data: &mut Vec<u8>) -> Result<u8, Fault> {
        let result = match &self.way {
            Way::Open => true,
            Way::Gcm(gcm, start) => {
                let front = if start.len() == 4 { 8 } else { 0 };
                if data.len() < front + 16 {
                    return Err(Fault::Damaged);
                }
                let (nonce, extra) = (self.nonce(start, &data[..front]), self.extra(kind, data.len() - front - 16, data.len()));
                let end = data.len() - 16;
                let (body, tag) = data[front..].split_at_mut(end - front);
                let good = gcm.open(&nonce, &extra, body, tag);
                data.truncate(end);
                data.drain(..front);
                good
            }
            Way::ChaCha(key, start) => {
                let Some(end) = data.len().checked_sub(16) else { return Err(Fault::Damaged) };
                let (nonce, extra) = (self.nonce(start, &[]), self.extra(kind, end, data.len()));
                let (body, tag) = data.split_at_mut(end);
                let good = chacha::open(key[..].try_into().unwrap(), &nonce, &extra, body, (&*tag).try_into().unwrap());
                data.truncate(end);
                good
            }
            Way::Cbc { .. } => {
                let head = self.head(kind);
                let explicit = self.version > V10;
                let Way::Cbc { aes, mac, sum, chain } = &mut self.way else { unreachable!() };
                if data.len() % 16 != 0 || data.len() < 16 * (1 + usize::from(explicit)) {
                    return Err(Fault::Damaged);
                }
                if explicit {
                    chain.copy_from_slice(&data[..16]);
                    data.drain(..16);
                }
                aes.cbc_decrypt(chain, data);
                let length = with!(*sum, H => cbc::open::<H>(mac, &head, data));
                data.truncate(length.unwrap_or(0));
                length.is_some()
            }
        };
        if !result {
            return Err(Fault::Damaged);
        }
        self.number += 1;
        let mut kind = kind;
        if self.version == V13 && !self.is_open() {
            // Hinter der wahren Art dürfen Nullen stehen, um die Länge zu verbergen.
            let end = data.iter().rposition(|&byte| byte != 0).ok_or(Fault::Protocol)?;
            kind = data[end];
            data.truncate(end);
            if !(21..=23).contains(&kind) || data.is_empty() && kind != 23 {
                return Err(Fault::Protocol);
            }
        }
        if data.len() > MOST {
            return Err(Fault::Protocol);
        }
        if data.is_empty() && kind == HANDSHAKE {
            return Err(Fault::Protocol);
        }
        Ok(kind)
    }
}
