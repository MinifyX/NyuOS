// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicher und Threads eines anderen Prozesses, so wie ein Browser seine Hilfsprozesse vorbereitet
use crate::api::{CreateProcessW, region};
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
#[cfg(target_arch = "x86_64")]
use core::sync::atomic::{AtomicU64, Ordering};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn VirtualAllocEx(process: u64, address: u64, size: usize, kind: u32, protection: u32) -> u64;
    fn VirtualFreeEx(process: u64, address: u64, size: usize, kind: u32) -> i32;
    fn VirtualProtectEx(process: u64, address: u64, size: usize, new: u32, old: *mut u32) -> i32;
    fn ReadProcessMemory(process: u64, address: u64, buffer: *mut u8, size: usize, done: *mut usize) -> i32;
    fn WriteProcessMemory(process: u64, address: u64, buffer: *const u8, size: usize, done: *mut usize) -> i32;
    fn CreateRemoteThread(process: u64, security: u64, stack: usize, start: u64, value: u64, flags: u32, id: *mut u32) -> u64;
    fn VirtualAlloc(address: u64, size: u64, kind: u32, protection: u32) -> u64;
    fn VirtualFree(address: u64, size: u64, kind: u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetProcessIdOfThread(thread: u64) -> u32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn ResumeThread(thread: u64) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    #[cfg(target_arch = "x86_64")]
    fn GetModuleHandleA(name: *const u8) -> u64;
    #[cfg(target_arch = "x86_64")]
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
}
const RESERVE_COMMIT: u32 = 0x3000;
const RELEASE: u32 = 0x8000;
const READ_ONLY: u32 = 2;
const READ_WRITE: u32 = 4;
const EXECUTE_READ: u32 = 0x20;
const OWN: u64 = u64::MAX;

static mut SEEN: String = String::new();
macro_rules! say {
    ($($text:tt)*) => {{ let seen = &mut *(&raw mut SEEN); seen.push_str(&format!($($text)*)); seen.push('\n'); }}
}
/// Eine Adresse, die dem Kernel gehört, und eine, an der sonst nichts liegt
const KERNEL: u64 = if size_of::<nt::Word>() == 8 { 0xffff_8000_0000_0000 } else { 0xffff_0000 };
const FIXED: u64 = if size_of::<nt::Word>() == 8 { 0x5_1234_0000 } else { 0x1234_0000 };
unsafe fn result(answer: i32) -> String {
    if answer != 0 { "ja".into() } else { format!("Fehler {}", GetLastError()) }
}
/// Kind, das noch nicht losgelaufen ist
unsafe fn start(mode: &str, flags: u32) -> [u64; 3] {
    let mut path = [0u16; 300];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 300) as usize;
    let mut line: Vec<u16> = [34].into_iter().chain(path[..length].iter().copied()).chain([34, 32]).chain(mode.encode_utf16()).chain([0]).collect();
    let (mut startup, mut made) = ([0u64; 13], [0u64; 3]);
    startup[0] = 104;
    assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, flags | 8, 0, null(), &startup, &mut made) != 0);
    made
}
unsafe fn read(process: u64, address: u64, size: usize) -> String {
    let (mut data, mut done) = (alloc::vec![0xeeu8; size.max(1)], 77);
    SetLastError(0);
    let answer = result(ReadProcessMemory(process, address, data.as_mut_ptr(), size, &mut done));
    format!("{answer}, {done} Bytes, vorn {:x}, hinten {:x}", data[0], data[size.max(1) - 1])
}
unsafe fn write(process: u64, address: u64, data: &[u8]) -> String {
    let mut done = 77;
    let answer = result(WriteProcessMemory(process, address, data.as_ptr(), data.len(), &mut done));
    format!("{answer}, {done} Bytes")
}
unsafe fn protect(process: u64, address: u64, size: usize, new: u32) -> String {
    let mut old = 0;
    let answer = result(VirtualProtectEx(process, address, size, new, &mut old));
    // Was bei einem Fehler dort steht, ist Zufall.
    if answer == "ja" { format!("ja, vorher {old:#x}") } else { answer }
}
/// Zustand, Schutz, Art und Größe
unsafe fn about(process: u64, address: u64) -> String {
    SetLastError(0);
    let about = region(process, address);
    match about[3] {
        0 => format!("Fehler {}", GetLastError()),
        _ => format!("48: Anfang {:#x}, Größe {:#x}, Zustand {:#x}, Schutz {:#x}, Art {:#x}", address - about[0], about[3], about[4] as u32, about[4] >> 32, about[5] as u32),
    }
}
unsafe fn run_there(process: u64, code: u64, value: u64) -> String {
    let mut id = 0;
    let thread = CreateRemoteThread(process, 0, 0, code, value, 0, &mut id);
    if thread == 0 {
        return format!("Fehler {}", GetLastError());
    }
    let waited = WaitForSingleObject(thread, 5000);
    let mut answer = 0;
    GetExitCodeThread(thread, &mut answer);
    CloseHandle(thread);
    format!("Warten {waited}, Antwort {answer}, Nummer {}", id != 0)
}

