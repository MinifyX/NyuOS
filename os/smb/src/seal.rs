// SPDX-License-Identifier: GPL-2.0-or-later
//! Signieren und Verschlüsseln der Nachrichten (MS-SMB2, 3.1.4)
use crate::{bytes::{put, View}, Error};
use alloc::vec::Vec;
use krypto::{aes::Aes, ccm::{cmac, Ccm, NONCE}, gcm::Gcm, hash::{Hmac, Sha256}, same, Secret};

/// Kopf einer verschlüsselten Nachricht
pub const HEAD: usize = 52;
pub const SEALED: [u8; 4] = [0xfd, b'S', b'M', b'B'];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cipher {
    Ccm128 = 1,
    Gcm128 = 2,
    Ccm256 = 3,
    Gcm256 = 4,
}
impl Cipher {
    /// Was wir anbieten, das Liebste zuerst
    pub const ALL: [Cipher; 4] = [Cipher::Gcm128, Cipher::Gcm256, Cipher::Ccm128, Cipher::Ccm256];
    fn key_size(self) -> usize {
        if matches!(self, Cipher::Ccm128 | Cipher::Gcm128) { 16 } else { 32 }
    }
}
/// Neuer Schlüssel aus dem der Sitzung (SP 800-108 mit Zähler)
pub fn derive(key: &[u8], label: &[u8], context: &[u8], size: usize) -> Secret {
    let mut out = Hmac::<Sha256>::of(key, &[&1u32.to_be_bytes(), label, &[0], context, &(8 * size as u32).to_be_bytes()]);
    let key = Secret::new(&out[..size]);
    krypto::wipe(&mut out);
    key
}

pub enum Signer {
    /// SMB 2
    Hmac(Secret),
    /// SMB 3
    Cmac(Aes),
}
impl Signer {
    /// `head` steht am Anfang jeder Nachricht, das Feld für die Prüfsumme zählt als leer.
    fn sum(&self, message: &[u8]) -> [u8; 16] {
        let parts = [&message[..48], &[0; 16], &message[64..]];
        match self {
            Signer::Hmac(key) => *Hmac::<Sha256>::of(key, &parts).first_chunk().unwrap(),
            Signer::Cmac(aes) => cmac(aes, &parts),
        }
    }
    pub fn sign(&self, message: &mut [u8]) {
        let sum = self.sum(message);
        put(message, 48, &sum);
    }
    pub fn fits(&self, message: &[u8]) -> bool {
        message.len() >= 64 && same(&self.sum(message), &message[48..64])
    }
}

enum Lock {
    Ccm(Ccm),
    Gcm(Gcm),
}
impl Lock {
    fn new(cipher: Cipher, key: &[u8]) -> Self {
        if matches!(cipher, Cipher::Ccm128 | Cipher::Ccm256) { Lock::Ccm(Ccm::new(key)) } else { Lock::Gcm(Gcm::new(key)) }
    }
}
/// Verschlüsselt alles in beide Richtungen, je mit einem eigenen Schlüssel.
pub struct Sealer {
    to: Lock,
    from: Lock,
    session: u64,
    /// Zählt die Nachrichten. Unter einem Schlüssel kommt so keine Nonce doppelt vor.
    count: u64,
}
impl Sealer {
    /// `context`: Bei SMB 3.1.1 die Prüfsumme über alles, was bis dahin unverschlüsselt hin und her ging.
    pub fn new(cipher: Cipher, key: &[u8], context: Option<&[u8]>, session: u64) -> Self {
        let size = cipher.key_size();
        let (to, from) = match context {
            Some(context) => (derive(key, b"SMBC2SCipherKey\0", context, size), derive(key, b"SMBS2CCipherKey\0", context, size)),
            None => (derive(key, b"SMB2AESCCM\0", b"ServerIn \0", size), derive(key, b"SMB2AESCCM\0", b"ServerOut\0", size)),
        };
        Sealer { to: Lock::new(cipher, &to), from: Lock::new(cipher, &from), session, count: 0 }
    }
    pub fn seal(&mut self, mut message: Vec<u8>) -> Vec<u8> {
        let mut head = [0; HEAD];
        put(&mut head, 0, &SEALED);
        self.count += 1;
        put(&mut head, 20, &self.count.to_le_bytes());
        put(&mut head, 36, &(message.len() as u32).to_le_bytes());
        put(&mut head, 42, &[1, 0]);
        put(&mut head, 44, &self.session.to_le_bytes());
        let extra = &head[20..];
        let tag = match &self.to {
            Lock::Ccm(ccm) => ccm.seal(extra.first_chunk::<NONCE>().unwrap(), extra, &mut message),
            Lock::Gcm(gcm) => gcm.seal(extra.first_chunk().unwrap(), extra, &mut message),
        };
        put(&mut head, 4, &tag);
        [&head[..], &message].concat()
    }
    pub fn open(&self, mut sealed: Vec<u8>) -> Result<Vec<u8>, Error> {
        let view = View(&sealed);
        if view.part(0, 4)? != SEALED || view.u32(36)? as usize != sealed.len() - HEAD.min(sealed.len()) || view.u64(44)? != self.session {
            return Err(Error::Protocol);
        }
        let mut message = sealed.split_off(HEAD);
        let (extra, tag) = (&sealed[20..], &sealed[4..20]);
        let fine = match &self.from {
            Lock::Ccm(ccm) => ccm.open(extra.first_chunk::<NONCE>().unwrap(), extra, &mut message, tag),
            Lock::Gcm(gcm) => gcm.open(extra.first_chunk().unwrap(), extra, &mut message, tag),
        };
        if fine { Ok(message) } else { Err(Error::Forged) }
    }
}
