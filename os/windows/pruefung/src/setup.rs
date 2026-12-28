// SPDX-License-Identifier: GPL-2.0-or-later
//! Spielt eine Installation nach. Was der Kernel dabei mitschreibt, prüft danach sein Selbsttest. Nur in NyuOS.
use crate::api::CreateProcessW;
use crate::{copying::{exists, load, store}, say, wide};
use alloc::{format, string::String};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn MapViewOfFile(section: u64, access: u32, high: u32, low: u32, size: u64) -> u64;
    fn UnmapViewOfFile(view: u64) -> i32;
    fn FindFirstFileW(name: *const u16, data: *mut [u32; 148]) -> u64;
    fn GetLastError() -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, below: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const FOLDER: &str = r"C:\Benutzer\Nutzer\Spur";

unsafe fn start(program: &str, mode: &str) {
    let (mut startup, mut result, mut code) = ([0u64; 13], [0u64; 3], 0);
    startup[0] = 104;
    let mut line = wide(&format!("\"{program}\" {mode}"));
    assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut result) != 0, "{program}: Fehler {}", GetLastError());
    assert!(WaitForSingleObject(result[0], 10_000) == 0 && GetExitCodeProcess(result[0], &mut code) != 0 && code == 0, "{program} {mode}: {code}");
    result[..2].iter().for_each(|&handle| assert!(CloseHandle(handle) != 0));
}
unsafe fn folder(name: &str) {
    assert!(CreateDirectoryW(wide(&format!(r"{FOLDER}\{name}")).as_ptr(), 0) != 0, "{name}: Fehler {}", GetLastError());
}
unsafe fn rename(from: &str, to: &str) {
    let path = |name: &str| wide(&format!(r"{FOLDER}\{name}"));
    assert!(MoveFileExW(path(from).as_ptr(), path(to).as_ptr(), 1) != 0, "{from}: Fehler {}", GetLastError());
}
fn at(name: &str) -> String {
    format!(r"{FOLDER}\{name}")
}

/// Ein gewöhnliches Programm bereitet alles vor, startet die Installation und danach das installierte Programm.
pub unsafe fn run() {
    folder("");
    for name in ["bleibt", "geaendert", "geloescht", "ersetzt", "abgebildet", "alt"] {
        store(&at(&format!("{name}.txt")), format!("vorher {name}").as_bytes());
    }
    let own = load(r"C:\Programme\pruefung.exe").unwrap();
    store(&at("nyu-setup.exe"), &own);
    start(&at("nyu-setup.exe"), "einrichten");
    start(&at(r"Ziel\nyu.exe"), "einrichten-betrieb");
    // Danach wieder ohne Installation
    store(&at("danach.txt"), b"fremd");
    assert!(load(&at(r"Ziel\nyu.txt")).as_deref() == Some(b"neu"));
    // An das Protokoll kommt niemand.
    let log = wide(r"C:\Windows\Installationen\0001\Spur.txt");
    assert!(CreateFileW(log.as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0) == u64::MAX && GetLastError() == 5);
    assert!(FindFirstFileW(wide(r"C:\Windows\Installationen\*").as_ptr(), &mut [0; 148]) == u64::MAX && GetLastError() == 5);
    say!("Installation: OK");
}

/// Die Installation selbst
pub unsafe fn install() {
    folder("Vorlaeufig");
    store(&at(r"Vorlaeufig\nyu.txt"), b"neu");
    store(&at(r"Vorlaeufig\nyu.exe"), &load(&at("nyu-setup.exe")).unwrap());
    rename("Vorlaeufig", "Ziel");
    // Zweimal, der alte Stand ist trotzdem der erste.
    store(&at("geaendert.txt"), b"mitten drin");
    store(&at("geaendert.txt"), b"nachher");
    assert!(DeleteFileW(wide(&at("geloescht.txt")).as_ptr()) != 0);
    store(&at("neu.tmp"), b"nachher");
    rename("neu.tmp", "ersetzt.txt");
    rename("alt.txt", "umbenannt.txt");
    store(&at("kurz.tmp"), b"weg");
    assert!(DeleteFileW(wide(&at("kurz.tmp")).as_ptr()) != 0);
    // Auch über eine Abbildung im Speicher
    let file = CreateFileW(wide(&at("abgebildet.txt")).as_ptr(), 0xc000_0000, 0, 0, 3, 0, 0);
    let section = CreateFileMappingW(file, 0, 4, 0, 0, null());
    let view = MapViewOfFile(section, 2, 0, 0, 0);
    assert!(view != 0);
    (view as *mut u8).write(b'V');
    assert!(UnmapViewOfFile(view) != 0 && CloseHandle(section) != 0 && CloseHandle(file) != 0);
    let value = wide("1.0");
    assert_eq!(RegSetKeyValueW(USER, wide(r"Software\Nyu Spur").as_ptr(), wide("Fassung").as_ptr(), 1, value.as_ptr().cast(), 2 * value.len() as u32), 0);
    // Was sie startet, gehört dazu.
    start(r"C:\Programme\pruefung.exe", "einrichten-helfer");
}
pub unsafe fn helper() {
    store(&at("helfer.txt"), b"neu");
}
/// Das installierte Programm: Neues zählt, Vorhandenes geht niemanden etwas an.
pub unsafe fn operate() {
    store(&at("einstellungen.txt"), b"neu");
    store(&at("bleibt.txt"), b"vom Benutzer gespeichert");
    assert!(exists(&at("bleibt.txt")));
}
