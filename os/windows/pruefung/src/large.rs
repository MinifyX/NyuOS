// SPDX-License-Identifier: GPL-2.0-or-later
//! Eingeblendete Dateien, die größer sind als der freie Speicher
use crate::api::*;
use alloc::{vec, vec::Vec};
use core::{ptr::null, sync::atomic::{AtomicU32, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn MapViewOfFile(mapping: u64, access: u32, high: u32, low: u32, size: u64) -> u64;
    fn UnmapViewOfFile(address: u64) -> i32;
    fn GlobalMemoryStatus(status: *mut [nt::Word; 7]);
}
const NAME: *const u8 = c"C:\\Benutzer\\Nutzer\\gross.bin".as_ptr().cast();
const MIB: u64 = 1 << 20;
const SIZE: u64 = 10 * MIB + 5000;
const LEFT: u64 = 5 * MIB;

fn number(at: u64) -> u32 {
    (at as u32).wrapping_mul(0x9e37_79b1) ^ 0x55
}
unsafe fn free() -> u64 {
    let mut status = [0; 7];
    GlobalMemoryStatus(&mut status);
    client::sign(status[if WORD == 8 { 2 } else { 3 }])
}
unsafe fn read_at(file: u64, at: u64, buffer: *mut u8, length: u32) -> u32 {
    let mut count = 0;
    assert!(SetFilePointerEx(file, at as i64, core::ptr::null_mut(), 0) == 1);
    if ReadFile(file, buffer, length, &mut count, 0) == 1 { count } else { 0 }
}
static WRONG: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn reader(base: u64) -> u32 {
    // Quer durch die Datei, damit sich beide ständig Seiten wegnehmen.
    let mut random = base | 1;
    for _ in 0..3000 {
        random = random.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        let at = (random >> 20) % (SIZE / 4) * 4;
        if (((base & !1) + at) as *const u32).read_volatile() != number(at) {
            WRONG.fetch_add(1, SeqCst);
        }
    }
    0
}

pub unsafe fn run() {
    laid_out();
    let file = CreateFileA(NAME, 0xc000_0000, 3, 0, 2, 0, 0);
    assert!(file != u64::MAX);
    let mut at = 0;
    while at < SIZE {
        let part: Vec<u32> = (at..(at + MIB).min(SIZE)).step_by(4).map(number).collect();
        let mut count = 0;
        assert!(WriteFile(file, part.as_ptr().cast(), 4 * part.len() as u32, &mut count, 0) == 1);
        at += u64::from(count);
    }
    let mapping = CreateFileMappingW(file, 0, 4, 0, 0, null());
    let before = free();
    let base = MapViewOfFile(mapping, 6, 0, 0, 0);
    assert!(mapping != 0 && base != 0 && before - free() < MIB, "Einblenden allein kostet nichts");
    let region = region(0, base + 5000);
    assert!(region[0] == base + 4096 && region[3] == SIZE.next_multiple_of(4096) - 4096 && region[4] == 4 << 32 | 0x1000);

    // Fast allen Speicher belegen, dann passt die Datei nicht mehr hinein.
    let mut blocks = Vec::with_capacity(1024);
    while free() > LEFT {
        let block = VirtualAlloc(0, MIB / 4, 0x3000, 4);
        // Mit 32 Bit gehen vorher die Adressen aus.
        if WORD == 4 && block == 0 {
            break;
        }
        assert!(block != 0);
        blocks.push(block);
    }
    let get = |at: u64| ((base + at) as *const u32).read_volatile();
    for round in 0..2 {
        assert!((0..SIZE).step_by(1024).all(|at| get(at) == number(at)), "Runde {round}");
    }
    assert!(MapViewOfFile(mapping, 1, 0, 0, 0) == 0 && GetLastError() == 8, "Eine eigene Kopie braucht Speicher");
    let threads = [base, base | 1].map(|argument| CreateThread(0, 0, reader, argument, 0, core::ptr::null_mut()));
    for thread in threads {
        assert!(WaitForSingleObject(thread, 15_000) == 0 && CloseHandle(thread) == 1);
    }
    assert!(WRONG.load(SeqCst) == 0);

    // Geänderte Seiten kommen in die Datei, bevor sie weichen.
    for at in (0..SIZE).step_by(4096) {
        ((base + at) as *mut u32).write_volatile(!number(at));
    }
    assert!((0..SIZE).step_by(2048).all(|at| get(at) == if at % 4096 == 0 { !number(at) } else { number(at) }));

    // Aus der Ansicht in dieselbe Datei schreiben und aus ihr hineinlesen, auch wenn dort noch keine Seite ist
    let mut count = 0;
    assert!(SetFilePointerEx(file, 0, core::ptr::null_mut(), 2) == 1);
    assert!(WriteFile(file, (base + 100) as *const u8, 300_000, &mut count, 0) == 1 && count == 300_000);
    let mut copy = vec![0u8; 300_000];
    assert!(read_at(file, SIZE, copy.as_mut_ptr(), 400_000) == 300_000);
    assert!(copy == core::slice::from_raw_parts((base + 100) as *const u8, 300_000));
    assert!(read_at(file, SIZE, (base + 9 * MIB + 3) as *mut u8, 400_000) == 300_000);
    assert!(copy == core::slice::from_raw_parts((base + 9 * MIB + 3) as *const u8, 300_000));

    // Nicht mehr gebrauchte Seiten machen neuem Speicher Platz.
    let wanted = free() + MIB / 2;
    let block = VirtualAlloc(0, wanted, 0x3000, 4);
    assert!(block != 0 && VirtualFree(block, 0, 0x8000) == 1);

    // Solange sie eingeblendet ist, wird die Datei nicht kürzer.
    assert!(SetFilePointerEx(file, 5000, core::ptr::null_mut(), 0) == 1);
    assert!(SetEndOfFile(file) == 0 && GetLastError() == 1224);
    assert!(UnmapViewOfFile(base) == 1 && CloseHandle(mapping) == 1);
    let mut word = 0u32;
    for at in (0..9 * MIB).step_by(256 * 1024) {
        assert!(read_at(file, at, (&raw mut word).cast(), 4) == 4 && word == !number(at));
    }
    assert!(SetFilePointerEx(file, 5000, core::ptr::null_mut(), 0) == 1 && SetEndOfFile(file) == 1);
    assert!(blocks.iter().all(|&block| VirtualFree(block, 0, 0x8000) == 1));
    assert!(CloseHandle(file) == 1 && DeleteFileA(NAME) == 1);
}

/// Eine Bibliothek zum Ansehen: Alles liegt, wo es geladen läge, und Speicher kostet nur, was jemand ansieht. Chrome holt so in jedem
/// Prozess seine 300 MB große Bibliothek.
unsafe fn laid_out() {
    let file = CreateFileA(c"C:\\Windows\\System32\\comctl32.dll".as_ptr().cast(), 0x8000_0000, 1, 0, 3, 0, 0);
    let mut data = vec![0u8; 8 << 20];
    let length = read_at(file, 0, data.as_mut_ptr(), data.len() as u32);
    data.truncate(length as usize);
    let number = |at: usize, count: usize| data[at..at + count].iter().rev().fold(0, |sum, &byte| sum << 8 | usize::from(byte));
    for kind in [0x100_0002, 0x1100_0002] {
        let before = free();
        let mapping = CreateFileMappingW(file, 0, kind, 0, 0, null());
        let base = MapViewOfFile(mapping, 4, 0, 0, 0);
        assert!(mapping != 0 && base != 0 && before.saturating_sub(free()) < MIB / 2);
        let header = number(0x3c, 4);
        let (sections, size) = (header + 24 + number(header + 20, 2), number(header + 80, 4));
        let mut wanted = vec![0u8; size.next_multiple_of(4096)];
        let head = number(header + 84, 4);
        wanted[..head].copy_from_slice(&data[..head]);
        for at in (0..number(header + 6, 2)).map(|i| sections + 40 * i) {
            let [virtual_size, to, stored, from] = [8, 12, 16, 20].map(|field| number(at + field, 4));
            let length = stored.min(virtual_size);
            wanted[to..to + length].copy_from_slice(&data[from..from + length]);
        }
        assert!(core::slice::from_raw_parts(base as *const u8, wanted.len()) == wanted);
        assert!(MapViewOfFile(mapping, 2, 0, 0, 0) == 0 && GetLastError() == 5);
        assert!(UnmapViewOfFile(base) == 1 && CloseHandle(mapping) == 1);
    }
    CloseHandle(file);
    let file = CreateFileA(c"C:\\Windows\\Fonts\\UwUSans-Regular.ttf".as_ptr().cast(), 0x8000_0000, 1, 0, 3, 0, 0);
    assert!(CreateFileMappingW(file, 0, 0x100_0002, 0, 0, null()) == 0 && GetLastError() == 193);
    CloseHandle(file);
}

/// Ein Teil der Datei liegt auf einem kaputten Sektor. Der Rest bleibt lesbar, dort gibt es eine Ausnahme.
pub unsafe fn broken() {
    let file = CreateFileA(c"C:\\Test\\defekt.bin".as_ptr().cast(), 0x8000_0000, 3, 0, 3, 0, 0);
    let base = MapViewOfFile(CreateFileMappingW(file, 0, 2, 0, 0, null()), 4, 0, 0, 0);
    assert!(base != 0);
    let mut whole = [0u8; 4096];
    assert!(read_at(file, 0, whole.as_mut_ptr(), 4096) == 4096);
    assert!(core::slice::from_raw_parts(base as *const u8, 4096) == whole);
    // Ein Systemaufruf meldet es als Fehler …
    let other = CreateFileA(NAME, 0xc000_0000, 3, 0, 2, 0, 0);
    let mut count = 0;
    assert!(WriteFile(other, (base + 4096) as *const u8, 10, &mut count, 0) == 0 && GetLastError() == 999);
    assert!(CloseHandle(other) == 1 && DeleteFileA(NAME) == 1);
    // … und ein direkter Zugriff beendet das Programm mit STATUS_IN_PAGE_ERROR.
    ((base + 4096) as *const u8).read_volatile();
}
