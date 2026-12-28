// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel, die `ncrypt` aufhebt. Das läuft nur in NyuOS, auf echtem Windows bliebe dabei etwas liegen.
use crate::{say, vault::*, wide};
use alloc::{format, string::String, vec, vec::Vec};
use client::kernel32::*;
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "ncrypt", kind = "raw-dylib")]
extern "system" {
    fn NCryptEnumKeys(provider: u64, scope: *const u16, found: *mut *mut Named, state: *mut *mut u8, flags: u32) -> u32;
    fn NCryptEnumStorageProviders(count: *mut u32, list: *mut *mut [*const u16; 2], flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetFileSecurityW(name: *const u16, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor: *const u8, revision: u32, parts: u32, text: *mut *mut u16, length: *mut u32) -> i32;
}
/// NCryptKeyName
#[repr(C)]
struct Named {
    name: *const u16,
    algorithm: *const u16,
    old_kind: u32,
    flags: u32,
}
const MACHINE: u32 = 0x20;
const OVERWRITE: u32 = 0x80;
const PERSIST: u32 = 0x8000_0000;
const EXISTS: u32 = 0x8009_000f;
const OTHER_STATE: u32 = 0x8009_000b;
const NOT_THERE: u32 = 0x8009_0016;
const NOT_SUPPORTED: u32 = 0x8009_0029;
const NO_MORE: u32 = 0x8009_002a;

unsafe fn create(provider: u64, algorithm: &str, name: &str, flags: u32) -> (u32, u64) {
    let mut key = 0;
    (NCryptCreatePersistedKey(provider, &mut key, wide(algorithm).as_ptr(), wide(name).as_ptr(), 0, flags), key)
}
unsafe fn open(provider: u64, name: &str, flags: u32) -> (u32, u64) {
    let mut key = 0;
    (NCryptOpenKey(provider, &mut key, wide(name).as_ptr(), 0, flags), key)
}
unsafe fn names(provider: u64, flags: u32) -> Vec<String> {
    let (mut state, mut all) = (null_mut(), Vec::new());
    loop {
        let mut found = null_mut();
        match NCryptEnumKeys(provider, null(), &mut found, &mut state, flags) {
            0 => all.push(format!("{} {}", text((*found).name), text((*found).algorithm))),
            error => {
                assert!(error == NO_MORE, "{error:x}");
                break;
            }
        }
        NCryptFreeBuffer(found.cast());
    }
    NCryptFreeBuffer(state);
    all.sort();
    all
}
unsafe fn path(key: u64, folder: &str) -> String {
    let mut place = [0u16; 300];
    let count = GetEnvironmentVariableW(wide(folder).as_ptr(), place.as_mut_ptr(), 300) as usize;
    let name = property(key, "Unique Name").unwrap();
    let name: Vec<u16> = name.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|&unit| unit != 0).collect();
    format!("{}\\Microsoft\\Crypto\\Keys\\{}", String::from_utf16(&place[..count]).unwrap(), String::from_utf16(&name).unwrap())
}
unsafe fn file(path: &str, new: Option<&[u8]>) -> Vec<u8> {
    let (access, how) = if new.is_some() { (0x4000_0000, 2) } else { (0x8000_0000, 3) };
    let file = CreateFileW(wide(path).as_ptr(), access, 7, 0, how, 0, 0);
    assert!(file != u64::MAX, "{path}");
    let (mut data, mut count) = (vec![0u8; 1 << 16], 0);
    match new {
        Some(new) => assert!(WriteFile(file, new.as_ptr(), new.len() as u32, &mut count, 0) != 0),
        None => assert!(ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0) != 0),
    }
    CloseHandle(file);
    data.truncate(count as usize);
    data
}
unsafe fn is_there(path: &str) -> bool {
    GetFileAttributesW(wide(path).as_ptr()) != u32::MAX
}
fn contains(all: &[u8], part: &[u8]) -> bool {
    all.windows(part.len()).any(|window| window == part)
}

