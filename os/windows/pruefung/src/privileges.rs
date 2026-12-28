// SPDX-License-Identifier: GPL-2.0-or-later
//! Privilegien ein- und ausschalten und wegnehmen. `privileges.txt` hält fest, was Windows dazu sagt.
//! Gearbeitet wird nur an Kopien des eigenen Tokens, denen vorher alles bis auf eines genommen wurde.
use alloc::{format, string::String};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn DuplicateTokenEx(token: u64, access: u32, security: u64, level: u32, kind: u32, new: *mut u64) -> i32;
    fn CreateRestrictedToken(token: u64, flags: u32, deny: u32, denied: *const [nt::Word; 2], drop: u32, dropped: *const [u32; 3],
        limit: u32, limiting: *const [nt::Word; 2], new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn AdjustTokenPrivileges(token: u64, all_off: i32, new: *const u32, length: u32, old: *mut u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CloseHandle(handle: u64) -> i32;
}
const PROCESS: u64 = u64::MAX;
const ALL: u32 = 0xf01ff;
const NOTIFY: u32 = 23;
/// Die gibt es in keinem Token.
const NONE: u32 = 60;

unsafe fn held(token: u64) -> String {
    let (mut data, mut needed) = ([0u32; 256], 0);
    if GetTokenInformation(token, 3, data.as_mut_ptr().cast(), 1024, &mut needed) == 0 {
        return format!("Fehler {}", GetLastError());
    }
    format!("{needed} Bytes {:x?}", &data[..needed as usize / 4])
}
unsafe fn adjust(token: u64, off: i32, new: &[u32], length: u32, room: u32) -> String {
    let (mut old, mut needed) = ([0xeeu32; 16], 0xeeu32);
    SetLastError(77);
    let old_list = if room == u32::MAX { null_mut() } else { old.as_mut_ptr() };
    let answer = AdjustTokenPrivileges(token, off, if new.is_empty() { null() } else { new.as_ptr() }, if room == u32::MAX { length } else { room },
        old_list, if room == u32::MAX { null_mut() } else { &mut needed });
    let error = GetLastError();
    format!("{answer} {error}, vorher {needed:x} {:x?}, jetzt {}", &old[..4], held(token))
}
unsafe fn copy(from: u64, access: u32) -> u64 {
    let mut new = 0;
    assert!(DuplicateTokenEx(from, access, 0, 0, 1, &mut new) == 1);
    new
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($t:tt)*) => { out += &format!($($t)*); out.push('\n') }; }
    let (mut own, mut few) = (0, 0);
    assert!(OpenProcessToken(PROCESS, ALL, &mut own) == 1);
    assert!(CreateRestrictedToken(own, 1, 0, null(), 0, null(), 0, null(), &mut few) == 1);
    say!("übrig: {}", held(few));
    const NOTHING: u32 = u32::MAX;
    for (name, off, new) in [
        ("aus", 0, &[1u32, NOTIFY, 0, 0][..]), ("wieder ein", 0, &[1, NOTIFY, 0, 2]), ("noch einmal ein", 0, &[1, NOTIFY, 0, 2]),
        ("fremdes ein", 0, &[1, NONE, 0, 2]), ("fremdes aus", 0, &[1, NONE, 0, 0]), ("fremdes weg", 0, &[1, NONE, 0, 4]),
        ("beides", 0, &[2, NONE, 0, 2, NOTIFY, 0, 0]), ("großer Teil", 0, &[1, NOTIFY, 1, 2]), ("doppelt", 0, &[2, NOTIFY, 0, 2, NOTIFY, 0, 0]),
        ("unbekanntes Merkmal", 0, &[1, NOTIFY, 0, 0x8000_0002]), ("leer", 0, &[0]), ("alles aus", 1, &[]), ("alles aus trotz Liste", 1, &[1, NOTIFY, 0, 2]),
        ("ein und weg", 0, &[1, NOTIFY, 0, 6]), ("weg und wieder ein", 0, &[1, NOTIFY, 0, 2]), ("alles aus ohne eines", 1, &[]),
    ] {
        say!("{name}: {}", adjust(few, off, new, 0, 64));
    }
    say!("nichts angegeben: {}", adjust(few, 0, &[], 0, 64));
    CloseHandle(few);
    // Der Platz für die alte Liste
    assert!(CreateRestrictedToken(own, 1, 0, null(), 0, null(), 0, null(), &mut few) == 1);
    for room in [0, 4, 15, 16, NOTHING] {
        say!("Platz {room:x}: {}", adjust(few, 0, &[1, NOTIFY, 0, 0], 16, room));
        say!("  zurück: {}", adjust(few, 0, &[1, NOTIFY, 0, 2], 16, NOTHING));
    }
    // Welche Rechte am Handle es braucht
    for access in [8u32, 0x20, 0x28] {
        let part = copy(few, access);
        say!("Handle {access:x}: {}", adjust(part, 0, &[1, NOTIFY, 0, 0], 16, NOTHING));
        say!("  mit alter Liste: {}", adjust(part, 0, &[1, NOTIFY, 0, 0], 16, 64));
        CloseHandle(part);
    }
    // Eine Kopie behält, was aus ist, und eine Kopie davon ändert das Vorbild nicht.
    adjust(few, 0, &[1, NOTIFY, 0, 0], 16, NOTHING);
    let second = copy(few, ALL);
    say!("Kopie: {}", held(second));
    say!("Kopie ein: {}", adjust(second, 0, &[1, NOTIFY, 0, 2], 16, NOTHING));
    say!("Vorbild: {}", held(few));
    say!("Kopie weg: {}", adjust(second, 0, &[1, NOTIFY, 0, 4], 16, NOTHING));
    let mut third = 0;
    assert!(CreateRestrictedToken(second, 0, 0, null(), 0, null(), 0, null(), &mut third) == 1);
    say!("Kopie der Kopie: {}", held(third));
    let mut dropped = 0;
    assert!(CreateRestrictedToken(few, 0, 0, null(), 1, &[NOTIFY, 0, 0], 0, null(), &mut dropped) == 1);
    say!("beim Einschränken genommen: {}", held(dropped));
    say!("festes Handle: {} {}", AdjustTokenPrivileges(PROCESS - 3, 1, null(), 0, null_mut(), null_mut()), GetLastError());
    for token in [own, few, second, third, dropped] {
        CloseHandle(token);
    }
    out
}
