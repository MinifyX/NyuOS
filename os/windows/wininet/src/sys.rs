// SPDX-License-Identifier: GPL-2.0-or-later
//! Text und Zeit
use alloc::vec::Vec;
use client::kernel32::CloseHandle;
pub use client::letters::Letters;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: u64, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn GetModuleHandleExW(flags: u32, name: *const u16, module: *mut u64) -> i32;
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Sekunden seit 1970
pub fn now() -> i64 {
    let mut time = nt::Full::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    (u64::from(time) / 10_000_000).saturating_sub(11_644_473_600) as i64
}
/// Startet einen Thread. Die Bibliothek bleibt dann geladen, auch wenn das Programm sie freigibt: Er läuft mit ihrem Code.
pub unsafe fn spawn(entry: u64, argument: u64) -> bool {
    const BY_ADDRESS: u32 = 4;
    const PIN: u32 = 1;
    GetModuleHandleExW(BY_ADDRESS | PIN, spawn as *const () as *const u16, &mut 0);
    let thread = CreateThread(0, 0, entry, argument, 0, &mut 0);
    if thread != 0 {
        CloseHandle(thread);
    }
    thread != 0
}
