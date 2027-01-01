// SPDX-License-Identifier: GPL-2.0-or-later
//! Die C-Bibliothek, die ältere und mit MinGW gebaute Programme benutzen. Verhalten nach
//! dem C-Standard und der öffentlichen Doku von Microsoft.
//!
//! Unter `ucrtbase.dll` und `vcruntime140.dll` lädt `ntdll` dieselbe Bibliothek. Die neueren
//! Namen stehen vor allem in `ucrt.rs`.
#![no_std]
#![allow(non_snake_case, non_upper_case_globals, clippy::missing_safety_doc)]
extern crate alloc;

mod bytes;
mod chars;
#[cfg_attr(target_arch = "x86", path = "cpp_32.rs")]
mod cpp;
#[cfg(not(target_arch = "x86"))]
mod cpp4;
mod file;
mod float;
mod format;
#[cfg(target_arch = "x86")]
mod handlers_32;
#[cfg(target_arch = "x86")]
mod intrinsics_32;
mod kept;
mod keys;
mod math;
mod memory;
mod names;
mod objects;
mod old;
mod paths;
mod scan;
mod start;
mod string;
mod throw;
mod time;
mod ucrt;
mod wide;

use client::ntdll;

include!(concat!(env!("OUT_DIR"), "/names.rs"));

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn GetStdHandle(which: u32) -> u64;
    fn SetStdHandle(which: u32, handle: u64) -> i32;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: u64, size: u32) -> i32;
    fn GetFileType(file: u64) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32,
        template: u64) -> u64;
    fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32;
    fn ReadConsoleInputW(handle: u64, records: *mut [u16; 10], length: u32, count: *mut u32) -> i32;
    fn PeekConsoleInputW(handle: u64, records: *mut [u16; 10], length: u32, count: *mut u32) -> i32;
    fn SetConsoleMode(handle: u64, mode: u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, from: u32) -> i32;
    fn GetFileInformationByHandle(file: u64, data: *mut [u32; 13]) -> i32;
    fn GetFileAttributesExW(name: *const u16, class: u32, data: *mut u32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn GetCommandLineA() -> *mut u8;
    fn GetCommandLineW() -> *mut u16;
    fn GetEnvironmentStringsW() -> *mut u16;
    fn FreeEnvironmentStringsW(strings: *mut u16) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn GetFullPathNameW(name: *const u16, size: u32, target: *mut u16, file: *mut *mut u16) -> u32;
    fn GetCurrentDirectoryW(size: u32, target: *mut u16) -> u32;
    fn SetCurrentDirectoryW(name: *const u16) -> i32;
    fn FindFirstFileW(name: *const u16, data: *mut [u32; 148]) -> u64;
    fn FindNextFileW(search: u64, data: *mut [u32; 148]) -> i32;
    fn FindClose(search: u64) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn FlushFileBuffers(file: u64) -> i32;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    fn GetTempPathW(size: u32, target: *mut u16) -> u32;
    fn CreateThread(security: u64, stack: usize, entry: usize, argument: usize, flags: u32, id: *mut u32) -> u64;
    fn ResumeThread(thread: u64) -> u32;
    fn ExitThread(code: u32) -> !;
    fn GetCurrentProcessId() -> u32;
    fn GetModuleFileNameW(module: u64, target: *mut u16, size: u32) -> u32;
    fn GetProcessTimes(process: u64, start: *mut nt::Full, end: *mut nt::Full, kernel: *mut nt::Full, user: *mut nt::Full) -> i32;
}

/// Was jeder Thread für sich hat.
#[derive(Default)]
struct Own {
    errno: i32,
    system_error: u32,
    /// Hier macht `strtok` weiter.
    token: usize,
    wide_token: usize,
    random: u32,
    time: [i32; 9],
    text: [u8; 32],
    wide_text: [u16; 32],
    catching: cpp::Innermost,
    #[cfg(not(target_arch = "x86"))]
    left: cpp::Left,
    /// Geworfene, die noch niemand gefangen hat
    uncaught: i32,
    float_error: i32,
    signal_details: nt::Word,
    /// Was `signal` für Fehler im Code dieses Threads einstellt: ungültiger Befehl, Rechnen, Speicher
    faults: [usize; 3],
    /// Macht aus Fehlern im Code C++-Ausnahmen, siehe `_set_se_translator`.
    translator: usize,
    /// Den hat er gerade vor sich.
    foreign: cpp::Record,
    /// Sein Handle, wenn er es am Ende selbst schließt, siehe `_beginthread`
    thread: u64,
    /// Wen dieser Thread bei falschen Angaben ruft
    wrong: usize,
    /// Texte, die bis zum nächsten Aufruf gelten
    digits: alloc::vec::Vec<u8>,
    wide_message: alloc::vec::Vec<u16>,
}
static mut SLOT: u32 = 0;

