// SPDX-License-Identifier: GPL-2.0-or-later
//! Geschützte Daten: `CryptProtectData` verschließt sie mit dem Schlüssel des Kontos, der ohne dessen Kennwort nirgends offen liegt.
//! Der Aufbau ist der von Windows, damit Programme ihn wiedererkennen. Wie aus dem Schlüssel des Kontos der für die Daten wird, ist
//! eigen: Was Windows verschlossen hat, öffnet nur Windows. `CryptProtectMemory` ist `SystemFunction040` aus `advapi32`.
use crate::{fail, INVALID};
use alloc::vec::Vec;
use client::{ntdll::*, set_last_error};
use core::ptr::null_mut;
use krypto::{aes::Aes, hash::{Hmac, Sha512}, wipe};
use nt::{account::{GUARD_MACHINE, GUARD_USER}, Status};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalAlloc(flags: u32, size: usize) -> *mut u8;
    fn LocalFree(block: *mut u8) -> *mut u8;
}

/// DATA_BLOB
#[repr(C)]
pub struct Blob {
    size: u32,
    data: *mut u8,
}

const LOCAL_MACHINE: u32 = 4;
const AUDIT: u32 = 0x10;
/// CRYPTPROTECT_CRED_SYNC: Hier gibt es nichts zu verschließen.
const SYNC: u32 = 8;
const INVALID_DATA: u32 = 13;
/// NTE_BAD_KEY_STATE
const OTHER_KEY: u32 = 0x8009_000b;
/// CALG_AES_256 und CALG_SHA_512 mit ihren Größen in Bits. Andere kennt Windows, hier entstehen sie nie.
const CIPHER: [u32; 2] = [0x6610, 256];
const SUM: [u32; 2] = [0x800e, 512];
/// STATUS_INVALID_PARAMETER als HRESULT
const BAD_ALGORITHM: u32 = 0xd000_000d;
/// Fassung 1 und die Kennung des Anbieters, df9d8cd0-1501-11d1-8c7a-00c04fc297eb
const HEAD: [u8; 20] = [1, 0, 0, 0, 0xd0, 0x8c, 0x9d, 0xdf, 1, 0x15, 0xd1, 0x11, 0x8c, 0x7a, 0, 0xc0, 0x4f, 0xc2, 0x97, 0xeb];
/// Kürzer geht gar nicht.
const SHORTEST: u32 = 52;

unsafe fn bytes<'a>(blob: *const Blob) -> Option<&'a [u8]> {
    let blob = blob.as_ref().filter(|blob| !blob.data.is_null())?;
    Some(core::slice::from_raw_parts(blob.data, blob.size as usize))
}
/// Gibt etwas zurück, das der Aufrufer mit `LocalFree` freigibt.
unsafe fn local(bytes: &[u8]) -> Option<*mut u8> {
    let block = LocalAlloc(0, bytes.len().max(1));
    if block.is_null() {
        return None;
    }
    block.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
    Some(block)
}
unsafe fn give(bytes: &[u8], out: &mut Blob) -> bool {
    let Some(data) = local(bytes) else { return false };
    *out = Blob { size: bytes.len() as u32, data };
    true
}

/// Der Schlüssel des Kontos oder des Rechners, bis er nicht mehr gebraucht wird
struct Master([u8; 32]);
impl Drop for Master {
    fn drop(&mut self) {
        wipe(&mut self.0);
    }
}
impl Master {
    fn get(flags: u32) -> Result<Self, u32> {
        let mut key = Master([0; 32]);
        match unsafe { NyuQueryGuard(if flags & LOCAL_MACHINE != 0 { GUARD_MACHINE } else { GUARD_USER }, key.0.as_mut_ptr()) } {
            Status::SUCCESS => Ok(key),
            Status::NO_SUCH_LOGON_SESSION => Err(OTHER_KEY),
            status => Err(unsafe { RtlNtStatusToDosError(status) }),
        }
    }
    /// Steht offen dabei und sagt nur, welcher Schlüssel es war.
    fn name(&self) -> [u8; 16] {
        let sum = Hmac::<Sha512>::of(&self.0, &[b"Name"]);
        core::array::from_fn(|at| sum[at])
    }
    /// Einer zum Verschließen und einer für die Unterschrift, mit jedem Salz andere. `more` kennt nur das Programm.
    fn keys(&self, salt: &[u8], more: &[u8]) -> [u8; 64] {
        Hmac::<Sha512>::of(&self.0, &[b"Daten", salt, more])
    }
}
/// Unterschrieben ist alles hinter der Kennung des Anbieters, die prüft auch Windows nicht.
fn sign(keys: &[u8; 64], salt: &[u8], covered: &[u8]) -> Hmac<Sha512> {
    let mut sum = Hmac::<Sha512>::new(&keys[32..]);
    sum.add(salt);
    sum.add(covered);
    sum
}

