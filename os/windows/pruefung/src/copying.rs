// SPDX-License-Identifier: GPL-2.0-or-later
//! Kopieren mit Fortschritt und Abbruch, bekannte Ordner. Läuft auch auf echtem Windows, dort im Ordner für Vorübergehendes.
use crate::{say, wide};
use alloc::{string::String, vec, vec::Vec};
use core::ptr::null;

type Routine = unsafe extern "system" fn(nt::Word, nt::Word, nt::Word, nt::Word, u32, u32, nt::Word, nt::Word, nt::Word) -> u32;
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CopyFileExW(from: *const u16, to: *const u16, routine: Option<Routine>, data: u64, cancel: *const i32, flags: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetLastError() -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(kind: *const u8, flags: u32, token: u64, path: *mut *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
}

pub unsafe fn store(path: &str, data: &[u8]) {
    // GENERIC_WRITE, CREATE_ALWAYS
    let file = CreateFileW(wide(path).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    assert_ne!(file, u64::MAX, "{path}: Fehler {}", GetLastError());
    let mut count = 0;
    assert!(WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len());
    CloseHandle(file);
}
pub unsafe fn load(path: &str) -> Option<Vec<u8>> {
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let (mut all, mut part, mut count) = (Vec::new(), vec![0u8; 65536], 0);
    while ReadFile(file, part.as_mut_ptr(), 65536, &mut count, 0) != 0 && count > 0 {
        all.extend_from_slice(&part[..count as usize]);
    }
    CloseHandle(file);
    Some(all)
}
pub unsafe fn exists(path: &str) -> bool {
    GetFileAttributesW(wide(path).as_ptr()) != u32::MAX
}

/// Was der Zuschauer gesehen hat, und wann er was antwortet
struct Seen {
    calls: Vec<(u64, u64, u32, u32)>,
    answer: u32,
    /// Ab so vielen kopierten Bytes
    after: u64,
}
#[bridge::callback]
unsafe extern "system" fn watch(size: u64, copied: u64, stream: u64, stream_copied: u64, number: u32, reason: u32, from: u64, to: u64,
    data: u64) -> u32 {
    let seen = &mut *(data as *mut Seen);
    assert!((stream, stream_copied) == (size, copied) && from != 0 && to != 0 && from != to);
    seen.calls.push((size, copied, number, reason));
    if copied >= seen.after { seen.answer } else { 0 }
}

pub unsafe fn run() {
    let mut buffer = [0u16; 300];
    let count = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
    let folder = String::from_utf16_lossy(&buffer[..count]) + "nyu-kopie";
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    let path = |name: &str| alloc::format!("{folder}\\{name}");
    let (from, to, empty) = (path("von.bin"), path("nach.bin"), path("leer.bin"));
    let data: Vec<u8> = (0..5_300_001u32).map(|at| (at.wrapping_mul(0x9e37_79b1) >> 24) as u8).collect();
    store(&from, &data);
    store(&empty, &[]);
    let copy = |from: &str, answer: u32, after: u64, cancel: *const i32, flags: u32| {
        let mut seen = Seen { calls: Vec::new(), answer, after };
        let done = CopyFileExW(wide(from).as_ptr(), wide(&to).as_ptr(), Some(watch), &raw mut seen as u64, cancel, flags);
        let error = if done != 0 { 0 } else { GetLastError() };
        (error, seen.calls)
    };
    let size = data.len() as u64;
    // Ganz durch: Am Anfang steht der Datenstrom mit 0 Bytes, am Ende alles.
    let (error, calls) = copy(&from, 0, 0, null(), 0);
    assert!(error == 0 && load(&to).as_deref() == Some(&data[..]));
    assert_eq!(calls[0], (size, 0, 1, 1));
    assert!(calls.len() > 2 && calls[1..].iter().all(|call| (call.0, call.2, call.3) == (size, 1, 0)));
    assert!(calls.windows(2).all(|two| two[0].1 < two[1].1) && calls.last().unwrap().1 == size);
    // Nicht ersetzen
    assert_eq!(copy(&from, 0, 0, null(), 1), (80, Vec::new()));
    // Will nichts mehr hören, bekommt aber die ganze Kopie.
    let (error, calls) = copy(&from, 3, 0, null(), 0);
    assert!(error == 0 && calls.len() == 1 && load(&to).as_deref() == Some(&data[..]));
    // Mittendrin abgebrochen: Es bleibt nichts liegen.
    let (error, calls) = copy(&from, 1, 1, null(), 0);
    assert!(error == 1235 && calls.len() == 2 && !exists(&to), "{error} {calls:?}");
    assert!(copy(&from, 1, 0, null(), 0).0 == 1235 && !exists(&to));
    // Der Schalter von außen
    let stop = 1;
    assert!(copy(&from, 0, 0, &stop, 0).0 == 1235 && !exists(&to));
    // Auch angehalten bleibt bei Windows nichts liegen, selbst mit COPY_FILE_RESTARTABLE.
    for flags in [0, 2] {
        assert!(copy(&from, 2, 1, null(), flags).0 == 1235 && !exists(&to), "{flags}");
    }
    // Leere Datei
    let (error, calls) = copy(&empty, 0, 0, null(), 0);
    assert!(error == 0 && load(&to).is_some_and(|data| data.is_empty()), "{error}");
    assert_eq!(calls, [(0, 0, 1, 1)]);
    for file in [&from, &to, &empty] {
        assert!(DeleteFileW(wide(file).as_ptr()) != 0);
    }
    assert!(RemoveDirectoryW(wide(&folder).as_ptr()) != 0);
    known();
    say!("Kopieren: OK");
}
/// Dokumente, Downloads und die anderen
unsafe fn known() {
    let kinds: [[u8; 16]; 6] = [
        [0xd0, 0x9a, 0xd3, 0xfd, 0x8f, 0x23, 0xaf, 0x46, 0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7],
        [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b],
        [0x30, 0x81, 0xe2, 0x33, 0x1e, 0x4e, 0x76, 0x46, 0x83, 0x5a, 0x98, 0x39, 0x5c, 0x3b, 0xc3, 0xbb],
        [0x71, 0xd5, 0xd8, 0x4b, 0x19, 0x6d, 0xd3, 0x48, 0xbe, 0x97, 0x42, 0x22, 0x20, 0x08, 0x0e, 0x43],
        [0x1d, 0x9b, 0x98, 0x18, 0xb5, 0x99, 0x5b, 0x45, 0x84, 0x1c, 0xab, 0x7c, 0x74, 0xe4, 0xdd, 0xfc],
        // Programme, die sich nur ein Benutzer installiert
        [0xe2, 0xae, 0xd7, 0x5c, 0x19, 0x22, 0x67, 0x4a, 0xb8, 0x5d, 0x6c, 0x9c, 0xe1, 0x56, 0x60, 0xcb],
    ];
    let mut all = Vec::new();
    for kind in kinds {
        let mut path = core::ptr::null_mut();
        assert_eq!(SHGetKnownFolderPath(kind.as_ptr(), 0, 0, &mut path), 0);
        let length = (0..).position(|at| path.add(at).read() == 0).unwrap();
        let text = String::from_utf16_lossy(core::slice::from_raw_parts(path, length));
        CoTaskMemFree(path);
        assert!(exists(&text) && !all.contains(&text), "{text}");
        all.push(text);
    }
    let mut path = 1 as *mut u16;
    assert!(SHGetKnownFolderPath([7u8; 16].as_ptr(), 0, 0, &mut path) == 0x8007_0002 && path.is_null());
}
