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
    use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, old::{Md5, Sha1}};
    let data = if length == 0 { &[] } else { core::slice::from_raw_parts(data, length as usize) };
    let sum = match kind {
        0 | 0x8004 => Sha1::of(&[data]).to_vec(),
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
