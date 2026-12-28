// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel aus zwei Teilen: RSA und die Kurven. Unterschreiben, prüfen, einlesen, ausgeben
use crate::{cipher::Job, curves::Curve, sums::Kind as Hashes, *};
use krypto::{pair, rsa};

const NONE: u32 = 1;
const PKCS1: u32 = 2;
const OAEP: u32 = 4;
const PSS: u32 = 8;
/// NTE_BAD_DATA, das nimmt Windows bei RSA auch hier.
const BAD_BLOB: u32 = 0x8009_0005;

enum Body {
    /// Teiler, öffentlicher Exponent und alles, wenn der geheime Teil dabei ist
    Rsa(Vec<u8>, Vec<u8>, Option<pair::Pair>),
    Curve(Curve, Vec<u8>, Option<Secret>),
}
pub struct Pair {
    algorithm: &'static Algorithm,
    body: Body,
}
pub unsafe fn pair(handle: u64) -> Result<Arc<Pair>, u32> {
    match &*get(handle)?.kind.lock() {
        Kind::Pair(pair) => Ok(pair.clone()),
        Kind::Key(_) | Kind::Password(_) => Err(NOT_SUPPORTED),
        _ => Err(INVALID_HANDLE),
    }
}

/// Rechnet mit dem Verfahren hinter einem Namen.
macro_rules! with_hash {
    ($kind:expr, $hash:ident => $work:expr) => {
        match $kind {
            Hashes::Md5 => { type $hash = krypto::old::Md5; $work }
            Hashes::Sha1 => { type $hash = krypto::old::Sha1; $work }
            Hashes::Sha256 => { type $hash = krypto::hash::Sha256; $work }
            Hashes::Sha384 => { type $hash = krypto::hash::Sha384; $work }
            Hashes::Sha512 => { type $hash = krypto::hash::Sha512; $work }
        }
    };
}
unsafe fn hash_named(name: *const u16) -> Result<Hashes, u32> {
    Hashes::named(&text(name)?).ok_or(NOT_SUPPORTED)
}
/// BCRYPT_PSS_PADDING_INFO. Bei PKCS #1 gibt es nur den Namen.
#[repr(C)]
struct Padding {
    hash: *const u16,
    salt: u32,
}
/// BCRYPT_OAEP_PADDING_INFO
#[repr(C)]
struct Sealing {
    hash: *const u16,
    label: *const u8,
    length: u32,
}
enum Way {
    /// Prüfsumme, mit dem Namen des Verfahrens davor oder ohne
    Old(Vec<u8>),
    Pss(Hashes, usize),
}
unsafe fn way(info: *const u8, hash: &[u8], flags: u32) -> Result<Way, u32> {
    if info.is_null() {
        return Err(INVALID);
    }
    let name = info.cast::<*const u16>().read_unaligned();
    match flags {
        0 | PKCS1 if name.is_null() => Ok(Way::Old(hash.to_vec())),
        0 | PKCS1 | PSS => {
            let kind = hash_named(name)?;
            if hash.len() != kind.size() {
                return Err(INVALID);
            }
            if flags == PSS {
                return Ok(Way::Pss(kind, info.cast::<Padding>().read_unaligned().salt as usize));
            }
            let (oid, size) = (kind.oid(), hash.len() as u8);
            let count = oid.len() as u8;
            Ok(Way::Old([&[0x30, count + 6 + size, 0x30, count + 2], oid, &[5, 0, 4, size], hash].concat()))
        }
        _ => Err(INVALID),
    }
}

