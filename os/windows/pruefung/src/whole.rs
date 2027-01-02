// SPDX-License-Identifier: GPL-2.0-or-later
//! Everything about an open file at once, and how it was opened: that is how Node.js and with it every Electron program asks for `stat` and
//! takes over a pipe. Runs the same on real Windows, `whole.txt` is from there.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: Word, how: u32, flags: u32, template: Word) -> Word;
    fn WriteFile(file: Word, data: *const u8, length: u32, written: *mut u32, overlapped: Word) -> i32;
    fn CloseHandle(handle: Word) -> i32;
    fn CreateNamedPipeW(name: *const u16, open: u32, mode: u32, most: u32, out: u32, within: u32, time: u32, security: Word) -> Word;
    fn CreatePipe(read: *mut Word, write: *mut Word, security: Word, size: u32) -> i32;
    fn GetTempPathW(room: u32, target: *mut u16) -> u32;
    fn CreateDirectoryW(name: *const u16, security: Word) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQueryInformationFile(file: Word, result: *mut [Word; 2], buffer: *mut nt::Full, length: u32, class: u32) -> u32;
    fn NtQueryVolumeInformationFile(file: Word, result: *mut [Word; 2], buffer: *mut nt::Full, length: u32, class: u32) -> u32;
}
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const ATTRIBUTES: u32 = 0x80;
const MODE: u32 = 16;
const ALL: u32 = 18;
const FOLDER: u32 = 0x0200_0000;
const OVERLAPPED: u32 = 0x4000_0000;

