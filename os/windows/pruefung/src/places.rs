// SPDX-License-Identifier: GPL-2.0-or-later
//! Eigene Ordner verlegen. Das stellt wirklich um, deshalb nie auf echtem Windows ausführen.
use crate::{copying::{exists, load, store}, say, wide};
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetKnownFolderPath(kind: *const u8, flags: u32, token: u64, path: *mut *mut u16) -> u32;
    fn SHSetKnownFolderPath(kind: *const [u8; 16], flags: u32, token: u64, path: *const u16) -> u32;
    fn SHGetFolderPathW(window: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoTaskMemFree(memory: *mut u16);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}

const DOCUMENTS: [u8; 16] = [0xd0, 0x9a, 0xd3, 0xfd, 0x8f, 0x23, 0xaf, 0x46, 0xad, 0xb4, 0x6c, 0x85, 0x48, 0x03, 0x69, 0xc7];
const DOWNLOADS: [u8; 16] = [0x90, 0xe2, 0x4d, 0x37, 0x3f, 0x12, 0x65, 0x45, 0x91, 0x64, 0x39, 0xc4, 0x92, 0x5e, 0x46, 0x7b];
const PICTURES: [u8; 16] = [0x30, 0x81, 0xe2, 0x33, 0x1e, 0x4e, 0x76, 0x46, 0x83, 0x5a, 0x98, 0x39, 0x5c, 0x3b, 0xc3, 0xbb];
/// Bilder\Screenshots
const SCREENSHOTS: [u8; 16] = [0x81, 0xde, 0xbe, 0xb7, 0x94, 0xdf, 0x82, 0x46, 0xa7, 0xd8, 0x57, 0xa5, 0x26, 0x20, 0xb8, 0x6f];
/// Windows selbst, das bleibt, wo es ist.
const WINDOWS: [u8; 16] = [0x04, 0xf4, 0x8b, 0xf3, 0x43, 0x1d, 0xf2, 0x42, 0x93, 0x05, 0x67, 0xde, 0x0b, 0x28, 0xfc, 0x23];
const BAD: u32 = 0x8007_0057;

unsafe fn text(path: *const u16) -> String {
    let length = (0..).position(|at| path.add(at).read() == 0).unwrap();
    String::from_utf16_lossy(core::slice::from_raw_parts(path, length))
}
unsafe fn place(kind: &[u8; 16]) -> Result<String, u32> {
    let mut path = core::ptr::null_mut();
    match SHGetKnownFolderPath(kind.as_ptr(), 0, 0, &mut path) {
        0 => {
            let found = text(path);
            CoTaskMemFree(path);
            Ok(found)
        }
        error => Err(error),
    }
}
/// Wert und Art unter „User Shell Folders“ oder „Shell Folders“
unsafe fn stored(key: &str, name: &str) -> (u32, String) {
    let (mut kind, mut data, mut size) = (0, [0u16; 260], 520);
    let key = format!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\{key}");
    // RRF_RT_ANY, RRF_NOEXPAND
    assert_eq!(RegGetValueW(0xffff_ffff_8000_0001, wide(&key).as_ptr(), wide(name).as_ptr(), 0x1000_ffff, &mut kind, data.as_mut_ptr().cast(), &mut size), 0, "{key} {name}");
    (kind, text(data.as_ptr()))
}

