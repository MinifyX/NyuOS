// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Kurven und das gemeinsame Geheimnis zweier Schlüssel
use crate::{sums::Buffers, *};
use krypto::{p256, p384, x25519};

#[derive(Clone, Copy, PartialEq)]
pub enum Curve {
    P256,
    P384,
    X25519,
}
impl Curve {
    pub fn named(name: &str, class: u32) -> Option<Curve> {
        match name {
            "nistP256" => Some(Curve::P256),
            "nistP384" => Some(Curve::P384),
            "curve25519" if class == AGREEMENT => Some(Curve::X25519),
            _ => None,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Curve::P256 => "nistP256",
            Curve::P384 => "nistP384",
            Curve::X25519 => "curve25519",
        }
    }
    pub fn bits(self) -> u32 {
        match self {
            Curve::P256 => 256,
            Curve::P384 => 384,
            Curve::X25519 => 255,
        }
    }
    /// Länge einer Zahl in Bytes
    pub fn size(self) -> usize {
        self.bits().div_ceil(8) as usize
    }
    /// Der öffentliche Punkt, x und y hintereinander. Bei Curve25519 bleibt y leer. `None`: Die Zahl taugt nicht.
    pub fn public(self, secret: &[u8]) -> Option<Vec<u8>> {
        match self {
            Curve::P256 => p256::public(secret.try_into().ok()?).map(|point| point[1..].to_vec()),
            Curve::P384 => p384::public(secret.try_into().ok()?).map(|point| point[1..].to_vec()),
            Curve::X25519 => {
                let secret: &[u8; 32] = secret.try_into().ok()?;
                (secret[0] & 7 == 0 && secret[31] & 0xc0 == 0x40).then(|| [x25519::public(secret), [0; 32]].concat())
            }
        }
    }
    pub fn is_point(self, point: &[u8]) -> bool {
        match self {
            Curve::P256 => p256::is_point(&with_mark(point)),
            Curve::P384 => p384::is_point(&with_mark(point)),
            Curve::X25519 => point[..32].iter().any(|&byte| byte != 0) && point[32..].iter().all(|&byte| byte == 0),
        }
    }
    pub fn generate(self) -> (Secret, Vec<u8>) {
        loop {
            let mut secret = Secret::zeros(self.size());
            random(&mut secret);
            if self == Curve::X25519 {
                secret[0] &= 0xf8;
                secret[31] = secret[31] & 0x7f | 0x40;
            }
            if let Some(public) = self.public(&secret) {
                return (secret, public);
            }
        }
    }
    pub fn agree(self, secret: &[u8], point: &[u8]) -> Option<Secret> {
        match self {
            Curve::P256 => p256::agree(secret.try_into().ok()?, &with_mark(point)).map(|found| Secret::new(&found)),
            Curve::P384 => p384::agree(secret.try_into().ok()?, &with_mark(point)).map(|found| Secret::new(&found)),
            Curve::X25519 => x25519::agree(secret.try_into().ok()?, point.first_chunk()?).map(|found| Secret::new(&found)),
        }
    }
    /// Von einer zu langen Prüfsumme zählt der Anfang, eine kürzere steht hinten.
    pub fn sign(self, secret: &[u8], hash: &[u8]) -> Option<Vec<u8>> {
        let hash = &hash[..hash.len().min(self.size())];
        let mut whole = [0; 48];
        let whole = &mut whole[..self.size()];
        whole[self.size() - hash.len()..].copy_from_slice(hash);
        match self {
            Curve::P256 => p256::sign(secret.try_into().ok()?, (&*whole).try_into().ok()?).map(|signature| signature.to_vec()),
            Curve::P384 => p384::sign(secret.try_into().ok()?, (&*whole).try_into().ok()?).map(|signature| signature.to_vec()),
            Curve::X25519 => None,
        }
    }
    /// `None`, wenn schon die Länge nicht stimmt
    pub fn verify(self, point: &[u8], hash: &[u8], signature: &[u8]) -> Option<bool> {
        match self {
            Curve::P256 => Some(p256::verify(&with_mark(point), hash, signature.try_into().ok()?)),
            Curve::P384 => Some(p384::verify(&with_mark(point), hash, signature.try_into().ok()?)),
            Curve::X25519 => None,
        }
    }
}
/// So schreiben alle anderen einen Punkt: 4, dann x und y.
fn with_mark(point: &[u8]) -> Vec<u8> {
    [&[4], point].concat()
}

#[bridge::export]
pub unsafe extern "system" fn BCryptSecretAgreement(own: u64, theirs: u64, secret: *mut u64, flags: u32) -> u32 {
    code((|| {
        let (own, theirs) = (pairs::pair(own)?, pairs::pair(theirs)?);
        if secret.is_null() || flags != 0 {
            return Err(INVALID);
        }
        Ok(hand_out(Kind::Agreed(own.agree(&theirs)?), secret))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDestroySecret(secret: u64) -> u32 {
    drop_if(secret, |kind| matches!(kind, Kind::Agreed(_)))
}
#[bridge::export]
pub unsafe extern "system" fn BCryptDeriveKey(secret: u64, way: *const u16, parameters: *const Buffers, target: *mut u8, room: u32, done: *mut u32,
    flags: u32) -> u32 {
    code((|| {
        const HASH_NAME: u32 = 0;
        const BEFORE: u32 = 1;
        const AFTER: u32 = 2;
        const KEY: u32 = 3;
        const SECRET_IS_KEY: u32 = 1;
        let secret = match &*get(secret)?.kind.lock() {
            Kind::Agreed(secret) => secret.clone(),
            _ => return Err(INVALID_HANDLE),
        };
        if done.is_null() {
            return Err(INVALID);
        }
        let way = text(way)?;
        let found = match way.as_str() {
            "TRUNCATE" => Secret::from(secret.iter().rev().copied().collect::<Vec<_>>()),
            "HASH" | "HMAC" => {
                let (mut kind, mut key, mut before, mut after) = (sums::Kind::Sha1, None, Vec::new(), Vec::new());
                for (what, given) in Buffers::all(parameters)? {
                    match what {
                        HASH_NAME => kind = Buffers::hash(given)?,
                        BEFORE => before.push(given),
                        AFTER => after.push(given),
                        KEY => key = Some(given),
                        _ => return Err(INVALID),
                    }
                }
                let parts: Vec<&[u8]> = before.into_iter().chain([&*secret]).chain(after).collect();
                match (way.as_str(), key, flags & SECRET_IS_KEY != 0) {
                    ("HASH", ..) => kind.of(&parts),
                    (_, Some(key), false) => kind.mac(key, &parts),
                    (_, None, true) => kind.mac(&secret, &parts),
                    _ => return Err(INVALID),
                }
            }
            _ => return Err(NOT_SUPPORTED),
        };
        // Wer weniger Platz hat, bekommt nur den Anfang.
        let count = if target.is_null() { found.len() } else { found.len().min(room as usize) };
        Ok(give(&found[..count], target, room, done))
    })())
}