impl Pair {
    fn generate(provider: &Provider, bits: u32) -> Result<Pair, u32> {
        let body = match (provider.algorithm.way, provider.curve) {
            (super::Way::Rsa, _) => {
                let made = pair::Pair::generate(bits as usize, random).ok_or(INVALID)?;
                Body::Rsa(made.n.clone(), made.e.clone(), Some(made))
            }
            (_, Some(curve)) => {
                let (secret, public) = curve.generate();
                Body::Curve(curve, public, Some(secret))
            }
            _ => return Err(INVALID),
        };
        Ok(Pair { algorithm: provider.algorithm, body })
    }
    pub fn property(&self, name: &str) -> Result<Vec<u8>, u32> {
        let class = self.algorithm.class;
        match (name, &self.body) {
            ("AlgorithmName", _) => Ok(wide(self.algorithm.name)),
            ("KeyLength" | "KeyStrength" | "PublicKeyLength", Body::Rsa(n, ..)) => number(8 * n.len() as u32 - n[0].leading_zeros()),
            ("SignatureLength" | "BlockLength", Body::Rsa(n, ..)) => number(n.len() as u32),
            // Diese Zahl meldet Windows wirklich.
            ("KeyLength", Body::Curve(Curve::X25519, ..)) => number(253),
            ("KeyLength" | "PublicKeyLength", Body::Curve(curve, ..)) => number(curve.bits()),
            ("SignatureLength", Body::Curve(curve, ..)) if class == SIGNATURE => number(2 * curve.size() as u32),
            ("ECCCurveName", Body::Curve(curve, ..)) => Ok(wide(curve.name())),
            _ => Err(NOT_SUPPORTED),
        }
    }
    pub fn agree(&self, theirs: &Pair) -> Result<Secret, u32> {
        if [self, theirs].iter().any(|one| one.algorithm.class != AGREEMENT) {
            return Err(NOT_SUPPORTED);
        }
        match (&self.body, &theirs.body) {
            (Body::Curve(curve, _, Some(secret)), Body::Curve(other, point, _)) if curve == other => curve.agree(secret, point).ok_or(INVALID),
            _ => Err(INVALID),
        }
    }

    unsafe fn sign(&self, info: *const u8, hash: &[u8], flags: u32) -> Result<Vec<u8>, u32> {
        if self.algorithm.class == AGREEMENT {
            return Err(NOT_SUPPORTED);
        }
        match &self.body {
            // Flaggen gibt es hier keine, und Windows sieht darüber hinweg.
            Body::Curve(curve, _, Some(secret)) => curve.sign(secret, hash),
            Body::Rsa(_, _, Some(pair)) => match way(info, hash, flags)? {
                Way::Old(named) => pair.sign(&named),
                Way::Pss(kind, salt) => with_hash!(kind, H => pair.sign_pss::<H>(hash, salt, random)),
            },
            _ => None,
        }.ok_or(INVALID)
    }
    /// So lang wird die Unterschrift.
    fn signature_length(&self) -> usize {
        match &self.body {
            Body::Rsa(n, ..) => n.len(),
            Body::Curve(curve, ..) => 2 * curve.size(),
        }
    }
    unsafe fn verify(&self, info: *const u8, hash: &[u8], signature: &[u8], flags: u32) -> Result<bool, u32> {
        if self.algorithm.class == AGREEMENT {
            return Err(NOT_SUPPORTED);
        }
        match &self.body {
            _ if signature.len() != self.signature_length() => Err(INVALID),
            Body::Curve(curve, point, _) => curve.verify(point, hash, signature).ok_or(INVALID),
            Body::Rsa(n, e, _) => Ok(match way(info, hash, flags)? {
                Way::Old(named) => rsa::verify_old(n, e, &named, signature),
                Way::Pss(kind, salt) => with_hash!(kind, H => rsa::verify_pss_old::<H>(n, e, hash, salt, signature)),
            }),
        }
    }
    pub unsafe fn crypt(&self, job: &Job, seals: bool) -> Result<u32, u32> {
        let Body::Rsa(n, e, pair) = &self.body else { return Err(NOT_SUPPORTED) };
        if self.algorithm.class != ENCRYPTION {
            return Err(NOT_SUPPORTED);
        }
        if job.output.is_null() {
            job.needed.write(n.len() as u32);
            return Ok(OK);
        }
        job.needed.write(0);
        let (hash, label) = if job.flags == OAEP {
            if job.info.is_null() {
                return Err(INVALID);
            }
            let info = job.info.cast::<Sealing>().read_unaligned();
            (hash_named(info.hash)?, bytes(info.label, info.length)?)
        } else {
            (Hashes::Sha1, &[][..])
        };
        let found = if seals {
            match job.flags {
                NONE => rsa::raise_old(n, e, job.input),
                PKCS1 => rsa::encrypt_old(n, e, job.input, random),
                OAEP => with_hash!(hash, H => pair::encrypt_oaep::<H>(n, e, job.input, label, random)),
                _ => None,
            }.map(Secret::from)
        } else {
            let pair = pair.as_ref().ok_or(INVALID)?;
            match job.flags {
                NONE => pair.calculate(job.input),
                PKCS1 => pair.decrypt(job.input),
                OAEP => with_hash!(hash, H => pair.decrypt_oaep::<H>(job.input, label)),
                _ => None,
            }
        };
        Ok(give(&found.ok_or(INVALID)?, job.output, job.room, job.needed))
    }

