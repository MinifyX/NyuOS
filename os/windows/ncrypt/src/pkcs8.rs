// SPDX-License-Identifier: GPL-2.0-or-later
//! Geheime Schlüssel als PKCS #8 (RFC 5958), so tauschen Programme sie untereinander aus. RSA steht darin nach RFC 8017, Kurven nach RFC 5915.
use alloc::{vec, vec::Vec};
use krypto::Secret;
use zert::der::{Der, BITS, BYTES, OID, SEQUENCE};

/// rsaEncryption, id-ecPublicKey und die beiden Kurven, mit Kennung und Länge
const RSA: &[u8] = &[6, 9, 0x2a, 0x86, 0x48, 0x86, 0xf7, 0x0d, 1, 1, 1];
const CURVE: &[u8] = &[6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1];
const CURVES: [(&[u8], usize); 2] = [(&[6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7], 32), (&[6, 5, 0x2b, 0x81, 4, 0, 0x22], 48)];
/// id-ce-keyUsage: Hier vermerkt Windows, wofür ein Schlüssel auf einer Kurve da ist.
const USAGE: &[u8] = &[6, 3, 0x55, 0x1d, 0x0f];
const SIGNS: u8 = 0x80;
const AGREES: u8 = 8;
/// Zum Aushandeln schreibt Windows beides dazu.
const BOTH: u8 = SIGNS | AGREES;

/// Ein Stück DER. Ein Geheimnis darin ist danach überschrieben.
fn wrap(tag: u8, parts: &[&[u8]]) -> Secret {
    let length = parts.iter().map(|part| part.len()).sum::<usize>();
    let mut out = Secret::default();
    match length {
        0..0x80 => out.extend(&[tag, length as u8]),
        0x80..0x100 => out.extend(&[tag, 0x81, length as u8]),
        _ => out.extend(&[tag, 0x82, (length >> 8) as u8, length as u8]),
    }
    parts.iter().for_each(|part| out.extend(part));
    out
}
fn number(bytes: &[u8]) -> Secret {
    let bytes = &bytes[bytes.iter().position(|&byte| byte != 0).unwrap_or(bytes.len().saturating_sub(1))..];
    wrap(2, &[if bytes.first().is_none_or(|&first| first >= 0x80) { &[0] } else { &[] }, bytes])
}
fn info(algorithm: &[&[u8]], key: &[u8], purpose: &[u8]) -> Secret {
    wrap(SEQUENCE, &[&[2, 1, 0], &wrap(SEQUENCE, algorithm), &wrap(BYTES, &[key]), purpose])
}
/// n, e, d, p, q, d mod p-1, d mod q-1 und q hoch -1 mod p
pub fn write_rsa(numbers: [&[u8]; 8]) -> Secret {
    let numbers = numbers.map(number);
    let mut parts: Vec<&[u8]> = vec![&[2, 1, 0]];
    parts.extend(numbers.iter().map(|number| &**number));
    info(&[RSA, &[5, 0]], &wrap(SEQUENCE, &parts), &[])
}
pub fn write_curve(point: &[u8], secret: &[u8], signs: bool) -> Option<Secret> {
    let curve = CURVES.iter().find(|curve| curve.1 == secret.len())?.0;
    let key = wrap(SEQUENCE, &[&[2, 1, 1], &wrap(BYTES, &[secret]), &wrap(0xa0, &[curve]), &wrap(0xa1, &[&wrap(BITS, &[&[0, 4], point])])]);
    let purpose = wrap(0xa0, &[&wrap(SEQUENCE, &[USAGE, &wrap(0x31, &[&[3, 2, 0, if signs { SIGNS } else { BOTH }]])])]);
    Some(info(&[CURVE, curve], &key, &purpose))
}

pub enum Found<'a> {
    /// n, e, p und q, alles Weitere folgt daraus.
    Rsa([&'a [u8]; 4]),
    /// Punkt, wenn er dabeisteht, Geheimnis und ob es nur zum Aushandeln da ist
    Curve(Option<&'a [u8]>, &'a [u8], bool),
}
pub fn read(whole: &[u8]) -> Option<Found<'_>> {
    // Dahinter darf noch etwas stehen, das nimmt auch Windows hin.
    let mut info = Der(whole).inside(SEQUENCE)?;
    let version = info.number()?;
    let mut algorithm = info.inside(SEQUENCE)?;
    let kind = algorithm.take(OID)?;
    let mut key = Der(info.take(BYTES)?).inside(SEQUENCE)?;
    if version.iter().any(|&byte| byte > 1) {
        return None;
    }
    if kind == &RSA[2..] {
        let _version = key.number()?;
        let [n, e, _, p, q] = [key.number()?, key.number()?, key.number()?, key.number()?, key.number()?];
        return Some(Found::Rsa([n, e, p, q]));
    }
    let named = algorithm.take(OID)?;
    let size = CURVES.iter().find(|curve| kind == &CURVE[2..] && &curve.0[2..] == named)?.1;
    let _version = key.number()?;
    let secret = key.take(BYTES).filter(|secret| secret.len() == size)?;
    if let Some(mut again) = key.maybe(0xa0)?.map(Der) {
        again.take(OID).filter(|again| *again == named)?;
    }
    let point = match key.maybe(0xa1)? {
        Some(point) => Some(Der(point).take(BITS)?.strip_prefix(&[0, 4]).filter(|point| point.len() == 2 * size)?),
        None => None,
    };
    // Nur wo ausdrücklich Unterschreiben und sonst nichts von beidem steht, ist er dafür.
    let mut agrees = true;
    let mut purposes = Der(info.maybe(0xa0)?.unwrap_or(&[]));
    while !purposes.is_empty() {
        let mut purpose = purposes.inside(SEQUENCE)?;
        if purpose.take(OID)? == &USAGE[2..] {
            let bits = purpose.inside(0x31)?.take(BITS)?;
            agrees = bits.get(1)? & BOTH != SIGNS;
        }
    }
    Some(Found::Curve(point, secret, agrees))
}
