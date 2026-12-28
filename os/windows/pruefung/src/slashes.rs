// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateifunktionen mit einem Schrägstrich am Ende des Namens. Läuft genauso auf echtem Windows, `slashes.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn GetFileAttributesExW(name: *const u16, level: u32, data: *mut u8) -> i32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, only_new: i32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut folder = [0u16; 300];
    let length = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let base = format!("{}nyu-strich", String::from_utf16_lossy(&folder[..length]));
    let path = |name: &str| wide(&format!("{base}\\{name}"));
    macro_rules! answer {
        ($call:expr) => { if $call { "ja".into() } else { format!("{}", GetLastError()) } };
    }
    // Vor jeder Messung steht alles wieder da.
    let prepare = || {
        for name in ["datei", "neu", "ordner", "ordner\\datei"] {
            DeleteFileW(path(name).as_ptr());
        }
        for name in ["neu", "ordner"] {
            RemoveDirectoryW(path(name).as_ptr());
        }
        CreateDirectoryW(path("ordner").as_ptr(), 0);
        CloseHandle(CreateFileW(path("datei").as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0));
    };
    CreateDirectoryW(wide(&base).as_ptr(), 0);
    for name in ["ordner", "ordner\\", "datei", "datei\\", "neu", "neu\\", "fehlt\\x\\"] {
        let at = path(name);
        prepare();
        let mut line = String::new();
        let mut put = |word: &str, text: String| line += &format!(" {word} {text}");
        let mut data = [0u8; 36];
        put("Merkmale", answer!(GetFileAttributesW(at.as_ptr()) != u32::MAX));
        put("mehr", answer!(GetFileAttributesExW(at.as_ptr(), 0, data.as_mut_ptr()) != 0));
        put("setzen", answer!(SetFileAttributesW(at.as_ptr(), 0x80) != 0));
        put("kopieren von", answer!(CopyFileW(at.as_ptr(), path("neu").as_ptr(), 0) != 0));
        prepare();
        put("kopieren nach", answer!(CopyFileW(path("datei").as_ptr(), at.as_ptr(), 0) != 0));
        prepare();
        put("nach, nur neu", answer!(CopyFileW(path("datei").as_ptr(), at.as_ptr(), 1) != 0));
        prepare();
        put("Datei nach", answer!(MoveFileW(path("datei").as_ptr(), at.as_ptr()) != 0));
        prepare();
        put("Ordner nach", answer!(MoveFileW(path("ordner").as_ptr(), at.as_ptr()) != 0));
        prepare();
        put("verschieben von", answer!(MoveFileW(at.as_ptr(), path("neu").as_ptr()) != 0));
        prepare();
        put("löschen", answer!(DeleteFileW(at.as_ptr()) != 0));
        prepare();
        put("Ordner löschen", answer!(RemoveDirectoryW(at.as_ptr()) != 0));
        prepare();
        put("Ordner anlegen", answer!(CreateDirectoryW(at.as_ptr(), 0) != 0));
        out += &format!("{name}:{line}\n");
    }
    prepare();
    DeleteFileW(path("datei").as_ptr());
    RemoveDirectoryW(path("ordner").as_ptr());
    out += &format!("aufgeräumt {}\n", RemoveDirectoryW(wide(&base).as_ptr()));
    out
}