    pub fn export(&self, kind: &str) -> Result<Secret, u32> {
        let mut out = Secret::default();
        let mut put = |numbers: &[u32], parts: &[&[u8]]| {
            numbers.iter().for_each(|number| out.extend(&number.to_le_bytes()));
            parts.iter().for_each(|part| out.extend(part));
        };
        match (&self.body, kind) {
            (Body::Curve(curve, point, _), "ECCPUBLICBLOB" | "PUBLICBLOB") => put(&[self.mark(*curve, false), curve.size() as u32], &[point]),
            (Body::Curve(curve, point, secret), "ECCPRIVATEBLOB" | "PRIVATEBLOB") => {
                put(&[self.mark(*curve, true), curve.size() as u32], &[point, secret.as_ref().ok_or(INVALID)?]);
            }
            (Body::Rsa(n, e, _), "RSAPUBLICBLOB" | "PUBLICBLOB") => {
                put(&[RSA_MARKS[0], bits(n), e.len() as u32, n.len() as u32, 0, 0], &[e, n]);
            }
            (Body::Rsa(n, e, pair), "RSAPRIVATEBLOB" | "RSAFULLPRIVATEBLOB" | "PRIVATEBLOB") => {
                let pair = pair.as_ref().ok_or(INVALID)?;
                let full = kind == "RSAFULLPRIVATEBLOB";
                put(&[RSA_MARKS[1 + usize::from(full)], bits(n), e.len() as u32, n.len() as u32, pair.p.len() as u32, pair.q.len() as u32],
                    &[e, n, &pair.p, &pair.q]);
                if full {
                    let [dp, dq, inverse] = pair.parts().ok_or(INVALID)?;
                    put(&[], &[&dp, &dq, &inverse, &pair.d]);
                }
            }
            // So wie das alte CryptoAPI es schreibt: das niedrigste Byte zuerst
            (Body::Rsa(n, e, _), "CAPIPUBLICBLOB") if e.len() <= 4 => {
                let exponent = e.iter().fold(0, |all, &byte| all << 8 | u32::from(byte));
                put(&[OLD_HEAD[0], OLD_HEAD[1], OLD_HEAD[2], bits(n), exponent], &[&n.iter().rev().copied().collect::<Vec<_>>()]);
            }
            _ => return Err(NOT_SUPPORTED),
        }
        Ok(out)
    }
    fn mark(&self, curve: Curve, is_secret: bool) -> u32 {
        mark(self.algorithm.class, curve, is_secret)
    }
    fn import(provider: &Provider, kind: &str, blob: &[u8]) -> Result<Pair, u32> {
        let body = match (provider.algorithm.way, kind) {
            (super::Way::Rsa, "RSAPUBLICBLOB" | "RSAPRIVATEBLOB" | "RSAFULLPRIVATEBLOB" | "PUBLICBLOB" | "PRIVATEBLOB") => read_rsa(kind, blob)?,
            (super::Way::Curve(_), "ECCPUBLICBLOB" | "PUBLICBLOB") => read_curve(provider, blob, false).ok_or(INVALID)?,
            (super::Way::Curve(_), "ECCPRIVATEBLOB" | "PRIVATEBLOB") => read_curve(provider, blob, true).ok_or(INVALID)?,
            _ => return Err(NOT_SUPPORTED),
        };
        Ok(Pair { algorithm: provider.algorithm, body })
    }
}
const RSA_MARKS: [u32; 3] = [u32::from_le_bytes(*b"RSA1"), u32::from_le_bytes(*b"RSA2"), u32::from_le_bytes(*b"RSA3")];
/// PUBLICKEYSTRUC und Kennung: öffentlicher Schlüssel, Fassung 2, zum Verschlüsseln
const OLD_HEAD: [u32; 3] = [0x0206, 0xa400, RSA_MARKS[0]];
fn bits(n: &[u8]) -> u32 {
    8 * n.len() as u32 - n[0].leading_zeros()
}
/// Kennung vor einem Punkt. Curve25519 hat keine eigene, da steht nur, dass es irgendeine Kurve ist.
fn mark(class: u32, curve: Curve, is_secret: bool) -> u32 {
    let letters = if class == AGREEMENT { *b"ECK" } else { *b"ECS" };
    let last = match (curve, is_secret) {
        (Curve::P256, false) => b'1',
        (Curve::P256, true) => b'2',
        (Curve::P384, false) => b'3',
        (Curve::P384, true) => b'4',
        (Curve::X25519, _) => return any_mark(class, is_secret),
    };
    u32::from_le_bytes([letters[0], letters[1], letters[2], last])
}
fn any_mark(class: u32, is_secret: bool) -> u32 {
    u32::from_le_bytes([b'E', b'C', if class == AGREEMENT { b'K' } else { b'D' }, if is_secret { b'V' } else { b'P' }])
}
/// Zahlen am Anfang und der Rest dahinter
fn head<const N: usize>(blob: &[u8]) -> Option<([u32; N], &[u8])> {
    let (head, rest) = blob.split_at_checked(4 * N)?;
    let mut numbers = [0; N];
    numbers.iter_mut().zip(head.as_chunks().0).for_each(|(number, part)| *number = u32::from_le_bytes(*part));
    Some((numbers, rest))
}
fn read_curve(provider: &Provider, blob: &[u8], is_secret: bool) -> Option<Body> {
    let ([given, size], rest) = head::<2>(blob)?;
    let class = provider.algorithm.class;
    let curve = if given == any_mark(class, is_secret) {
        provider.curve?
    } else {
        [Curve::P256, Curve::P384].into_iter().find(|&curve| mark(class, curve, is_secret) == given)?
    };
    let count = curve.size();
    if provider.curve.is_some_and(|own| own != curve) || size as usize != count {
        return None;
    }
    // Dahinter darf noch etwas stehen.
    let (point, secret) = rest.get(..count * if is_secret { 3 } else { 2 })?.split_at(2 * count);
    if !is_secret {
        return curve.is_point(point).then(|| Body::Curve(curve, point.to_vec(), None));
    }
    // Ohne Punkt rechnen wir ihn aus.
    let public = curve.public(secret)?;
    (public == point || point.iter().all(|&byte| byte == 0)).then(|| Body::Curve(curve, public, Some(Secret::new(secret))))
}
fn trimmed(bytes: &[u8]) -> &[u8] {
    &bytes[bytes.iter().position(|&byte| byte != 0).unwrap_or(bytes.len())..]
}
/// Unter 512 Bit nimmt auch Windows nichts.
fn read_public(n: &[u8], e: &[u8]) -> Option<(Vec<u8>, Vec<u8>)> {
    let (n, e) = (trimmed(n), trimmed(e));
    let is_fine = n.last()? & 1 != 0 && (pair::LEAST..=pair::MOST).contains(&(bits(n) as usize)) && (1..=8).contains(&e.len()) && e != [1]
        && e.last()? & 1 != 0;
    is_fine.then(|| (n.to_vec(), e.to_vec()))
}
fn read_rsa(kind: &str, blob: &[u8]) -> Result<Body, u32> {
    let ([given, _, e, n, p, q], rest) = head::<6>(blob).ok_or(BAD_BLOB)?;
    let is_public = matches!(kind, "RSAPUBLICBLOB" | "PUBLICBLOB");
    let marks = if is_public { &RSA_MARKS[..1] } else { &RSA_MARKS[1..] };
    if !marks.contains(&given) {
        return Err(BAD_BLOB);
    }
    let (e, rest) = rest.split_at_checked(e as usize).ok_or(BAD_BLOB)?;
    let (n, rest) = rest.split_at_checked(n as usize).ok_or(BAD_BLOB)?;
    let (n, e) = read_public(n, e).ok_or(INVALID)?;
    if is_public {
        return Ok(Body::Rsa(n, e, None));
    }
    let (p, rest) = rest.split_at_checked(p as usize).ok_or(BAD_BLOB)?;
    let q = rest.get(..q as usize).ok_or(BAD_BLOB)?;
    // Alles Weitere lässt sich daraus ausrechnen.
    if p.is_empty() || q.is_empty() || p.len().max(q.len()) > n.len() {
        return Err(INVALID);
    }
    let pair = pair::Pair::new(&e, p, q).filter(|pair| pair.n == n).ok_or(INVALID)?;
    Ok(Body::Rsa(n, e, Some(pair)))
}