pub unsafe fn run() -> String {
    let child = start("fremd-ende", 4);
    let [process, thread, ids] = child;
    let id = ids as u32;
    say!("Hauptthread gehört dazu: {}", GetProcessIdOfThread(thread) == id);

    // Die Sandbox von Chrome und Firefox sucht die Aufrufe im Kind dort, wo sie bei ihr selbst liegen. Mit 32 Bit ist das nicht zugesagt.
    #[cfg(target_arch = "x86_64")]
    {
        // Auch das Programm selbst: Dieselbe Variable steht im Kind an derselben Adresse und lässt sich dort setzen.
        static MARK: AtomicU64 = AtomicU64::new(0x4e79_754f_5331);
        let (mark, mut seen, mut count) = (MARK.as_ptr() as u64, 0u64, 0);
        assert!(ReadProcessMemory(process, mark, (&raw mut seen).cast(), 8, &mut count) != 0 && seen == 0x4e79_754f_5331, "Programm liegt im Kind woanders: {seen:x}");
        assert!(WriteProcessMemory(process, mark, [7u8; 8].as_ptr(), 8, &mut count) != 0 && count == 8 && MARK.load(Ordering::Relaxed) == seen);
        let at = GetProcAddress(GetModuleHandleA(b"ntdll.dll\0".as_ptr()), b"NtOpenFile\0".as_ptr());
        let (mut there, mut done) = ([0u8; 32], 0);
        let answer = ReadProcessMemory(process, at, there.as_mut_ptr(), 32, &mut done);
        assert!(at != 0 && answer != 0 && done == 32 && there == *(at as *const [u8; 32]), "ntdll liegt im Kind woanders: {done}");
        // So setzt die Sandbox ihre Umleitung ein: eigene Kopie der Seite (PAGE_WRITECOPY), schreiben, wieder ausführbar
        let mut old = 0;
        assert!(VirtualProtectEx(process, at, 16, 8, &mut old) != 0 && old == 0x20, "PAGE_WRITECOPY: {old:#x}, Fehler {}", GetLastError());
        let new = [0x90u8; 16];
        assert!(WriteProcessMemory(process, at, new.as_ptr(), 16, &mut done) != 0 && done == 16);
        assert!(VirtualProtectEx(process, at, 16, 0x20, &mut old) != 0 && old == 4, "nach dem Schreiben: {old:#x}");
        assert!(ReadProcessMemory(process, at, there.as_mut_ptr(), 32, &mut done) != 0 && there[..16] == new);
        assert!(*(at as *const [u8; 16]) != new, "die eigene ntdll hat sich mitgeändert");
        assert!(WriteProcessMemory(process, at, at as *const u8, 16, &mut done) != 0);
    }

    let place = VirtualAllocEx(process, 0, 3 * 4096, RESERVE_COMMIT, READ_WRITE);
    say!("anlegen: {}, {}", place != 0, about(process, place));
    say!("leer: {}", read(process, place, 16));
    say!("schreiben: {}", write(process, place + 4090, b"ueber die Grenze"));
    say!("lesen: {}", read(process, place + 4090, 16));
    say!("nichts: {} / {}", read(process, place, 0), write(process, place, b""));
    say!("nichts, wo nichts ist: {} / {}", read(process, 0x10, 0), write(process, 0x10, b""));
    // Über das Ende hinaus
    let gap = VirtualFreeEx(process, place + 2 * 4096, 4096, 0x4000);
    say!("Ende weg: {}, {}", result(gap), about(process, place + 2 * 4096));
    say!("lesen über das Ende: {}", read(process, place + 2 * 4096 - 8, 16));
    say!("schreiben über das Ende: {}", write(process, place + 2 * 4096 - 8, &[7; 16]));
    say!("davon da: {}", read(process, place + 2 * 4096 - 8, 8));
    say!("lesen, wo nichts ist: {}", read(process, place + 2 * 4096, 8));
    say!("ganz vorn: {}, im Kernel: {}", read(process, 0x10, 8), read(process, KERNEL, 8));
    say!("schreiben im Kernel: {}", write(process, KERNEL, &[1; 8]));
    let mut done = 77;
    say!("eigener Puffer falsch: {} {done}", result(ReadProcessMemory(process, place, 0x10 as *mut u8, 8, &mut done)));
    say!("ohne Zähler: {}", result(ReadProcessMemory(process, place, (&raw mut done).cast(), 8, null_mut())));

    // Eine eigene Kopie gibt es nur bei geladenen Programmen.
    for protection in [8, 0x80] {
        let mut old = 0;
        SetLastError(0);
        assert!(VirtualProtectEx(process, place, 4096, protection, &mut old) == 0 && GetLastError() == 87, "{protection:#x}");
    }
    // Schutz
    say!("nur lesen: {}", protect(process, place, 4096, READ_ONLY));
    say!("schreiben trotzdem: {}, danach {}", write(process, place, &[3; 8]), about(process, place));
    say!("kein Zugriff: {}", protect(process, place, 4096, 1));
    say!("lesen: {}, schreiben: {}", read(process, place, 8), write(process, place, &[3; 8]));
    // lea eax, [rcx + 1]; ret
    #[cfg(target_arch = "x86_64")]
    let code = [0x8d, 0x41, 0x01, 0xc3];
    // mov eax, [esp + 4]; inc eax; ret 4
    #[cfg(target_arch = "x86")]
    let code = [0x8b, 0x44, 0x24, 0x04, 0x40, 0xc2, 0x04, 0x00];
    say!("wieder schreiben: {}, {}", protect(process, place, 4096, READ_WRITE), write(process, place, &code));
    say!("ausführen: {}", protect(process, place, 4096, EXECUTE_READ));
    say!("schreiben in Code: {}, danach {}", write(process, place, &code), about(process, place));
    say!("falscher Schutz: {}, wo nichts ist: {}", protect(process, place, 4096, 0x99), protect(process, place + 2 * 4096, 4096, READ_ONLY));

    // Threads darin, während der erste noch wartet
    say!("Thread darin: {}", run_there(process, place, 41));
    let mut thread_id = 0;
    let waiting = CreateRemoteThread(process, 0, 0, place, 9, 4, &mut thread_id);
    say!("angehalten: {}, {}", WaitForSingleObject(waiting, 30), GetProcessIdOfThread(waiting) == id);
    say!("weiter: {}, {}", ResumeThread(waiting), WaitForSingleObject(waiting, 5000));
    CloseHandle(waiting);

    // Was welches Recht erlaubt
    for (name, access) in [("alles", 0x1f_ffffu32), ("ansehen", 0x1000), ("lesen", 0x10), ("schreiben", 0x20), ("ändern", 8), ("schreiben und ändern", 0x28),
        ("Threads", 2), ("Threads und mehr", 0x43a), ("ausfragen", 0x400)] {
        let weak = OpenProcess(access, 0, id);
        let made = VirtualAllocEx(weak, 0, 4096, RESERVE_COMMIT, READ_WRITE);
        let made = if made == 0 { format!("Fehler {}", GetLastError()) } else { VirtualFreeEx(process, made, 0, RELEASE); "ja".into() };
        say!("Recht {name}: lesen {} / schreiben {} / in Code {}", read(weak, place, 4), write(weak, place + 4096, &[1]), write(weak, place, &code));
        say!("  anlegen {made}, schützen {}, ansehen {}", protect(weak, place + 4096, 4096, READ_WRITE), about(weak, place + 4096));
        // Einen Thread bekam echtes Windows hier sogar ohne das Recht dazu. NyuOS verlangt es wie die Dokumentation.
        if access & 2 != 0 && access & 0x400 != 0 {
            say!("  Thread {}", run_there(weak, place, 1));
        }
        CloseHandle(weak);
    }

    // Freigeben und danach
    say!("falsch freigeben: {} / {}", result(VirtualFreeEx(process, place + 4096, 0, RELEASE)), result(VirtualFreeEx(process, place, 4096, RELEASE)));
    say!("freigeben: {}, danach {}", result(VirtualFreeEx(process, place, 0, RELEASE)), read(process, place, 4));
    let fixed = VirtualAllocEx(process, FIXED + 0x5678, 8192, RESERVE_COMMIT, READ_WRITE);
    say!("an fester Stelle: {fixed:#x}, noch einmal: {:#x} {}", VirtualAllocEx(process, FIXED, 4096, 0x2000, READ_WRITE), GetLastError());

    // Für sich selbst geht es genauso.
    let own = VirtualAlloc(0, 4096, RESERVE_COMMIT, READ_WRITE);
    say!("eigener Speicher: {}, {}", write(OWN, own, b"abcd"), read(OWN, own, 4));
    say!("  geschützt: {}, {}", protect(OWN, own, 4096, READ_ONLY), write(OWN, own, b"abcd"));
    VirtualFree(own, 0, RELEASE);

    // Es läuft danach ganz normal los.
    ResumeThread(thread);
    let mut code = 0;
    say!("Ende: {}", WaitForSingleObject(process, 10_000));
    GetExitCodeProcess(process, &mut code);
    say!("Antwort: {code}");
    say!("danach: lesen {}, schreiben {}", read(process, fixed, 4), write(process, fixed, &[1]));
    say!("  anlegen {:#x} {}, Thread {}", VirtualAllocEx(process, 0, 4096, RESERVE_COMMIT, READ_WRITE), GetLastError(), run_there(process, fixed, 1));
    CloseHandle(process);
    CloseHandle(thread);

    // Ein Prozess, der nie losläuft, lässt sich mit allem darin beenden.
    let [process, thread, _] = start("fremd-ende", 4);
    VirtualAllocEx(process, 0, 1 << 20, RESERVE_COMMIT, READ_WRITE);
    say!("beenden: {}, {}", result(TerminateProcess(process, 5)), WaitForSingleObject(process, 5000));
    CloseHandle(process);
    CloseHandle(thread);
    core::mem::take(&mut *(&raw mut SEEN))
}
pub fn child(_mode: &str) -> u32 {
    33
}