fn seal(data: &[u8], about: &[u16], more: &[u8], flags: u32) -> Result<Vec<u8>, u32> {
    let (master, mut random) = (Master::get(flags)?, [0u8; 64]);
    if unsafe { NtQuerySystemInformation(nt::SYSTEM_RANDOM, random.as_mut_ptr(), 64, null_mut()) } != Status::SUCCESS {
        return Err(0x8009_0020); // NTE_FAIL
    }
    let (salt, sum_salt) = random.split_at(32);
    let mut out = HEAD.to_vec();
    let number = |out: &mut Vec<u8>, value: u32| out.extend(value.to_le_bytes());
    number(&mut out, 1);
    out.extend(master.name());
    number(&mut out, flags & (LOCAL_MACHINE | AUDIT));
    number(&mut out, 2 * about.len() as u32);
    out.extend(about.iter().flat_map(|unit| unit.to_le_bytes()));
    CIPHER.iter().for_each(|value| number(&mut out, *value));
    number(&mut out, 32);
    out.extend(salt);
    number(&mut out, 0);
    SUM.iter().for_each(|value| number(&mut out, *value));
    number(&mut out, 32);
    out.extend(sum_salt);
    // Aufgefüllt nach PKCS #7. Der Schlüssel gilt nur für dieses eine Mal, deshalb darf der Anfang immer derselbe sein.
    let (pad, mut keys) = (16 - data.len() % 16, master.keys(salt, more));
    number(&mut out, u32::try_from(data.len() + pad).map_err(|_| INVALID)?);
    let start = out.len();
    out.extend(data);
    out.resize(out.len() + pad, pad as u8);
    Aes::new(&keys[..32]).cbc_encrypt(&mut [0; 16], &mut out[start..]);
    let sum = sign(&keys, sum_salt, &out[20..]).finish();
    number(&mut out, 64);
    out.extend(sum);
    wipe(&mut keys);
    Ok(out)
}

/// Liest der Reihe nach. Jede Länge kommt vom Aufrufer und kann falsch sein.
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Result<&'a [u8], u32> {
        let (part, rest) = self.0.split_at_checked(count).ok_or(INVALID_DATA)?;
        self.0 = rest;
        Ok(part)
    }
    fn number(&mut self) -> Result<u32, u32> {
        self.take(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    }
    fn part(&mut self) -> Result<&'a [u8], u32> {
        let count = self.number()? as usize;
        self.take(count)
    }
}
/// Daten und Beschreibung
fn open<'a>(sealed: &'a [u8], more: &[u8]) -> Result<(Vec<u8>, &'a [u8]), u32> {
    let mut reader = Reader(sealed);
    let version = reader.number()?;
    reader.take(16)?;
    if version != 1 || reader.number()? != 1 {
        return Err(INVALID_DATA);
    }
    let (name, flags, about) = (reader.take(16)?, reader.number()?, reader.part()?);
    let cipher = [reader.number()?, reader.number()?];
    let (salt, _) = (reader.part()?, reader.part()?);
    let kind = [reader.number()?, reader.number()?];
    let (sum_salt, data) = (reader.part()?, reader.part()?);
    let covered = &sealed[20..sealed.len() - reader.0.len()];
    let sum = reader.part()?;
    // Erst wenn alle Längen aufgehen, zählt der Inhalt.
    if cipher[0] != CIPHER[0] || kind[0] != SUM[0] {
        return Err(BAD_ALGORITHM);
    }
    if cipher != CIPHER || kind != SUM {
        return Err(INVALID_DATA);
    }
    let master = Master::get(flags)?;
    if master.name() != name {
        return Err(OTHER_KEY);
    }
    let mut keys = master.keys(salt, more);
    let mut plain = Vec::new();
    if sign(&keys, sum_salt, covered).fits(sum) && !data.is_empty() && data.len() % 16 == 0 {
        plain.extend(data);
        Aes::new(&keys[..32]).cbc_decrypt(&mut [0; 16], &mut plain);
    }
    wipe(&mut keys);
    // Die Unterschrift stimmt, also ist auch das Ende von uns. Trotzdem nachsehen.
    let pad = plain.last().map_or(0, |last| usize::from(*last));
    if pad == 0 || pad > 16 || about.len() % 2 != 0 {
        return Err(INVALID_DATA);
    }
    plain.truncate(plain.len() - pad);
    Ok((plain, about))
}

