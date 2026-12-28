// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus einem Geheimnis werden Schlüssel: bis TLS 1.2 mit der PRF (RFC 5246, RFC 2246), ab 1.3 mit HKDF (RFC 8446, 7.1).
use crate::suite::Sum;
use alloc::vec::Vec;
use krypto::{hash::{expand, extract, Hash, Hmac, Sha256, Sha384}, old::{Md5, Sha1}, Secret};

/// Ruft den Ausdruck mit dem passenden Verfahren auf.
macro_rules! with {
    ($sum:expr, $hash:ident => $body:expr) => {
        match $sum {
            Sum::Sha1 => { type $hash = Sha1; $body }
            Sum::Sha256 => { type $hash = Sha256; $body }
            Sum::Sha384 => { type $hash = Sha384; $body }
        }
    };
}
pub(crate) use with;

impl Sum {
    pub fn size(self) -> usize {
        with!(self, H => H::SIZE)
    }
    pub fn of(self, bytes: &[u8]) -> Vec<u8> {
        with!(self, H => <H as Hash>::of(&[bytes]).to_vec())
    }
    pub fn mac(self, key: &[u8], bytes: &[u8]) -> Secret {
        with!(self, H => Secret::new(&Hmac::<H>::of(key, &[bytes])))
    }
    pub fn extract(self, salt: &[u8], secret: &[u8]) -> Secret {
        with!(self, H => Secret::new(&extract::<H>(salt, secret)))
    }
    /// HKDF-Expand-Label
    pub fn expand(self, secret: &[u8], label: &str, context: &[u8], length: usize) -> Secret {
        let mut info = Vec::from((length as u16).to_be_bytes());
        info.push(6 + label.len() as u8);
        info.extend(b"tls13 ");
        info.extend(label.as_bytes());
        info.push(context.len() as u8);
        info.extend(context);
        let mut out = Secret::zeros(length);
        assert!(with!(self, H => expand::<H>(secret, &info, &mut out)));
        out
    }
    /// Derive-Secret, `seen` ist der bisherige Handschlag
    pub fn derive(self, secret: &[u8], label: &str, seen: &[u8]) -> Secret {
        self.expand(secret, label, &self.of(seen), self.size())
    }
}

fn stretch<H: Hash>(secret: &[u8], seed: &[&[u8]], out: &mut [u8]) {
    let mut a = Hmac::<H>::of(secret, seed);
    for part in out.chunks_mut(H::SIZE) {
        let mut mac = Hmac::<H>::new(secret);
        mac.add(a.as_ref());
        seed.iter().for_each(|seed| mac.add(seed));
        // Mit XOR lassen sich zwei Verfahren übereinanderlegen.
        part.iter_mut().zip(mac.finish().as_ref()).for_each(|(out, byte)| *out ^= byte);
        a = Hmac::<H>::of(secret, &[a.as_ref()]);
    }
}
/// Die PRF bis TLS 1.2. Vor 1.2 rechnen MD5 und SHA-1 zusammen, jedes mit einer Hälfte des Geheimnisses.
pub fn prf(version: u16, sum: Sum, secret: &[u8], label: &str, seed: &[u8], length: usize) -> Secret {
    let (mut out, seed) = (Secret::zeros(length), [label.as_bytes(), seed]);
    if version >= crate::V12 {
        with!(sum, H => stretch::<H>(secret, &seed, &mut out));
    } else {
        let half = secret.len().div_ceil(2);
        stretch::<Md5>(&secret[..half], &seed, &mut out);
        stretch::<Sha1>(&secret[secret.len() - half..], &seed, &mut out);
    }
    out
}
/// Prüfsumme über den Handschlag, wie sie bis TLS 1.2 in die PRF geht
pub fn seen(version: u16, sum: Sum, transcript: &[u8]) -> Vec<u8> {
    if version >= crate::V12 {
        return sum.of(transcript);
    }
    [&Md5::of(&[transcript])[..], &Sha1::of(&[transcript])].concat()
}
