// SPDX-License-Identifier: GPL-2.0-or-later
//! Everything about a file in one answer (`FileAllInformation`). Node.js asks this way for the root of a drive.
//! Runs the same on real Windows, `wholes.txt` comes from there.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn NtQueryInformationFile(file: u64, result: *mut [nt::Word; 2], buffer: *mut u8, length: u32, class: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn SetFilePointer(file: u64, distance: i32, high: *mut i32, from: u32) -> u32;
}
const ALL: u32 = 18;
#[repr(align(8))]
struct Room([u8; 600]);

unsafe fn ask(file: u64, class: u32, length: u32) -> (u32, usize, Room) {
    let (mut room, mut result) = (Room([0xaa; 600]), [0x77; 2]);
    let status = NtQueryInformationFile(file, &mut result, room.0.as_mut_ptr(), length, class);
    (status, result[1] as usize, room)
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    for (path, access, flags) in [("C:\\", 0x80, 0x200_0000), ("C:\\Windows\\System32", 0x80, 0x220_0000), ("C:\\Windows\\System32\\ntdll.dll", 0x8000_0000u32, 0), ("C:\\Windows\\System32\\ntdll.dll", 0x8000_0000, 0x4000_0000),
        ("C:\\Windows\\System32\\ntdll.dll", 0x10_0000, 0)] {
        let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
        let file = CreateFileW(wide.as_ptr(), access, 7, 0, 3, flags, 0);
        out += &format!("{path} {access:x} {flags:x}: {}", file != u64::MAX);
        if flags == 0 {
            SetFilePointer(file, 7, core::ptr::null_mut(), 0);
        }
        for length in [103, 104, 108, 600] {
            let (status, used, room) = ask(file, ALL, length);
            out += &format!(", {length}: {status:x}");
            if status >> 30 != 3 {
                let name = u32::from_le_bytes(room.0[96..100].try_into().unwrap());
                out += &format!(" {used} name {name} {}", room.0[used.min(600)..].iter().all(|&b| b == 0xaa));
            }
        }
        let (status, _, room) = ask(file, ALL, 600);
        if status == 0 {
            // Each part is what its own question answers.
            for (class, at, size) in [(4, 0, 36), (5, 40, 22), (6, 64, 8), (8, 76, 4), (14, 80, 8), (9, 96, 4)] {
                let (status, _, part) = ask(file, class, 600);
                out += &format!(", {class} {}", status == 0 && part.0[..size] == room.0[at..at + size]);
            }
            let length = u32::from_le_bytes(room.0[96..100].try_into().unwrap()) as usize;
            let name: Vec<u16> = room.0[100..100 + length].chunks(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
            out += &format!(", position {}, mode {:x}, \"{}\"", room.0[80], u32::from_le_bytes(room.0[88..92].try_into().unwrap()), String::from_utf16_lossy(&name));
        }
        CloseHandle(file);
        out.push('\n');
    }
    out
}
