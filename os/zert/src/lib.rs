// SPDX-License-Identifier: GPL-2.0-or-later
//! Zertifikate lesen und prüfen (X.509, RFC 5280, Namen nach RFC 9525): Führt eine Kette von Unterschriften zu einem Stammzertifikat,
//! und gehört sie zu genau diesem Rechner?
//!
//! Dieselben Ketten bestätigen auch, von wem ein Programm ist (`program`).
//!
//! Im Zweifel gilt ein Zertifikat nicht. Unterschriften mit SHA-1 oder MD5 zählen nie. Ob ein Zertifikat zurückgezogen wurde, steht in
//! `revoked`, denn dafür braucht es Auskünfte aus dem Netz.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
mod chain;
pub mod der;
pub mod lists;
mod name;
mod program;
pub mod revoked;
#[cfg(test)]
mod tests;

pub use chain::{check, describe, judge, path_to, trace, Roots, Trace};
pub use name::{is_address, is_host};
pub use krypto::rsa::Kind;
pub use program::{examine, examine_package, has_signed, organization, signer, signer_of, Examined, Layout, LONGEST};
use der::*;
use alloc::vec::Vec;
use krypto::{ed25519, hash::{Hash, Sha256, Sha384, Sha512}, p256, p384, rsa};

/// Warum ein Zertifikat nicht gilt
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fault {
    /// Es lässt sich nicht lesen oder enthält etwas, das wir verstehen müssten.
    Broken,
    /// Kein Weg führt zu einem Stammzertifikat.
    Unknown,
    /// Es gehört zu einem anderen Namen.
    Name,
    Expired,
    Early,
    /// Es ist nicht für Server gedacht.
    Purpose,
    /// Ein Aussteller auf dem Weg durfte das nicht ausstellen.
    Forbidden,
    /// Der Aussteller hat es zurückgezogen. Das findet nur heraus, wer danach fragt, siehe `revoked`.
    Revoked,
    /// Es steht auf der Sperrliste von Microsoft. Darüber hilft nichts hinweg.
    Blocked,
}
impl Fault {
    pub const ALL: [Fault; 9] = [Fault::Broken, Fault::Unknown, Fault::Name, Fault::Expired, Fault::Early, Fault::Purpose, Fault::Forbidden, Fault::Revoked, Fault::Blocked];
}
impl core::fmt::Display for Fault {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Fault::Broken => "Das Zertifikat des Servers ist beschädigt oder enthält etwas Unbekanntes.",
            Fault::Unknown => "Das Zertifikat des Servers stammt von keinem Aussteller, dem NyuOS vertraut.",
            Fault::Name => "Das Zertifikat des Servers gehört zu einem anderen Namen.",
            Fault::Expired => "Das Zertifikat des Servers ist abgelaufen.",
            Fault::Early => "Das Zertifikat des Servers gilt noch nicht. Vielleicht geht die Uhr falsch.",
            Fault::Purpose => "Das Zertifikat ist nicht für einen Server gedacht.",
            Fault::Forbidden => "Der Aussteller durfte dieses Zertifikat nicht ausstellen.",
            Fault::Revoked => "Der Aussteller hat das Zertifikat des Servers zurückgezogen.",
            Fault::Blocked => "Das Zertifikat des Servers ist gesperrt, weil es als gefährlich bekannt ist.",
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key<'a> {
    Rsa { n: &'a [u8], e: &'a [u8] },
    P256(&'a [u8]),
    P384(&'a [u8]),
    Ed25519(&'a [u8; 32]),
}
/// Verfahren einer Unterschrift
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Rsa(rsa::Kind),
    Pss(rsa::Kind),
    Ecdsa(rsa::Kind),
    Ed25519,
}
impl Key<'_> {
    /// Passt die Unterschrift? Hier gelten auch die alten Verfahren, das Fernhalten ist Sache dessen, der fragt.
    #[must_use]
    pub fn verify(&self, method: Method, message: &[u8], signature: &[u8]) -> bool {
        use rsa::Kind;
        match (*self, method) {
            (Key::Rsa { n, e }, Method::Rsa(kind)) => rsa::verify(n, e, kind, message, signature),
            (Key::Rsa { n, e }, Method::Pss(Kind::Sha256)) => rsa::verify_pss::<Sha256>(n, e, message, signature),
            (Key::Rsa { n, e }, Method::Pss(Kind::Sha384)) => rsa::verify_pss::<Sha384>(n, e, message, signature),
            (Key::Rsa { n, e }, Method::Pss(Kind::Sha512)) => rsa::verify_pss::<Sha512>(n, e, message, signature),
            (Key::P256(_) | Key::P384(_), Method::Ecdsa(kind)) => {
                let (mut sum, mut length) = ([0; 64], 0);
                let mut keep = |hash: &[u8]| {
                    sum[..hash.len()].copy_from_slice(hash);
                    length = hash.len();
                };
                match kind {
                    Kind::Sha256 => keep(&<Sha256 as Hash>::of(&[message])),
                    Kind::Sha384 => keep(&Sha384::of(&[message])),
                    Kind::Sha512 => keep(&Sha512::of(&[message])),
                    Kind::Sha1 => keep(&krypto::old::Sha1::of(&[message])),
                    Kind::Md5Sha1 => return false,
                }
                match *self {
                    Key::P256(point) => plain::<64>(signature).is_some_and(|signature| p256::verify(point, &sum[..length], &signature)),
                    Key::P384(point) => plain::<96>(signature).is_some_and(|signature| p384::verify(point, &sum[..length], &signature)),
                    _ => false,
                }
            }
            (Key::Ed25519(key), Method::Ed25519) => signature.try_into().is_ok_and(|signature| ed25519::verify(key, message, signature)),
            _ => false,
        }
    }
}
/// Aus der Schreibweise in DER werden r und s mit fester Länge.
fn plain<const N: usize>(signature: &[u8]) -> Option<[u8; N]> {
    let mut outer = Der(signature);
    let mut parts = outer.inside(SEQUENCE)?;
    let mut out = [0; N];
    for half in out.chunks_mut(N / 2) {
        let number = parts.number()?;
        let start = half.len().checked_sub(number.len())?;
        half[start..].copy_from_slice(number);
    }
    (outer.is_empty() && parts.is_empty()).then_some(out)
}

const RSA: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 1];
const RSA_PSS: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 10];
const MGF1: &[u8] = &[0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 8];
const EC: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1];
const ON_P256: &[u8] = &[0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7];
const ON_P384: &[u8] = &[0x2b, 0x81, 4, 0, 34];
const ED25519: &[u8] = &[0x2b, 0x65, 112];
/// Auskünfte rund um den Aussteller
const ACCESS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 1, 1];
/// Danach kommt 1 für SHA-256, 2 für SHA-384 und 3 für SHA-512.
const SHA2: &[u8] = &[0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2];

