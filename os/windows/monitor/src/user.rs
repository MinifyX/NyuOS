// SPDX-License-Identifier: GPL-2.0-or-later
//! Wem ein Prozess gehört
use alloc::string::String;
use client::kernel32::CloseHandle;
use core::ptr::null;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn LookupAccountSidW(system: *const u16, sid: *const u8, name: *mut u16, name_size: *mut u32, domain: *mut u16, domain_size: *mut u32,
        kind: *mut u32) -> i32;
}

/// Leer, wenn es sich nicht herausfinden lässt.
pub unsafe fn name_of(process: u64) -> String {
    let (mut token, mut buffer) = (0, [0u64; 16]);
    // TOKEN_QUERY, TokenUser
    if OpenProcessToken(process, 8, &mut token) == 0 {
        return String::new();
    }
    let known = GetTokenInformation(token, 1, buffer.as_mut_ptr().cast(), 128, &mut 0) != 0;
    CloseHandle(token);
    let (mut name, mut size, mut domain, mut domain_size) = ([0u16; 128], 128, [0u16; 128], 128);
    if !known || LookupAccountSidW(null(), buffer[0] as *const u8, name.as_mut_ptr(), &mut size, domain.as_mut_ptr(), &mut domain_size, &mut 0) == 0 {
        return String::new();
    }
    String::from_utf16_lossy(&name[..size as usize])
}
/// Läuft der Systemmonitor selbst mit Administratorrechten?
pub fn is_admin() -> bool {
    let (mut token, mut elevated) = (0, 0u32);
    unsafe {
        // Der eigene Prozess, TOKEN_QUERY, TokenElevation
        if OpenProcessToken(u64::MAX, 8, &mut token) == 0 {
            return false;
        }
        let known = GetTokenInformation(token, 20, (&raw mut elevated).cast(), 4, &mut 0) != 0;
        CloseHandle(token);
        known && elevated != 0
    }
}
