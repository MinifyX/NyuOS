// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel: die öffentlichen der Server und die eigenen aus Dateien im Format von OpenSSH
use crate::wire::{base64, clean, from_base64, Error, Put, Reader, Result};
use alloc::{format, string::String, vec::Vec};
use krypto::{aes::Ctr, bcrypt, ed25519, gcm::Gcm, hash::{Hash, Sha256}, p256, rsa, Secret};

#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Public {
    Ed25519([u8; 32]),
    P256([u8; 65]),
    Rsa { e: Vec<u8>, n: Vec<u8> },
}
pub const ED25519: &str = "ssh-ed25519";
pub const P256: &str = "ecdsa-sha2-nistp256";
pub const RSA: &str = "ssh-rsa";
pub const RSA_256: &str = "rsa-sha2-256";
pub const RSA_512: &str = "rsa-sha2-512";

impl Public {
    pub fn read(blob: &[u8]) -> Result<Self> {
        let mut from = Reader(blob);
        let key = match from.string()? {
            name if name == ED25519.as_bytes() => Public::Ed25519(from.string()?.try_into().map_err(|_| Error::Broken("Schlüssel mit falscher Länge"))?),
            name if name == P256.as_bytes() => {
                if from.string()? != b"nistp256" {
                    return Err(Error::Broken("falsche Kurve"));
                }
                Public::P256(from.string()?.try_into().ok().filter(|point: &[u8; 65]| p256::is_point(point)).ok_or(Error::Broken("Schlüssel ist kein Punkt"))?)
            }
            name if name == RSA.as_bytes() => {
                let (e, n) = (from.big()?, from.big()?);
                if !rsa::is_fine(n, e) {
                    return Err(Error::Broken("RSA-Schlüssel zu kurz oder unbrauchbar"));
                }
                Public::Rsa { e: e.into(), n: n.into() }
            }
            _ => return Err(Error::Broken("unbekannte Art von Schlüssel")),
        };
        from.end()?;
        Ok(key)
    }
    pub fn write(&self) -> Vec<u8> {
        let mut out = Vec::new();
        out.string(self.name().as_bytes());
        match self {
            Public::Ed25519(key) => out.string(key),
            Public::P256(point) => {
                out.string(b"nistp256");
                out.string(point);
            }
            Public::Rsa { e, n } => {
                out.big(e);
                out.big(n);
            }
        }
        out
    }
    /// Name der Art, auch in `known_hosts`
    pub fn name(&self) -> &'static str {
        match self {
            Public::Ed25519(_) => ED25519,
            Public::P256(_) => P256,
            Public::Rsa { .. } => RSA,
        }
    }
    /// Für Menschen
    pub fn kind(&self) -> &'static str {
        match self {
            Public::Ed25519(_) => "ED25519",
            Public::P256(_) => "ECDSA",
            Public::Rsa { .. } => "RSA",
        }
    }
    pub fn fingerprint(&self) -> String {
        format!("SHA256:{}", base64(&<Sha256 as Hash>::of(&[&self.write()])))
    }
    /// Prüft eine Unterschrift, die mit genau diesem Verfahren gemacht sein muss.
    pub fn verify(&self, algorithm: &str, message: &[u8], signature: &[u8]) -> Result<()> {
        let mut from = Reader(signature);
        let (name, value) = (from.string()?, from.string()?);
        from.end()?;
        let good = name == algorithm.as_bytes() && match (self, algorithm) {
            (Public::Ed25519(key), ED25519) => value.try_into().is_ok_and(|value| ed25519::verify(key, message, value)),
            (Public::P256(point), P256) => {
                let (mut from, mut both) = (Reader(value), [0; 64]);
                for part in both.chunks_mut(32) {
                    let number = from.big()?;
                    let start = part.len().checked_sub(number.len()).ok_or(Error::WrongSignature)?;
                    part[start..].copy_from_slice(number);
                }
                from.end()?;
                p256::verify(point, &<Sha256 as Hash>::of(&[message]), &both)
            }
            (Public::Rsa { e, n }, RSA_256) => rsa::verify(n, e, rsa::Kind::Sha256, message, value),
            (Public::Rsa { e, n }, RSA_512) => rsa::verify(n, e, rsa::Kind::Sha512, message, value),
            _ => false,
        };
        if good { Ok(()) } else { Err(Error::WrongSignature) }
    }
}

