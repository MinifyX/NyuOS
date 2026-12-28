// SPDX-License-Identifier: GPL-2.0-or-later
//! `GetFileInformationByHandleEx` bei Pipes, Dateien und anderem. Läuft genauso auf echtem Windows.
use crate::wide;
use alloc::{format, string::String};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, limit: u32, out: u32, into: u32, timeout: u32,
        security: *const [nt::Word; 3]) -> u64;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn GetFileInformationByHandleEx(file: u64, class: u32, data: *mut u8, length: u32) -> i32;
    fn WriteFile(file: u64, data: *const u8, length: u32, done: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut handles = [0u64; 7];
    handles[0] = CreateNamedPipeW(wide(r"\\.\pipe\Nyu-Auskunft\Mit Ordner").as_ptr(), 3, 0, 2, 4096, 8192, 0, null());
    handles[1] = CreateFileW(wide(r"\\.\pipe\nyu-auskunft\mit ordner").as_ptr(), 0xc000_0000, 0, 0, 3, 0, 0);
    let [_, _, read, write, ..] = &mut handles;
    CreatePipe(read, write, null(), 4096);
    handles[4] = CreateFileW(wide(r"C:\Windows\System32\kernel32.dll").as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    handles[5] = CreateFileW(wide("NUL").as_ptr(), 0xc000_0000, 3, 0, 3, 0, 0);
    handles[6] = CreateEventW(0, 1, 0, null());
    WriteFile(handles[1], b"hallo".as_ptr(), 5, &mut 0, 0);
    for (name, handle) in ["Server", "Client", "Lesen", "Schreiben", "Datei", "NUL", "Ereignis"].into_iter().zip(handles) {
        for (class, size) in [(2, 600), (2, 20), (2, 8), (2, 7), (0, 40), (0, 39), (1, 24), (1, 23)] {
            let mut data = [0xaau64; 80];
            SetLastError(0);
            let good = GetFileInformationByHandleEx(handle, class, data.as_mut_ptr().cast(), size);
            let error = GetLastError();
            out += &format!("{name} {class} mit {size}: {good} {error}");
            let bytes = core::slice::from_raw_parts(data.as_ptr().cast::<u8>(), size as usize);
            if class == 2 && (good != 0 || error == 234) {
                let units = bytes[4..].chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]]));
                let length = data[0] as u32;
                out += &format!(" {length} {:?}", String::from_utf16_lossy(&units.take(length as usize / 2).collect::<alloc::vec::Vec<_>>()));
            } else if good != 0 && name != "Datei" {
                out += &format!(" {bytes:x?}");
            }
            out += "\n";
        }
    }
    for handle in handles {
        CloseHandle(handle);
    }
    out
}
