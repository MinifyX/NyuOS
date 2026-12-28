// SPDX-License-Identifier: GPL-2.0-or-later
//! Geheime Schlüssel im alten CryptoAPI: AES mit CBC und ECB, zufällig, aus einer Prüfsumme oder von außen.
//! Ältere Verfahren (RC4, DES) kann NyuOS nicht, und Schlüsselpaare legt es nicht an.
use crate::{crypt::*, *};
use krypto::{aes::{Aes, Block}, wipe};

const BLOCK: usize = 16;
const KINDS: [(u32, usize); 3] = [(0x660e, 16), (0x660f, 24), (0x6610, 32)];
const EXPORTABLE: u32 = 1;
const CBC: u32 = 1;
const ECB: u32 = 2;
const PLAIN_BLOB: u8 = 8;

#[derive(Clone)]
pub struct Cipher {
    kind: usize,
    key: Vec<u8>,
    start: Block,
    /// Der letzte Block, an den ein Stück anschließt, das noch nicht das letzte war
    chain: Block,
    mode: u32,
    exportable: bool,
}
impl Drop for Cipher {
    fn drop(&mut self) {
        wipe(&mut self.key);
    }
}
impl Cipher {
    fn new(kind: usize, key: Vec<u8>, flags: u32) -> Self {
        Cipher { kind, key, start: [0; BLOCK], chain: [0; BLOCK], mode: CBC, exportable: flags & EXPORTABLE != 0 }
    }
    fn run(&mut self, data: &mut [u8], encrypt: bool, last: bool) {
        let aes = Aes::new(&self.key);
        match self.mode {
            // Jeder Block für sich, also eine Kette, die immer wieder bei 0 beginnt
            ECB => data.chunks_mut(BLOCK).for_each(|block| match encrypt {
                true => aes.cbc_encrypt(&mut [0; BLOCK], block),
                false => aes.cbc_decrypt(&mut [0; BLOCK], block),
            }),
            _ if encrypt => aes.cbc_encrypt(&mut self.chain, data),
            _ => aes.cbc_decrypt(&mut self.chain, data),
        }
        if last {
            self.chain = self.start;
        }
    }
    pub fn param(&self, what: u32) -> Option<Vec<u8>> {
        let number = |value: u32| Some(value.to_le_bytes().to_vec());
        match what {
            1 => Some(self.start.to_vec()),
            3 => number(1), // PKCS5_PADDING
            4 => number(self.mode),
            5 => number(0),
            7 => number(KINDS[self.kind].0),
            8 => number(8 * BLOCK as u32),
            9 => number(8 * self.key.len() as u32),
            _ => None,
        }
    }
    /// PLAINTEXTKEYBLOB: Art, Fassung, Verfahren, Länge, Schlüssel
    pub fn blob(&self, kind: u32) -> Result<Vec<u8>, u32> {
        match kind {
            _ if kind != PLAIN_BLOB.into() => Err(BAD_TYPE),
            _ if !self.exportable => Err(0x8009_000b), // NTE_BAD_KEY_STATE
            _ => Ok([&[PLAIN_BLOB, 2, 0, 0][..], &KINDS[self.kind].0.to_le_bytes(), &(self.key.len() as u32).to_le_bytes(), &self.key].concat()),
        }
    }
    pub fn from_blob(blob: &[u8], flags: u32) -> Result<Self, u32> {
        let number = |at: usize| blob.get(at..at + 4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]])).ok_or(BAD_LENGTH);
        let (algorithm, length) = (number(4)?, number(8)? as usize);
        let kind = KINDS.iter().position(|kind| kind.0 == algorithm).ok_or(BAD_ALGORITHM)?;
        match blob[12..].get(..length) {
            Some(key) if length == KINDS[kind].1 => Ok(Self::new(kind, key.to_vec(), flags)),
            _ => Err(BAD_DATA),
        }
    }
}
/// Verfahren und Anbieter müssen passen, AES kann nur der jüngere.
fn find(provider: u64, algorithm: u32) -> Option<usize> {
    let kind = self::provider(provider)?;
    let found = KINDS.iter().position(|known| known.0 == algorithm).filter(|_| kind == AES);
    if found.is_none() {
        fail(BAD_ALGORITHM);
    }
    found
}