unsafe fn ask(file: Word, class: u32, length: u32) -> (u32, Word, [u64; 80]) {
    let (mut result, mut buffer) = ([0, 0], [!0u64; 80]);
    let status = NtQueryInformationFile(file, &mut result, buffer.as_mut_ptr(), length, class);
    (status, result[1], buffer)
}
unsafe fn mode(file: Word) -> String {
    let (status, used, data) = ask(file, MODE, 4);
    if status == 0 { format!(" {:x}/{used}", data[0] as u32) } else { format!(" !{status:x}") }
}
pub fn run() -> String {
    unsafe { [all(), modes(), volume()].concat() }
}
unsafe fn temp(name: &str) -> String {
    let mut path = [0; 300];
    let length = GetTempPathW(300, path.as_mut_ptr()) as usize;
    String::from_utf16_lossy(&path[..length]) + name
}
unsafe fn all() -> String {
    let mut out = String::new();
    let (folder, path) = (temp("ganz-geprueft"), temp("ganz-geprueft\\Datei.txt"));
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    let file = CreateFileW(wide(&path).as_ptr(), READ | WRITE, 3, 0, 2, 0, 0);
    WriteFile(file, c"hallo".as_ptr().cast(), 5, &mut 0, 0);
    for (name, file) in [("Datei", file), ("nur Merkmale", CreateFileW(wide(&path).as_ptr(), ATTRIBUTES, 3, 0, 3, FOLDER, 0)), ("Ordner", CreateFileW(wide(&folder).as_ptr(), ATTRIBUTES, 7, 0, 3, FOLDER, 0))] {
        let (status, used, data) = ask(file, ALL, 640);
        let part = |class, length| ask(file, class, length).2;
        let (basic, standard, number, position) = (part(4, 40), part(5, 24), part(6, 8), part(14, 8));
        // Everything in it is what the single questions say.
        out += &format!("{name}: {status:x} einzeln gleich {} {} {} {}", data[..4] == basic[..4] && data[4] as u32 == basic[4] as u32, data[5..7] == standard[..2] && data[7] & 0xffff_ffff_ffff == standard[2] & 0xffff_ffff_ffff, data[8] == number[0], data[10] == position[0]);
        out += &format!(", Rechte {:x}, Stelle {}, Art {:x}", data[9] >> 32, data[10], data[11] as u32);
        let length = data[12] as u32 as usize;
        if status != 0 {
            return out + &format!(" Fehler {status:x}\n");
        }
        let text: Vec<u16> = (0..length / 2).map(|i| data.as_ptr().cast::<u16>().add(50 + i).read()).collect();
        let text = String::from_utf16_lossy(&text);
        out += &format!(", Name {} {}, Länge {}\n", path.ends_with(&text) || folder.ends_with(&text), text.starts_with('\\'), used as usize == 100 + length);
        for room in [103, 104, 108, 100 + length as u32 - 2] {
            let (status, used, data) = ask(file, ALL, room);
            out += &format!(" {} {status:x}", if room > 108 { "knapp".into() } else { format!("{room}") });
            if status != 0xc000_0004 {
                out += &format!(" {} {} {}", used as u32 == room, data[12] as u32 as usize == length, data[13] >> 32 == 0xffff_ffff);
            }
        }
        out += "\n";
        CloseHandle(file);
    }
    DeleteFileW(wide(&path).as_ptr());
    RemoveDirectoryW(wide(&folder).as_ptr());
    out
}
unsafe fn modes() -> String {
    let path = temp("wie-geprueft.txt");
    let mut out = String::from("Wie geöffnet:");
    for flags in [0, OVERLAPPED, 0x8000_0000, 0x0800_0000, 0x1000_0000, 0x0400_0000, 0xc000_0000, 0x2000_0000] {
        let file = CreateFileW(wide(&path).as_ptr(), READ | WRITE | 0x1_0000, 7, 0, 4, flags, 0);
        out += &mode(file);
        CloseHandle(file);
    }
    let file = CreateFileW(wide(&path).as_ptr(), READ | WRITE, 7, 0, 4, 0, 0);
    out += &format!(", zu klein {:x}", ask(file, MODE, 3).0);
    CloseHandle(file);
    DeleteFileW(wide(&path).as_ptr());
    out += "\nPipes:";
    let name = wide("\\\\.\\pipe\\wie-geprueft");
    for flags in [0, OVERLAPPED] {
        let server = CreateNamedPipeW(name.as_ptr(), 3 | flags, 0, 1, 0, 0, 0, 0);
        let client = CreateFileW(name.as_ptr(), READ | WRITE, 0, 0, 3, flags ^ OVERLAPPED, 0);
        out += &format!("{}{}", mode(server), mode(client));
        CloseHandle(client);
        CloseHandle(server);
    }
    // libuv names its own pipes this way. Both mean the same place.
    for (server, client) in [(r"\\?\pipe\uv\wie-geprueft", r"\\.\pipe\uv\wie-geprueft"), (r"\\.\pipe\wie-geprueft", r"\\?\PIPE\wie-geprueft"), (r"//?/pipe/wie-geprueft", r"//./pipe/wie-geprueft")] {
        let server = CreateNamedPipeW(wide(server).as_ptr(), 3, 0, 1, 0, 0, 0, 0);
        let client = CreateFileW(wide(client).as_ptr(), READ | WRITE, 0, 0, 3, 0, 0);
        out += &format!(" {} {}", server != !0, client != !0);
        CloseHandle(client);
        CloseHandle(server);
    }
    let (mut read, mut write) = (0, 0);
    CreatePipe(&mut read, &mut write, 0, 0);
    out += &format!(", namenlos{}{}\n", mode(read), mode(write));
    CloseHandle(read);
    CloseHandle(write);
    out
}
/// Of the drive most only want the serial number, and have no room for its name.
unsafe fn volume() -> String {
    let folder = temp("");
    let file = CreateFileW(wide(&folder).as_ptr(), ATTRIBUTES, 7, 0, 3, FOLDER, 0);
    let mut out = String::new();
    // Name: where its length is, where it begins, what is asked for at least
    for (class, place, start, least) in [(1, 12, 18, 24), (5, 8, 12, 16)] {
        let ask = |length: u32| {
            let (mut result, mut buffer) = ([0, 0], [!0u64; 80]);
            let status = NtQueryVolumeInformationFile(file, &mut result, buffer.as_mut_ptr(), length, class);
            (status, result[1] as usize, buffer)
        };
        let (status, used, whole) = ask(640);
        let length = whole.as_ptr().cast::<u8>().add(place).cast::<u32>().read_unaligned() as usize;
        out += &format!("Laufwerk {class}: {status:x} {}", used == start + length);
        for room in [least - 1, least] {
            let (status, used, part) = ask(room);
            let fits = start + length <= room as usize;
            // How long the name is differs from computer to computer.
            out += &format!(", {room} {}", if status == if fits { 0 } else { 0x8000_0005 } { "wie erwartet".into() } else { format!("{status:x}") });
            if status != 0xc000_0004 {
                let said = part.as_ptr().cast::<u8>().add(place).cast::<u32>().read_unaligned() as usize;
                out += &format!(" {} {} {}", used == if fits { start + length } else { room as usize }, part[0] == whole[0], said == if class == 1 { length } else { length.min(room as usize - start) });
            }
        }
        out += "\n";
    }
    // Size and free space, with and without what the user may not have: the same as the shorter question, as long as nobody has a limit.
    let ask = |length: u32, class: u32| {
        let (mut result, mut buffer) = ([0, 0], [!0u64; 4]);
        let status = NtQueryVolumeInformationFile(file, &mut result, buffer.as_mut_ptr(), length, class);
        (status, result[1], buffer)
    };
    let (_, _, short) = ask(24, 3);
    let (status, used, full) = ask(32, 7);
    out += &format!("Platz: {status:x} {used} {} {} {}, zu klein {:x}\n", full[0] == short[0], full[1] == full[2], full[3] == short[2], ask(31, 7).0);
    CloseHandle(file);
    out
}
