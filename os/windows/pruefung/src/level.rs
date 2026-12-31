// SPDX-License-Identifier: GPL-2.0-or-later
//! Schutzstufen von Dateien und Ordnern: setzen, auch zusammen mit der Zugriffsliste, auslesen und vererben. So richtet Firefox den
//! Ordner seines Medienprozesses ein, und ohne ihn startet der Prozess nicht. Läuft genauso auf echtem Windows, `level.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
        system: *mut *const u8, whole: *mut *mut u8) -> u32;
    fn SetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
    fn SetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
    fn SetKernelObjectSecurity(handle: u64, parts: u32, descriptor: *const u8) -> i32;
    fn InitializeSecurityDescriptor(descriptor: *mut u8, revision: u32) -> i32;
    fn SetSecurityDescriptorSacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn GetLastError() -> u32;
    fn CreateDirectoryW(path: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(path: *const u16) -> i32;
    fn DeleteFileW(path: *const u16) -> i32;
    fn CreateFileW(path: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
const FILE: u32 = 1;
const ACCESS: u32 = 4;
const LABEL: u32 = 0x10;
const PROTECTED: u32 = 0x8000_0000;
const INHERITS: u32 = 0x2000_0000;
const READ_CONTROL: u32 = 0x2_0000;
const WRITE_DAC: u32 = 0x4_0000;
const WRITE_OWNER: u32 = 0x8_0000;

/// Liste mit einem Eintrag: S-1-16-`level`, vererbt sich nach `flags`, `policy` 1 heißt: niemand von weiter unten darf schreiben
fn label(level: u32, flags: u32, policy: u32) -> [u32; 7] {
    [2 | 28 << 16, 1, 0x11 | flags << 8 | 20 << 16, policy, 1 | 1 << 8, 0x1000_0000, level]
}
/// Eine Liste ohne Eintrag
const NOTHING: [u32; 2] = [2 | 8 << 16, 0];

/// Fehler, Zahl der Einträge und vom ersten Art, Vererbung, Regel und Stufe
unsafe fn found(path: *const u16) -> String {
    let (mut list, mut whole) = (null(), null_mut());
    let error = GetNamedSecurityInfoW(path, FILE, LABEL, null_mut(), null_mut(), null_mut(), &mut list, &mut whole);
    let text = if error != 0 {
        format!("[{error}]")
    } else if list.is_null() {
        "[keine]".into()
    } else if list.cast::<u16>().add(2).read() == 0 {
        "[leer]".into()
    } else {
        let entry = list.cast::<u32>();
        format!("[{:x} {:x} {:x}]", entry.add(2).read(), entry.add(3).read(), entry.add(6).read())
    };
    LocalFree(whole);
    text
}
unsafe fn make(path: *const u16) {
    CloseHandle(CreateFileW(path, 0x4000_0000, 7, 0, 2, 0, 0));
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut place = [0u16; 300];
    let length = GetTempPathW(260, place.as_mut_ptr()) as usize;
    let base = format!("{}nyu-stufe", String::from_utf16_lossy(&place[..length]));
    let (folder, file, below, deep) = (wide(&base), wide(&format!("{base}\\a.txt")), wide(&format!("{base}\\b")), wide(&format!("{base}\\b\\c.txt")));
    let folder = folder.as_ptr();
    out += &format!("Ordner {} {}\n", CreateDirectoryW(folder, 0), found(folder));
    let (mut list, mut whole) = (null(), null_mut());
    out += &format!("Liste {}\n", GetNamedSecurityInfoW(folder, FILE, ACCESS, null_mut(), null_mut(), &mut list, null_mut(), &mut whole));
    let set = |parts: u32, access: *const u8, system: *const u32| {
        let error = SetNamedSecurityInfoW(folder, FILE, parts, null(), null(), access, system.cast());
        format!("{error} {}", found(folder))
    };
    out += &format!("Liste und keine Stufe {}\n", set(INHERITS | LABEL | ACCESS, list, null()));
    out += &format!("nur keine Stufe {}\n", set(LABEL, null(), null()));
    out += &format!("leere Liste {}\n", set(LABEL, null(), NOTHING.as_ptr()));
    for (name, level, flags, policy) in [("mittel", 0x2000, 0, 1), ("niedrig", 0x1000, 0, 1), ("ohne Vertrauen", 0, 0, 1), ("dazwischen", 0x1800, 3, 7), ("hoch", 0x3000, 0, 1),
        ("System", 0x4000, 0, 1), ("ohne Regel", 0x1000, 0, 0), ("fremde Regel", 0x1000, 0, 0x18)] {
        out += &format!("{name} {}\n", set(LABEL, null(), label(level, flags, policy).as_ptr()));
    }
    out += &format!("Liste und niedrig, vererbt {}\n", set(PROTECTED | LABEL | ACCESS, list, label(0x1000, 3, 1).as_ptr()));
    make(file.as_ptr());
    CreateDirectoryW(below.as_ptr(), 0);
    make(deep.as_ptr());
    out += &format!("darin {} {} {}\n", found(file.as_ptr()), found(below.as_ptr()), found(deep.as_ptr()));
    for path in [&deep, &file] {
        DeleteFileW(path.as_ptr());
    }
    RemoveDirectoryW(below.as_ptr());
    // Nur an Dateien vererbt
    out += &format!("nur Dateien {}\n", set(LABEL, null(), label(0x1000, 1, 1).as_ptr()));
    make(file.as_ptr());
    CreateDirectoryW(below.as_ptr(), 0);
    make(deep.as_ptr());
    out += &format!("darin {} {} {}\n", found(file.as_ptr()), found(below.as_ptr()), found(deep.as_ptr()));
    // Die Liste allein ändert nichts an der Stufe.
    out += &format!("nur die Liste {}\n", set(ACCESS | PROTECTED, list, null()));
    out += &format!("wieder keine {}\n", set(LABEL, null(), null()));
    for path in [&deep, &file] {
        DeleteFileW(path.as_ptr());
    }
    RemoveDirectoryW(below.as_ptr());
    LocalFree(whole);
    // Wer die Stufe setzt, braucht dasselbe Recht wie für den Besitzer. `SetSecurityInfo` liest dazu erst, was da ist.
    for access in [WRITE_DAC, WRITE_OWNER, WRITE_DAC | WRITE_OWNER, READ_CONTROL | WRITE_OWNER, READ_CONTROL | WRITE_DAC] {
        let handle = CreateFileW(folder, access, 7, 0, 3, 0x200_0000, 0);
        out += &format!("Handle {access:x}: {}", SetSecurityInfo(handle, FILE, LABEL, null(), null(), null(), label(0x1000, 0, 1).as_ptr().cast()));
        let mut own = [0u64; 5];
        InitializeSecurityDescriptor(own.as_mut_ptr().cast(), 1);
        for present in [0, 1] {
            SetSecurityDescriptorSacl(own.as_mut_ptr().cast(), present, null(), 0);
            let done = SetKernelObjectSecurity(handle, LABEL, own.as_ptr().cast());
            out += &format!(" {done} {} {}", if done == 0 { GetLastError() } else { 0 }, found(folder));
        }
        CloseHandle(handle);
        out += "\n";
    }
    out + &format!("weg {}\n", RemoveDirectoryW(folder))
}
