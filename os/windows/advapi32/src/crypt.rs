// SPDX-License-Identifier: GPL-2.0-or-later
//! Das alte CryptoAPI, soweit Programme es zum Prüfen und für Zufall brauchen: Prüfsummen, öffentliche RSA-Schlüssel und Unterschriften. Geheime Schlüssel stehen in `cipher`.
//! Eigene Schlüssel hebt NyuOS noch nicht auf. Es gibt darum nur Anbieter ohne Behälter, und unterschreiben kann niemand.
use crate::*;
use client::Mutex;
use krypto::{hash::{Hash, Sha256, Sha384, Sha512}, old::{Md5, Sha1}, rsa};

pub const INVALID: u32 = 87;
pub const MORE_DATA: u32 = 234;
pub const BAD_LENGTH: u32 = 0x8009_0004;
pub const BAD_DATA: u32 = 0x8009_0005;
const BAD_SIGNATURE: u32 = 0x8009_0006;
const BAD_VERSION: u32 = 0x8009_0007;
pub const BAD_ALGORITHM: u32 = 0x8009_0008;
const BAD_FLAGS: u32 = 0x8009_0009;
pub const BAD_TYPE: u32 = 0x8009_000a;
pub const BAD_KEY: u32 = 0x8009_0003;
pub const BAD_HASH_STATE: u32 = 0x8009_000c;
const BAD_PROVIDER_TYPE: u32 = 0x8009_0014;
pub const NO_KEY: u32 = 0x8009_000d;
const NO_KEYSET: u32 = 0x8009_0016;
const NO_SUCH_TYPE: u32 = 0x8009_0017;
const NO_SUCH_PROVIDER: u32 = 0x8009_0019;
const WRONG_TYPE: u32 = 0x8009_001b;

const FULL: u32 = 1;
pub const AES: u32 = 24;
const PROVIDERS: [(u32, &str); 5] = [(FULL, "Microsoft Base Cryptographic Provider v1.0"), (FULL, "Microsoft Enhanced Cryptographic Provider v1.0"),
    (FULL, "Microsoft Strong Cryptographic Provider"), (AES, "Microsoft Enhanced RSA and AES Cryptographic Provider"),
    (AES, "Microsoft Enhanced RSA and AES Cryptographic Provider (Prototype)")];

#[derive(Clone)]
enum Sum {
    Md5(Md5),
    Sha1(Sha1),
    Sha256(Sha256),
    Sha384(Sha384),
    Sha512(Sha512),
}
/// Zu jedem Verfahren: Nummer, Länge und sein Name, wie er in Unterschriften vor der Prüfsumme steht
const SUMS: [(u32, usize, &[u8]); 5] = [
    (0x8003, 16, &[0x30, 32, 0x30, 12, 6, 8, 0x2a, 0x86, 0x48, 0x86, 0xf7, 13, 2, 5, 5, 0, 4, 16]),
    (0x8004, 20, &[0x30, 33, 0x30, 9, 6, 5, 0x2b, 14, 3, 2, 26, 5, 0, 4, 20]),
    (0x800c, 32, &[0x30, 49, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 1, 5, 0, 4, 32]),
    (0x800d, 48, &[0x30, 65, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 2, 5, 0, 4, 48]),
    (0x800e, 64, &[0x30, 81, 0x30, 13, 6, 9, 0x60, 0x86, 0x48, 1, 0x65, 3, 4, 2, 3, 5, 0, 4, 64])];
