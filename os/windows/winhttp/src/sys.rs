// SPDX-License-Identifier: GPL-2.0-or-later
//! Was wir vom System brauchen
use alloc::string::String;
use client::kernel32::GetTickCount64;
use core::ops::RangeInclusive;
pub use secure::{now, random, roots, wide};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    pub fn SetEvent(event: u64) -> i32;
    pub fn WaitForMultipleObjects(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32) -> u32;
    pub fn CreateThread(security: u64, stack: u64, entry: u64, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32;
}
pub fn ticks() -> u64 {
    unsafe { GetTickCount64() }
}
/// Die Bibliothek bleibt geladen, auch wenn das Programm sie freigibt: Es laufen noch Threads mit ihrem Code.
pub fn stay() {
    const BY_ADDRESS: u32 = 4;
    const PIN: u32 = 1;
    unsafe { GetModuleHandleExW(BY_ADDRESS | PIN, stay as *const () as *const u16, &mut 0) };
}

/// Welche Fassungen von TLS erlaubt sind. `wanted` ist der Wunsch des Programms (`WINHTTP_FLAG_SECURE_PROTOCOL_*`), 0 für das Übliche.
pub fn versions(wanted: u32) -> Option<RangeInclusive<u16>> {
    const COMMON: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Internet Settings\WinHttp";
    let wanted = if wanted == 0 { secure::number(COMMON, "DefaultSecureProtocols").unwrap_or(0) } else { wanted };
    secure::range(secure::allowed(wanted))
}

/// # Safety
/// `text` muss 0 sein oder auf `length` Zeichen zeigen, bei `u32::MAX` bis zu einer Null.
pub unsafe fn text(text: *const u16, length: u32) -> String {
    if text.is_null() {
        return String::new();
    }
    let units = if length == u32::MAX { base::text::slice(text) } else { core::slice::from_raw_parts(text, length as usize) };
    String::from_utf16_lossy(units)
}
