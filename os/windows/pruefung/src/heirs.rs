// SPDX-License-Identifier: GPL-2.0-or-later
//! What a program hands to a copy of itself, which `fork` in Git Bash is built on, and the names of this PC from the security policy.
//! Runs the same way on real Windows.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use client::{Started, Startup};
use core::ptr::null;
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetStartupInfoW(info: *mut Startup);
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
        folder: *const u16, startup: *const Startup, result: *mut Started) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetComputerNameW(name: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn LsaOpenPolicy(system: u64, attributes: *const [Word; 6], access: u32, policy: *mut u64) -> u32;
    fn LsaQueryInformationPolicy(policy: u64, class: u32, result: *mut u64) -> u32;
    fn LsaFreeMemory(memory: u64) -> u32;
    fn LsaClose(policy: u64) -> u32;
}
/// Libraries this program does not need itself
const LIBRARIES: [&str; 3] = ["version.dll", "winmm.dll", "msvcrt.dll"];
/// The C runtime reads the same bytes: First comes how many open files it inherits, so none.
const NONE: [u8; 8] = [0; 8];
fn places() -> Vec<u8> {
    NONE.into_iter().chain(LIBRARIES.iter().flat_map(|name| unsafe { LoadLibraryW(wide(name).as_ptr()) }.to_le_bytes())).chain(*b"odd").collect()
}
/// 100 plus one for every library that lies somewhere else
pub fn child() -> u32 {
    let mut info = Startup::EMPTY;
    unsafe { GetStartupInfoW(&mut info) };
    let told = match info.more_data {
        0 => return 1,
        start => unsafe { core::slice::from_raw_parts(start as usize as *const u8, info.more.into()) },
    };
    let own = places();
    if told.len() != own.len() || !told.ends_with(b"odd") {
        return 2;
    }
    100 + own.chunks(8).zip(told.chunks(8)).filter(|(own, told)| own != told).count() as u32
}
unsafe fn copy(runtime: &[u8]) -> u32 {
    let mut path = [0u16; 300];
    GetModuleFileNameW(0, path.as_mut_ptr(), 300);
    let mut line = wide("pruefung erben-kind");
    let startup = Startup { more: runtime.len() as u16, more_data: runtime.as_ptr() as usize as Word, ..Startup::EMPTY };
    let (mut started, mut code) = (Started::default(), 0);
    if CreateProcessW(path.as_ptr(), line.as_mut_ptr(), 0, 0, 0, 0, 0, null(), &startup, &mut started) == 0 {
        return 0;
    }
    let [process, thread] = [started.process, started.thread].map(client::sign);
    WaitForSingleObject(process, 20_000);
    GetExitCodeProcess(process, &mut code);
    CloseHandle(process);
    CloseHandle(thread);
    code
}
unsafe fn text(at: *const Word) -> String {
    let length = (at.cast::<u16>().read() / 2) as usize;
    if length == 0 { String::new() } else { String::from_utf16_lossy(core::slice::from_raw_parts(at.add(1).read() as usize as *const u16, length)) }
}
pub fn run() -> String {
    let mut out = String::new();
    unsafe {
        let own = places();
        out += &format!("copy: {}\ntoo short: {}\nnothing told: {}\n", copy(&own), copy(&NONE), copy(&[]));
        let (mut policy, attributes) = (0, [0; 6]);
        out += &format!("policy: {:x}\n", LsaOpenPolicy(0, &attributes, 1, &mut policy));
        let (mut computer, mut size, mut found) = ([0u16; 300], 300, 0);
        GetComputerNameW(computer.as_mut_ptr(), &mut size);
        let status = LsaQueryInformationPolicy(policy, 5, &mut found);
        let words = found as usize as *const Word;
        let sid = core::slice::from_raw_parts(words.add(2).read() as usize as *const u8, 12);
        out += &format!("accounts: {status:x}, this PC: {}, {sid:?}\n", text(words).eq_ignore_ascii_case(&String::from_utf16_lossy(&computer[..size as usize])));
        LsaFreeMemory(found);
        let status = LsaQueryInformationPolicy(policy, 3, &mut found);
        let words = found as usize as *const Word;
        out += &format!("group: {status:x}, {}, SID: {}\n", !text(words).is_empty(), words.add(2).read() != 0);
        LsaFreeMemory(found);
        let status = LsaQueryInformationPolicy(policy, 12, &mut found);
        let words = found as usize as *const Word;
        let rest = core::slice::from_raw_parts(words.add(6), 16 / size_of::<Word>() + 1);
        out += &format!("domain: {status:x}, {}, {:?}, {:?}, {}\n", !text(words).is_empty(), text(words.add(2)), text(words.add(4)), rest.iter().all(|&word| word == 0));
        out += &format!("free: {:x}, close: {:x}\n", LsaFreeMemory(found), LsaClose(policy));
    }
    out
}