impl Sum {
    fn new(kind: usize) -> Self {
        match kind {
            0 => Sum::Md5(Md5::default()),
            1 => Sum::Sha1(Sha1::default()),
            2 => Sum::Sha256(Sha256::default()),
            3 => Sum::Sha384(Sha384::default()),
            _ => Sum::Sha512(Sha512::default()),
        }
    }
    fn add(&mut self, bytes: &[u8]) {
        match self {
            Sum::Md5(hash) => hash.add(bytes),
            Sum::Sha1(hash) => hash.add(bytes),
            Sum::Sha256(hash) => hash.add(bytes),
            Sum::Sha384(hash) => hash.add(bytes),
            Sum::Sha512(hash) => hash.add(bytes),
        }
    }
    fn finish(self) -> Vec<u8> {
        match self {
            Sum::Md5(hash) => hash.finish().to_vec(),
            Sum::Sha1(hash) => hash.finish().to_vec(),
            Sum::Sha256(hash) => hash.finish().to_vec(),
            Sum::Sha384(hash) => hash.finish().to_vec(),
            Sum::Sha512(hash) => hash.finish().to_vec(),
        }
    }
}
#[derive(Clone)]
pub struct Digest {
    kind: usize,
    sum: Sum,
    /// Steht fest, sobald jemand danach fragt. Dann kommt nichts mehr dazu.
    done: Option<Vec<u8>>,
}
impl Digest {
    /// `false`, wenn die Prüfsumme schon feststeht
    pub fn add(&mut self, bytes: &[u8]) -> bool {
        if self.done.is_none() {
            self.sum.add(bytes);
        }
        self.done.is_none()
    }
    /// MD5 oder SHA-1
    pub fn is_old(&self) -> bool {
        self.kind < 2
    }
    /// Dasselbe Verfahren für andere Daten
    pub fn same_of(&self, bytes: &[u8]) -> Vec<u8> {
        let mut sum = Sum::new(self.kind);
        sum.add(bytes);
        sum.finish()
    }
    pub fn value(&mut self) -> &[u8] {
        self.done.get_or_insert_with(|| self.sum.clone().finish())
    }
}
#[derive(Clone)]
pub struct Key {
    kind: u32,
    n: Vec<u8>,
    e: [u8; 4],
}
pub enum Object {
    Provider { kind: u32, name: &'static str, users: u32 },
    /// Solange jemand damit rechnet, ist es `None`.
    Digest(Option<Digest>),
    Key(Key),
    Cipher(cipher::Cipher),
}
static OBJECTS: Mutex<Vec<Option<Object>>> = Mutex::new(Vec::new());
fn place(handle: u64) -> usize {
    if handle % 16 == 0 { (handle / 16).wrapping_sub(1) as usize } else { usize::MAX }
}
pub fn keep(object: Object) -> u64 {
    let mut all = OBJECTS.lock();
    let at = all.iter().position(Option::is_none).unwrap_or(all.len());
    if at == all.len() {
        all.push(None);
    }
    all[at] = Some(object);
    16 * (at as u64 + 1)
}
/// `None` und Fehler 87, wenn das Handle zu nichts Passendem gehört.
pub fn with<R>(handle: u64, get: impl FnOnce(&mut Object) -> Option<R>) -> Option<R> {
    let found = OBJECTS.lock().get_mut(place(handle)).and_then(Option::as_mut).and_then(get);
    if found.is_none() {
        fail(INVALID);
    }
    found
}
pub fn provider(handle: u64) -> Option<u32> {
    with(handle, |object| if let Object::Provider { kind, .. } = object { Some(*kind) } else { None })
}
fn key(handle: u64) -> Option<Key> {
    with(handle, |object| if let Object::Key(key) = object { Some(key.clone()) } else { None })
}
/// Rechnet außerhalb der Sperre. Große Dateien hielten sonst alle anderen auf.
pub fn digest<R>(handle: u64, work: impl FnOnce(&mut Digest) -> R) -> Option<R> {
    let mut own = with(handle, |object| if let Object::Digest(digest) = object { digest.take() } else { None })?;
    let result = work(&mut own);
    with(handle, |object| {
        *object = Object::Digest(Some(own));
        Some(())
    });
    Some(result)
}
fn remove(handle: u64, fits: fn(&Object) -> bool) -> i32 {
    match OBJECTS.lock().get_mut(place(handle)) {
        Some(slot) if slot.as_ref().is_some_and(fits) => {
            *slot = None;
            1
        }
        _ => fail(INVALID),
    }
}
/// Schreibt eine Antwort. Ohne Puffer kommt nur die Länge.
pub unsafe fn answer(value: &[u8], data: *mut u8, size: *mut u32) -> i32 {
    if size.is_null() {
        return fail(INVALID);
    }
    let room = core::mem::replace(&mut *size, value.len() as u32);
    if data.is_null() {
        return 1;
    }
    if (room as usize) < value.len() {
        return fail(MORE_DATA);
    }
    core::ptr::copy_nonoverlapping(value.as_ptr(), data, value.len());
    1
}

#[bridge::export]
pub unsafe extern "system" fn CryptAcquireContextW(result: *mut u64, container: *const u16, name: *const u16, kind: u32, flags: u32) -> i32 {
    const VERIFY_ONLY: u32 = 0xf000_0000;
    const NEW: u32 = 8;
    const DELETE: u32 = 16;
    const SILENT: u32 = 64;
    if result.is_null() {
        return fail(INVALID);
    }
    result.write(0);
    if !(1..1000).contains(&kind) {
        return fail(BAD_PROVIDER_TYPE);
    }
    // Ohne Namen gilt der übliche seiner Art.
    let mut known = if kind == AES { PROVIDERS[3].1 } else { PROVIDERS[2].1 };
    if !name.is_null() && !slice(name).is_empty() {
        let name = alloc::string::String::from_utf16_lossy(slice(name));
        match PROVIDERS.iter().find(|provider| provider.1.eq_ignore_ascii_case(&name)) {
            None => return fail(NO_SUCH_PROVIDER),
            Some(provider) if provider.0 != kind => return fail(WRONG_TYPE),
            Some(provider) => known = provider.1,
        }
    }
    if kind != FULL && kind != AES {
        return fail(NO_SUCH_TYPE);
    }
    if flags & !(VERIFY_ONLY | NEW | DELETE | SILENT | 32) != 0 {
        return fail(BAD_FLAGS);
    }
    if flags & VERIFY_ONLY != VERIFY_ONLY {
        // Aufgehobene Schlüssel gibt es nicht, und anlegen ließe sich nichts, das bleibt.
        return fail(if flags & NEW != 0 { ERROR_NOT_SUPPORTED } else { NO_KEYSET });
    }
    if !container.is_null() && !slice(container).is_empty() {
        return fail(BAD_FLAGS);
    }
    result.write(keep(Object::Provider { kind, name: known, users: 1 }));
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptAcquireContextA(result: *mut u64, container: *const u8, name: *const u8, kind: u32, flags: u32) -> i32 {
    let text = |text: *const u8| (!text.is_null()).then(|| wide(text).into_iter().chain([0]).collect::<Vec<u16>>());
    let pointer = |text: &Option<Vec<u16>>| text.as_ref().map_or(core::ptr::null(), |text| text.as_ptr());
    let (container, name) = (text(container), text(name));
    CryptAcquireContextW(result, pointer(&container), pointer(&name), kind, flags)
}
/// Die Anbieter der Reihe nach, `size` zählt Bytes mit der 0 am Ende.
#[bridge::export]
pub unsafe extern "system" fn CryptEnumProvidersW(at: u32, reserved: u64, flags: u32, kind: *mut u32, name: *mut u16, size: *mut u32) -> i32 {
    const NO_MORE: u32 = 259;
    if reserved != 0 || kind.is_null() || size.is_null() {
        return fail(INVALID);
    }
    if flags != 0 {
        return fail(BAD_FLAGS);
    }
    let Some(provider) = PROVIDERS.get(at as usize) else { return fail(NO_MORE) };
    kind.write(provider.0);
    let bytes: Vec<u8> = provider.1.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect();
    answer(&bytes, name.cast(), size)
}
#[bridge::export]
pub unsafe extern "system" fn CryptContextAddRef(handle: u64, _reserved: u64, _flags: u32) -> i32 {
    with(handle, |object| if let Object::Provider { users, .. } = object { Some(*users += 1) } else { None }).is_some().into()
}
#[bridge::export]
pub extern "system" fn CryptReleaseContext(handle: u64, flags: u32) -> i32 {
    let mut all = OBJECTS.lock();
    let Some(slot @ Some(Object::Provider { .. })) = all.get_mut(place(handle)) else { return fail(INVALID) };
    if let Some(Object::Provider { users, .. }) = slot {
        *users -= 1;
        if *users == 0 {
            *slot = None;
        }
    }
    if flags != 0 { fail(BAD_FLAGS) } else { 1 }
}
#[bridge::export]
pub unsafe extern "system" fn CryptGenRandom(handle: u64, length: u32, buffer: *mut u8) -> i32 {
    if provider(handle).is_none() {
        return 0;
    }
    if SystemFunction036(buffer, length) == 0 { fail(0x8009_0020) } else { 1 } // NTE_FAIL
}

#[bridge::export]
pub unsafe extern "system" fn CryptCreateHash(handle: u64, kind: u32, _key: u64, flags: u32, result: *mut u64) -> i32 {
    const NEEDS_KEY: [u32; 2] = [0x8009, 0x8005];
    let Some(provider) = provider(handle) else { return 0 };
    if result.is_null() {
        return fail(INVALID);
    }
    if flags != 0 {
        return fail(BAD_FLAGS);
    }
    if NEEDS_KEY.contains(&kind) {
        return fail(BAD_KEY);
    }
    // SHA-2 kennt nur der jüngere Anbieter.
    let Some(kind) = SUMS.iter().position(|sum| sum.0 == kind).filter(|&at| at < 2 || provider == AES) else { return fail(BAD_ALGORITHM) };
    result.write(keep(Object::Digest(Some(Digest { kind, sum: Sum::new(kind), done: None }))));
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptDuplicateHash(handle: u64, _reserved: u64, _flags: u32, result: *mut u64) -> i32 {
    if result.is_null() {
        return fail(INVALID);
    }
    let Some(copy) = digest(handle, |digest| digest.clone()) else { return 0 };
    result.write(keep(Object::Digest(Some(copy))));
    1
}
#[bridge::export]
pub extern "system" fn CryptDestroyHash(handle: u64) -> i32 {
    remove(handle, |object| matches!(object, Object::Digest(_)))
}
#[bridge::export]
pub unsafe extern "system" fn CryptHashData(handle: u64, data: *const u8, length: u32, flags: u32) -> i32 {
    if flags != 0 {
        return fail(BAD_FLAGS);
    }
    let bytes = if length == 0 { &[] } else { core::slice::from_raw_parts(data, length as usize) };
    match digest(handle, |digest| digest.add(bytes)) {
        Some(true) => 1,
        Some(false) => fail(BAD_HASH_STATE),
        None => 0,
    }
}
const HASH_ALGORITHM: u32 = 1;
const HASH_VALUE: u32 = 2;
const HASH_SIZE: u32 = 4;
#[bridge::export]
pub unsafe extern "system" fn CryptGetHashParam(handle: u64, what: u32, data: *mut u8, size: *mut u32, _flags: u32) -> i32 {
    let value = digest(handle, |digest| match what {
        HASH_ALGORITHM => Some(SUMS[digest.kind].0.to_le_bytes().to_vec()),
        HASH_SIZE => Some((SUMS[digest.kind].1 as u32).to_le_bytes().to_vec()),
        // Nur nach der Länge zu fragen, schließt noch nicht ab.
        HASH_VALUE if data.is_null() || !size.is_null() && (*size as usize) < SUMS[digest.kind].1 => Some(alloc::vec![0; SUMS[digest.kind].1]),
        HASH_VALUE => Some(digest.value().to_vec()),
        _ => None,
    });
    match value {
        Some(Some(value)) => answer(&value, data, size),
        Some(None) => fail(BAD_TYPE),
        None => 0,
    }
}
/// Eine fertige Prüfsumme einsetzen, um dafür eine Unterschrift zu prüfen
#[bridge::export]
pub unsafe extern "system" fn CryptSetHashParam(handle: u64, what: u32, data: *const u8, _flags: u32) -> i32 {
    if what != HASH_VALUE || data.is_null() {
        return fail(if data.is_null() { INVALID } else { BAD_TYPE });
    }
    match digest(handle, |digest| {
        let fits = digest.done.is_none();
        if fits {
            digest.done = Some(core::slice::from_raw_parts(data, SUMS[digest.kind].1).to_vec());
        }
        fits
    }) {
        Some(true) => 1,
        Some(false) => fail(BAD_HASH_STATE),
        None => 0,
    }
}

/// PUBLICKEYBLOB: Art, Fassung, Verfahren, `RSA1` (das prüft auch Windows nicht), Bits, Exponent, Teiler. Die Zahlen beginnen hinten.
const BLOB_HEAD: usize = 20;
#[bridge::export]
pub unsafe extern "system" fn CryptImportKey(handle: u64, blob: *const u8, length: u32, _with: u64, flags: u32, result: *mut u64) -> i32 {
    const PUBLIC: u8 = 6;
    const PLAIN: u8 = 8;
    let Some(provider) = provider(handle) else { return 0 };
    if blob.is_null() || result.is_null() {
        return fail(INVALID);
    }
    let blob = core::slice::from_raw_parts(blob, length as usize);
    if blob.len() < BLOB_HEAD && !(blob.len() >= 12 && blob[0] == PLAIN) {
        return fail(BAD_LENGTH);
    }
    if blob[1] != 2 {
        return fail(BAD_VERSION);
    }
    let number = |at: usize| u32::from_le_bytes([blob[at], blob[at + 1], blob[at + 2], blob[at + 3]]);
    if blob[0] == PLAIN && provider == AES {
        return match cipher::Cipher::from_blob(blob, flags) {
            Ok(cipher) => {
                result.write(keep(Object::Cipher(cipher)));
                1
            }
            Err(error) => fail(error),
        };
    }
    if blob[0] != PUBLIC {
        return fail(BAD_DATA); // Geheime und gemeinsame Schlüssel nimmt es nicht an.
    }
    let (kind, bits) = (number(4), number(12) as usize);
    if ![0x2400, 0xa400].contains(&kind) {
        return fail(BAD_ALGORITHM);
    }
    if !(384..=16384).contains(&bits) || bits % 8 != 0 {
        return fail(BAD_DATA);
    }
    let Some(n) = blob[BLOB_HEAD..].get(..bits / 8) else { return fail(BAD_LENGTH) };
    let n = n.iter().rev().copied().collect();
    result.write(keep(Object::Key(Key { kind, n, e: number(16).to_be_bytes() })));
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptExportKey(handle: u64, _with: u64, kind: u32, _flags: u32, data: *mut u8, size: *mut u32) -> i32 {
    if let Some(blob) = with(handle, |object| Some(if let Object::Cipher(cipher) = object { Some(cipher.blob(kind)) } else { None })).flatten() {
        return blob.map_or_else(|error| fail(error), |blob| answer(&blob, data, size));
    }
    let Some(key) = key(handle) else { return 0 };
    if kind != 6 {
        return fail(BAD_TYPE);
    }
    let mut blob = alloc::vec![6, 2, 0, 0];
    blob.extend(key.kind.to_le_bytes());
    blob.extend(b"RSA1");
    blob.extend((8 * key.n.len() as u32).to_le_bytes());
    blob.extend(key.e.iter().rev());
    blob.extend(key.n.iter().rev());
    answer(&blob, data, size)
}
#[bridge::export]
pub unsafe extern "system" fn CryptGetKeyParam(handle: u64, what: u32, data: *mut u8, size: *mut u32, _flags: u32) -> i32 {
    if let Some(value) = with(handle, |object| Some(if let Object::Cipher(cipher) = object { Some(cipher.param(what)) } else { None })).flatten() {
        return value.map_or_else(|| fail(BAD_TYPE), |value| answer(&value, data, size));
    }
    let Some(key) = key(handle) else { return 0 };
    let value = match what {
        7 => key.kind,
        8 | 9 => 8 * key.n.len() as u32, // Block und Länge
        _ => return fail(BAD_TYPE),
    };
    answer(&value.to_le_bytes(), data, size)
}
#[bridge::export]
pub extern "system" fn CryptDestroyKey(handle: u64) -> i32 {
    remove(handle, |object| matches!(object, Object::Key(_) | Object::Cipher(_)))
}
/// Wie bei Windows steht danach die Prüfsumme fest. `about` nimmt es nicht mehr an, das warnt auch Microsofts Doku.
unsafe fn verify(handle: u64, signature: *const u8, length: u32, public: u64, about: bool, flags: u32) -> i32 {
    let Some(key) = key(public) else { return 0 };
    if signature.is_null() {
        return fail(INVALID);
    }
    if flags != 0 {
        return fail(BAD_FLAGS);
    }
    let Some(named) = digest(handle, |digest| (!about).then(|| [SUMS[digest.kind].2, digest.value()].concat())) else { return 0 };
    let Some(named) = named else { return fail(BAD_HASH_STATE) };
    let signature: Vec<u8> = core::slice::from_raw_parts(signature, length as usize).iter().rev().copied().collect();
    if rsa::verify_old(&key.n, &key.e, &named, &signature) { 1 } else { fail(BAD_SIGNATURE) }
}
#[bridge::export]
pub unsafe extern "system" fn CryptVerifySignatureW(handle: u64, signature: *const u8, length: u32, public: u64, about: *const u16, flags: u32) -> i32 {
    verify(handle, signature, length, public, !about.is_null(), flags)
}
#[bridge::export]
pub unsafe extern "system" fn CryptVerifySignatureA(handle: u64, signature: *const u8, length: u32, public: u64, about: *const u8, flags: u32) -> i32 {
    verify(handle, signature, length, public, !about.is_null(), flags)
}
/// Ohne eigenen Schlüssel geht das nicht.
#[bridge::export]
pub extern "system" fn CryptSignHashW(_: nt::Values<6>) -> i32 {
    fail(NO_KEY)
}
#[bridge::export]
pub extern "system" fn CryptSignHashA(_: nt::Values<6>) -> i32 {
    fail(NO_KEY)
}