unsafe extern "system" fn free_own(own: *mut Own) {
    drop(alloc::boxed::Box::from_raw(own));
}
fn own() -> &'static mut Own {
    unsafe {
        let mut value = 0;
        ntdll::RtlFlsGetValue(SLOT, &mut value);
        if value == 0 {
            value = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(Own { random: 1, ..Own::default() })) as u64;
            ntdll::RtlFlsSetValue(SLOT, value);
        }
        &mut *(value as *mut Own)
    }
}

#[bridge::export]
unsafe extern "system" fn library_entry(_module: u64, reason: u32, _reserved: u64) -> i32 {
    match reason {
        1 => {
            let status = ntdll::RtlFlsAlloc(free_own as *const () as usize, &raw mut SLOT);
            if status != nt::Status::SUCCESS {
                return 0;
            }
            start::prepare();
            file::prepare();
            time::_tzset();
        }
        0 => {
            file::flush_all();
        }
        _ => {}
    }
    1
}

mod code {
    pub const ENOENT: i32 = 2;
    pub const EIO: i32 = 5;
    pub const EBADF: i32 = 9;
    pub const ENOMEM: i32 = 12;
    pub const EACCES: i32 = 13;
    pub const EEXIST: i32 = 17;
    pub const EINVAL: i32 = 22;
    pub const EMFILE: i32 = 24;
    pub const ENOSPC: i32 = 28;
    pub const ESPIPE: i32 = 29;
    pub const EROFS: i32 = 30;
    pub const EPIPE: i32 = 32;
    pub const ERANGE: i32 = 34;
    pub const ENOSYS: i32 = 40;
    pub const ENOTEMPTY: i32 = 41;
    pub const EILSEQ: i32 = 42;
}
fn set_errno(value: i32) {
    own().errno = value;
}
/// Übersetzt den letzten Fehler von Win32.
fn set_system_error() {
    let error = unsafe { GetLastError() };
    own().system_error = error;
    set_errno(match error {
        2 | 3 | 123 | 161 | 206 | 267 => code::ENOENT,
        5 | 32 | 33 => code::EACCES,
        6 => code::EBADF,
        8 | 14 => code::ENOMEM,
        19 => code::EROFS,
        80 | 183 => code::EEXIST,
        112 => code::ENOSPC,
        145 => code::ENOTEMPTY,
        109 | 232 | 233 => code::EPIPE,
        1117 | 121 => code::EIO,
        _ => code::EINVAL,
    });
}
#[bridge::export]
pub extern "C" fn _errno() -> *mut i32 {
    &mut own().errno
}
#[bridge::export]
pub extern "C" fn __doserrno() -> *mut u32 {
    &mut own().system_error
}
#[bridge::export]
pub unsafe extern "C" fn _get_errno(value: *mut i32) -> i32 {
    value.write(own().errno);
    0
}
#[bridge::export]
pub extern "C" fn _set_errno(value: i32) -> i32 {
    set_errno(value);
    0
}

/// Englisch und in diesem Wortlaut, Programme und Skripte vergleichen das.
const fn message(error: i32) -> &'static [u8] {
    match error {
        0 => b"No error\0",
        1 => b"Operation not permitted\0",
        2 => b"No such file or directory\0",
        3 => b"No such process\0",
        4 => b"Interrupted function call\0",
        5 => b"Input/output error\0",
        6 => b"No such device or address\0",
        7 => b"Arg list too long\0",
        8 => b"Exec format error\0",
        9 => b"Bad file descriptor\0",
        10 => b"No child processes\0",
        11 => b"Resource temporarily unavailable\0",
        12 => b"Not enough space\0",
        13 => b"Permission denied\0",
        14 => b"Bad address\0",
        16 => b"Resource device\0",
        17 => b"File exists\0",
        18 => b"Improper link\0",
        19 => b"No such device\0",
        20 => b"Not a directory\0",
        21 => b"Is a directory\0",
        22 => b"Invalid argument\0",
        23 => b"Too many open files in system\0",
        24 => b"Too many open files\0",
        25 => b"Inappropriate I/O control operation\0",
        27 => b"File too large\0",
        28 => b"No space left on device\0",
        29 => b"Invalid seek\0",
        30 => b"Read-only file system\0",
        31 => b"Too many links\0",
        32 => b"Broken pipe\0",
        33 => b"Domain error\0",
        34 => b"Result too large\0",
        36 => b"Resource deadlock avoided\0",
        38 => b"Filename too long\0",
        39 => b"No locks available\0",
        40 => b"Function not implemented\0",
        41 => b"Directory not empty\0",
        42 => b"Illegal byte sequence\0",
        _ => b"Unknown error\0",
    }
}
#[bridge::export]
pub extern "C" fn strerror(error: i32) -> *const u8 {
    message(error).as_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn perror(text: *const u8) {
    let error = own().errno;
    let text = base::text::slice(text);
    if !text.is_empty() {
        file::error_output(text);
        file::error_output(b": ");
    }
    file::error_output(message(error).split_last().map_or(&[], |(_, text)| text));
    file::error_output(b"\n");
}

