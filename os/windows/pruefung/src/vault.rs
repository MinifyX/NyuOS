// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel über `ncrypt`. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben. Was mit Zufall entsteht, steht hier nur
//! als Länge oder als „passt“ oder „passt nicht“. Gespeichert wird hier nichts, das prüft `kept_keys`, und das nur in NyuOS.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "ncrypt", kind = "raw-dylib")]
extern "system" {
    pub fn NCryptOpenStorageProvider(provider: *mut u64, name: *const u16, flags: u32) -> u32;
    pub fn NCryptIsAlgSupported(provider: u64, name: *const u16, flags: u32) -> u32;
    pub fn NCryptEnumAlgorithms(provider: u64, operations: u32, count: *mut u32, list: *mut *mut Listed, flags: u32) -> u32;
    pub fn NCryptFreeBuffer(block: *mut u8) -> u32;
    pub fn NCryptOpenKey(provider: u64, key: *mut u64, name: *const u16, spec: u32, flags: u32) -> u32;
    pub fn NCryptCreatePersistedKey(provider: u64, key: *mut u64, algorithm: *const u16, name: *const u16, spec: u32, flags: u32) -> u32;
    pub fn NCryptFinalizeKey(key: u64, flags: u32) -> u32;
    pub fn NCryptDeleteKey(key: u64, flags: u32) -> u32;
    pub fn NCryptFreeObject(object: u64) -> u32;
    pub fn NCryptIsKeyHandle(key: u64) -> i32;
    pub fn NCryptGetProperty(object: u64, name: *const u16, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn NCryptSetProperty(object: u64, name: *const u16, value: *const u8, length: u32, flags: u32) -> u32;
    pub fn NCryptImportKey(provider: u64, wrapping: u64, kind: *const u16, parameters: *const Buffers, key: *mut u64, data: *const u8, length: u32, flags: u32) -> u32;
    pub fn NCryptExportKey(key: u64, wrapping: u64, kind: *const u16, parameters: *const Buffers, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn NCryptEncrypt(key: u64, input: *const u8, length: u32, info: *const u8, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn NCryptDecrypt(key: u64, input: *const u8, length: u32, info: *const u8, output: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn NCryptSignHash(key: u64, info: *const u8, hash: *const u8, hash_length: u32, target: *mut u8, room: u32, needed: *mut u32, flags: u32) -> u32;
    pub fn NCryptVerifySignature(key: u64, info: *const u8, hash: *const u8, hash_length: u32, signature: *const u8, length: u32, flags: u32) -> u32;
    pub fn NCryptSecretAgreement(own: u64, theirs: u64, secret: *mut u64, flags: u32) -> u32;
    pub fn NCryptDeriveKey(secret: u64, way: *const u16, parameters: *const Buffers, target: *mut u8, room: u32, done: *mut u32, flags: u32) -> u32;
}
/// NCryptAlgorithmName
#[repr(C)]
pub struct Listed {
    pub name: *const u16,
    pub class: u32,
    pub operations: u32,
    pub flags: u32,
}
/// NCryptBuffer und NCryptBufferDesc
#[repr(C)]
pub struct Buffer {
    pub length: u32,
    pub kind: u32,
    pub data: *const u8,
}
#[repr(C)]
pub struct Buffers {
    pub version: u32,
    pub count: u32,
    pub list: *const Buffer,
}
#[repr(C)]
struct Padding {
    hash: *const u16,
    salt: u32,
}
#[repr(C)]
struct Sealing {
    hash: *const u16,
    label: *const u8,
    length: u32,
}

pub unsafe fn text(from: *const u16) -> String {
    let length = (0..).take_while(|&at| *from.add(at) != 0).count();
    String::from_utf16_lossy(core::slice::from_raw_parts(from, length))
}
fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
pub unsafe fn property(object: u64, name: &str) -> Result<Vec<u8>, u32> {
    let (mut found, mut count) = (vec![0u8; 600], 0);
    match NCryptGetProperty(object, wide(name).as_ptr(), found.as_mut_ptr(), 600, &mut count, 0) {
        0 => {
            found.truncate(count as usize);
            Ok(found)
        }
        error => Err(error),
    }
}
/// Zahlen als Bytes, Text als Text. Was jedes Mal anders ist, nur mit der Länge
pub unsafe fn shown(object: u64, name: &str) -> String {
    match property(object, name) {
        Err(error) => format!("{error:x}"),
        Ok(value) if ["Unique Name", "Modified", "Provider Handle"].contains(&name) => format!("{} Bytes", value.len()),
        Ok(value) if name.contains("Name") || name.contains("Group") => {
            let units: Vec<u16> = value.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
            format!("„{}“", String::from_utf16_lossy(&units).replace('\0', "|"))
        }
        Ok(value) => hex(&value),
    }
}
pub unsafe fn set(object: u64, name: &str, value: u32) -> u32 {
    NCryptSetProperty(object, wide(name).as_ptr(), (&raw const value).cast(), 4, 0)
}
unsafe fn made(provider: u64, algorithm: &str) -> (u32, u64) {
    let mut key = 0;
    let status = NCryptCreatePersistedKey(provider, &mut key, wide(algorithm).as_ptr(), null(), 0, 0);
    (status, key)
}
pub unsafe fn export(key: u64, kind: &str) -> Result<Vec<u8>, u32> {
    let mut needed = 0;
    let status = NCryptExportKey(key, 0, wide(kind).as_ptr(), null(), null_mut(), 0, &mut needed, 0);
    if status != 0 {
        return Err(status);
    }
    let mut blob = vec![0u8; needed as usize];
    match NCryptExportKey(key, 0, wide(kind).as_ptr(), null(), blob.as_mut_ptr(), needed, &mut needed, 0) {
        0 => {
            blob.truncate(needed as usize);
            Ok(blob)
        }
        error => Err(error),
    }
}
pub unsafe fn import(provider: u64, kind: &str, blob: &[u8], flags: u32) -> (u32, u64) {
    let mut key = 0;
    let status = NCryptImportKey(provider, 0, wide(kind).as_ptr(), null(), &mut key, blob.as_ptr(), blob.len() as u32, flags);
    (status, key)
}
fn size(result: &Result<Vec<u8>, u32>) -> String {
    match result {
        Ok(blob) => format!("{} Bytes {}", blob.len(), hex(&blob[..blob.len().min(8)])),
        Err(error) => format!("{error:x}"),
    }
}

const OF_KEYS: [&str; 24] = ["Name", "Unique Name", "Algorithm Name", "Algorithm Group", "Length", "Lengths", "Block Length", "Export Policy", "Key Usage", "Key Type", "Impl Type", "Modified",
    "Provider Handle", "SignatureLength", "PublicKeyLength", "ECCCurveName", "ECCParameters", "Chaining Mode", "UI Policy", "Security Descr Support", "Use Context", "Use Count", "Version", "quatsch"];
const PUBLIC: [&str; 4] = ["RSAPUBLICBLOB", "ECCPUBLICBLOB", "PUBLICBLOB", "quatsch"];
const SECRET: [&str; 7] = ["RSAPRIVATEBLOB", "RSAFULLPRIVATEBLOB", "ECCPRIVATEBLOB", "PRIVATEBLOB", "PKCS8_PRIVATEKEY", "OpaqueTransport", "KeyDataBlob"];

unsafe fn providers(out: &mut String) -> u64 {
    let mut provider = 0;
    for (name, flags) in [(None, 0), (Some("Microsoft Software Key Storage Provider"), 0), (Some("microsoft software key storage provider"), 0), (Some("quatsch"), 0), (Some(""), 0), (None, 0x40), (None, 0x1000),
        (None, 2)] {
        let mut handle = 0;
        let name = name.map(wide);
        let status = NCryptOpenStorageProvider(&mut handle, name.as_ref().map_or(null(), |name| name.as_ptr()), flags);
        *out += &format!("Anbieter {flags:x}: {status:x} {} Schlüssel {}", handle != 0, NCryptIsKeyHandle(handle));
        *out += &format!(" zu {:x}\n", if handle == 0 { 1 } else { NCryptFreeObject(handle) });
    }
    *out += &format!("Ohne Ziel {:x}\n", NCryptOpenStorageProvider(null_mut(), null(), 0));
    NCryptOpenStorageProvider(&mut provider, null(), 0);
    for name in ["Name", "Impl Type", "Version", "Max Name Length", "Security Descr Support", "Use Context", "HWND Handle", "Length", "Algorithm Name", "Provider Handle", "quatsch"] {
        *out += &format!("  {name}: {}\n", shown(provider, name));
    }
    *out += &format!("  setzen {:x} {:x} {:x}\n", set(provider, "Length", 1), set(provider, "HWND Handle", 0), set(provider, "quatsch", 1));
    for name in ["RSA", "rsa", "RSA_SIGN", "DSA", "DH", "ECDSA", "ECDSA_P256", "ECDSA_P384", "ECDSA_P521", "ECDH", "ECDH_P256", "ECDH_P384", "ECDH_P521", "AES", "3DES", "SHA256", "RNG", "quatsch"] {
        *out += &format!("  kann {name}: {:x}\n", NCryptIsAlgSupported(provider, wide(name).as_ptr(), 0));
    }
    *out += &format!("  kann nichts {:x} Schalter {:x} {:x}\n", NCryptIsAlgSupported(provider, null(), 0), NCryptIsAlgSupported(provider, wide("RSA").as_ptr(), 0x40), NCryptIsAlgSupported(provider, wide("RSA").as_ptr(), 2));
    for operations in [0, 1, 2, 4, 8, 16, 32] {
        let (mut count, mut list) = (0, null_mut());
        let status = NCryptEnumAlgorithms(provider, operations, &mut count, &mut list, 0);
        *out += &format!("  Liste {operations}: {status:x} {count}");
        for at in 0..if status == 0 { count as usize } else { 0 } {
            let one = &*list.add(at);
            // Neuere Verfahren gibt es erst mit Windows 11 25H2.
            *out += &format!(" {} {:x} {:x} {:x}", text(one.name), one.class, one.operations, one.flags);
        }
        if status == 0 {
            NCryptFreeBuffer(list.cast());
        }
        *out += "\n";
    }
    provider
}
unsafe fn handles(out: &mut String, provider: u64) {
    let (mut key, mut count, mut found) = (77, 0, [0u8; 16]);
    let name = wide("Name");
    *out += &format!("Kein Handle: {:x} {:x} {:x} {}", NCryptFreeObject(0), NCryptGetProperty(0, name.as_ptr(), found.as_mut_ptr(), 16, &mut count, 0), NCryptFinalizeKey(0, 0), NCryptIsKeyHandle(0));
    *out += &format!(" Anbieter als Schlüssel {:x} {}", NCryptFinalizeKey(provider, 0), size(&export(provider, "RSAPUBLICBLOB")));
    *out += &format!(" klein {:x} {count}", NCryptGetProperty(provider, name.as_ptr(), found.as_mut_ptr(), 16, &mut count, 0));
    *out += &format!(" nur Länge {:x} {count}", NCryptGetProperty(provider, name.as_ptr(), null_mut(), 0, &mut count, 0));
    *out += &format!(" ohne Länge {:x}\n", NCryptGetProperty(provider, name.as_ptr(), found.as_mut_ptr(), 16, null_mut(), 0));
    let gone = wide("NyuOS Prüfung, gibt es nicht");
    *out += &format!("Öffnen: {:x} {key}", NCryptOpenKey(provider, &mut key, gone.as_ptr(), 0, 0));
    *out += &format!(" ohne Namen {:x} Rechner {:x} leise {:x}", NCryptOpenKey(provider, &mut key, null(), 0, 0), NCryptOpenKey(provider, &mut key, gone.as_ptr(), 0, 0x20), NCryptOpenKey(provider, &mut key, gone.as_ptr(), 0, 0x40));
    *out += &format!(" leer {:x} Schalter {:x} Art {:x}", NCryptOpenKey(provider, &mut key, [0].as_ptr(), 0, 0), NCryptOpenKey(provider, &mut key, gone.as_ptr(), 0, 2), NCryptOpenKey(provider, &mut key, gone.as_ptr(), 1, 0));
    *out += &format!(" ohne Ziel {:x}\n", NCryptOpenKey(provider, null_mut(), gone.as_ptr(), 0, 0));
}
/// Ein flüchtiger Schlüssel, vom Anlegen bis zum Ende
unsafe fn life(out: &mut String, provider: u64, algorithm: &str, lengths: &[u32]) {
    let (status, key) = made(provider, algorithm);
    *out += &format!("{algorithm}: {status:x}\n");
    if status != 0 {
        return;
    }
    let all = |out: &mut String| {
        for name in OF_KEYS {
            *out += &format!("  {name}: {}\n", shown(key, name));
        }
    };
    *out += &format!("  vorher {} {} Schalter {:x}\n", size(&export(key, "PUBLICBLOB")), NCryptIsKeyHandle(key), NCryptFinalizeKey(key, 2));
    all(out);
    for length in lengths {
        *out += &format!("  Länge {length}: {:x} {}\n", set(key, "Length", *length), shown(key, "Length"));
    }
    for (name, value) in [("Export Policy", 0x100), ("Export Policy", 3), ("Key Usage", 0xff_ffff), ("Impl Type", 1), ("Algorithm Name", 1), ("quatsch", 1)] {
        *out += &format!("  setzen {name} {value:x}: {:x}\n", set(key, name, value));
    }
    *out += &format!("  fertig {:x} noch einmal {:x}\n", NCryptFinalizeKey(key, 0), NCryptFinalizeKey(key, 0));
    all(out);
    *out += &format!("  danach Länge {:x} {} Ausfuhr {:x} Nutzung {:x}\n", set(key, "Length", lengths[0]), shown(key, "Length"), set(key, "Export Policy", 0), set(key, "Key Usage", 1));
    for kind in PUBLIC.iter().chain(&SECRET) {
        *out += &format!("  {kind}: {}\n", size(&export(key, kind)));
    }
    *out += &format!("  löschen {:x}\n", NCryptDeleteKey(key, 0));
}
unsafe fn rsa(out: &mut String, provider: u64) {
    let (_, key) = made(provider, "RSA");
    *out += &format!("RSA {:x} {:x} {:x}", set(key, "Length", 1024), set(key, "Export Policy", 3), NCryptFinalizeKey(key, 0));
    let (public, secret) = (export(key, "RSAPUBLICBLOB").unwrap(), export(key, "RSAFULLPRIVATEBLOB").unwrap());
    let ((first, open), (second, hidden)) = (import(provider, "RSAPUBLICBLOB", &public, 0), import(provider, "RSAFULLPRIVATEBLOB", &secret, 0));
    *out += &format!(" einlesen {first:x} {second:x} kaputt {:x} {:x} {:x}\n", import(provider, "RSAPUBLICBLOB", &public[..20], 0).0, import(provider, "quatsch", &public, 0).0, import(provider, "ECCPUBLICBLOB", &public, 0).0);
    for (name, key) in [("öffentlich", open), ("geheim", hidden)] {
        *out += &format!("  {name}:");
        for what in ["Name", "Algorithm Name", "Length", "Export Policy", "Key Usage", "Key Type", "SignatureLength", "Block Length"] {
            *out += &format!(" {}", shown(key, what));
        }
        *out += &format!(" {} {} fertig {:x}\n", size(&export(key, "RSAPUBLICBLOB")), size(&export(key, "RSAFULLPRIVATEBLOB")), NCryptFinalizeKey(key, 0));
    }
    // Erst einlesen, dann die Ausfuhr erlauben
    let (status, late) = import(provider, "RSAFULLPRIVATEBLOB", &secret, 0x400);
    *out += &format!("  offen eingelesen {status:x} {:x} {:x} {}\n", set(late, "Export Policy", 2), NCryptFinalizeKey(late, 0), size(&export(late, "RSAFULLPRIVATEBLOB")));
    let (hash, sha) = ([7u8; 32], wide("SHA256"));
    for (name, salt, flags) in [("PKCS1", 0, 2), ("PSS", 32, 8), ("PSS leise", 20, 0x48), ("ohne", 0, 0)] {
        let padding = Padding { hash: sha.as_ptr(), salt };
        let info = &raw const padding as *const u8;
        let (mut signature, mut count) = (vec![0u8; 256], 0);
        let status = NCryptSignHash(hidden, info, hash.as_ptr(), 32, null_mut(), 0, &mut count, flags);
        *out += &format!("  Unterschrift {name}: {status:x} {count}");
        let status = NCryptSignHash(hidden, info, hash.as_ptr(), 32, signature.as_mut_ptr(), 256, &mut count, flags);
        *out += &format!(" {status:x} {count}");
        let fits = |key, hash: &[u8], length| NCryptVerifySignature(key, info, hash.as_ptr(), hash.len() as u32, signature.as_ptr(), length, flags);
        *out += &format!(" prüfen {:x} {:x} anders {:x} kurz {:x}", fits(open, &hash, count), fits(hidden, &hash, count), fits(open, &[8; 32], count), fits(open, &hash, 100));
        let (mut small, mut count) = ([0u8; 10], 0);
        *out += &format!(" klein {:x} {count}", NCryptSignHash(hidden, info, hash.as_ptr(), 32, small.as_mut_ptr(), 10, &mut count, flags));
        *out += &format!(" ohne Geheimnis {:x}\n", NCryptSignHash(open, info, hash.as_ptr(), 32, small.as_mut_ptr(), 10, &mut count, flags));
    }
    let sealing = Sealing { hash: sha.as_ptr(), label: null(), length: 0 };
    let (mut signature, mut count) = ([0u8; 256], 0);
    *out += &format!("  Unterschrift falsch: {:x}\n", NCryptSignHash(hidden, (&raw const sealing).cast(), hash.as_ptr(), 32, signature.as_mut_ptr(), 256, &mut count, 4));
    for (name, info, flags) in [("PKCS1", null(), 2), ("OAEP", &raw const sealing as *const u8, 4), ("ohne", null(), 1), ("nichts", null(), 0)] {
        let (mut sealed, mut plain, mut count) = ([0u8; 256], [0u8; 256], 0);
        *out += &format!("  verschlüsseln {name}: {:x} {count}", NCryptEncrypt(open, b"geheim".as_ptr(), 6, info, null_mut(), 0, &mut count, flags));
        *out += &format!(" {:x} {count}", NCryptEncrypt(open, b"geheim".as_ptr(), 6, info, sealed.as_mut_ptr(), 256, &mut count, flags));
        *out += &format!(" zurück {:x}", NCryptDecrypt(hidden, sealed.as_ptr(), 128, info, null_mut(), 0, &mut count, flags));
        let status = NCryptDecrypt(hidden, sealed.as_ptr(), 128, info, plain.as_mut_ptr(), 256, &mut count, flags);
        *out += &format!(" {status:x} {} klein {:x}", plain[..6] == *b"geheim", NCryptDecrypt(hidden, sealed.as_ptr(), 128, info, plain.as_mut_ptr(), 2, &mut count, flags));
        sealed[5] ^= 1;
        *out += &format!(" kaputt {:x} ohne Geheimnis {:x}\n", NCryptDecrypt(hidden, sealed.as_ptr(), 128, info, plain.as_mut_ptr(), 256, &mut count, flags),
            NCryptDecrypt(open, sealed.as_ptr(), 128, info, plain.as_mut_ptr(), 256, &mut count, flags));
    }
    // Nur zum Unterschreiben
    let (_, narrow) = made(provider, "RSA");
    let (mut count, mut sealed) = (0, [0u8; 256]);
    *out += &format!("  nur Unterschrift {:x} {:x} {:x}", set(narrow, "Length", 1024), set(narrow, "Key Usage", 2), NCryptFinalizeKey(narrow, 0));
    let padding = Padding { hash: sha.as_ptr(), salt: 0 };
    let status = NCryptSignHash(narrow, (&raw const padding).cast(), hash.as_ptr(), 32, sealed.as_mut_ptr(), 256, &mut count, 2);
    *out += &format!(" {status:x} entschlüsseln {:x} ausgeben {}\n", NCryptDecrypt(narrow, sealed.as_ptr(), 128, null(), sealed.as_mut_ptr(), 256, &mut count, 1), size(&export(narrow, "RSAPRIVATEBLOB")));
    for key in [key, open, hidden, late, narrow] {
        *out += &format!(" {:x}", NCryptFreeObject(key));
    }
    *out += "\n";
}
unsafe fn curves(out: &mut String, provider: u64) {
    let (_, key) = made(provider, "ECDSA_P256");
    *out += &format!("ECDSA {:x} {:x}", set(key, "Export Policy", 2), NCryptFinalizeKey(key, 0));
    let (public, secret) = (export(key, "ECCPUBLICBLOB").unwrap(), export(key, "ECCPRIVATEBLOB").unwrap());
    let ((first, open), (second, hidden)) = (import(provider, "ECCPUBLICBLOB", &public, 0), import(provider, "ECCPRIVATEBLOB", &secret, 0));
    let mut wrong = public.clone();
    wrong[20] ^= 1;
    *out += &format!(" einlesen {first:x} {second:x} kaputt {:x} kurz {:x}\n", import(provider, "ECCPUBLICBLOB", &wrong, 0).0, import(provider, "ECCPUBLICBLOB", &public[..40], 0).0);
    let (hash, mut signature, mut count) = ([7u8; 32], [0u8; 128], 0);
    *out += &format!("  Unterschrift {:x} {count}", NCryptSignHash(hidden, null(), hash.as_ptr(), 32, null_mut(), 0, &mut count, 0));
    *out += &format!(" {:x} {count}", NCryptSignHash(hidden, null(), hash.as_ptr(), 32, signature.as_mut_ptr(), 128, &mut count, 0));
    *out += &format!(" prüfen {:x} {:x}", NCryptVerifySignature(open, null(), hash.as_ptr(), 32, signature.as_ptr(), count, 0), NCryptVerifySignature(open, null(), hash.as_ptr(), 31, signature.as_ptr(), count, 0));
    *out += &format!(" mit Auffüllen {:x} ohne Geheimnis {:x}\n", NCryptSignHash(hidden, null(), hash.as_ptr(), 32, signature.as_mut_ptr(), 128, &mut count, 2), NCryptSignHash(open, null(), hash.as_ptr(), 32, signature.as_mut_ptr(), 128, &mut count, 0));
    let sides: Vec<(u64, u64)> = (0..2).map(|_| {
        let (_, own) = made(provider, "ECDH_P256");
        NCryptFinalizeKey(own, 0);
        (own, import(provider, "ECCPUBLICBLOB", &export(own, "ECCPUBLICBLOB").unwrap(), 0).1)
    }).collect();
    let (mut one, mut two, mut none) = (0, 0, 0);
    *out += &format!("  Geheimnis {:x} {:x} falsch {:x} Schlüssel {}", NCryptSecretAgreement(sides[0].0, sides[1].1, &mut one, 0), NCryptSecretAgreement(sides[1].0, sides[0].1, &mut two, 0),
        NCryptSecretAgreement(hidden, sides[0].1, &mut none, 0), NCryptIsKeyHandle(one));
    let sha = wide("SHA256");
    let list = [Buffer { length: 2 * sha.len() as u32, kind: 0, data: sha.as_ptr().cast() }];
    let parameters = Buffers { version: 0, count: 1, list: list.as_ptr() };
    for (way, parameters) in [("HASH", null()), ("HASH", &raw const parameters), ("TRUNCATE", null()), ("quatsch", null())] {
        let (mut left, mut right) = ([0u8; 64], [1u8; 64]);
        let status = NCryptDeriveKey(one, wide(way).as_ptr(), parameters, left.as_mut_ptr(), 64, &mut count, 0);
        NCryptDeriveKey(two, wide(way).as_ptr(), parameters, right.as_mut_ptr(), 64, &mut count, 0);
        *out += &format!(" {way} {status:x} {} {}", if status == 0 { count } else { 0 }, status == 0 && left[..count as usize] == right[..count as usize]);
    }
    *out += &format!(" zu {:x} {:x}\n", NCryptFreeObject(one), NCryptFreeObject(two));
}
/// Zwei Schlüssel, die nur für diese Prüfung gemacht sind
const RSA: &str = "525341320002000003000000400000002000000020000000010001ba62548bee5035f16a4393d4d89944c67f710c9876da12746f306a20e94a44a7aa0cf65fb86be46895718439252a6937a2568a1ce40c980d9542c4b5ea39b001ecd419f05005e0104c10f34ab195f6a8fbe878a13d64bf113b6c99e71e85b51dc978d9027c845b79f1e5cab26bf5edef54fd8682af502d5f1f030d40d2762535";
pub const CURVE: &str = "45435332200000000f206b3cab47b12bf193616162472b40a999cf12a3803fc091aa94b61bd91130f8d5291efeeb7e54bceb851e4d70cef1c0ee29cf9c1d7dd5ed74983134863229158889f6071c4b88c3789156712effe78470ea408ae3316ebed0cba8255e049c";

pub fn unhex(text: &str) -> Vec<u8> {
    (0..text.len() / 2).map(|at| u8::from_str_radix(&text[2 * at..2 * at + 2], 16).unwrap()).collect()
}
/// Was aus festen Schlüsseln wird, steht hier ganz da.
unsafe fn formats(out: &mut String, provider: u64) {
    const ON_CURVE: [&str; 3] = ["ECCPUBLICBLOB", "ECCPRIVATEBLOB", "PRIVATEBLOB"];
    for (kind, blob, kinds) in [("RSAPRIVATEBLOB", unhex(RSA), ["RSAPUBLICBLOB", "RSAPRIVATEBLOB", "RSAFULLPRIVATEBLOB"]), ("ECCPRIVATEBLOB", unhex(CURVE), ON_CURVE),
        ("ECCPRIVATEBLOB", unhex(&CURVE.replacen("45435332", "45434b32", 1)), ON_CURVE)] {
        let (status, key) = import(provider, kind, &blob, 0x400);
        *out += &format!("Fest {kind}: {status:x} {:x} {:x} {} {}\n", set(key, "Export Policy", 3), NCryptFinalizeKey(key, 0), shown(key, "Algorithm Name"), shown(key, "Algorithm Group"));
        let show = |out: &mut String, key, kind: &str| *out += &format!("  {kind}: {}\n", export(key, kind).map_or_else(|error| format!("{error:x}"), |blob| hex(&blob)));
        for kind in kinds {
            show(out, key, kind);
        }
        show(out, key, "PKCS8_PRIVATEKEY");
        if let Ok(whole) = export(key, "PKCS8_PRIVATEKEY") {
            let (status, again) = import(provider, "PKCS8_PRIVATEKEY", &whole, 0x400);
            *out += &format!("  zurück {status:x} {:x} {:x} {} {}\n", set(again, "Export Policy", 3), NCryptFinalizeKey(again, 0), shown(again, "Algorithm Name"), shown(again, "Length"));
            show(out, again, kinds[1]);
            NCryptFreeObject(again);
            *out += &format!("  gekürzt {:x} mit Rest {:x}", import(provider, "PKCS8_PRIVATEKEY", &whole[..40], 0).0, import(provider, "PKCS8_PRIVATEKEY", &[&whole[..], &[0; 5]].concat(), 0).0);
            *out += &format!(" als anderes {:x} ohne Fertigmachen {:x}\n", import(provider, kind, &whole, 0).0, import(provider, "PKCS8_PRIVATEKEY", &whole, 2).0);
        }
        NCryptFreeObject(key);
        // Nur verschlossen ausführbar heißt: offen nicht.
        let (_, key) = import(provider, kind, &blob, 0x400);
        set(key, "Export Policy", 1);
        *out += &format!("  nur verschlossen {:x} {} {}\n", NCryptFinalizeKey(key, 0), size(&export(key, kind)), size(&export(key, "PKCS8_PRIVATEKEY")));
        NCryptFreeObject(key);
    }
}
/// Geheime Schlüssel für P-256, wie andere Programme sie schreiben: ohne Zweck, ohne die Kurve ein zweites Mal, ohne den Punkt
unsafe fn foreign_formats(out: &mut String, provider: u64) {
    let blob = unhex(CURVE);
    let (point, secret) = (&blob[8..72], &blob[72..]);
    let wrap = |tag: u8, parts: &[&[u8]]| {
        let inner = parts.concat();
        let length = inner.len() as u8;
        [if length < 128 { vec![tag, length] } else { vec![tag, 0x81, length] }, inner].concat()
    };
    let (public, curve) = ([6, 7, 0x2a, 0x86, 0x48, 0xce, 0x3d, 2, 1], [6, 8, 0x2a, 0x86, 0x48, 0xce, 0x3d, 3, 1, 7]);
    let whole = |again: bool, with_point: bool, usage: Option<u8>| {
        let mut key = vec![wrap(2, &[&[1]]), wrap(4, &[secret])];
        if again {
            key.push(wrap(0xa0, &[&curve]));
        }
        if with_point {
            key.push(wrap(0xa1, &[&wrap(3, &[&[0, 4], point])]));
        }
        let key = wrap(4, &[&wrap(0x30, &[&key.concat()])]);
        let purpose = usage.map(|usage| wrap(0xa0, &[&wrap(0x30, &[&[6, 3, 0x55, 0x1d, 0x0f], &wrap(0x31, &[&[3, 2, 0, usage]])])]));
        wrap(0x30, &[&[2, 1, 0], &wrap(0x30, &[&public, &curve]), &key, &purpose.unwrap_or_default()])
    };
    for (again, with_point, usage) in [(true, true, Some(0x80)), (true, true, None), (false, true, None), (false, false, None), (true, false, Some(0x80)), (false, true, Some(0x80)), (false, true, Some(8)), (false, true, Some(0x88)), (false, true, Some(0x20))] {
        let (status, key) = import(provider, "PKCS8_PRIVATEKEY", &whole(again, with_point, usage), 0x400);
        *out += &format!("Von anderen {again} {with_point} {usage:x?}: {status:x} {:x} {:x} {}", set(key, "Export Policy", 2), NCryptFinalizeKey(key, 0), shown(key, "Algorithm Name"));
        *out += &format!(" {} {}\n", size(&export(key, "ECCPRIVATEBLOB")), export(key, "ECCPRIVATEBLOB").is_ok_and(|found| found[8..] == blob[8..]));
        if status == 0 {
            NCryptFreeObject(key);
        }
    }
}
/// Die Kurve erst später nennen
unsafe fn curve_names(out: &mut String, provider: u64) {
    for (algorithm, curve) in [("ECDSA", "nistP256"), ("ECDH", "nistP384"), ("ECDH", "curve25519"), ("ECDSA", "curve25519"), ("ECDSA", "quatsch"), ("ECDSA_P256", "nistP256"), ("RSA", "nistP256")] {
        let (_, key) = made(provider, algorithm);
        let name = wide(curve);
        let status = NCryptSetProperty(key, wide("ECCCurveName").as_ptr(), name.as_ptr().cast(), 2 * name.len() as u32, 0);
        *out += &format!("Kurve {algorithm} {curve}: {status:x} fertig {:x}", NCryptFinalizeKey(key, 0));
        for name in ["Algorithm Name", "Algorithm Group", "Length", "Lengths", "ECCCurveName", "SignatureLength", "PublicKeyLength", "ECCParameters"] {
            *out += &format!(" {}", shown(key, name));
        }
        *out += &format!(" {} {}\n", size(&export(key, "ECCPUBLICBLOB")), size(&export(key, "PUBLICBLOB")));
        if curve == "curve25519" {
            // Hinter den festen Zahlen der Kurve steht der Punkt, der ist jedes Mal anders.
            *out += &format!("  {}\n", export(key, "PUBLICBLOB").map_or_else(|error| format!("{error:x}"), |blob| hex(&blob[..blob.len() - 64])));
        }
        NCryptFreeObject(key);
    }
}
/// NCRYPT_CIPHER_PADDING_INFO
#[repr(C)]
struct Chain {
    size: u32,
    flags: u32,
    iv: *mut u8,
    iv_length: u32,
    other: *mut u8,
    other_length: u32,
}
unsafe fn cipher(out: &mut String, provider: u64) {
    let secret: Vec<u8> = (0..16).collect();
    let data = [&b"KDBM"[..], &1u32.to_le_bytes(), &16u32.to_le_bytes(), &secret].concat();
    let name = wide("AES");
    let name: Vec<u8> = name.iter().flat_map(|unit| unit.to_le_bytes()).collect();
    let whole = [&16u32.to_le_bytes()[..], b"CPHR", &(name.len() as u32).to_le_bytes(), &(data.len() as u32).to_le_bytes(), &name, &data].concat();
    let swapped = [&16u32.to_le_bytes()[..], b"CPHR", &(name.len() as u32).to_le_bytes(), &16u32.to_le_bytes(), &name, &secret].concat();
    *out += &format!("AES einlesen {:x} {:x} {:x}\n", import(provider, "KeyDataBlob", &data, 0).0, import(provider, "CipherKeyBlob", &whole, 0).0, import(provider, "CipherKeyBlob", &swapped, 0).0);
    let (mut status, mut key) = (1, 0);
    for blob in [&whole, &swapped] {
        if status != 0 {
            (status, key) = import(provider, "CipherKeyBlob", blob, 0x400);
        }
    }
    if status != 0 {
        (status, key) = made(provider, "AES");
        *out += &format!("  erzeugt {:x}", set(key, "Length", 128));
    }
    *out += &format!("  offen {status:x} {:x}", set(key, "Export Policy", 3));
    let mode = |key, mode: &str| {
        let mode = wide(mode);
        NCryptSetProperty(key, wide("Chaining Mode").as_ptr(), mode.as_ptr().cast(), 2 * mode.len() as u32, 0)
    };
    *out += &format!(" fertig {:x} {} {}", NCryptFinalizeKey(key, 0), shown(key, "Algorithm Name"), shown(key, "Length"));
    *out += &format!(" ausgeben {} {}\n", export(key, "CipherKeyBlob").map_or_else(|error| format!("{error:x}"), |blob| hex(&blob)), size(&export(key, "KeyDataBlob")));
    let input = [9u8; 40];
    for (chaining, length, flags, padding) in [("ChainingModeCBC", 32, 0x10, 0), ("ChainingModeCBC", 40, 0x10, 0), ("ChainingModeCBC", 40, 0x10, 1), ("ChainingModeCBC", 32, 0x10, 1), ("ChainingModeECB", 32, 0x10, 0),
        ("ChainingModeCFB", 40, 0x10, 0), ("ChainingModeGCM", 32, 0x10, 0), ("quatsch", 32, 0x10, 0), ("ChainingModeCBC", 32, 0, 0), ("ChainingModeCBC", 32, 1, 0), ("ChainingModeCBC", 0, 0x10, 1)] {
        *out += &format!("  {chaining} {length} {flags:x} {padding}: {:x}", mode(key, chaining));
        let (mut iv, mut sealed, mut plain, mut count) = ([3u8; 16], [0u8; 80], [0u8; 80], 0);
        let mut info = Chain { size: size_of::<Chain>() as u32, flags: padding, iv: iv.as_mut_ptr(), iv_length: if chaining == "ChainingModeECB" { 0 } else { 16 }, other: null_mut(), other_length: 0 };
        let info = (&raw mut info).cast::<u8>().cast_const();
        *out += &format!(" {:x} {count}", NCryptEncrypt(key, input.as_ptr(), length, info, null_mut(), 0, &mut count, flags));
        let status = NCryptEncrypt(key, input.as_ptr(), length, info, sealed.as_mut_ptr(), 80, &mut count, flags);
        *out += &format!(" {status:x} {}", hex(&sealed[..if status == 0 { count as usize } else { 0 }]));
        *out += &format!(" iv {}", hex(&iv[..4]));
        iv.fill(3);
        let status = NCryptDecrypt(key, sealed.as_ptr(), count, info, plain.as_mut_ptr(), 80, &mut count, flags);
        *out += &format!(" zurück {status:x} {} {}\n", if status == 0 { count } else { 0 }, status == 0 && plain[..length as usize] == input[..length as usize]);
    }
    *out += &format!("  zu {:x}\n", NCryptFreeObject(key));
}
/// Jede Aufgabe mit jeder Art Schlüssel, vor und nach dem Fertigstellen
unsafe fn mismatched(out: &mut String, provider: u64) {
    let sha = wide("SHA256");
    let padding = Padding { hash: sha.as_ptr(), salt: 0 };
    let info = (&raw const padding).cast::<u8>();
    for algorithm in ["RSA", "ECDSA_P256", "ECDH_P256", "AES", "ECDH"] {
        let (_, key) = made(provider, algorithm);
        for when in ["vorher", "nachher"] {
            *out += &format!("Aufgaben {algorithm} {when}:");
            let (hash, mut room, mut count, mut secret) = ([7u8; 32], [0u8; 512], 0, 0);
            for (info, flags) in [(info, 2), (null(), 0), (null(), 2), (null(), 1), (info, 0x1002)] {
                *out += &format!(" {:x}", NCryptSignHash(key, info, hash.as_ptr(), 32, room.as_mut_ptr(), 512, &mut count, flags));
                *out += &format!(" {:x}", NCryptVerifySignature(key, info, hash.as_ptr(), 32, [1u8; 64].as_ptr(), 64, flags));
                *out += &format!(" {:x}", NCryptEncrypt(key, hash.as_ptr(), 32, null(), room.as_mut_ptr(), 512, &mut count, flags));
                // Mit einem zufälligen Schlüssel endet einer von 256 Texten zufällig wie ein aufgefüllter. Drei hintereinander nie.
                let status = [7u8, 8, 9].map(|fill| NCryptDecrypt(key, [fill; 32].as_ptr(), 32, null(), room.as_mut_ptr(), 512, &mut count, flags));
                *out += &format!(" {:x}", status.into_iter().find(|&status| status != 0).unwrap_or(0));
            }
            *out += &format!(" ohne Hash {:x} ohne Zahl {:x}", NCryptSignHash(key, info, null(), 32, room.as_mut_ptr(), 512, &mut count, 2), NCryptSignHash(key, info, hash.as_ptr(), 32, room.as_mut_ptr(), 512, null_mut(), 2));
            *out += &format!(" falscher Hash {:x}", NCryptSignHash(key, info, hash.as_ptr(), 20, room.as_mut_ptr(), 512, &mut count, 2));
            let status = NCryptSecretAgreement(key, key, &mut secret, 0);
            *out += &format!(" Geheimnis {status:x} {:x} fertig {:x}\n", if status == 0 { NCryptFreeObject(secret) } else { 0 }, NCryptFinalizeKey(key, 0));
        }
        NCryptFreeObject(key);
    }
}
/// Was sich zusätzlich an einen Schlüssel hängen lässt
unsafe fn extras(out: &mut String, provider: u64) {
    let (_, key) = made(provider, "RSA");
    let (window, note) = (0usize, wide("Prüfung"));
    // NCRYPT_UI_POLICY: Fassung, Schalter und drei Texte
    let plain = [1usize, 0, 0, 0];
    for when in ["vorher", "nachher"] {
        let set = |name: &str, value: *const u8, length: usize| NCryptSetProperty(key, wide(name).as_ptr(), value, length as u32, 0);
        *out += &format!("Dazu {when}: Fenster {:x} Zweck {:x} {}", set("HWND Handle", (&raw const window).cast(), size_of::<usize>()), set("Use Context", note.as_ptr().cast(), 2 * note.len()), property(key, "Use Context").map_or_else(|error| format!("{error:x}"), |value| hex(&value)));
        *out += &format!(" kurz {:x} {:x} ohne Wert {:x} Schalter {:x} Rückfrage {:x}", set("Export Policy", [1u8, 0].as_ptr(), 2), set("Key Usage", [1u8, 0].as_ptr(), 2), set("Export Policy", null(), 4),
            NCryptSetProperty(key, wide("Export Policy").as_ptr(), [1u8, 0, 0, 0].as_ptr(), 4, 2), set("UI Policy", plain.as_ptr().cast(), if size_of::<usize>() == 8 { 32 } else { 20 }));
        *out += &format!(" ohne Namen {:x} fertig {:x}\n", NCryptSetProperty(key, null(), [1u8, 0, 0, 0].as_ptr(), 4, 0), NCryptFinalizeKey(key, 0));
    }
    NCryptFreeObject(key);
}
unsafe fn named(out: &mut String, provider: u64) {
    // Ohne NCryptFinalizeKey bleibt nichts liegen.
    let (name, mut key) = (wide("NyuOS Prüfung, wird nie fertig"), 0);
    *out += &format!("Mit Namen: {:x}", NCryptCreatePersistedKey(provider, &mut key, wide("RSA").as_ptr(), name.as_ptr(), 0, 0));
    *out += &format!(" {} {}", shown(key, "Name"), shown(key, "Unique Name"));
    let mut other = 0;
    *out += &format!(" öffnen {:x} schließen {:x}", NCryptOpenKey(provider, &mut other, name.as_ptr(), 0, 0), NCryptFreeObject(key));
    let long = wide(&"x".repeat(300));
    let status = NCryptCreatePersistedKey(provider, &mut key, wide("RSA").as_ptr(), long.as_ptr(), 0, 0);
    *out += &format!(" lang {status:x}");
    if status == 0 {
        NCryptFreeObject(key);
    }
    *out += &format!(" unbekannt {:x} ohne {:x} Schalter {:x} ohne Ziel {:x}\n", NCryptCreatePersistedKey(provider, &mut key, wide("quatsch").as_ptr(), null(), 0, 0),
        NCryptCreatePersistedKey(provider, &mut key, null(), null(), 0, 0), NCryptCreatePersistedKey(provider, &mut key, wide("RSA").as_ptr(), null(), 0, 2),
        NCryptCreatePersistedKey(provider, null_mut(), wide("RSA").as_ptr(), null(), 0, 0));
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let provider = providers(&mut out);
    handles(&mut out, provider);
    life(&mut out, provider, "RSA", &[1000, 511, 512, 1024, 1032, 16392, 2048]);
    life(&mut out, provider, "ECDSA_P256", &[256, 384]);
    life(&mut out, provider, "ECDH_P384", &[384]);
    life(&mut out, provider, "AES", &[100, 256, 128]);
    life(&mut out, provider, "ECDSA", &[256]);
    rsa(&mut out, provider);
    curves(&mut out, provider);
    formats(&mut out, provider);
    foreign_formats(&mut out, provider);
    curve_names(&mut out, provider);
    cipher(&mut out, provider);
    extras(&mut out, provider);
    mismatched(&mut out, provider);
    named(&mut out, provider);
    out += &format!("Zu: {:x}\n", NCryptFreeObject(provider));
    out
}
