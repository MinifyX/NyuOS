// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechte und Schutzstufe von Fensterstationen und Desktops, wie die Sandbox der Browser sie braucht. Läuft genauso auf echtem Windows,
//! `fence.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetProcessWindowStation() -> u64;
    fn CreateWindowStationW(name: *const u16, flags: u32, access: u32, security: u64) -> u64;
    fn CloseWindowStation(station: u64) -> i32;
    fn CreateDesktopW(name: *const u16, device: u64, mode: u64, flags: u32, access: u32, security: u64) -> u64;
    fn CloseDesktop(desktop: u64) -> i32;
    fn GetThreadDesktop(thread: u32) -> u64;
    fn GetUserObjectSecurity(object: u64, parts: *const u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn GetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
        system: *mut *const u8, whole: *mut *mut u8) -> u32;
    fn SetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
}
const WINDOW_OBJECT: u32 = 7;
const ACCESS: u32 = 4;
const LABEL: u32 = 0x10;

/// Liste mit einem Eintrag: S-1-16-`level`, niemand von weiter unten darf schreiben
fn label(level: u32) -> [u32; 7] {
    [2 | 28 << 16, 1, 0x11 | 20 << 16, 1, 1 | 1 << 8, 0x1000_0000, level]
}
unsafe fn look(out: &mut String, what: &str, object: u64) {
    let (mut access, mut whole) = (null(), null_mut());
    let error = GetSecurityInfo(object, WINDOW_OBJECT, ACCESS, null_mut(), null_mut(), &mut access, null_mut(), &mut whole);
    *out += &format!("{what}: {error} {}", !access.is_null() && access.read() >= 2);
    LocalFree(whole);
    let (mut place, mut needed) = ([0u8; 4000], 0);
    let short = GetUserObjectSecurity(object, &ACCESS, place.as_mut_ptr(), 4, &mut needed);
    *out += &format!(" knapp {short} {} {}", if short == 0 { GetLastError() } else { 0 }, needed > 20);
    *out += &format!(" ganz {} {}\n", GetUserObjectSecurity(object, &ACCESS, place.as_mut_ptr(), 4000, &mut needed), place[0]);
}
pub unsafe fn run() -> String {
    let (mut out, name): (String, Vec<u16>) = (String::new(), "nyu_zaun".encode_utf16().chain([0]).collect());
    look(&mut out, "Station", GetProcessWindowStation());
    look(&mut out, "Desktop", GetThreadDesktop(GetCurrentThreadId()));
    let station = CreateWindowStationW(null(), 0, 0x8000_0000 | 8, 0);
    look(&mut out, "neue Station", station);
    // Anlegen, lesen, Liste und Besitzer ändern: so öffnet ihn Chromium.
    let desktop = CreateDesktopW(name.as_ptr(), 0, 0, 0, 0xe_0003, 0);
    look(&mut out, "neuer Desktop", desktop);
    for level in [0x1000, 0, 0x2000, 0x4000] {
        out += &format!(" Stufe {level:x}: {}", SetSecurityInfo(desktop, WINDOW_OBJECT, LABEL, null(), null(), null(), label(level).as_ptr().cast()));
    }
    let weak = CreateDesktopW(name.as_ptr(), 0, 0, 0, 0x2_0003, 0);
    out += &format!(" ohne Recht: {}\n", SetSecurityInfo(weak, WINDOW_OBJECT, LABEL, null(), null(), null(), label(0x1000).as_ptr().cast()));
    out += &format!("zu {} {} {}\n", CloseDesktop(weak), CloseDesktop(desktop), CloseWindowStation(station));
    out
}