pub unsafe fn run() {
    let mut provider = 0;
    assert!(NCryptOpenStorageProvider(&mut provider, null(), 0) == 0);
    let (mut count, mut list) = (0, null_mut());
    assert!(NCryptEnumStorageProviders(&mut count, &mut list, 0) == 0 && count == 1 && text((*list)[0]) == "Microsoft Software Key Storage Provider");
    NCryptFreeBuffer(list.cast());
    let before = (names(provider, 0), names(provider, MACHINE));

    // Anlegen, zumachen, wieder öffnen. Groß und klein ist beim Namen gleich.
    let name = "Prüfschlüssel \\ Mühle";
    let (status, key) = create(provider, "RSA", name, 0);
    assert!(status == 0 && open(provider, name, 0).0 == NOT_THERE, "{status:x}");
    assert!(set(key, "Export Policy", 2) == 0 && set(key, "Key Usage", 3) == 0 && NCryptFinalizeKey(key, 0) == 0);
    let (public, secret, place) = (export(key, "RSAPUBLICBLOB").unwrap(), export(key, "RSAPRIVATEBLOB").unwrap(), path(key, "APPDATA"));
    assert!(property(key, "Modified").is_ok_and(|time| time.len() == 8));
    NCryptFreeObject(key);
    let (status, key) = open(provider, "PRÜFSCHLÜSSEL \\ mühle", 0);
    assert!(status == 0 && shown(key, "Name") == format!("„{name}|“") && shown(key, "Length") == "00040000", "{status:x} {}", shown(key, "Name"));
    assert!(shown(key, "Export Policy") == "02000000" && shown(key, "Key Usage") == "03000000" && export(key, "RSAPUBLICBLOB").unwrap() == public);
    assert!(NCryptFinalizeKey(key, 0) == 0x8009_0026 && export(key, "RSAPRIVATEBLOB").unwrap() == secret);
    // Auf dem Datenträger steht davon nichts lesbar.
    let sealed = file(&place, None);
    for part in [&public[27..60], &secret[secret.len() - 40..], b"RSA2", &name.encode_utf16().take(8).flat_map(u16::to_le_bytes).collect::<Vec<_>>()] {
        assert!(!contains(&sealed, part));
    }
    // Die Rechte nachträglich enger machen gilt auch nach dem Schließen.
    let policy = 0u32;
    assert!(NCryptSetProperty(key, wide("Export Policy").as_ptr(), (&raw const policy).cast(), 4, PERSIST) == 0);
    NCryptFreeObject(key);
    let (_, key) = open(provider, name, 0);
    assert!(shown(key, "Export Policy") == "00000000" && export(key, "RSAPRIVATEBLOB") == Err(NOT_SUPPORTED));
    NCryptFreeObject(key);

    // Überschreiben nur auf Wunsch, und der alte bleibt, bis der neue fertig ist.
    assert!(create(provider, "RSA", name, 0).0 == EXISTS);
    let (status, key) = create(provider, "ECDH_P256", name, OVERWRITE);
    let old = open(provider, name, 0);
    assert!(status == 0 && old.0 == 0 && export(old.1, "RSAPUBLICBLOB").unwrap() == public);
    NCryptFreeObject(old.1);
    assert!(NCryptFinalizeKey(key, 0) == 0);
    NCryptFreeObject(key);
    let (_, key) = open(provider, name, 0);
    assert!(shown(key, "Algorithm Name") == "„ECDH_P256|“");
    NCryptFreeObject(key);

    // Curve25519 und einer, der sich von zwei Seiten gleichzeitig anlegen lässt: Der Zweite kommt zu spät.
    let ((_, key), (_, late)) = (create(provider, "ECDH", "Kurve", 0), create(provider, "AES", "kurve", 0));
    let curve = wide("curve25519");
    assert!(NCryptSetProperty(key, wide("ECCCurveName").as_ptr(), curve.as_ptr().cast(), 2 * curve.len() as u32, 0) == 0 && NCryptFinalizeKey(key, 0) == 0);
    assert!(NCryptFinalizeKey(late, 0) == EXISTS);
    let public = export(key, "ECCPUBLICBLOB").unwrap();
    NCryptFreeObject(key);
    NCryptFreeObject(late);
    let (_, key) = open(provider, "Kurve", 0);
    assert!(export(key, "ECCPUBLICBLOB").unwrap() == public && shown(key, "ECCCurveName") == "„curve25519|“");
    NCryptFreeObject(key);

    // Beim Einlesen gleich mit Namen, und für den ganzen Rechner
    let named = wide("Rechner");
    let list = [Buffer { length: 2 * named.len() as u32, kind: 45, data: named.as_ptr().cast() }];
    let parameters = Buffers { version: 0, count: 1, list: list.as_ptr() };
    let mut key = 0;
    let blob = unhex(CURVE);
    let status = NCryptImportKey(provider, 0, wide("ECCPRIVATEBLOB").as_ptr(), &parameters, &mut key, blob.as_ptr(), blob.len() as u32, MACHINE);
    assert!(status == 0 && shown(key, "Key Type") == "20000000", "{status:x}");
    let machine = path(key, "ProgramData");
    NCryptFreeObject(key);
    assert!(open(provider, "Rechner", 0).0 == NOT_THERE);
    let (status, key) = open(provider, "Rechner", MACHINE);
    let (hash, mut signature, mut count) = ([7u8; 32], [0u8; 64], 0);
    assert!(status == 0 && NCryptSignHash(key, null(), hash.as_ptr(), 32, signature.as_mut_ptr(), 64, &mut count, 0) == 0);
    let (_, public) = import(provider, "ECCPUBLICBLOB", &export(key, "ECCPUBLICBLOB").unwrap(), 0);
    assert!(NCryptVerifySignature(public, null(), hash.as_ptr(), 32, signature.as_ptr(), 64, 0) == 0);
    NCryptFreeObject(public);
    // Diese Datei dürfen nur der Ersteller, das System und Administratoren anfassen, denn verschlossen ist sie für jeden auf dem Rechner.
    let (mut descriptor, mut needed, mut rights) = ([0u64; 64], 0, null_mut());
    assert!(GetFileSecurityW(wide(&machine).as_ptr(), 4, descriptor.as_mut_ptr().cast(), 512, &mut needed) != 0);
    assert!(ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor.as_ptr().cast(), 1, 4, &mut rights, null_mut()) != 0);
    let rights = text(rights);
    let (list, own) = (rights.split_once('(').map_or("", |(_, list)| list), rights.matches("(A;;FA;;;").count());
    assert!(own == 3 && rights.matches('(').count() == 3 && list.contains(";SY)") && list.contains(";BA)") && list.contains("S-1-5-21-"), "{rights}");

    let (own, whole) = (names(provider, 0), names(provider, MACHINE));
    assert!(own.len() == before.0.len() + 2 && own.contains(&"Kurve ECDH".into()) && own.contains(&format!("{name} ECDH_P256")), "{own:?}");
    assert!(whole.len() == before.1.len() + 1 && whole.contains(&"Rechner ECDSA_P256".into()), "{whole:?}");

    // Eine Rückfrage vor dem Benutzen gibt es nicht. Wer sie verlangt, erfährt das, statt sich darauf zu verlassen.
    let (_, asks) = create(provider, "RSA", "Mit Rückfrage", 0);
    let policy = [1u32, 1, 0, 0, 0, 0, 0, 0];
    assert!(NCryptSetProperty(asks, wide("UI Policy").as_ptr(), policy.as_ptr().cast(), 32, 0) == NOT_SUPPORTED);
    NCryptFreeObject(asks);

    // Beschädigt heißt nicht verschwunden.
    let mut broken = sealed.clone();
    let middle = broken.len() / 2;
    broken[middle] ^= 1;
    for bytes in [&broken[..], &sealed[..30], &[]] {
        file(&place, Some(bytes));
        assert!(open(provider, name, 0).0 == OTHER_STATE && !names(provider, 0).contains(&format!("{name} ECDH_P256")));
    }
    // Eine ältere, heile Fassung geht wieder auf.
    file(&place, Some(&sealed));
    for (name, flags, place) in [(name, 0, &place), ("Kurve", 0, &String::new()), ("Rechner", MACHINE, &machine)] {
        if flags != 0 {
            NCryptFreeObject(key);
        }
        let (status, key) = open(provider, name, flags);
        assert!(status == 0 && NCryptDeleteKey(key, 0) == 0 && NCryptIsKeyHandle(key) == 0, "{name} {status:x}");
        assert!(open(provider, name, flags).0 == NOT_THERE && (place.is_empty() || !is_there(place)));
    }
    assert!((names(provider, 0), names(provider, MACHINE)) == before && NCryptFreeObject(provider) == 0);
    say!("Aufbewahrte Schlüssel: OK");
}