#[bridge::export]
pub unsafe extern "system" fn CryptGenKey(provider: u64, algorithm: u32, flags: u32, result: *mut u64) -> i32 {
    // AT_KEYEXCHANGE, AT_SIGNATURE und die Verfahren dazu: ein Schlüsselpaar
    if matches!(algorithm, 1 | 2 | 0x2400 | 0xa400) && self::provider(provider).is_some() {
        return fail(ERROR_NOT_SUPPORTED);
    }
    let Some(kind) = find(provider, algorithm) else { return 0 };
    if result.is_null() {
        return fail(INVALID);
    }
    let mut key = alloc::vec![0; KINDS[kind].1];
    if SystemFunction036(key.as_mut_ptr(), key.len() as u32) == 0 {
        return fail(0x8009_0020); // NTE_FAIL
    }
    result.write(keep(Object::Cipher(Cipher::new(kind, key, flags))));
    1
}
/// Aus einer Prüfsumme, die danach feststeht. Bei MD5 und SHA-1 wird sie dafür wie in Microsofts Doku beschrieben verlängert.
#[bridge::export]
pub unsafe extern "system" fn CryptDeriveKey(provider: u64, algorithm: u32, hash: u64, flags: u32, result: *mut u64) -> i32 {
    let Some(kind) = find(provider, algorithm) else { return 0 };
    if result.is_null() {
        return fail(INVALID);
    }
    let Some(mut key) = digest(hash, |digest| {
        let value = digest.value().to_vec();
        if !digest.is_old() {
            return value;
        }
        [0x36u8, 0x5c].iter().flat_map(|&fill| {
            let mut block = [fill; 64];
            block.iter_mut().zip(&value).for_each(|(byte, own)| *byte ^= own);
            digest.same_of(&block)
        }).collect()
    }) else { return 0 };
    if key.len() < KINDS[kind].1 {
        return fail(BAD_LENGTH);
    }
    wipe(&mut key[KINDS[kind].1..]);
    key.truncate(KINDS[kind].1);
    result.write(keep(Object::Cipher(Cipher::new(kind, key, flags))));
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptDuplicateKey(handle: u64, reserved: u64, flags: u32, result: *mut u64) -> i32 {
    if reserved != 0 || flags != 0 || result.is_null() {
        return fail(INVALID);
    }
    let copy = with(handle, |object| match object {
        Object::Key(key) => Some(Object::Key(key.clone())),
        Object::Cipher(cipher) => Some(Object::Cipher(cipher.clone())),
        _ => None,
    });
    let Some(copy) = copy else { return 0 };
    result.write(keep(copy));
    1
}
/// Eigene Schlüsselpaare hebt es nicht auf.
#[bridge::export]
pub unsafe extern "system" fn CryptGetUserKey(provider: u64, _which: u32, result: *mut u64) -> i32 {
    if self::provider(provider).is_none() {
        return 0;
    }
    if !result.is_null() {
        result.write(0);
    }
    fail(NO_KEY)
}
#[bridge::export]
pub unsafe extern "system" fn CryptSetKeyParam(handle: u64, what: u32, data: *const u8, _flags: u32) -> i32 {
    if data.is_null() {
        return fail(INVALID);
    }
    let number = || data.cast::<u32>().read_unaligned();
    match with(handle, |object| {
        let Object::Cipher(cipher) = object else { return if matches!(object, Object::Key(_)) { Some(BAD_TYPE) } else { None } };
        Some(match what {
            1 => {
                cipher.start = data.cast::<Block>().read();
                cipher.chain = cipher.start;
                0
            }
            3 if number() == 1 => 0,
            4 if matches!(number(), CBC | ECB) => {
                cipher.mode = number();
                0
            }
            3 | 4 => BAD_DATA,
            _ => BAD_TYPE,
        })
    }) {
        Some(0) => 1,
        Some(error) => fail(error),
        None => 0,
    }
}
fn cipher(handle: u64) -> Option<Cipher> {
    match with(handle, |object| match object {
        Object::Cipher(cipher) => Some(Some(cipher.clone())),
        Object::Key(_) => Some(None),
        _ => None,
    }) {
        Some(None) => {
            fail(BAD_KEY); // Mit einem öffentlichen Schlüssel geht nur das Prüfen.
            None
        }
        found => found.flatten(),
    }
}
/// Rechnet außerhalb der Sperre. Danach gilt die neue Kette.
fn put_back(handle: u64, cipher: Cipher) {
    with(handle, |object| {
        if let Object::Cipher(own) = object {
            own.chain = cipher.chain;
        }
        Some(())
    });
}
/// Der Klartext geht auf Wunsch zugleich in eine Prüfsumme.
fn count_in(hash: u64, data: &[u8]) -> bool {
    hash == 0 || match digest(hash, |digest| digest.add(data)) {
        Some(false) => {
            fail(BAD_HASH_STATE);
            false
        }
        found => found.is_some(),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CryptEncrypt(handle: u64, hash: u64, last: i32, _flags: u32, data: *mut u8, length: *mut u32, room: u32) -> i32 {
    let Some(mut cipher) = cipher(handle) else { return 0 };
    if length.is_null() {
        return fail(INVALID);
    }
    let (used, last) = (length.read() as usize, last != 0);
    // Das letzte Stück wird immer aufgefüllt, auch wenn es schon aufgeht.
    let whole = if last { (used / BLOCK + 1) * BLOCK } else { used };
    if data.is_null() {
        length.write(whole as u32);
        return 1;
    }
    if whole % BLOCK != 0 {
        return fail(BAD_LENGTH);
    }
    if (room as usize) < whole {
        length.write(whole as u32);
        return fail(MORE_DATA);
    }
    if !count_in(hash, core::slice::from_raw_parts(data, used)) {
        return 0;
    }
    let data = core::slice::from_raw_parts_mut(data, whole);
    data[used..].fill((whole - used) as u8);
    cipher.run(data, true, last);
    length.write(whole as u32);
    put_back(handle, cipher);
    1
}
#[bridge::export]
pub unsafe extern "system" fn CryptDecrypt(handle: u64, hash: u64, last: i32, _flags: u32, data: *mut u8, length: *mut u32) -> i32 {
    let Some(mut cipher) = cipher(handle) else { return 0 };
    if length.is_null() || data.is_null() {
        return fail(INVALID);
    }
    let (used, last) = (length.read() as usize, last != 0);
    if used % BLOCK != 0 || last && used == 0 {
        return fail(BAD_LENGTH);
    }
    let data = core::slice::from_raw_parts_mut(data, used);
    cipher.run(data, false, last);
    put_back(handle, cipher);
    let mut end = used;
    if last {
        let fill = usize::from(data[used - 1]);
        if !(1..=BLOCK).contains(&fill) || data[used - fill..].iter().any(|&byte| usize::from(byte) != fill) {
            return fail(BAD_DATA);
        }
        end -= fill;
    }
    length.write(end as u32);
    count_in(hash, &data[..end]).into()
}
/// Name, Fassung und Art des Anbieters
#[bridge::export]
pub unsafe extern "system" fn CryptGetProvParam(handle: u64, what: u32, data: *mut u8, size: *mut u32, _flags: u32) -> i32 {
    let Some(kind) = provider(handle) else { return 0 };
    let Some(name) = with(handle, |object| if let Object::Provider { name, .. } = object { Some(*name) } else { None }) else { return 0 };
    let number = |value: u32| value.to_le_bytes().to_vec();
    let value = match what {
        3 => number(2), // in Software
        4 => name.bytes().chain([0]).collect(),
        5 => number(0x200),
        16 => number(kind),
        _ => return fail(BAD_TYPE),
    };
    answer(&value, data, size)
}
#[bridge::export]
pub extern "system" fn CryptSetProvParam(handle: u64, _what: u32, _data: u64, _flags: u32) -> i32 {
    if provider(handle).is_none() { 0 } else { fail(BAD_TYPE) }
}
