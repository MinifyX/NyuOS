// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleinigkeiten, nach denen Firefox und seine Helfer fragen: Rechte ausrechnen, Speicherwünsche, Farben und Schriften ohne Design.
//! Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use alloc::{format, string::String};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentProcess() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetProcessWorkingSetSize(process: u64, least: *mut usize, most: *mut usize) -> i32;
    fn SetProcessWorkingSetSize(process: u64, least: usize, most: usize) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetSysColor(index: i32) -> u32;
    fn SetProcessDefaultLayout(layout: u32) -> i32;
    fn GetProcessDefaultLayout(layout: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "uxtheme", kind = "raw-dylib")]
extern "system" {
    fn GetThemeSysColor(theme: u64, index: i32) -> u32;
    fn GetThemeSysFont(theme: u64, which: i32, font: *mut [u8; 92]) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn DuplicateToken(token: u64, level: u32, new: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn InitializeSecurityDescriptor(descriptor: *mut u8, revision: u32) -> i32;
    fn SetSecurityDescriptorOwner(descriptor: *mut u8, owner: *const u8, default: i32) -> i32;
    fn SetSecurityDescriptorGroup(descriptor: *mut u8, group: *const u8, default: i32) -> i32;
    fn SetSecurityDescriptorDacl(descriptor: *mut u8, present: i32, list: *const u8, default: i32) -> i32;
    fn InitializeAcl(list: *mut u8, size: u32, revision: u32) -> i32;
    fn AddAccessAllowedAce(list: *mut u8, revision: u32, access: u32, sid: *const u8) -> i32;
    fn AccessCheck(descriptor: *const u8, token: u64, access: u32, mapping: *const [u32; 4], privileges: *mut u8, length: *mut u32, granted: *mut u32,
        allowed: *mut i32) -> i32;
}

static MAPPING: [u32; 4] = [0x12_0089, 0x12_0116, 0x12_00a0, 0x1f_01ff];
const MOST: u32 = 0x200_0000;
const READ: u32 = 0x8000_0000;

unsafe fn check(out: &mut String, name: &str, descriptor: *const u8, token: u64, access: u32, room: u32) {
    let (mut set, mut room, mut granted, mut allowed) = ([0u8; 64], room, 9, 9);
    SetLastError(0);
    let result = AccessCheck(descriptor, token, access, &MAPPING, set.as_mut_ptr(), &mut room, &mut granted, &mut allowed);
    *out += &format!("{name} {access:x}: {result} {} {granted:x} {allowed} {room}\n", GetLastError());
}
unsafe fn rights(out: &mut String) {
    let (mut own, mut acting, mut naming, mut nobody) = (0, 0, 0, 0);
    OpenProcessToken(GetCurrentProcess(), 0xa, &mut own);
    for (level, target) in [(2, &mut acting), (1, &mut naming), (0, &mut nobody)] {
        *out += &format!("Token {}\n", DuplicateToken(own, level, target));
    }
    let (mut user, mut needed) = ([0 as Word; 32], 0);
    GetTokenInformation(own, 1, user.as_mut_ptr().cast(), size_of_val(&user) as u32, &mut needed);
    let me = user[0] as usize as *const u8;
    let mut descriptor = [0 as Word; 5];
    let place = descriptor.as_mut_ptr().cast::<u8>();
    InitializeSecurityDescriptor(place, 1);
    check(out, "ohne Besitzer", place, acting, 1, 64);
    SetSecurityDescriptorOwner(place, me, 0);
    check(out, "ohne Gruppe", place, acting, 1, 64);
    SetSecurityDescriptorGroup(place, me, 0);
    for access in [0x1f_01ff, MOST, READ, 1] {
        check(out, "ohne Liste", place, acting, access, 64);
    }
    let mut list = [0u32; 50];
    let entries = list.as_mut_ptr().cast::<u8>();
    InitializeAcl(entries, 200, 2);
    SetSecurityDescriptorDacl(place, 1, entries, 0);
    for access in [1, 0x2_0000, MOST] {
        check(out, "leer", place, acting, access, 64);
    }
    AddAccessAllowedAce(entries, 2, 0x12_0089, me);
    for access in [1, 2, 3, MOST, MOST | 1, MOST | 2, 0, 0x100_0000] {
        check(out, "lesen", place, acting, access, 64);
    }
    check(out, "klein", place, acting, 1, 0);
    for (name, token) in [("weist nur aus", naming), ("namenlos", nobody), ("kein Abbild", own), ("kein Handle", 0x1234)] {
        check(out, name, place, token, 1, 64);
    }
    check(out, "kein Abbild", place, own, READ, 64);
}
pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        rights(&mut out);
        let mut sizes = |what: &str, least: usize, most: usize| {
            SetLastError(0);
            let result = if what.is_empty() { 1 } else { SetProcessWorkingSetSize(GetCurrentProcess(), least, most) };
            let error = GetLastError();
            let (mut least, mut most) = (0, 0);
            let asked = GetProcessWorkingSetSize(GetCurrentProcess(), &mut least, &mut most);
            out += &format!("{what} {result} {error}: {asked} {least} {most}\n");
        };
        sizes("", 0, 0);
        sizes("mehr", 409_600, 4_096_000);
        sizes("verkehrt", 4_096_000, 409_600);
        sizes("null", 0, 409_600);
        sizes("klein", 4096, 8192);
        sizes("leeren", usize::MAX, usize::MAX);
        for layout in [1, 0, 16] {
            SetLastError(0);
            let result = SetProcessDefaultLayout(layout);
            let (error, mut now) = (GetLastError(), 9);
            let asked = GetProcessDefaultLayout(&mut now);
            out += &format!("Richtung {layout}: {result} {error} {asked} {now}\n");
        }
        out += &format!("Farben gleich: {}\n", (0..31).all(|index| GetThemeSysColor(0, index) == GetSysColor(index)));
        for which in 800..808 {
            let mut font = [0u8; 92];
            let result = GetThemeSysFont(0, which, &mut font);
            out += &format!("Schrift {which}: {result:x} {}\n", i32::from_le_bytes([font[0], font[1], font[2], font[3]]) < 0);
        }
    }
    out
}
