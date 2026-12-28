// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen aus Ordnern an einem Abschlussport. So warten Chrome, Node.js und viele Editoren auf Änderungen.
//! Läuft genauso auf echtem Windows, `outlet.txt` stammt von dort.
use crate::api::{Overlapped, EVENT};
use alloc::{format, string::String};
use core::{ffi::CStr, ptr::null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileA(name: *const u8, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn DeleteFileA(name: *const u8) -> i32;
    fn CreateDirectoryA(name: *const u8, security: u64) -> i32;
    fn RemoveDirectoryA(name: *const u8) -> i32;
    fn GetLastError() -> u32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn CreateIoCompletionPort(file: u64, port: u64, key: u64, threads: u32) -> u64;
    fn GetQueuedCompletionStatus(port: u64, count: *mut u32, key: *mut u64, overlapped: *mut u64, milliseconds: u32) -> i32;
    fn SetFileCompletionNotificationModes(file: u64, modes: u8) -> i32;
    fn CancelIoEx(file: u64, overlapped: *const Overlapped) -> i32;
    fn ReadDirectoryChangesW(folder: u64, buffer: *mut u8, length: u32, tree: i32, filter: u32, used: *mut u32,
        overlapped: *mut Overlapped, routine: u64) -> i32;
}
#[repr(align(4))]
struct Buffer([u8; 2000]);
const NAMES: u32 = 3;

unsafe fn create(name: &CStr) {
    CloseHandle(CreateFileA(name.as_ptr().cast(), 0x4000_0000, 7, 0, 2, 0, 0));
}
unsafe fn open(flags: u32) -> u64 {
    CreateFileA(c"Postfach".as_ptr().cast(), 1, 7, 0, 3, 0x0200_0000 | flags, 0)
}
#[bridge::callback]
unsafe extern "system" fn never(_error: u32, _count: u32, _overlapped: u64) {}

pub unsafe fn run() -> String {
    let mut out = String::new();
    CreateDirectoryA(c"Postfach".as_ptr().cast(), 0);
    let mut buffer = Buffer([0; 2000]);
    let mut order = [0; EVENT + 1];
    let room = buffer.0.as_mut_ptr();
    // Was als Nächstes am Port liegt
    let next = |port: u64, wait: u32, order: *const Overlapped| {
        let (mut count, mut key, mut found) = (9, 9, 0);
        let done = GetQueuedCompletionStatus(port, &mut count, &mut key, &mut found, wait);
        let error = if done == 0 { GetLastError() } else { 0 };
        format!("{done} Fehler {error}, {count} Bytes, Schlüssel {key}, unser Auftrag {}, Status {:x}\n", found as usize == order as usize, (*order)[0] as u32)
    };
    let plain = open(0);
    let port = CreateIoCompletionPort(plain, 0, 5, 0);
    out += &format!("Ohne Hintergrund: {} Fehler {}\n", port != 0, GetLastError());
    CloseHandle(plain);

    let folder = open(0x4000_0000);
    let port = CreateIoCompletionPort(folder, 0, 77, 0);
    out += &format!("Mit Hintergrund: {}\n", port != 0);
    let again = CreateIoCompletionPort(folder, port, 78, 0);
    out += &format!("Noch einmal: {} Fehler {}\n", again != 0, GetLastError());
    out += &format!("Anfangen: {}\n", ReadDirectoryChangesW(folder, room, 2000, 1, NAMES, null_mut(), &mut order, 0));
    out += &format!("Noch nichts: {}", next(port, 0, &order));
    create(c"Postfach\\a.txt");
    out += &format!("Neue Datei: {}", next(port, 5000, &order));
    out += &format!("Eintrag: {:?}\n", &buffer.0[..22]);
    out += &format!("Danach: {}", next(port, 50, &order));
    // Ein Rückruf und ein Port zugleich
    let done = ReadDirectoryChangesW(folder, room, 2000, 1, NAMES, null_mut(), &mut order, never as *const () as u64);
    out += &format!("Mit Rückruf: {done} Fehler {}\n", if done == 0 { GetLastError() } else { 0 });
    // Ein Ereignis dazu. Das unterste Bit heißt: nicht an den Port melden.
    for quiet in [0, 1] {
        let event = CreateEventW(0, 1, 0, null_mut());
        order[EVENT] = event as nt::Word | quiet;
        out += &format!("Mit Ereignis {quiet}: {}, ", ReadDirectoryChangesW(folder, room, 2000, 1, NAMES, null_mut(), &mut order, 0));
        if quiet == 0 { DeleteFileA(c"Postfach\\a.txt".as_ptr().cast()); } else { create(c"Postfach\\a.txt"); }
        out += &format!("gesetzt {}, {}", WaitForSingleObject(event, 5000) == 0, next(port, 50, &order));
        order[EVENT] = 0;
        CloseHandle(event);
    }
    // Zu wenig Platz: Fertig, aber ohne Einträge
    out += &format!("Zu klein: {}, ", ReadDirectoryChangesW(folder, room, 16, 1, NAMES, null_mut(), &mut order, 0));
    DeleteFileA(c"Postfach\\a.txt".as_ptr().cast());
    out += &next(port, 5000, &order);
    out += &format!("Abbrechen: {} ", ReadDirectoryChangesW(folder, room, 2000, 1, NAMES, null_mut(), &mut order, 0));
    out += &format!("{}, {}", CancelIoEx(folder, &order), next(port, 5000, &order));
    out += &format!("Eigene Regeln: {}\n", SetFileCompletionNotificationModes(folder, 1));
    out += &format!("Schließen: {} ", ReadDirectoryChangesW(folder, room, 2000, 1, NAMES, null_mut(), &mut order, 0));
    out += &format!("{}, {}", CloseHandle(folder), next(port, 5000, &order));
    CloseHandle(port);
    out += &format!("Aufräumen: {}\n", RemoveDirectoryA(c"Postfach".as_ptr().cast()));
    out
}
