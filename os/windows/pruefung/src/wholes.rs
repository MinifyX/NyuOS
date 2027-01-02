// SPDX-License-Identifier: GPL-2.0-or-later
//! Everything about a file in one answer (`FileAllInformation`), the volume with little room, and how the names of pipes begin. Node.js asks this way for the root of a drive.
//! Runs the same on real Windows, `wholes.txt` comes from there.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn NtQueryInformationFile(file: u64, result: *mut [nt::Word; 2], buffer: *mut u8, length: u32, class: u32) -> u32;
    fn NtQueryVolumeInformationFile(file: u64, result: *mut [nt::Word; 2], buffer: *mut u8, length: u32, class: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, limit: u32, out: u32, into: u32, timeout: u32, security: u64) -> u64;
    fn WaitNamedPipeW(name: *const u16, timeout: u32) -> i32;
    fn GetLastError() -> u32;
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
    // The volume: too little room for the name still gives the beginning. Names differ, so only how they fit is compared.
    let file = CreateFileW("C:\\\0".encode_utf16().collect::<Vec<u16>>().as_ptr(), 0x80, 7, 0, 3, 0x200_0000, 0);
    for (class, smallest) in [(1, 24), (3, 24), (4, 8), (5, 16)] {
        out += &format!("volume {class}:");
        for length in [smallest - 1, smallest, smallest + 1, 600] {
            let (mut room, mut result) = (Room([0xaa; 600]), [0x77; 2]);
            let status = NtQueryVolumeInformationFile(file, &mut result, room.0.as_mut_ptr(), length, class);
            // The label of the drive is another one on every computer, so is whether it fits.
            out += &if class == 1 && status >> 30 != 3 { String::from(" given") } else { format!(" {status:x}") };
            if status >> 30 != 3 {
                let (used, at) = (result[1] as usize, if class == 1 { 12 } else { 8 });
                let name = u32::from_le_bytes(room.0[at..at + 4].try_into().unwrap()) as usize;
                let whole = match class {
                    1 => 18 + name,
                    5 => 12 + name,
                    _ => smallest as usize,
                };
                // Nothing is written behind what it says is there, and it is as much as fits.
                let clean = room.0[used.min(600)..].iter().all(|&b| b == 0xaa) && used == whole.min(length as usize);
                // A cut name of a file system has its full length on FAT and the cut one on NTFS.
                out += &format!(" {}", clean && (class == 5 || (status == 0) == (whole <= length as usize)));
            }
        }
        out.push('\n');
    }
    CloseHandle(file);
    // How the name of a pipe may begin: made, waited for and opened in each spelling, and opened in the usual one. Node.js takes the second.
    let usual: Vec<u16> = "\\\\.\\pipe\\nyu-wholes\0".encode_utf16().collect();
    for start in ["\\\\.\\pipe\\", "\\\\?\\pipe\\", "\\\\?\\PIPE\\", "//?/pipe/", "//./pipe/", "\\\\?/pipe\\", "\\??\\pipe\\"] {
        let name: Vec<u16> = start.encode_utf16().chain("nyu-wholes\0".encode_utf16()).collect();
        let made = |pipe| if pipe == u64::MAX { GetLastError() } else { 0 };
        let pipe = CreateNamedPipeW(name.as_ptr(), 3, 0, 1, 512, 512, 0, 0);
        out += &format!("{start} made {}", made(pipe));
        CloseHandle(pipe);
        for open in [&name, &usual] {
            let pipe = CreateNamedPipeW(usual.as_ptr(), 3, 0, 1, 512, 512, 0, 0);
            let waited = if WaitNamedPipeW(open.as_ptr(), 1) == 0 { GetLastError() } else { 0 };
            let end = CreateFileW(open.as_ptr(), 0xc000_0000, 0, 0, 3, 0, 0);
            out += &format!(", waited {waited} opened {}", made(end));
            CloseHandle(end);
            CloseHandle(pipe);
        }
        out.push('\n');
    }
    out
}
