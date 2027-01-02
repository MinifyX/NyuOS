// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen bei geänderten Ordnern und Aufrufe in einem wartenden Thread
use crate::api::*;
use alloc::{format, string::String, vec::Vec};
use core::{ffi::CStr, ptr::null_mut, sync::atomic::{AtomicU32, AtomicU64, Ordering::SeqCst}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ReadDirectoryChangesW(folder: u64, buffer: *mut u8, length: u32, tree: i32, filter: u32, used: *mut u32,
        overlapped: *mut Overlapped, routine: u64) -> i32;
    fn GetOverlappedResult(file: u64, overlapped: *const Overlapped, count: *mut u32, wait: i32) -> i32;
    fn CancelIo(file: u64) -> i32;
    fn CancelIoEx(file: u64, overlapped: *const Overlapped) -> i32;
    fn FindFirstChangeNotificationA(name: *const u8, tree: i32, filter: u32) -> u64;
    fn FindNextChangeNotification(handle: u64) -> i32;
    fn FindCloseChangeNotification(handle: u64) -> i32;
    fn QueueUserAPC(routine: unsafe extern "system" fn(nt::Word), thread: u64, value: u64) -> u32;
    fn SleepEx(milliseconds: u32, alertable: i32) -> u32;
    fn WaitForSingleObjectEx(handle: u64, milliseconds: u32, alertable: i32) -> u32;
    fn WaitForMultipleObjectsEx(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32, alertable: i32) -> u32;
    fn GetCurrentThread() -> u64;
    fn ResumeThread(thread: u64) -> u32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn NtQueryInformationThread(thread: nt::Word, class: u32, buffer: *mut nt::Word, length: u32, needed: *mut u32) -> u32;
}
const NONE: u64 = u64::MAX;
const NAMES: u32 = 3;
const CONTENT: u32 = 0x18;
const CALLED: u32 = 0xc0;
const TIMEOUT: u32 = 258;

