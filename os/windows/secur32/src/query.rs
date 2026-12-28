// SPDX-License-Identifier: GPL-2.0-or-later
//! Auskünfte über eine Verbindung
use crate::{context::{sizes, BOOK}, errors::*, package, Handle};
use client::letters::Letters::{self, *};
use nt::Word;
use tls::{Cipher, Client, Exchange, Sum, V10, V11, V12, V13};
use zert::{Certificate, Key};

#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CertOpenStore(provider: *const u8, encoding: u32, crypt: u64, flags: u32, about: *const u8) -> u64;
    fn CertAddEncodedCertificateToStore(store: u64, encoding: u32, encoded: *const u8, size: u32, how: u32, result: *mut u64) -> i32;
    fn CertFreeCertificateContext(context: u64) -> i32;
    fn CertCloseStore(store: u64, flags: u32) -> i32;
}

const SIZES: u32 = 0;
const LIFESPAN: u32 = 2;
const STREAM_SIZES: u32 = 4;
const KEY_INFO: u32 = 5;
const PACKAGE_INFO: u32 = 10;
const NEGOTIATION_INFO: u32 = 12;
const PROTOCOL: u32 = 35;
const REMOTE_CERTIFICATE: u32 = 0x53;
const LOCAL_CERTIFICATE: u32 = 0x54;
const ISSUERS: u32 = 0x59;
const CONNECTION: u32 = 0x5a;
const CIPHER: u32 = 0x64;

const X25519: u16 = 29;
const NO_CURVE: u32 = 255;

/// `CALG_*` und Länge der Prüfsumme in Bits
fn sum(sum: Sum) -> (&'static str, u32, u32) {
    match sum {
        Sum::Sha1 => ("SHA1", 0x8004, 160),
        Sum::Sha256 => ("SHA256", 0x800c, 256),
        Sum::Sha384 => ("SHA384", 0x800d, 384),
    }
}
fn cipher(client: &Client) -> (&'static str, u32, u32) {
    let suite = client.suite();
    let code = match (suite.cipher, suite.key) {
        (Cipher::ChaCha, _) => return ("CHACHA20_POLY1305", 0, 256),
        (_, 16) => 0x660e,
        _ => 0x6610,
    };
    ("AES", code, suite.key as u32 * 8)
}
fn curve_bits(group: u16) -> u32 {
    match group {
        23 => 256,
        24 => 384,
        _ => NO_CURVE,
    }
}
/// Länge des RSA-Schlüssels im Zertifikat des Servers
fn rsa_bits(client: &Client) -> u32 {
    match client.chain().first().and_then(|one| Certificate::read(one).ok()).and_then(|one| one.key()) {
        Some(Key::Rsa { n, .. }) => n.len() as u32 * 8 - n.first().map_or(0, |top| top.leading_zeros()),
        _ => 0,
    }
}

/// SecPkgContext_ConnectionInfo
unsafe fn connection(client: &Client, target: *mut [u32; 7]) {
    let (version, suite) = (client.details().0, client.suite());
    let protocol = match version {
        V10 => 0x80,
        V11 => 0x200,
        V12 => 0x800,
        _ => 0x2000,
    };
    let (_, code, bits) = cipher(client);
    let (hash, hash_bits) = if suite.cipher == Cipher::Cbc { (sum(suite.mac).1, sum(suite.mac).2) } else { (sum(suite.sum).1, 0) };
    let (exchange, exchange_bits) = match suite.exchange {
        Exchange::Free => (0, curve_bits(client.group())),
        Exchange::Curve => (0xae06, curve_bits(client.group())),
        Exchange::Classic => (0xaa02, client.prime_bits()),
        Exchange::Rsa => (0xa400, rsa_bits(client)),
    };
    target.write([protocol, code, bits, hash, hash_bits, exchange, exchange_bits]);
}
/// SecPkgContext_CipherInfo
#[repr(C)]
struct CipherInfo {
    version: u32,
    protocol: u32,
    suite: u32,
    base: u32,
    name: [u16; 64],
    cipher: [u16; 64],
    bits: u32,
    block: u32,
    hash: [u16; 64],
    hash_bits: u32,
    exchange: [u16; 64],
    least: u32,
    most: u32,
    certificate: [u16; 64],
    key: u32,
}
fn field(text: &str) -> [u16; 64] {
    let mut out = [0; 64];
    out.iter_mut().take(63).zip(text.encode_utf16()).for_each(|(out, unit)| *out = unit);
    out
}
unsafe fn cipher_info(client: &Client, target: *mut CipherInfo) {
    let ((version, name), suite) = (client.details(), client.suite());
    let (cipher, _, bits) = cipher(client);
    let is_cbc = suite.cipher == Cipher::Cbc;
    let (exchange, least, most) = match suite.exchange {
        Exchange::Free => ("", 0, 0),
        Exchange::Curve => ("ECDH", 0, 65536),
        Exchange::Classic => ("DH", 1024, 4096),
        Exchange::Rsa => ("RSA", 512, 16384),
    };
    let key = if matches!(suite.exchange, Exchange::Free | Exchange::Curve) { u32::from(client.group()) } else { 0 };
    let certificate = if version == V13 { "" } else if suite.curve { "ECDSA" } else { "RSA" };
    target.write_unaligned(CipherInfo { version: 1, protocol: version.into(), suite: suite.code.into(), base: suite.code.into(), name: field(name), cipher: field(cipher), bits,
        block: if suite.cipher == Cipher::ChaCha { 0 } else { 16 }, hash: field(if is_cbc { sum(suite.mac).0 } else { "" }), hash_bits: if is_cbc { sum(suite.mac).2 } else { 0 },
        exchange: field(exchange), least, most, certificate: field(certificate), key });
}
/// Das Zertifikat des Servers. In seinem Speicher liegen auch die der Aussteller, die der Server mitgeschickt hat.
unsafe fn certificate(client: &Client) -> Option<u64> {
    const MEMORY: *const u8 = 2 as *const u8;
    const BOTH: u32 = 0x0001_0001;
    const ALWAYS: u32 = 4;
    let store = CertOpenStore(MEMORY, 0, 0, 0, core::ptr::null());
    if store == 0 {
        return None;
    }
    let mut first = None;
    for one in client.chain() {
        let mut context = 0;
        if CertAddEncodedCertificateToStore(store, BOTH, one.as_ptr(), one.len() as u32, ALWAYS, &mut context) != 0 {
            if first.is_none() { first = Some(context) } else { CertFreeCertificateContext(context); }
        } else if first.is_none() {
            break;
        }
    }
    // Das Zertifikat hält seinen Speicher fest.
    CertCloseStore(store, 0);
    first
}