pub unsafe fn run() {
    let set = |kind: &[u8; 16], flags: u32, path: &str| SHSetKnownFolderPath(kind, flags, 0, wide(path).as_ptr());
    let mut buffer = [0u16; 300];
    GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), buffer.as_mut_ptr(), 300);
    let home = text(buffer.as_ptr());
    GetTempPathW(300, buffer.as_mut_ptr());
    let new = format!("{}orte", text(buffer.as_ptr()));
    CreateDirectoryW(wide(&new).as_ptr(), 0);

    // Ab Werk steht beides schon da.
    const NAME: &str = "{374DE290-123F-4565-9164-39C4925E467B}";
    let old = place(&DOWNLOADS).unwrap();
    assert_eq!(stored("User Shell Folders", NAME), (2, r"%USERPROFILE%\Downloads".into()));
    assert_eq!(stored("Shell Folders", NAME), (1, old.clone()));

    assert_eq!(set(&DOWNLOADS, 0, &new), 0);
    assert_eq!(place(&DOWNLOADS).as_ref(), Ok(&new));
    let short = format!("%USERPROFILE%{}", new.strip_prefix(&home).unwrap());
    assert_eq!(stored("User Shell Folders", NAME), (2, short));
    assert_eq!(stored("Shell Folders", NAME), (1, new.clone()));
    // KF_FLAG_DONT_UNEXPAND
    assert_eq!(set(&DOWNLOADS, 0x2000, &new), 0);
    assert_eq!(stored("User Shell Folders", NAME).1, new);
    assert_eq!(place(&DOWNLOADS).as_ref(), Ok(&new));
    // Was abgelehnt wird, ändert nichts.
    assert_eq!(set(&DOWNLOADS, 0, &format!(r"{new}\fehlt")), 0x8007_0002);
    for path in ["Downloads", r"\Downloads", r"%USERPROFILE%\Downloads", ""] {
        assert_eq!(set(&DOWNLOADS, 0, path), BAD, "{path}");
    }
    assert_eq!(SHSetKnownFolderPath(&DOWNLOADS, 0, 0, core::ptr::null()), BAD);
    assert_eq!(set(&WINDOWS, 0, &new), BAD);
    assert_eq!(set(&[7; 16], 0, &new), BAD);
    assert_eq!(place(&DOWNLOADS).as_ref(), Ok(&new));
    // Fehlt der Ordner, kommt er nicht heimlich woanders wieder.
    assert!(RemoveDirectoryW(wide(&new).as_ptr()) != 0);
    assert_eq!(place(&DOWNLOADS), Err(0x8007_0002));
    assert!(!exists(&new));
    assert_eq!(set(&DOWNLOADS, 0, &old), 0);
    assert_eq!(place(&DOWNLOADS), Ok(old));
    assert_eq!(stored("User Shell Folders", NAME), (2, r"%USERPROFILE%\Downloads".into()));

    // Was in „Bilder“ liegt, zieht mit.
    let old = place(&PICTURES).unwrap();
    CreateDirectoryW(wide(&new).as_ptr(), 0);
    CreateDirectoryW(wide(&format!(r"{new}\Screenshots")).as_ptr(), 0);
    assert_eq!(set(&PICTURES, 0, &new), 0);
    assert_eq!(place(&SCREENSHOTS), Ok(format!(r"{new}\Screenshots")));
    assert_eq!(set(&PICTURES, 0, &old), 0);
    for path in [format!(r"{new}\Screenshots"), new] {
        assert!(RemoveDirectoryW(wide(&path).as_ptr()) != 0);
    }
    say!("orte: OK");
}

/// Legt an, was gleich mit umzieht.
pub unsafe fn fill() {
    let path = place(&DOCUMENTS).unwrap();
    assert!(path.starts_with("C:"), "{path}");
    CreateDirectoryW(wide(&format!(r"{path}\umzug")).as_ptr(), 0);
    store(&format!(r"{path}\umzug\eins.txt"), b"eins");
    store(&format!(r"{path}\umzug\leer.txt"), b"");
    let long: Vec<u8> = (0..600_000u32).map(|at| (at * 7 >> 3) as u8).collect();
    store(&format!(r"{path}\lang.bin"), &long);
}
/// Liegt alles auf diesem Laufwerk und nur dort?
pub unsafe fn look(letter: &str) {
    let path = place(&DOCUMENTS).unwrap();
    assert!(path.starts_with(letter), "{path}");
    let mut other = [0u16; 260];
    assert!(SHGetFolderPathW(0, 5, 0, 0, other.as_mut_ptr()) == 0 && text(other.as_ptr()) == path);
    let long = load(&format!(r"{path}\lang.bin")).unwrap();
    assert!(long.len() == 600_000 && long.iter().enumerate().all(|(at, &byte)| byte == (at * 7 >> 3) as u8));
    assert_eq!(load(&format!(r"{path}\umzug\eins.txt")).unwrap(), b"eins");
    assert!(load(&format!(r"{path}\umzug\leer.txt")).unwrap().is_empty());
    let mut home = [0u16; 300];
    GetEnvironmentVariableW(wide("USERPROFILE").as_ptr(), home.as_mut_ptr(), 300);
    let usual = format!(r"{}\Dokumente", text(home.as_ptr()));
    assert!(usual == path || !exists(&usual), "Am alten Ort ist noch etwas.");
    say!("umzug: OK");
}
/// Wohin kommen neue Programme?
pub unsafe fn programs(letter: &str) {
    let mut path = [0u16; 300];
    GetEnvironmentVariableW(wide("ProgramFiles").as_ptr(), path.as_mut_ptr(), 300);
    let wanted = format!(r"{letter}\Programme");
    assert_eq!(text(path.as_ptr()), wanted);
    for number in [0x26, 0x2a] {
        assert_eq!(SHGetFolderPathW(0, number, 0, 0, path.as_mut_ptr()), 0);
        assert_eq!(text(path.as_ptr()), wanted);
    }
    // Hinein schreibt nur, wer Administratorrechte hat.
    assert!(CreateDirectoryW(wide(&format!(r"{wanted}\frei")).as_ptr(), 0) == 0);
}