/// Nach dem Benutzer fragt hier nie ein Fenster, das tut auch Windows ab Werk nicht mehr. `prompt` bleibt deshalb ohne Wirkung.
#[bridge::export]
pub unsafe extern "system" fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, _: u64, _: u64, flags: u32, out: *mut Blob) -> i32 {
    let (Some(data), Some(out)) = (bytes(data), out.as_mut()) else { return fail(INVALID) };
    if flags & SYNC != 0 {
        *out = Blob { size: 0, data: null_mut() };
        return 1;
    }
    // Eine Beschreibung steht immer da, notfalls eine leere, samt der Null am Ende.
    let about = if about.is_null() { &[0][..] } else { core::slice::from_raw_parts(about, (0..).take_while(|&at| *about.add(at) != 0).count() + 1) };
    match seal(data, about, bytes(more).unwrap_or(&[]), flags) {
        Ok(sealed) if give(&sealed, out) => 1,
        Ok(_) => fail(8),
        Err(error) => fail(error),
    }
}
#[bridge::export]
pub unsafe extern "system" fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, _: u64, _: u64, _: u32, out: *mut Blob) -> i32 {
    let (Some(sealed), Some(out)) = (bytes(data).filter(|data| data.len() >= SHORTEST as usize), out.as_mut()) else { return fail(INVALID) };
    let (mut plain, text) = match open(sealed, bytes(more).unwrap_or(&[])) {
        Ok(found) => found,
        Err(error) => return fail(error),
    };
    let fine = give(&plain, out);
    wipe(&mut plain);
    if !fine {
        return fail(8);
    }
    if let Some(about) = about.as_mut() {
        // Fremde Daten kommen hier nicht an, sie wären nicht unterschrieben. Eine Null am Ende schadet trotzdem nicht.
        let mut text = text.to_vec();
        text.extend([0; 2]);
        let Some(text) = local(&text) else {
            LocalFree(out.data);
            *out = Blob { size: 0, data: null_mut() };
            return fail(8);
        };
        *about = text.cast();
    }
    1
}

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn SystemFunction040(data: *mut u8, size: u32, flags: u32) -> Status;
    fn SystemFunction041(data: *mut u8, size: u32, flags: u32) -> Status;
}
unsafe fn done(status: Status) -> i32 {
    if status == Status::SUCCESS {
        return 1;
    }
    set_last_error(RtlNtStatusToDosError(status));
    0
}
#[bridge::export]
pub unsafe extern "system" fn CryptProtectMemory(data: *mut u8, size: u32, flags: u32) -> i32 {
    done(SystemFunction040(data, size, flags))
}
#[bridge::export]
pub unsafe extern "system" fn CryptUnprotectMemory(data: *mut u8, size: u32, flags: u32) -> i32 {
    done(SystemFunction041(data, size, flags))
}