unsafe fn query(letters: Letters, context: *const Handle, what: u32, target: *mut u8) -> u32 {
    let Some(context) = BOOK.find(context) else { return INVALID_HANDLE };
    let context = context.lock();
    let client = &context.client;
    match what {
        PACKAGE_INFO => {
            // Nach dem Handschlag heißt es unter Windows immer gleich.
            let name = package::NAMES[if client.is_open() { 0 } else { context.package }];
            target.cast::<Word>().write_unaligned(package::describe(letters, &[name]) as usize as Word);
            return OK;
        }
        LOCAL_CERTIFICATE => return NO_CREDENTIALS,
        NEGOTIATION_INFO if !client.is_open() => {
            target.cast::<Word>().write_unaligned(package::describe(letters, &[package::NAMES[context.package]]) as usize as Word);
            target.add(size_of::<Word>()).cast::<u32>().write_unaligned(0);
            return OK;
        }
        ISSUERS => {
            target.write_bytes(0, 2 * size_of::<Word>());
            return OK;
        }
        _ if !client.is_open() => return INVALID_HANDLE,
        _ => {}
    }
    let (before, after) = sizes(client);
    let (suite, is_new) = (client.suite(), client.details().0 == V13);
    match what {
        SIZES => {
            let (signature, padding) = if suite.cipher == Cipher::Cbc { (suite.mac.size() as u32, 16) } else { (16, 0) };
            let around = if is_new { 5 + 17 } else { before + after } as u32;
            target.cast::<[u32; 4]>().write_unaligned([16384 - signature - padding, signature, 16, around]);
        }
        LIFESPAN => {
            crate::never(target.add(8).cast());
            target.cast::<[u32; 2]>().write_unaligned([0; 2]);
        }
        STREAM_SIZES => target.cast::<[u32; 5]>().write_unaligned([before as u32, after as u32, 16384, 4, 16]),
        KEY_INFO => {
            let signature = if is_new { ("", 0) } else if suite.curve { ("ECDSA", 0x2203) } else { ("RSA", 0x2400) };
            let (name, code, bits) = cipher(client);
            package::key_info(letters, target, signature, (name, code), bits);
        }
        PROTOCOL => {
            /// SecPkgContext_ApplicationProtocol
            #[repr(C)]
            struct Chosen {
                status: u32,
                kind: u32,
                length: u8,
                name: [u8; 255],
            }
            let mut chosen = Chosen { status: 0, kind: 0, length: 0, name: [0; 255] };
            if let Some(name) = client.protocol() {
                (chosen.status, chosen.kind, chosen.length) = (1, 2, name.len() as u8);
                chosen.name[..name.len()].copy_from_slice(name);
            }
            target.cast::<Chosen>().write_unaligned(chosen);
        }
        REMOTE_CERTIFICATE => match certificate(client) {
            Some(context) => target.cast::<Word>().write_unaligned(context as Word),
            None => return NO_CREDENTIALS,
        },
        CONNECTION => connection(client, target.cast()),
        CIPHER => {
            const _: () = assert!(X25519 == 29);
            cipher_info(client, target.cast());
        }
        _ => return UNSUPPORTED,
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn QueryContextAttributesW(context: *const Handle, what: u32, target: *mut u8) -> u32 {
    query(W, context, what, target)
}
#[bridge::export]
pub unsafe extern "system" fn QueryContextAttributesA(context: *const Handle, what: u32, target: *mut u8) -> u32 {
    query(A, context, what, target)
}