pub fn sha2(oid: &[u8]) -> Option<rsa::Kind> {
    match oid.strip_prefix(SHA2)? {
        [1] => Some(rsa::Kind::Sha256),
        [2] => Some(rsa::Kind::Sha384),
        [3] => Some(rsa::Kind::Sha512),
        _ => None,
    }
}
/// Welches Verfahren da steht. `None` auch für alles, was in Zertifikaten nicht mehr zählt.
fn method(mut from: Der) -> Option<Method> {
    use rsa::Kind::*;
    let oid = from.take(OID)?;
    // Bei RSA steht dahinter eine leere Angabe, manche lassen sie weg.
    let nothing = from.is_empty() || from.0 == [5, 0];
    match oid {
        [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, last @ 11..=13] if nothing => Some(Method::Rsa([Sha256, Sha384, Sha512][usize::from(last - 11)])),
        [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 3, last @ 2..=4] if from.is_empty() => Some(Method::Ecdsa([Sha256, Sha384, Sha512][usize::from(last - 2)])),
        ED25519 if from.is_empty() => Some(Method::Ed25519),
        RSA_PSS => {
            let mut all = from.inside(SEQUENCE)?;
            let kind = sha2(all.inside(0xa0)?.inside(SEQUENCE)?.take(OID)?)?;
            let mut mask = all.inside(0xa1)?.inside(SEQUENCE)?;
            let same = mask.take(OID)? == MGF1 && sha2(mask.inside(SEQUENCE)?.take(OID)?)? == kind;
            let salt = all.inside(0xa2)?.number()?;
            let wanted = match kind {
                Sha256 => 32,
                Sha384 => 48,
                _ => 64,
            };
            (same && salt == [wanted] && all.is_empty()).then_some(Method::Pss(kind))
        }
        _ => None,
    }
}
fn key(mut from: Der<'_>) -> Option<Key<'_>> {
    let mut kind = from.inside(SEQUENCE)?;
    let bits = from.bits()?;
    let key = match kind.take(OID)? {
        RSA if kind.0 == [5, 0] => {
            let mut outer = Der(bits);
            let mut parts = outer.inside(SEQUENCE)?;
            let (n, e) = (parts.number()?, parts.number()?);
            (outer.is_empty() && parts.is_empty() && rsa::is_fine(n, e)).then_some(Key::Rsa { n, e })?
        }
        EC => match kind.take(OID)? {
            ON_P256 if kind.is_empty() && p256::is_point(bits) => Key::P256(bits),
            ON_P384 if kind.is_empty() && p384::is_point(bits) => Key::P384(bits),
            _ => return None,
        },
        ED25519 if kind.is_empty() => Key::Ed25519(bits.try_into().ok()?),
        _ => return None,
    };
    from.is_empty().then_some(key)
}

#[derive(Clone, Copy)]
pub struct Certificate<'a> {
    raw: &'a [u8],
    /// Der unterschriebene Teil
    body: &'a [u8],
    method: Option<Method>,
    signature: &'a [u8],
    issuer: &'a [u8],
    serial: &'a [u8],
    subject: &'a [u8],
    from: u64,
    until: u64,
    /// Verfahren und Schlüssel, noch ungeprüft: Das zu prüfen dauert, und von den vielen Stammzertifikaten braucht man nur eins.
    owner: Der<'a>,
    /// Andere Namen, für die es gilt
    names: Option<&'a [u8]>,
    authority: bool,
    /// So viele Aussteller dürfen darunter höchstens noch kommen.
    depth: Option<usize>,
    usage: Option<u8>,
    purposes: Option<&'a [u8]>,
    /// The same said once more in Microsoft's own extension (application policies). Certificates of the store carry both.
    policies: Option<&'a [u8]>,
    limits: Option<&'a [u8]>,
    /// Wo Sperrlisten liegen und wer Auskunft gibt, noch ungelesen
    points: Option<&'a [u8]>,
    access: Option<&'a [u8]>,
    /// Nur bei Ausstellern aus der Liste für Programme: wofür sie bürgen
    rule: Option<lists::Rule>,
}
impl<'a> Certificate<'a> {
    pub fn read(raw: &'a [u8]) -> Result<Self, Fault> {
        Self::parse(raw).ok_or(Fault::Broken)
    }
    /// `None`: Damit können wir nicht rechnen, oder er taugt nichts.
    pub fn key(&self) -> Option<Key<'a>> {
        key(self.owner)
    }
    pub fn raw(&self) -> &'a [u8] {
        self.raw
    }
    pub fn subject(&self) -> &'a [u8] {
        self.subject
    }
    pub fn issuer(&self) -> &'a [u8] {
        self.issuer
    }
    pub fn times(&self) -> (u64, u64) {
        (self.from, self.until)
    }
    /// Die Prüfsumme, die der Aussteller unterschrieben hat, auch mit Verfahren, die sonst nicht mehr zählen
    fn signed_sum(&self) -> Option<Vec<u8>> {
        use krypto::old::{Md5, Sha1};
        let mut all = Der(self.raw).inside(SEQUENCE)?;
        all.any()?;
        let mut kind = all.inside(SEQUENCE)?;
        let body = &[self.body][..];
        let by = |kind| match kind {
            rsa::Kind::Sha256 => <Sha256 as Hash>::of(body).to_vec(),
            rsa::Kind::Sha384 => Sha384::of(body).to_vec(),
            _ => Sha512::of(body).to_vec(),
        };
        Some(match kind.take(OID)? {
            [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 4] => Md5::of(body).to_vec(),
            [0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 1, 1, 5] | [0x2a, 0x86, 0x48, 0xce, 0x3d, 4, 1] => Sha1::of(body).to_vec(),
            _ => match self.method? {
                Method::Rsa(kind) | Method::Pss(kind) | Method::Ecdsa(kind) => by(kind),
                Method::Ed25519 => by(rsa::Kind::Sha512),
            },
        })
    }
    /// Hat `issuer` das unterschrieben? Ob er es durfte, steht auf einem anderen Blatt.
    pub fn is_signed_by(&self, issuer: &Certificate) -> bool {
        self.method.zip(issuer.key()).is_some_and(|(method, key)| key.verify(method, self.body, self.signature))
    }
    /// Gehört es zu diesem Rechnernamen oder dieser Adresse?
    pub fn is_named(&self, host: &str) -> bool {
        name::Host::read(host).is_some_and(|host| name::check(self, &host).is_ok())
    }
    /// Nur der Inhaber, ohne alles andere zu lesen. In der Liste von Microsoft stehen hunderte, und zu einem Weg passen höchstens ein paar.
    fn subject_of(raw: &'a [u8]) -> Option<&'a [u8]> {
        let mut fields = Der(raw).inside(SEQUENCE)?.inside(SEQUENCE)?;
        fields.maybe(0xa0)?;
        fields.take(INTEGER)?;
        // Verfahren, Aussteller und Zeiten
        for _ in 0..3 {
            fields.any()?;
        }
        fields.take(SEQUENCE)
    }
    fn parse(raw: &'a [u8]) -> Option<Self> {
        let mut outer = Der(raw);
        let mut all = outer.inside(SEQUENCE)?;
        let (SEQUENCE, content, body) = all.any()? else { return None };
        let (SEQUENCE, kind, kind_raw) = all.any()? else { return None };
        let signature = all.bits()?;
        let mut fields = Der(content);
        let version = match fields.maybe(0xa0)? {
            Some(version) => match Der(version).number()? {
                [version @ 1..=2] => *version,
                _ => return None,
            },
            None => 0,
        };
        let serial = fields.take(INTEGER)?;
        // Das Verfahren steht zweimal da, einmal davon unterschrieben.
        if fields.any()?.2 != kind_raw || !outer.is_empty() || !all.is_empty() {
            return None;
        }
        let issuer = fields.take(SEQUENCE)?;
        let mut times = fields.inside(SEQUENCE)?;
        let (from, until) = (times.time()?, times.time()?);
        let subject = fields.take(SEQUENCE)?;
        let owner = fields.inside(SEQUENCE)?;
        fields.maybe(0x81)?;
        fields.maybe(0x82)?;
        let mut new = Certificate { raw, body, method: method(Der(kind)), signature, issuer, serial, subject, from, until, owner, names: None, authority: false,
            depth: None, usage: None, purposes: None, policies: None, limits: None, points: None, access: None, rule: None };
        if let Some(extensions) = fields.maybe(0xa3)? {
            let mut outer = Der(extensions);
            let mut list = outer.inside(SEQUENCE)?;
            if version != 2 || !outer.is_empty() || list.is_empty() {
                return None;
            }
            // Nichts darf zweimal vorkommen, sonst wäre offen, was gilt.
            let mut seen = 0u64;
            while !list.is_empty() {
                let mut one = list.inside(SEQUENCE)?;
                let (oid, critical, value) = (one.take(OID)?, one.flag()?, one.take(BYTES)?);
                if !one.is_empty() {
                    return None;
                }
                let known = match oid {
                    [0x55, 0x1d, number @ 0..64] => {
                        if seen >> number & 1 != 0 {
                            return None;
                        }
                        seen |= 1 << number;
                        new.extension(*number, value)?
                    }
                    ACCESS => {
                        new.access = Some(value);
                        false
                    }
                    APPLICATION_POLICIES => {
                        let mut whole = Der(value);
                        let list = whole.take(SEQUENCE)?;
                        let mut entries = Der(list);
                        // Twice, empty or damaged: nobody could say what it allows.
                        if new.policies.is_some() || !whole.is_empty() || list.is_empty() {
                            return None;
                        }
                        while !entries.is_empty() {
                            entries.inside(SEQUENCE)?.take(OID)?;
                        }
                        new.policies = Some(list);
                        true
                    }
                    _ => false,
                };
                if critical && !known {
                    return None;
                }
            }
        }
        (times.is_empty() && fields.is_empty()).then_some(new)
    }
    /// `false`: Das kennen wir nicht. Dann darf es nicht als wichtig markiert sein.
    fn extension(&mut self, number: u8, value: &'a [u8]) -> Option<bool> {
        let mut value = Der(value);
        match number {
            15 => {
                let (_, bits) = value.take(BITS)?.split_first()?;
                self.usage = Some(*bits.first()?);
            }
            17 => self.names = Some(value.take(SEQUENCE)?),
            19 => {
                let mut parts = value.inside(SEQUENCE)?;
                self.authority = parts.flag()?;
                if !parts.is_empty() {
                    self.depth = Some(match parts.number()? {
                        [] => 0,
                        [one] => usize::from(*one),
                        _ => usize::MAX,
                    });
                }
                if !parts.is_empty() {
                    return None;
                }
            }
            30 => self.limits = Some(value.take(SEQUENCE)?),
            // Ein kaputter Eintrag heißt hier nur, dass niemand gefragt werden kann.
            31 => {
                self.points = Some(value.0);
                return Some(false);
            }
            // Richtlinien: Wir verlangen keine bestimmte, damit ist jede recht.
            32 => return Some(true),
            37 => self.purposes = Some(value.take(SEQUENCE)?),
            _ => return Some(false),
        }
        value.is_empty().then_some(true)
    }
    /// Ohne Angabe ist ein Zertifikat für alles gut. Where both lists are there, both have to allow it. Windows only looks at the second one then.
    fn is_for(&self, purpose: &[u8]) -> bool {
        let usual = self.purposes.is_none_or(|list| oids(list).any(|oid| oid == purpose || oid == ANY_PURPOSE));
        usual && self.policies.is_none_or(|list| policies(list).any(|oid| oid == purpose || oid == ANY_POLICY))
    }
    /// Issued by Microsoft for a package in its store. Instead of a company it only names a number, but the store has checked what the manifest says.
    pub fn is_from_store(&self) -> bool {
        self.is_for(PROGRAMS) && self.purposes.is_some_and(|list| oids(list).any(|oid| oid == STORE)) && self.policies.is_some_and(|list| policies(list).any(|oid| oid == STORE))
    }
    /// Is exactly this purpose named in one of the two lists?
    fn names_purpose(&self, purpose: &[u8]) -> bool {
        self.purposes.is_some_and(|list| oids(list).any(|oid| oid == purpose)) || self.policies.is_some_and(|list| policies(list).any(|oid| oid == purpose))
    }
}
fn oids(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut list = Der(list);
    core::iter::from_fn(move || list.take(OID))
}
fn policies(list: &[u8]) -> impl Iterator<Item = &[u8]> {
    let mut list = Der(list);
    core::iter::from_fn(move || list.inside(SEQUENCE)?.take(OID))
}
/// szOID_APPLICATION_CERT_POLICIES: written like the certificate policies of RFC 5280, but it lists purposes
const APPLICATION_POLICIES: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 21, 10];
const STORE: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 76, 3, 1];
const ANY_POLICY: &[u8] = &[0x2b, 6, 1, 4, 1, 0x82, 0x37, 10, 12, 1];
const ANY_PURPOSE: &[u8] = &[0x55, 0x1d, 37, 0];
pub const SERVERS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 1];
pub const PROGRAMS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 3];
/// Wofür das Zertifikat dessen gilt, der die Zeit bestätigt
pub const STAMPS: &[u8] = &[0x2b, 6, 1, 5, 5, 7, 3, 8];
