// SPDX-License-Identifier: GPL-2.0-or-later
//! Calling off what another thread waits for: Node.js ends its readers that way and keeps trying until it works, so without it Visual Studio Code
//! never comes to an end. Runs the same on real Windows, `called_off.txt` is from there.
use alloc::{format, string::String};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetCurrentThreadId() -> u32;
    fn CreatePipe(read: *mut Word, write: *mut Word, security: Word, size: u32) -> i32;
    fn CreateNamedPipeW(name: *const u16, access: u32, mode: u32, most: u32, output: u32, input: u32, time: u32, security: Word) -> Word;
    fn ConnectNamedPipe(pipe: Word, overlapped: Word) -> i32;
    fn ReadFile(file: Word, data: *mut u8, length: u32, read: *mut u32, overlapped: Word) -> i32;
    fn WriteFile(file: Word, data: *const u8, length: u32, written: *mut u32, overlapped: Word) -> i32;
    fn CreateThread(security: Word, stack: Word, start: unsafe extern "system" fn(*mut u8) -> u32, argument: *mut u8, flags: u32, id: *mut u32) -> Word;
    fn OpenThread(access: u32, inherit: i32, id: u32) -> Word;
    fn CancelSynchronousIo(thread: Word) -> i32;
    fn WaitForSingleObject(handle: Word, time: u32) -> u32;
    fn CloseHandle(handle: Word) -> i32;
    fn Sleep(time: u32);
}
#[derive(Clone, Copy)]
enum What {
    Read(u32),
    Write(u32),
    Connect,
    Nothing,
}
struct Order {
    what: What,
    pipe: Word,
    /// What the function said, its error and how many bytes
    answer: (i32, u32, u32),
}
#[bridge::callback]
unsafe extern "system" fn work(order: *mut u8) -> u32 {
    let order = &mut *order.cast::<Order>();
    let (mut data, mut count) = ([7u8; 9000], 77);
    let done = match order.what {
        What::Read(length) => ReadFile(order.pipe, data.as_mut_ptr(), length, &mut count, 0),
        What::Write(length) => WriteFile(order.pipe, data.as_ptr(), length, &mut count, 0),
        What::Connect => ConnectNamedPipe(order.pipe, 0),
        What::Nothing => {
            Sleep(300);
            1
        }
    };
    order.answer = (done, if done == 0 { GetLastError() } else { 0 }, count);
    0
}
unsafe fn said(done: i32) -> String {
    if done != 0 { "ja".into() } else { format!("!{}", GetLastError()) }
}
/// Lets a thread wait and calls it off, as often as it takes to get there.
unsafe fn call_off(what: What, pipe: Word) -> String {
    let mut order = Order { what, pipe, answer: (-1, 0, 0) };
    let thread = CreateThread(0, 0, work, (&raw mut order).cast(), 0, core::ptr::null_mut());
    Sleep(50);
    let mut answer = said(CancelSynchronousIo(thread));
    for _ in 0..100 {
        if matches!(what, What::Nothing) || WaitForSingleObject(thread, 20) == 0 {
            break;
        }
        answer = said(CancelSynchronousIo(thread));
    }
    let ended = WaitForSingleObject(thread, 5000);
    let after = said(CancelSynchronousIo(thread));
    CloseHandle(thread);
    format!("{answer}, Ende {ended}, Antwort {:?}, danach {after}\n", order.answer)
}
pub fn run() -> String {
    unsafe {
        let (mut read, mut write) = (0, 0);
        CreatePipe(&mut read, &mut write, 0, 4096);
        let mut out = String::new();
        out += &format!("nichts lesen: {}", call_off(What::Read(0), read));
        out += &format!("lesen: {}", call_off(What::Read(4), read));
        // The pipe still works afterwards.
        let (mut data, mut count) = ([0u8; 8], 0);
        let sent = WriteFile(write, b"hallo".as_ptr(), 5, &mut count, 0);
        let got = ReadFile(read, data.as_mut_ptr(), 8, &mut count, 0);
        out += &format!("weiter: {sent} {got} {count} {}\n", data.starts_with(b"hallo"));
        out += &format!("schreiben: {}", call_off(What::Write(9000), write));
        out += &format!("ohne Auftrag: {}", call_off(What::Nothing, 0));
        let name = crate::wide(&format!(r"\\.\pipe\pruefung-abbrechen-{}", GetCurrentThreadId()));
        let server = CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 512, 512, 0, 0);
        out += &format!("warten auf jemanden: {}", call_off(What::Connect, server));
        let weak = OpenThread(0x40, 0, GetCurrentThreadId());
        out += &format!("ohne Recht: {}", said(CancelSynchronousIo(weak)));
        out += &format!(", falsches Handle: {} {}\n", said(CancelSynchronousIo(0)), said(CancelSynchronousIo(read)));
        [read, write, server, weak].into_iter().for_each(|handle| _ = CloseHandle(handle));
        out
    }
}