unsafe fn create(name: &CStr) {
    let file = CreateFileA(name.as_ptr().cast(), 0x4000_0000, 7, 0, 2, 0, 0);
    assert!(file != NONE && CloseHandle(file) == 1, "{name:?}");
}
unsafe fn delete(name: &CStr) {
    assert!(DeleteFileA(name.as_ptr().cast()) == 1, "{name:?}");
}
unsafe fn open_folder(name: &CStr) -> u64 {
    let folder = CreateFileA(name.as_ptr().cast(), 1, 7, 0, 3, 0x4200_0000, 0);
    assert!(folder != NONE);
    folder
}
/// FILE_NOTIFY_INFORMATION als Text wie "1 neu.txt"
fn changes(bytes: &[u8]) -> Vec<String> {
    let mut found = Vec::new();
    let mut at = 0;
    while at < bytes.len() {
        let word = |i: usize| u32::from_le_bytes(bytes[at + i..at + i + 4].try_into().unwrap());
        let name: Vec<u16> = bytes[at + 12..at + 12 + word(8) as usize].chunks(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect();
        found.push(format!("{} {}", word(4), String::from_utf16_lossy(&name)));
        if word(0) == 0 {
            break;
        }
        at += word(0) as usize;
    }
    found
}
#[repr(align(4))]
struct Buffer([u8; 2000]);

/// So benutzt es 7-Zip: Das Handle meldet sich, danach stellt man es neu scharf.
unsafe fn simple() {
    let watch = FindFirstChangeNotificationA(c"Meldungen".as_ptr().cast(), 0, NAMES);
    assert!(watch != NONE && WaitForSingleObject(watch, 0) == TIMEOUT);
    create(c"Meldungen\\a.txt");
    assert!(WaitForSingleObject(watch, 0) == 0 && WaitForSingleObject(watch, 0) == 0);
    assert!(FindNextChangeNotification(watch) == 1 && WaitForSingleObject(watch, 0) == TIMEOUT);
    // Was zwischen Meldung und Scharfstellen geschieht, geht nicht verloren.
    delete(c"Meldungen\\a.txt");
    create(c"Meldungen\\b.txt");
    assert!(FindNextChangeNotification(watch) == 1 && WaitForSingleObject(watch, 0) == 0);
    assert!(FindNextChangeNotification(watch) == 1 && WaitForSingleObject(watch, 0) == TIMEOUT);
    // Unterordner und andere Arten von Änderungen sind nicht gefragt.
    create(c"Meldungen\\tief\\c.txt");
    assert!(SetFileAttributesA(c"Meldungen\\b.txt".as_ptr().cast(), 2) == 1 && WaitForSingleObject(watch, 0) == TIMEOUT);
    assert!(FindCloseChangeNotification(watch) == 1);
    delete(c"Meldungen\\b.txt");
    delete(c"Meldungen\\tief\\c.txt");
    assert!(FindFirstChangeNotificationA(c"Meldungen\\fehlt".as_ptr().cast(), 0, NAMES) == NONE && GetLastError() == 2);
    assert!(FindFirstChangeNotificationA(c"Meldungen".as_ptr().cast(), 0, 0) == NONE && GetLastError() == 87);
}

unsafe fn with_event() {
    let (mut buffer, mut used) = (Buffer([0; 2000]), 0);
    let event = CreateEventA(0, 1, 1, core::ptr::null());
    let mut order = order_with(event);
    let folder = open_folder(c"Meldungen");
    let read = |buffer: &mut Buffer, order: *mut Overlapped, length: u32| {
        assert!(ReadDirectoryChangesW(folder, buffer.0.as_mut_ptr(), length, 1, NAMES | CONTENT, null_mut(), order, 0) == 1);
    };
    read(&mut buffer, &mut order, 2000);
    assert!(WaitForSingleObject(event, 0) == TIMEOUT && order[0] == 0x103);
    assert!(GetOverlappedResult(folder, &order, &mut used, 0) == 0 && GetLastError() == 996);
    create(c"Meldungen\\eins.txt");
    assert!(WaitForSingleObject(event, 5000) == 0 && GetOverlappedResult(folder, &order, &mut used, 1) == 1);
    assert!(changes(&buffer.0[..used as usize]) == ["1 eins.txt"]);

    // Was dazwischen geschieht, sammelt sich. Zweimal dasselbe hintereinander steht nur einmal da.
    let file = CreateFileA(c"Meldungen\\eins.txt".as_ptr().cast(), 0x4000_0000, 7, 0, 3, 0, 0);
    for _ in 0..3 {
        assert!(WriteFile(file, b"Text".as_ptr(), 4, &mut used, 0) == 1);
    }
    CloseHandle(file);
    assert!(MoveFileA(c"Meldungen\\eins.txt".as_ptr().cast(), c"Meldungen\\zwei.txt".as_ptr().cast()) == 1);
    assert!(MoveFileA(c"Meldungen\\zwei.txt".as_ptr().cast(), c"Meldungen\\tief\\drei.txt".as_ptr().cast()) == 1);
    delete(c"Meldungen\\tief\\drei.txt");
    read(&mut buffer, &mut order, 2000);
    assert!(GetOverlappedResult(folder, &order, &mut used, 1) == 1);
    let found = changes(&buffer.0[..used as usize]);
    assert!(found == ["3 eins.txt", "4 eins.txt", "5 zwei.txt", "2 zwei.txt", "1 tief\\drei.txt", "2 tief\\drei.txt"], "{found:?}");

    // Passt nicht einmal eine hinein oder sind es zu viele: Das Programm muss selbst nachsehen.
    create(c"Meldungen\\vier.txt");
    read(&mut buffer, &mut order, 16);
    assert!(GetOverlappedResult(folder, &order, &mut used, 1) == 1 && used == 0 && order[0] == 0x10c);
    for _ in 0..150 {
        delete(c"Meldungen\\vier.txt");
        create(c"Meldungen\\vier.txt");
    }
    read(&mut buffer, &mut order, 2000);
    assert!(GetOverlappedResult(folder, &order, &mut used, 1) == 1 && used == 0 && order[0] == 0x10c);
    delete(c"Meldungen\\vier.txt");
    read(&mut buffer, &mut order, 2000);
    assert!(GetOverlappedResult(folder, &order, &mut used, 1) == 1 && changes(&buffer.0[..used as usize]) == ["2 vier.txt"]);

    // Abbrechen. Danach rührt niemand mehr den Puffer an.
    read(&mut buffer, &mut order, 2000);
    let mut other = ORDER;
    assert!(CancelIoEx(folder, &other) == 0 && GetLastError() == 1168);
    read(&mut buffer, &mut other, 2000);
    assert!(CancelIoEx(folder, &other) == 1 && order[0] == 0x103);
    assert!(GetOverlappedResult(folder, &other, &mut used, 1) == 0 && GetLastError() == 995);
    buffer.0.fill(7);
    assert!(CloseHandle(folder) == 1);
    assert!(WaitForSingleObject(event, 5000) == 0 && GetOverlappedResult(folder, &order, &mut used, 1) == 0 && GetLastError() == 995);
    create(c"Meldungen\\eins.txt");
    delete(c"Meldungen\\eins.txt");
    Sleep(20);
    assert!(buffer.0 == [7; 2000]);
    let file = CreateFileA(c"C:\\Test\\zeilen.txt".as_ptr().cast(), 0x8000_0000, 7, 0, 3, 0, 0);
    assert!(ReadDirectoryChangesW(file, buffer.0.as_mut_ptr(), 2000, 0, NAMES, null_mut(), &mut other, 0) == 0 && GetLastError() == 87);
    CloseHandle(file);
    CloseHandle(event);
}

static RESULT: [AtomicU32; 3] = [const { AtomicU32::new(0) }; 3];
#[bridge::callback]
unsafe extern "system" fn arrived(error: u32, used: u32, order: *mut Overlapped) {
    RESULT[0].store(error, SeqCst);
    RESULT[1].store(used, SeqCst);
    RESULT[2].store((*order)[EVENT] as u32, SeqCst);
}
/// So benutzt es Notepad++: Die Antwort kommt als Aufruf in dem Thread, der gerade wartet.
unsafe fn with_routine() {
    let mut buffer = Buffer([0; 2000]);
    let folder = open_folder(c"Meldungen\\tief");
    let mut order = order_with(0x1234); // kein Ereignis, das Feld gehört dem Programm
    let mut read = |order: *mut Overlapped| {
        ReadDirectoryChangesW(folder, buffer.0.as_mut_ptr(), 2000, 0, NAMES, null_mut(), order, arrived as *const () as u64) == 1
    };
    assert!(read(&mut order) && SleepEx(10, 1) == 0);
    create(c"Meldungen\\tief\\x");
    Sleep(20); // so wird nichts aufgerufen
    assert!(RESULT[2].load(SeqCst) == 0 && SleepEx(5000, 1) == CALLED);
    assert!(RESULT.each_ref().map(|value| value.load(SeqCst)) == [0, 14, 0x1234]);
    assert!(read(&mut order) && CancelIo(folder) == 1 && SleepEx(5000, 1) == CALLED && RESULT[0].load(SeqCst) == 995);
    // Der Ordner selbst verschwindet.
    delete(c"Meldungen\\tief\\x");
    assert!(read(&mut order) && SleepEx(5000, 1) == CALLED && RESULT[0].load(SeqCst) == 0);
    assert!(read(&mut order) && CloseHandle(folder) == 1 && SleepEx(5000, 1) == CALLED && RESULT[0].load(SeqCst) == 995);
    let watch = FindFirstChangeNotificationA(c"Meldungen\\tief".as_ptr().cast(), 1, NAMES);
    assert!(watch != NONE && RemoveDirectoryA(c"Meldungen\\tief".as_ptr().cast()) == 1);
    assert!(WaitForSingleObject(watch, 0) == 0 && FindNextChangeNotification(watch) == 0 && GetLastError() == 5);
    assert!(FindCloseChangeNotification(watch) == 1);
}

#[bridge::callback]
unsafe extern "system" fn change_later(_: u64) -> u32 {
    Sleep(50);
    create(c"Meldungen\\spät");
    0
}
/// Ohne OVERLAPPED wartet der Aufruf selbst.
unsafe fn blocking() {
    let (mut buffer, mut used, mut id) = (Buffer([0; 2000]), 0, 0);
    let folder = open_folder(c"Meldungen");
    let thread = CreateThread(0, 0, change_later, 0, 0, &mut id);
    assert!(ReadDirectoryChangesW(folder, buffer.0.as_mut_ptr(), 2000, 0, NAMES, &mut used, null_mut(), 0) == 1);
    assert!(changes(&buffer.0[..used as usize]) == ["1 spät"]);
    assert!(WaitForSingleObject(thread, 5000) == 0);
    [thread, folder].iter().for_each(|&handle| assert!(CloseHandle(handle) == 1));
    delete(c"Meldungen\\spät");
}

static CALLS: AtomicU64 = AtomicU64::new(0);
#[bridge::callback]
unsafe extern "system" fn note(value: u64) {
    CALLS.store(CALLS.load(SeqCst) * 10 + value, SeqCst);
    if value == 1 {
        assert!(QueueUserAPC(note, GetCurrentThread(), 3) == 1); // kommt auch noch dran
    }
}
/// What was queued before the thread ran is done by now, although this one never waits.
#[bridge::callback]
unsafe extern "system" fn hurries(_: u64) -> u32 {
    CALLS.swap(0, SeqCst) as u32
}
/// Begins somewhere else than it was told, see `swap`.
#[bridge::callback]
unsafe extern "system" fn instead(value: u64) -> u32 {
    value as u32 + 100
}
/// As long as the thread has not begun, its start lies on its stack. Whoever changes it there decides where it begins. Git Bash does.
#[bridge::callback]
unsafe extern "system" fn swap(old: u64) {
    let end: usize;
    #[cfg(target_arch = "x86_64")]
    core::arch::asm!("mov {}, gs:[8]", out(reg) end);
    #[cfg(target_arch = "x86")]
    core::arch::asm!("mov {}, fs:[4]", out(reg) end);
    let mut place = (&raw const end).cast_mut();
    while (place as usize) < end {
        if place.read_volatile() == old as usize {
            place.write_volatile(instead as *const () as usize);
        }
        place = place.add(1);
    }
}
#[bridge::callback]
unsafe extern "system" fn waits(event: u64) -> u32 {
    assert!(WaitForSingleObjectEx(event, 5000, 1) == CALLED);
    WaitForMultipleObjectsEx(2, narrow_all(&[event, GetProcessHeap()]).as_ptr(), 0, 0, 1);
    WaitForMultipleObjectsEx(1, &(event as nt::Word), 0, 5000, 1)
}
unsafe fn calls() {
    let own = GetCurrentThread();
    assert!(QueueUserAPC(note, own, 1) == 1 && QueueUserAPC(note, own, 2) == 1 && CALLS.load(SeqCst) == 0);
    assert!(SleepEx(0, 0) == 0 && CALLS.load(SeqCst) == 0);
    assert!(SleepEx(u32::MAX, 1) == CALLED && CALLS.swap(0, SeqCst) == 123 && SleepEx(0, 1) == 0);
    const SUSPENDED: u32 = 4;
    let (mut id, mut code) = (0, 9);
    let early = CreateThread(0, 0, hurries, 0, SUSPENDED, &mut id);
    assert!(QueueUserAPC(note, early, 6) == 1 && QueueUserAPC(note, early, 2) == 1 && CALLS.load(SeqCst) == 0);
    assert!(ResumeThread(early) == 1 && WaitForSingleObject(early, 5000) == 0);
    assert!(GetExitCodeThread(early, &mut code) == 1 && code == 62 && CloseHandle(early) == 1);
    let early = CreateThread(0, 0, hurries, 5, SUSPENDED, &mut id);
    // Git Bash only does that if the system names the same start.
    let (mut start, mut needed, size) = (0, 0, size_of::<nt::Word>() as u32);
    assert!(NtQueryInformationThread(early as nt::Word, 9, &mut start, size, &mut needed) == 0 && start as usize == hurries as *const () as usize && needed == size);
    assert!(NtQueryInformationThread(early as nt::Word, 9, &mut start, size - 1, &mut needed) == 0xc000_0004);
    assert!(QueueUserAPC(swap, early, hurries as *const () as u64) == 1 && ResumeThread(early) == 1 && WaitForSingleObject(early, 5000) == 0);
    assert!(GetExitCodeThread(early, &mut code) == 1 && code == 105 && CloseHandle(early) == 1);
    let event = CreateEventA(0, 0, 0, core::ptr::null());
    let thread = CreateThread(0, 0, waits, event, 0, &mut id);
    Sleep(20);
    assert!(QueueUserAPC(note, thread, 7) == 1);
    while CALLS.load(SeqCst) != 7 {
        Sleep(1);
    }
    assert!(SetEvent(event) == 1 && WaitForSingleObject(thread, 5000) == 0);
    assert!(GetExitCodeThread(thread, &mut code) == 1 && code == 0);
    assert!(QueueUserAPC(note, thread, 8) == 0 && GetLastError() == 31); // schon zu Ende
    // Der Aufruf geht vor, auch wenn das Objekt schon bereit ist. Es bleibt dann bereit. Am echten Windows gemessen.
    CALLS.store(0, SeqCst);
    assert!(SetEvent(event) == 1 && QueueUserAPC(note, own, 4) == 1);
    assert!(WaitForSingleObjectEx(event, 0, 1) == CALLED && CALLS.swap(0, SeqCst) == 4 && QueueUserAPC(note, own, 5) == 1);
    assert!(WaitForMultipleObjectsEx(1, &(event as nt::Word), 1, 0, 1) == CALLED && WaitForSingleObjectEx(event, 0, 1) == 0);
    [thread, event].iter().for_each(|&handle| assert!(CloseHandle(handle) == 1));
}

pub unsafe fn run() {
    assert!(CreateDirectoryA(c"Meldungen".as_ptr().cast(), 0) == 1 && CreateDirectoryA(c"Meldungen\\tief".as_ptr().cast(), 0) == 1);
    calls();
    simple();
    with_event();
    with_routine();
    blocking();
    assert!(RemoveDirectoryA(c"Meldungen".as_ptr().cast()) == 1);
}
