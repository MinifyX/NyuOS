// SPDX-License-Identifier: GPL-2.0-or-later
//! Being told when group policies change. Visual Studio Code wants that before it opens its window. Runs the same on real Windows,
//! `policy.txt` is from there.
use alloc::{format, string::String};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CreateEventW(security: Word, manual: i32, set: i32, name: *const u16) -> Word;
    fn CloseHandle(handle: Word) -> i32;
    fn WaitForSingleObject(handle: Word, time: u32) -> u32;
}
#[bridge::import]
#[link(name = "userenv", kind = "raw-dylib")]
extern "system" {
    fn RegisterGPNotification(event: Word, machine: i32) -> i32;
    fn UnregisterGPNotification(event: Word) -> i32;
}
pub fn run() -> String {
    unsafe {
        let said = |done: i32| if done != 0 { String::from(" ja") } else { format!(" !{}", GetLastError()) };
        let on = |event, machine| { SetLastError(0); said(RegisterGPNotification(event, machine)) };
        let off = |event| { SetLastError(0); said(UnregisterGPNotification(event)) };
        let [first, second] = [0; 2].map(|_: i32| CreateEventW(0, 0, 0, core::ptr::null()));
        let mut out = format!("Ohne Ereignis:{}{}\nMit:{}{}{}", on(0, 1), on(0x7770, 0), on(first, 1), on(first, 1), on(second, 0));
        out += &format!(" {:x}", WaitForSingleObject(first, 20));
        out += &format!("\nAbmelden:{}{}{}{}{}{}\n", off(first), off(first), off(first), off(second), off(0), off(0x7770));
        CloseHandle(first);
        CloseHandle(second);
        out
    }
}