/// Der geheime Teil, dahinter was er zum Unterschreiben braucht
enum Own {
    /// Die 32 Bytes, aus denen alles andere entsteht, oder der Faktor
    Short(Secret),
    /// d
    Rsa(Secret),
}
pub struct Private {
    pub public: Public,
    own: Own,
}
#[derive(Debug, PartialEq, Eq)]
pub enum KeyError {
    /// Mit Kennwort geschützt, und es fehlt oder ist falsch
    Password,
    /// Eine andere Art Datei oder Schlüssel, mit einem Satz dazu
    Unknown(&'static str),
    Broken,
}
impl From<Error> for KeyError {
    fn from(_: Error) -> Self {
        KeyError::Broken
    }
}
/// Datei mit einem Schlüssel, noch verschlüsselt. Welcher es ist, steht auch ohne Kennwort darin.
pub struct KeyFile {
    pub public: Public,
    cipher: Vec<u8>,
    salt: Vec<u8>,
    rounds: u32,
    data: Secret,
    tag: Vec<u8>,
}
impl KeyFile {
    pub const MOST: usize = 64 * 1024;
    pub fn read(text: &str) -> core::result::Result<Self, KeyError> {
        const BEGIN: &str = "-----BEGIN OPENSSH PRIVATE KEY-----";
        const CONVERT: &str = "Altes Format. So wird es umgewandelt: ssh-keygen -p -f DATEI";
        let Some((_, rest)) = text.split_once(BEGIN) else {
            return Err(if text.contains("PRIVATE KEY-----") { KeyError::Unknown(CONVERT) }
                else if text.starts_with("PuTTY-User-Key-File") { KeyError::Unknown("Schlüssel von PuTTY. PuTTYgen kann ihn als OpenSSH-Schlüssel speichern.") }
                else if text.starts_with("ssh-") || text.starts_with("ecdsa-") { KeyError::Unknown("Das ist der öffentliche Schlüssel, nötig ist die Datei ohne .pub.") }
                else { KeyError::Unknown("Das ist keine Schlüsseldatei.") });
        };
        let body = rest.split_once("-----END OPENSSH PRIVATE KEY-----").ok_or(KeyError::Broken)?.0;
        let bytes = from_base64(body.trim()).ok_or(KeyError::Broken)?;
        let mut from = Reader(bytes.strip_prefix(b"openssh-key-v1\0").ok_or(KeyError::Broken)?);
        let (cipher, kdf, mut options) = (from.string()?, from.string()?, Reader(from.string()?));
        let (mut salt, mut rounds) = (Vec::new(), 0);
        match (cipher, kdf) {
            (b"none", b"none") => {}
            (b"aes128-ctr" | b"aes256-ctr" | b"aes256-gcm@openssh.com", b"bcrypt") => {
                (salt, rounds) = (options.string()?.into(), options.number()?);
                if salt.is_empty() || !(1..=bcrypt::MOST_ROUNDS).contains(&rounds) {
                    return Err(KeyError::Broken);
                }
            }
            _ => return Err(KeyError::Unknown("Dieses Verfahren für das Kennwort kennt NyuOS nicht, nur aes256-ctr, aes128-ctr und aes256-gcm.")),
        }
        if from.number()? != 1 {
            return Err(KeyError::Unknown("Dateien mit mehreren Schlüsseln gehen nicht."));
        }
        let public = Public::read(from.string()?).map_err(|_| KeyError::Unknown("Diese Art Schlüssel kennt NyuOS nicht, nur Ed25519, ECDSA mit nistp256 und RSA ab 2048 Bit."))?;
        let data = Secret::new(from.string()?);
        Ok(KeyFile { public, cipher: cipher.into(), salt, rounds, data, tag: from.0.into() })
    }
    pub fn is_locked(&self) -> bool {
        self.rounds > 0
    }
    pub fn open(&self, password: &[u8]) -> core::result::Result<Private, KeyError> {
        let mut data = self.data.clone();
        if self.is_locked() {
            if password.is_empty() {
                return Err(KeyError::Password);
            }
            let gcm = self.cipher.ends_with(b"gcm@openssh.com");
            let width = if self.cipher.starts_with(b"aes128") { 16 } else { 32 };
            let mut key = Secret::zeros(width + if gcm { 12 } else { 16 });
            if data.is_empty() || data.len() % 16 != 0 || !bcrypt::derive(password, &self.salt, self.rounds, &mut key) {
                return Err(KeyError::Broken);
            }
            let (key, start) = key.split_at(width);
            if let Ok(start) = start.try_into() {
                Ctr::new(key, start).apply(&mut data);
            } else if let Ok(start) = start.try_into() {
                if !Gcm::new(key).open(start, &[], &mut data, &self.tag) {
                    return Err(KeyError::Password);
                }
            }
        }
        let mut from = Reader(&data);
        if from.number()? != from.number()? {
            return Err(if self.is_locked() { KeyError::Password } else { KeyError::Broken });
        }
        let name = from.string()?;
        if name != self.public.name().as_bytes() {
            return Err(KeyError::Broken);
        }
        let own = match &self.public {
            Public::Ed25519(public) => {
                let (again, both) = (from.string()?, from.string()?);
                let seed = both.first_chunk::<32>().filter(|_| both.len() == 64).ok_or(KeyError::Broken)?;
                if again != public || both[32..] != *public || ed25519::public(seed) != *public {
                    return Err(KeyError::Broken);
                }
                Own::Short(Secret::new(seed))
            }
            Public::P256(public) => {
                let (_, again, factor) = (from.string()?, from.string()?, from.big()?);
                let mut secret = Secret::zeros(32);
                let start = 32usize.checked_sub(factor.len()).ok_or(KeyError::Broken)?;
                secret[start..].copy_from_slice(factor);
                let whole = secret.first_chunk().ok_or(KeyError::Broken)?;
                if again != public || p256::public(whole).as_ref() != Some(public) {
                    return Err(KeyError::Broken);
                }
                Own::Short(secret)
            }
            Public::Rsa { e, n } => {
                let (n2, e2, d) = (from.big()?, from.big()?, from.big()?);
                (0..3).try_for_each(|_| from.big().map(drop))?; // die übrigen Zahlen sparen nur Zeit
                if n2 != n || e2 != e {
                    return Err(KeyError::Broken);
                }
                Own::Rsa(Secret::new(d))
            }
        };
        from.string()?; // Bemerkung
        if from.0.iter().enumerate().any(|(i, &byte)| byte != i as u8 + 1) {
            return Err(KeyError::Broken);
        }
        Ok(Private { public: self.public.clone(), own })
    }
}
impl Private {
    /// `algorithm` passt zur Art des Schlüssels, bei RSA steht darin auch die Prüfsumme.
    pub fn sign(&self, algorithm: &str, message: &[u8]) -> Option<Vec<u8>> {
        let mut value = Vec::new();
        match (&self.public, &self.own) {
            (Public::Ed25519(_), Own::Short(seed)) => value.raw(&ed25519::sign(seed.first_chunk()?, message)),
            (Public::P256(_), Own::Short(secret)) => {
                let both = p256::sign(secret.first_chunk()?, &<Sha256 as Hash>::of(&[message]))?;
                both.chunks(32).for_each(|part| value.big(part));
            }
            (Public::Rsa { e, n }, Own::Rsa(d)) => {
                let kind = if algorithm == RSA_256 { rsa::Kind::Sha256 } else { rsa::Kind::Sha512 };
                value = rsa::sign(n, e, d, kind, message)?;
            }
            _ => return None,
        }
        let mut out = Vec::new();
        out.string(algorithm.as_bytes());
        out.string(&value);
        Some(out)
    }
}
/// Für Meldungen: Art und Fingerabdruck
impl core::fmt::Display for Public {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "{} {}", self.kind(), clean(self.fingerprint().as_bytes()))
    }
}
