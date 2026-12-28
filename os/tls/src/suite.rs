// SPDX-License-Identifier: GPL-2.0-or-later
//! Was wir anbieten: dieselben Verfahren wie Windows 11 ab Werk, die besten zuerst, dazu ChaCha20 für Prozessoren ohne AES
use krypto::rsa::Kind;
use zert::{Key, Method};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exchange {
    /// TLS 1.3 regelt den Tausch getrennt.
    Free,
    Curve,
    Classic,
    /// Der Client verschlüsselt das Geheimnis mit dem Schlüssel des Servers. Wird der später bekannt, ist alles Alte lesbar.
    Rsa,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Cipher {
    Gcm,
    ChaCha,
    Cbc,
}
/// Prüfsumme für Schlüssel oder für die Echtheit einzelner Pakete
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Sum {
    Sha1,
    Sha256,
    Sha384,
}
#[derive(Debug)]
pub struct Suite {
    pub code: u16,
    pub name: &'static str,
    pub exchange: Exchange,
    /// Der Server weist sich mit einer Kurve aus, nicht mit RSA.
    pub curve: bool,
    pub cipher: Cipher,
    /// Länge des Schlüssels
    pub key: usize,
    /// Nur bei CBC
    pub mac: Sum,
    pub sum: Sum,
}
const fn suite(code: u16, name: &'static str, exchange: Exchange, curve: bool, cipher: Cipher, key: usize, mac: Sum, sum: Sum) -> Suite {
    Suite { code, name, exchange, curve, cipher, key, mac, sum }
}
use {Cipher::*, Exchange::*, Sum::*};
pub static SUITES: [Suite; 30] = [
    suite(0x1302, "TLS_AES_256_GCM_SHA384", Free, false, Gcm, 32, Sha384, Sha384),
    suite(0x1301, "TLS_AES_128_GCM_SHA256", Free, false, Gcm, 16, Sha256, Sha256),
    suite(0x1303, "TLS_CHACHA20_POLY1305_SHA256", Free, false, ChaCha, 32, Sha256, Sha256),
    suite(0xc02c, "TLS_ECDHE_ECDSA_WITH_AES_256_GCM_SHA384", Curve, true, Gcm, 32, Sha384, Sha384),
    suite(0xc02b, "TLS_ECDHE_ECDSA_WITH_AES_128_GCM_SHA256", Curve, true, Gcm, 16, Sha256, Sha256),
    suite(0xc030, "TLS_ECDHE_RSA_WITH_AES_256_GCM_SHA384", Curve, false, Gcm, 32, Sha384, Sha384),
    suite(0xc02f, "TLS_ECDHE_RSA_WITH_AES_128_GCM_SHA256", Curve, false, Gcm, 16, Sha256, Sha256),
    suite(0xcca9, "TLS_ECDHE_ECDSA_WITH_CHACHA20_POLY1305_SHA256", Curve, true, ChaCha, 32, Sha256, Sha256),
    suite(0xcca8, "TLS_ECDHE_RSA_WITH_CHACHA20_POLY1305_SHA256", Curve, false, ChaCha, 32, Sha256, Sha256),
    suite(0x009f, "TLS_DHE_RSA_WITH_AES_256_GCM_SHA384", Classic, false, Gcm, 32, Sha384, Sha384),
    suite(0x009e, "TLS_DHE_RSA_WITH_AES_128_GCM_SHA256", Classic, false, Gcm, 16, Sha256, Sha256),
    suite(0xc024, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA384", Curve, true, Cbc, 32, Sha384, Sha384),
    suite(0xc023, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA256", Curve, true, Cbc, 16, Sha256, Sha256),
    suite(0xc028, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA384", Curve, false, Cbc, 32, Sha384, Sha384),
    suite(0xc027, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA256", Curve, false, Cbc, 16, Sha256, Sha256),
    suite(0xc00a, "TLS_ECDHE_ECDSA_WITH_AES_256_CBC_SHA", Curve, true, Cbc, 32, Sha1, Sha256),
    suite(0xc009, "TLS_ECDHE_ECDSA_WITH_AES_128_CBC_SHA", Curve, true, Cbc, 16, Sha1, Sha256),
    suite(0xc014, "TLS_ECDHE_RSA_WITH_AES_256_CBC_SHA", Curve, false, Cbc, 32, Sha1, Sha256),
    suite(0xc013, "TLS_ECDHE_RSA_WITH_AES_128_CBC_SHA", Curve, false, Cbc, 16, Sha1, Sha256),
    suite(0x006b, "TLS_DHE_RSA_WITH_AES_256_CBC_SHA256", Classic, false, Cbc, 32, Sha256, Sha256),
    suite(0x0067, "TLS_DHE_RSA_WITH_AES_128_CBC_SHA256", Classic, false, Cbc, 16, Sha256, Sha256),
    suite(0x0039, "TLS_DHE_RSA_WITH_AES_256_CBC_SHA", Classic, false, Cbc, 32, Sha1, Sha256),
    suite(0x0033, "TLS_DHE_RSA_WITH_AES_128_CBC_SHA", Classic, false, Cbc, 16, Sha1, Sha256),
    suite(0x009d, "TLS_RSA_WITH_AES_256_GCM_SHA384", Rsa, false, Gcm, 32, Sha384, Sha384),
    suite(0x009c, "TLS_RSA_WITH_AES_128_GCM_SHA256", Rsa, false, Gcm, 16, Sha256, Sha256),
    suite(0x003d, "TLS_RSA_WITH_AES_256_CBC_SHA256", Rsa, false, Cbc, 32, Sha256, Sha256),
    suite(0x003c, "TLS_RSA_WITH_AES_128_CBC_SHA256", Rsa, false, Cbc, 16, Sha256, Sha256),
    suite(0x0035, "TLS_RSA_WITH_AES_256_CBC_SHA", Rsa, false, Cbc, 32, Sha1, Sha256),
    suite(0x002f, "TLS_RSA_WITH_AES_128_CBC_SHA", Rsa, false, Cbc, 16, Sha1, Sha256),
    // Kein Verfahren, sondern ein Zeichen: Wir handeln eine Verbindung nie neu aus (RFC 5746).
    suite(0x00ff, "TLS_EMPTY_RENEGOTIATION_INFO_SCSV", Free, false, Gcm, 0, Sha256, Sha256),
];
impl Suite {
    pub fn find(code: u16) -> Option<&'static Suite> {
        SUITES.iter().find(|suite| suite.code == code && suite.key > 0)
    }
    /// Gibt es dieses Verfahren in dieser Fassung?
    pub fn suits(&self, version: u16) -> bool {
        match version {
            super::V13 => self.exchange == Free,
            super::V12 => self.exchange != Free,
            // Davor gab es weder GCM noch SHA-2.
            _ => self.exchange != Free && self.cipher == Cbc && self.mac == Sha1,
        }
    }
}

/// Unterschriften im Handschlag, die liebsten zuerst. SHA-1 steht am Ende und gilt nur bis TLS 1.2.
pub const SCHEMES: [u16; 12] = [0x0403, 0x0503, 0x0807, 0x0804, 0x0805, 0x0806, 0x0401, 0x0501, 0x0601, 0x0603, 0x0203, 0x0201];
/// Welches Verfahren das ist, wenn es zu Fassung und Schlüssel passt
pub fn scheme(code: u16, version: u16, key: &Key) -> Option<Method> {
    let method = match code {
        0x0403 => Method::Ecdsa(Kind::Sha256),
        0x0503 => Method::Ecdsa(Kind::Sha384),
        0x0603 => Method::Ecdsa(Kind::Sha512),
        0x0203 => Method::Ecdsa(Kind::Sha1),
        0x0804 => Method::Pss(Kind::Sha256),
        0x0805 => Method::Pss(Kind::Sha384),
        0x0806 => Method::Pss(Kind::Sha512),
        0x0807 => Method::Ed25519,
        0x0401 => Method::Rsa(Kind::Sha256),
        0x0501 => Method::Rsa(Kind::Sha384),
        0x0601 => Method::Rsa(Kind::Sha512),
        0x0201 => Method::Rsa(Kind::Sha1),
        _ => return None,
    };
    // Ab TLS 1.3 gehört zu jeder Kurve genau eine Prüfsumme, und RSA geht nur noch mit PSS.
    let fits = version < super::V13 || match code {
        0x0403 => matches!(key, Key::P256(_)),
        0x0503 => matches!(key, Key::P384(_)),
        0x0804..=0x0807 => true,
        _ => false,
    };
    fits.then_some(method)
}
