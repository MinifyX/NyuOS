// SPDX-License-Identifier: GPL-2.0-or-later
//! Threads, die sich selbst in den Hintergrund stellen. Browser tun das für alles, was warten kann.
//! Läuft genauso auf echtem Windows, `calm.txt` stammt von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentThread() -> u64;
    fn GetCurrentThreadId() -> u32;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn SetThreadPriority(thread: u64, priority: i32) -> i32;
    fn GetThreadPriority(thread: u64) -> i32;
    fn GetLastError() -> u32;
    fn CreateThread(security: u64, stack: u64, entry: Entry, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn ResumeThread(thread: u64) -> u32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
}
type Entry = unsafe extern "system" fn(nt::Word) -> u32;
const BEGIN: i32 = 0x1_0000;
const END: i32 = 0x2_0000;

#[bridge::callback]
unsafe extern "system" fn nothing(_: u64) -> u32 {
    0
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let own = GetCurrentThread();
    let mut set = |name: &str, thread: u64, priority: i32| {
        let done = SetThreadPriority(thread, priority);
        let error = if done == 0 { GetLastError() } else { 0 };
        out += &format!("{name}: {done} Fehler {error}, jetzt {}\n", GetThreadPriority(own));
    };
    set("Zurück ohne Anfang", own, END);
    set("Anfang", own, BEGIN);
    set("noch ein Anfang", own, BEGIN);
    set("darin höher", own, 1);
    set("zurück", own, END);
    set("noch einmal zurück", own, END);
    set("tiefer", own, -1);
    set("Anfang", own, BEGIN);
    set("zurück", own, END);
    set("gewöhnlich", own, 0);
    set("beides", own, BEGIN | END);
    // Ein echtes Handle auf denselben Thread
    let real = OpenThread(0x0060, 0, GetCurrentThreadId());
    set("Anfang über ein Handle", real, BEGIN);
    set("zurück über ein Handle", real, END);
    set("zurück", own, END);
    set("falsches Handle", 0x1234_5670, BEGIN);
    CloseHandle(real);
    // Nur der Thread selbst darf das.
    let other = CreateThread(0, 0, nothing, 0, 4, &mut 0);
    set("Anfang für einen anderen", other, BEGIN);
    set("zurück für einen anderen", other, END);
    ResumeThread(other);
    WaitForSingleObject(other, 5000);
    CloseHandle(other);
    out
}
