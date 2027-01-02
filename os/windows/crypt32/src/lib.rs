// SPDX-License-Identifier: GPL-2.0-or-later
//! `crypt32` und `wintrust`: Zertifikate lesen, in Speichern sammeln und prüfen, unterschriebene Nachrichten nach PKCS #7 und die Frage,
//! ob ein Programm wirklich von dem kommt, der es unterschrieben hat. Verhalten nach der Doku von Microsoft, gemessen an echtem Windows.
//!
//! Das Prüfen selbst macht `zert`, mit denselben Stammzertifikaten wie überall in NyuOS. Private Schlüssel gibt es noch nicht, darum
//! sind die Speicher für eigene Zertifikate leer. Ob etwas zurückgezogen wurde, prüft niemand, und wer danach fragt, erfährt das.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod cert;
mod chain;
mod encode;
mod layout;
mod message;
mod names;
mod shield;
mod store;
mod sys;
mod trust;

use client::set_last_error;

const INVALID: u32 = 87;
const MORE_DATA: u32 = 234;
const NOT_SUPPORTED: u32 = 50;
const NOT_FOUND: u32 = 0x8009_2004;
const BAD_ENCODING: u32 = 0x8009_310b;
const TOO_SHORT: u32 = 0x8009_3102;
/// X509_ASN_ENCODING, PKCS_7_ASN_ENCODING
const X509: u32 = 1;
const PKCS7: u32 = 0x1_0000;

fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}
/// Was an diesen Bytes nicht stimmt: Fehlt nur das Ende?
fn trouble(bytes: &[u8]) -> u32 {
    let length = match bytes {
        [0x30, 0x81, one, ..] => 3 + usize::from(*one),
        [0x30, 0x82, high, low, ..] => 4 + usize::from(u16::from_be_bytes([*high, *low])),
        [0x30, short @ ..=0x7f, ..] => 2 + usize::from(*short),
        _ => 0,
    };
    if length > bytes.len() { TOO_SHORT } else { BAD_ENCODING }
}
/// Schreibt eine Antwort in den Puffer des Programms. Ohne Puffer kommt nur die Länge.
unsafe fn answer(bytes: &[u8], target: *mut u8, size: *mut u32) -> i32 {
    layout::give(target, size, |out| {
        out.raw(bytes);
    })
}

macro_rules! refuse {
    ($($result:ty = $value:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> $result {
            set_last_error(NOT_SUPPORTED);
            $value
        }
    )*)* };
}
/// Prüfsumme über beliebige Bytes. Ohne Angabe ist es SHA-1.
#[bridge::export]
pub unsafe extern "system" fn CryptHashCertificate(_provider: u64, kind: u32, _flags: u32, data: *const u8, length: u32, target: *mut u8, size: *mut u32) -> i32 {
    let data = if length == 0 { &[] } else { core::slice::from_raw_parts(data, length as usize) };
    hashed(if kind == 0 { 0x8004 } else { kind }, data, target, size)
}
unsafe fn hashed(kind: u32, data: &[u8], target: *mut u8, size: *mut u32) -> i32 {
    use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, old::{Md5, Sha1}};
    let sum = match kind {
        0x8004 => Sha1::of(&[data]).to_vec(),
        0x8003 => Md5::of(&[data]).to_vec(),
        0x800c => Sha256::of(&[data]).to_vec(),
        0x800d => Sha384::of(&[data]).to_vec(),
        0x800e => Sha512::of(&[data]).to_vec(),
        _ => {
            set_last_error(0x8009_0008); // NTE_BAD_ALGID
            return 0;
        }
    };
    answer(&sum, target, size)
}
/// CERT_PUBLIC_KEY_INFO: name of the method, its parameters, then the key and how many bits at its end do not count
#[repr(C)]
pub struct PublicKey {
    name: nt::Word,
    parameters: [nt::Word; 2],
    length: nt::Word,
    bits: nt::Word,
    unused: u32,
}
/// Hash of a public key the way it stands in a certificate. Without a kind it is MD5 here, unlike above.
#[bridge::export]
pub unsafe extern "system" fn CryptHashPublicKeyInfo(_provider: u64, kind: u32, _flags: u32, _encoding: u32, key: *const PublicKey, target: *mut u8, size: *mut u32) -> i32 {
    let bytes = |start: nt::Word, length: nt::Word| if length as u32 == 0 || start == 0 { &[][..] } else { core::slice::from_raw_parts(start as usize as *const u8, length as u32 as usize) };
    let Some(key) = key.as_ref().filter(|key| key.name != 0) else { return fail(0x8007_0057) };
    let Some(name) = layout::oid_bytes(base::text::slice(key.name as usize as *const u8)) else { return fail(0x8009_3109) }; // CRYPT_E_ASN1_BADARGS
    let parameters = bytes(key.parameters[1], key.parameters[0]);
    let parameters = if parameters.is_empty() { &[5, 0] } else { parameters }; // NULL
    let method = layout::wrapped(0x30, &[&layout::wrapped(6, &[&name]), parameters]);
    // Bits that do not count are written as 0.
    let (unused, mut content) = (key.unused as u8 & 7, bytes(key.bits, key.length).to_vec());
    if let Some(last) = content.last_mut() {
        *last &= 0xff << unused;
    }
    let bits = layout::wrapped(3, &[&[unused], &content]);
    hashed(if kind == 0 { 0x8003 } else { kind }, &layout::wrapped(0x30, &[&method, &bits]), target, size)
}
refuse! {
    // Schlüssel zu eigenen Zertifikaten
    i32 = 0 => CryptAcquireCertificatePrivateKey(6);
    // Eigene Zertifikate ausstellen
    u64 = 0 => CertCreateSelfSignCertificate(8);
    i32 = 0 => CertStrToNameW(7) CryptEncodeObjectEx(7) CryptExportPublicKeyInfo(5) CryptSignAndEncodeCertificate(9);
    // Einzelne Teile eines Zertifikats auseinandernehmen, Nummern von Verfahren auflisten
    i32 = 0 => CryptDecodeObject(7) CryptDecodeObjectEx(8) CryptEnumOIDInfo(4);
    u64 = 0 => CertFindChainInStore(6) CryptFindOIDInfo(3);
    // Kataloge: Listen mit Prüfsummen von Dateien, die selbst keine Unterschrift tragen
    i32 = 0 => CryptCATAdminAcquireContext(3) CryptCATAdminAcquireContext2(5) CryptCATAdminCalcHashFromFileHandle(4) CryptCATAdminCalcHashFromFileHandle2(5)
        CryptCATAdminReleaseCatalogContext(3) CryptCATAdminReleaseContext(2) CryptCATCatalogInfoFromContext(3) CryptCATClose(1);
    u64 = 0 => CryptCATAdminEnumCatalogFromHash(5) CryptCATEnumerateMember(2);
    u64 = u64::MAX => CryptCATOpen(5);
}
