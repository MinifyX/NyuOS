// SPDX-License-Identifier: GPL-2.0-or-later
//! Gerechnet wird in `bcrypt`. Hier werden dessen Handles aufgeräumt und dessen Antworten zu denen von `ncrypt`.
use crate::{BAD_SIGNATURE, INVALID, NOT_SUPPORTED, TOO_SMALL, WRONG_HANDLE};
use alloc::{vec, vec::Vec};
use core::ptr::{null, null_mut};
use krypto::Secret;

#[bridge::import]
#[link(name = "bcrypt", kind = "raw-dylib")]
extern "system" {
    fn BCryptOpenAlgorithmProvider(handle: *mut u64, name: *const u16, maker: *const u16, flags: u32) -> u32;
    fn BCryptCloseAlgorithmProvider(handle: u64, flags: u32) -> u32;
    fn BCryptSetProperty(handle: u64, name: *const u16, value: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptGenRandom(handle: u64, target: *mut u8, length: u32, flags: u32) -> u32;
    fn BCryptGenerateKeyPair(algorithm: u64, key: *mut u64, bits: u32, flags: u32) -> u32;
    fn BCryptFinalizeKeyPair(key: u64, flags: u32) -> u32;
    fn BCryptImportKeyPair(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, input: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptImportKey(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, place: *mut u8, room: u32, input: *const u8, length: u32, flags: u32) -> u32;
    fn BCryptExportKey(key: u64, wrapping: u64, kind: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptDestroyKey(key: u64) -> u32;
    pub fn BCryptSignHash(key: u64, info: *const u8, hash: *const u8, hash_length: u32, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn BCryptVerifySignature(key: u64, info: *const u8, hash: *const u8, hash_length: u32, signature: *const u8, length: u32, flags: u32) -> u32;
    pub fn BCryptEncrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn BCryptDecrypt(key: u64, input: *const u8, length: u32, info: *mut u8, iv: *mut u8, iv_length: u32, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    fn BCryptSecretAgreement(own: u64, theirs: u64, secret: *mut u64, flags: u32) -> u32;
    fn BCryptDestroySecret(secret: u64) -> u32;
    pub fn BCryptDeriveKey(secret: u64, way: *const u16, parameters: *const u8, target: *mut u8, room: u32, done: *mut u32, flags: u32) -> u32;
}

/// Was `bcrypt` antwortet, als Fehler von hier. Ein paar reicht auch Windows unverändert weiter.
pub fn check(status: u32) -> Result<(), u32> {
    match status {
        0 => Ok(()),
        0xc000_000d => Err(INVALID),
        0xc000_00bb => Err(NOT_SUPPORTED),
        0xc000_0008 => Err(WRONG_HANDLE),
        0xc000_0023 => Err(TOO_SMALL),
        0xc000_a000 => Err(BAD_SIGNATURE),
        0xc000_0017 => Err(crate::NO_MEMORY),
        other => Err(other),
    }
}
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Womit `bcrypt` rechnen soll
#[derive(Clone, Copy, PartialEq)]
pub enum Work {
    Rsa,
    Aes,
    Signs(crate::Curve),
    Agrees(crate::Curve),
}
struct Provider(u64);
impl Provider {
    fn open(work: Work) -> Result<Self, u32> {
        let (name, curve) = match work {
            Work::Rsa => ("RSA", None),
            Work::Aes => ("AES", None),
            Work::Signs(curve) => ("ECDSA", Some(curve)),
            Work::Agrees(curve) => ("ECDH", Some(curve)),
        };
        let mut handle = 0;
        check(unsafe { BCryptOpenAlgorithmProvider(&mut handle, wide(name).as_ptr(), null(), 0) })?;
        let own = Provider(handle);
        if let Some(curve) = curve {
            own.set("ECCCurveName", curve.name())?;
        }
        Ok(own)
    }
    fn set(&self, name: &str, value: &str) -> Result<(), u32> {
        set(self.0, name, value)
    }
}
fn set(handle: u64, name: &str, value: &str) -> Result<(), u32> {
    let value = wide(value);
    check(unsafe { BCryptSetProperty(handle, wide(name).as_ptr(), value.as_ptr().cast(), 2 * value.len() as u32, 0) })
}
impl Drop for Provider {
    fn drop(&mut self) {
        unsafe { BCryptCloseAlgorithmProvider(self.0, 0) };
    }
}

/// Ein fertiger Schlüssel in `bcrypt`
pub struct Engine(pub u64);
impl Engine {
    pub fn generate(work: Work, bits: u32) -> Result<Self, u32> {
        if work == Work::Aes {
            let mut secret = Secret::zeros(bits as usize / 8);
            // BCRYPT_USE_SYSTEM_PREFERRED_RNG
            check(unsafe { BCryptGenRandom(0, secret.as_mut_ptr(), secret.len() as u32, 2) })?;
            return Self::import(work, "KeyDataBlob", &data_blob(&secret));
        }
        let (provider, mut key) = (Provider::open(work)?, 0);
        check(unsafe { BCryptGenerateKeyPair(provider.0, &mut key, bits, 0) })?;
        let own = Engine(key);
        check(unsafe { BCryptFinalizeKeyPair(key, 0) })?;
        Ok(own)
    }
    pub fn import(work: Work, kind: &str, blob: &[u8]) -> Result<Self, u32> {
        let (provider, kind, mut key) = (Provider::open(work)?, wide(kind), 0);
        check(unsafe {
            if work == Work::Aes {
                BCryptImportKey(provider.0, 0, kind.as_ptr(), &mut key, null_mut(), 0, blob.as_ptr(), blob.len() as u32, 0)
            } else {
                BCryptImportKeyPair(provider.0, 0, kind.as_ptr(), &mut key, blob.as_ptr(), blob.len() as u32, 0)
            }
        })?;
        Ok(Engine(key))
    }
    pub fn export(&self, kind: &str) -> Result<Secret, u32> {
        let (kind, mut needed) = (wide(kind), 0);
        check(unsafe { BCryptExportKey(self.0, 0, kind.as_ptr(), null_mut(), 0, &mut needed, 0) })?;
        let mut blob = Secret::from(vec![0; needed as usize]);
        check(unsafe { BCryptExportKey(self.0, 0, kind.as_ptr(), blob.as_mut_ptr(), needed, &mut needed, 0) })?;
        blob.truncate(needed as usize);
        Ok(blob)
    }
    pub fn set(&self, name: &str, value: &str) -> Result<(), u32> {
        set(self.0, name, value)
    }
    pub fn agree(&self, theirs: &Engine) -> Result<Agreed, u32> {
        let mut secret = 0;
        check(unsafe { BCryptSecretAgreement(self.0, theirs.0, &mut secret, 0) })?;
        Ok(Agreed(secret))
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe { BCryptDestroyKey(self.0) };
    }
}
/// Ein gemeinsames Geheimnis
pub struct Agreed(pub u64);
impl Drop for Agreed {
    fn drop(&mut self) {
        unsafe { BCryptDestroySecret(self.0) };
    }
}
/// KeyDataBlob: Kennung, Fassung, Länge
pub fn data_blob(secret: &[u8]) -> Secret {
    let mut blob = Secret::new(b"KDBM");
    [1, secret.len() as u32].iter().for_each(|number| blob.extend(&number.to_le_bytes()));
    blob.extend(secret);
    blob
}
