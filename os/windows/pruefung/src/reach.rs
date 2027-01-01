// SPDX-License-Identifier: GPL-2.0-or-later
//! Speicher mit Wünschen, wo er liegen soll: `VirtualAlloc2`, `MapViewOfFile3` und `NtMapViewOfSectionEx`. Git Bash legt damit seine
//! Stapel und gemeinsamen Bereiche an. Läuft genauso auf echtem Windows, `reach.txt` stammt von dort.
use crate::wide;
use alloc::{format, string::String};

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetCurrentProcess() -> nt::Word;
    fn VirtualFree(address: nt::Word, size: usize, kind: u32) -> i32;
    fn CreateFileMappingW(file: nt::Word, security: nt::Word, protection: u32, high: u32, low: u32, name: *const u16) -> nt::Word;
    fn CloseHandle(handle: nt::Word) -> i32;
    fn GetModuleHandleW(name: *const u16) -> nt::Word;
    fn GetProcAddress(library: nt::Word, name: *const u8) -> nt::Word;
}
#[bridge::import]
#[link(name = "kernelbase", kind = "raw-dylib")]
extern "system" {
    fn VirtualAlloc2(process: nt::Word, address: nt::Word, size: usize, kind: u32, protection: u32, wishes: *const Wish, count: u32) -> nt::Word;
    fn UnmapViewOfFile2(process: nt::Word, address: nt::Word, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtMapViewOfSectionEx(section: nt::Word, process: nt::Word, base: *mut nt::Word, offset: *mut i64, size: *mut usize, kind: u32, protection: u32, wishes: *const Wish, count: u32) -> u32;
}
/// MEM_EXTENDED_PARAMETER
#[repr(C)]
#[derive(Clone, Copy)]
struct Wish {
    kind: u64,
    value: u64,
}
/// MEM_ADDRESS_REQUIREMENTS: von, bis einschließlich, ausgerichtet auf
type Reach = [nt::Word; 3];
fn wish(reach: &Reach) -> Wish {
    Wish { kind: 1, value: reach.as_ptr() as usize as u64 }
}
/// Ohne Einträge muss auch der Zeiger fehlen.
fn start(list: &[Wish]) -> *const Wish {
    if list.is_empty() { core::ptr::null() } else { list.as_ptr() }
}
const NONE: nt::Word = !0;
const MIB: nt::Word = 1 << 20;

/// Liegt es so, wie es sollte?
fn place(at: nt::Word, size: nt::Word, reach: &Reach) -> String {
    let [low, high, step] = *reach;
    let step = if step == 0 { 0x1_0000 } else { step };
    format!("von {} bis {} ausgerichtet {}", at >= low, high == 0 || at + size - 1 <= high, at % step == 0)
}

pub fn run() -> String {
    unsafe { [known(), allocated(), mapped()].concat() }
}
/// Programme erkennen an diesen Namen, was für ein Windows es ist.
unsafe fn known() -> String {
    let mut out = String::from("Zu finden:");
    for library in ["kernel32", "kernelbase", "ntdll"] {
        let handle = GetModuleHandleW(wide(library).as_ptr());
        for name in [c"VirtualAlloc2", c"MapViewOfFile3", c"UnmapViewOfFile2", c"NtMapViewOfSectionEx", c"NtAllocateVirtualMemoryEx"] {
            out += if GetProcAddress(handle, name.as_ptr().cast()) != 0 { " ja" } else { " nein" };
        }
        out += ",";
    }
    out
}
unsafe fn allocated() -> String {
    let mut out = String::from("\nOhne Wunsch:");
    for process in [0, GetCurrentProcess()] {
        let at = VirtualAlloc2(process, 0, 5000, 0x3000, 4, core::ptr::null(), 0);
        out += &format!(" {} {}", at != 0, at % 0x1_0000);
        *(at as *mut u8).add(8000) = 1;
        out += &format!(" {}", VirtualFree(at, 0, 0x8000));
    }
    let size = 0x2_0000;
    for reach in [[0, 0, 0], [0x1000_0000, 0, 0], [0, 0x3fff_ffff, 0], [0x1000_0000, 0x5fff_ffff, 4 * MIB], [0, 0, 16 * MIB], [0, 0x3000_ffff, 0x2_0000]] {
        let at = VirtualAlloc2(0, 0, size as usize, 0x2000, 4, &wish(&reach), 1);
        out += &format!("\n{reach:x?}: {} {} frei {}", at != 0, place(at, size, &reach), VirtualFree(at, 0, 0x8000));
    }
    // So eng, dass nur eine Stelle bleibt
    let free = VirtualAlloc2(0, 0, 8 * MIB as usize, 0x2000, 4, core::ptr::null(), 0);
    VirtualFree(free, 0, 0x8000);
    let only = [free + 0x1_0000, free + 0x1_0000 + size - 1, 0];
    let [first, second] = [0; 2].map(|_: i32| {
        SetLastError(0);
        let at = VirtualAlloc2(0, 0, size as usize, 0x2000, 4, &wish(&only), 1);
        (at, GetLastError())
    });
    out += &format!("\nNur eine Stelle: {} {}, noch einmal {} {}", first.0 == only[0], first.1, second.0, second.1);
    VirtualFree(first.0, 0, 0x8000);
    out += "\nFalsch:";
    let fine: Reach = [0x1000_0000, 0x5fff_ffff, 0];
    let wrong: [Reach; 12] = [[1, 0, 0], [0x1000, 0, 0], [0, 0x1000_0000, 0], [0, 0x1000_0fff, 0], [0, 0, 1], [0, 0, 0x1000], [0, 0, 0x3_0000], [0x2000_0000, 0x1000_ffff, 0],
        [0x2000_0000, 0x2000_ffff, 0], [NONE - 0xffff, 0, 0], [0, NONE, 0], [0x8000, 0x1000_ffff, 0]];
    for reach in &wrong {
        out += &tried(0, size, 0x2000, &[wish(reach)]);
    }
    out += "\nFalsche Liste:";
    for list in [&[wish(&fine), wish(&fine)][..], &[Wish { kind: 0, value: 0 }], &[Wish { kind: 99, value: 0 }], &[wish(&fine), Wish { kind: 2, value: 0 }], &[Wish { kind: 1, value: 0 }], &[Wish { kind: 0x101, value: wish(&fine).value }]] {
        out += &tried(0, size, 0x2000, list);
    }
    out += &format!("\nMit Adresse: ohne Grenzen{} mit{}, Größe 0{}, Art 0{}", tried(free, size, 0x2000, &[wish(&[0, 0, 0])]), tried(free, size, 0x2000, &[wish(&fine)]),
        tried(0, 0, 0x2000, &[]), tried(0, size, 0, &[]));
    SetLastError(0);
    let missing = VirtualAlloc2(0, 0, size as usize, 0x2000, 4, core::ptr::null(), 1);
    out += &format!(", Liste fehlt {missing} {}", GetLastError());
    SetLastError(0);
    let unused = VirtualAlloc2(0, 0, size as usize, 0x2000, 4, &wish(&fine), 0);
    out + &format!(", Zeiger ohne Liste {unused} {}", GetLastError())
}
unsafe fn tried(at: nt::Word, size: nt::Word, kind: u32, list: &[Wish]) -> String {
    SetLastError(0);
    let got = VirtualAlloc2(0, at, size as usize, kind, 4, start(list), list.len() as u32);
    let error = GetLastError();
    if got != 0 {
        VirtualFree(got, 0, 0x8000);
    }
    format!(" {}/{error}", got != 0)
}
unsafe fn mapped() -> String {
    let section = CreateFileMappingW(NONE, 0, 4, 0, 0x3_0000, core::ptr::null());
    let mut out = String::from("\nAbschnitt:");
    let map = |base: nt::Word, offset: i64, size: usize, protection: u32, list: &[Wish]| {
        let (mut base, mut offset, mut size) = (base, offset, size);
        let status = NtMapViewOfSectionEx(section, GetCurrentProcess(), &mut base, &mut offset, &mut size, 0, protection, start(list), list.len() as u32);
        (status, base, offset, size)
    };
    let (status, first, offset, size) = map(0, 0, 0, 4, &[]);
    out += &format!(" {status:x} {offset} {size:x}");
    *(first as *mut u8).add(0x2_0005) = 77;
    for reach in [[0, 0x3fff_ffff, 0], [0x1000_0000, 0x5fff_ffff, 0], [0, 0, 0], [0, 0, 0x1_0000], [0, 0, MIB]] {
        let (status, at, offset, size) = map(0, 0x2_0000, 100, 2, &[wish(&reach)]);
        // Eine Ausrichtung geht hier nicht.
        if status != 0 {
            out += &format!("\n{reach:x?}: {status:x}");
            continue;
        }
        out += &format!("\n{reach:x?}: {status:x} {offset:x} {size:x} {}", place(at, size as nt::Word, &reach));
        let inside = (at as *const u8).add(5).read();
        out += &format!(" darin {inside} weg {}", UnmapViewOfFile2(GetCurrentProcess(), at, 0));
    }
    let fine: Reach = [0, 0x3fff_ffff, 0];
    out += &format!("\nFalsch: {:x} {:x} {:x} {:x} {:x} {:x}", map(0, 0, 0, 4, &[wish(&[1, 0, 0])]).0, map(0, 0, 0, 4, &[wish(&[0, 0, 0x3_0000])]).0, map(0, 5, 0, 4, &[]).0,
        map(0, 0, 0, 4, &[Wish { kind: 99, value: 0 }]).0, map(first + 16 * MIB, 0, 0, 4, &[wish(&fine)]).0, map(0, 0x4_0000, 0, 4, &[]).0);
    let (mut base, mut offset, mut size) = (0, 0, 0);
    out += &format!(", Zeiger ohne Liste {:x}", NtMapViewOfSectionEx(section, GetCurrentProcess(), &mut base, &mut offset, &mut size, 0, 4, &wish(&fine), 0));
    out += &format!(", weg {} {}", UnmapViewOfFile2(GetCurrentProcess(), first, 0), UnmapViewOfFile2(GetCurrentProcess(), first, 0));
    CloseHandle(section);
    out + "\n"
}