#[bridge::export]
pub unsafe extern "system" fn BCryptGenerateKeyPair(algorithm: u64, key: *mut u64, bits: u32, flags: u32) -> u32 {
    code((|| {
        let provider = provider(algorithm)?;
        if key.is_null() || flags != 0 {
            return Err(INVALID);
        }
        let bits = match (provider.algorithm.way, provider.curve) {
            (super::Way::Rsa, _) if (pair::LEAST..=pair::MOST).contains(&(bits as usize)) && bits % 8 == 0 => bits,
            (super::Way::Curve(_), Some(curve)) if bits == 0 || bits == curve.bits() => curve.bits(),
            (super::Way::Rsa | super::Way::Curve(_), _) => return Err(INVALID),
            _ => return Err(NOT_SUPPORTED),
        };
        Ok(hand_out(Kind::Ordered(provider, bits), key))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptFinalizeKeyPair(key: u64, flags: u32) -> u32 {
    code((|| {
        let thing = get(key)?;
        let (provider, bits) = match &*thing.kind.lock() {
            Kind::Ordered(provider, bits) => (*provider, *bits),
            _ => return Err(INVALID_HANDLE),
        };
        if flags != 0 {
            return Err(INVALID);
        }
        // Bei RSA dauert das, dabei bleibt nichts gesperrt.
        let made = Pair::generate(&provider, bits)?;
        *thing.kind.lock() = Kind::Pair(Arc::new(made));
        Ok(OK)
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptImportKeyPair(algorithm: u64, wrapped: u64, kind: *const u16, key: *mut u64, input: *const u8, length: u32,
    flags: u32) -> u32 {
    code((|| {
        /// Wer das setzt, will den Punkt nicht prüfen lassen. Geprüft wird trotzdem.
        const NO_CHECK: u32 = 8;
        let provider = provider(algorithm)?;
        let kind = text(kind)?;
        let input = bytes(input, length)?;
        if key.is_null() || flags & !NO_CHECK != 0 {
            return Err(INVALID);
        }
        if wrapped != 0 {
            return Err(NOT_SUPPORTED);
        }
        Ok(hand_out(Kind::Pair(Arc::new(Pair::import(&provider, &kind, input)?)), key))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptSignHash(key: u64, info: *const u8, hash: *const u8, hash_length: u32, target: *mut u8, room: u32, needed: *mut u32,
    flags: u32) -> u32 {
    code((|| {
        let pair = pair(key)?;
        let hash = bytes(hash, hash_length)?;
        if needed.is_null() {
            return Err(INVALID);
        }
        // Unterschreiben kostet Zeit. Reicht der Platz nicht oder fragt jemand nur, fällt sie weg.
        let length = pair.signature_length();
        if pair.algorithm.class != AGREEMENT && (target.is_null() || (room as usize) < length) {
            needed.write(length as u32);
            return Ok(if target.is_null() { OK } else { TOO_SMALL });
        }
        Ok(give(&pair.sign(info, hash, flags)?, target, room, needed))
    })())
}
#[bridge::export]
pub unsafe extern "system" fn BCryptVerifySignature(key: u64, info: *const u8, hash: *const u8, hash_length: u32, signature: *const u8, length: u32,
    flags: u32) -> u32 {
    code((|| {
        let is_right = pair(key)?.verify(info, bytes(hash, hash_length)?, bytes(signature, length)?, flags)?;
        Ok(if is_right { OK } else { BAD_SIGNATURE })
    })())
}
