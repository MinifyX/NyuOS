// SPDX-License-Identifier: GPL-2.0-or-later
//! Placeholders: address space that is kept free, split, joined and replaced by memory or by views (`VirtualAlloc2`, `MapViewOfFile3`).
//! JavaScript in newer browsers lives on them. Runs the same on real Windows, `vacant.txt` comes from there.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernelbase", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn VirtualAlloc2(process: u64, address: u64, size: usize, kind: u32, protection: u32, wishes: u64, count: u32) -> u64;
    fn MapViewOfFile3(mapping: u64, process: u64, base: u64, offset: nt::Full, size: usize, kind: u32, protection: u32, wishes: u64, count: u32) -> u64;
    fn UnmapViewOfFile2(process: u64, address: u64, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
#[allow(clashing_extern_declarations)]
extern "system" {
    fn VirtualAlloc(address: u64, size: usize, kind: u32, protection: u32) -> u64;
    fn VirtualFree(address: u64, size: usize, kind: u32) -> i32;
    fn VirtualProtect(address: u64, size: usize, new: u32, old: *mut u32) -> i32;
    fn VirtualQuery(address: u64, region: *mut Region, length: nt::Word) -> nt::Word;
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn GetCurrentProcess() -> u64;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
/// MEMORY_BASIC_INFORMATION
#[repr(C)]
#[derive(Default)]
struct Region {
    start: nt::Word,
    base: nt::Word,
    first: u32,
    #[cfg(target_pointer_width = "64")]
    partition: u32,
    size: nt::Word,
    state: u32,
    protection: u32,
    kind: u32,
    #[cfg(target_pointer_width = "64")]
    _rest: u32,
}
const STEP: u64 = 0x1_0000;
const COMMIT: u32 = 0x1000;
const RESERVE: u32 = 0x2000;
const REPLACE: u32 = 0x4000;
const PLACEHOLDER: u32 = 0x4_0000;
const RELEASE: u32 = 0x8000;
const DECOMMIT: u32 = 0x4000;
const COALESCE: u32 = 1;
const PRESERVE: u32 = 2;

/// Every piece of the eight steps from `base` on: where it starts, its own base, state, rights and kind
unsafe fn seen(base: u64) -> String {
    let (mut out, mut at) = (String::from(" ["), base);
    while at < base + 8 * STEP {
        let mut region = Region::default();
        VirtualQuery(at, &mut region, size_of::<Region>() as nt::Word);
        let end = (region.start as u64 + region.size as u64).min(base + 8 * STEP);
        let steps = |place: u64| (place as i64 - base as i64) as f64 / STEP as f64;
        let own = if region.state == 0x1_0000 { String::from("free") } else { format!("{}:{:x}:{:x}:{:x}:{:x}", steps(region.base as u64), region.state, region.first, region.protection, region.kind) };
        out += &format!("{}{}-{} {own}", if at == base { "" } else { ", " }, steps(at), steps(end));
        at = end;
    }
    out + "]"
}
unsafe fn told(works: bool) -> String {
    if works { String::from("ok") } else { format!("error {}", GetLastError()) }
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let process = GetCurrentProcess();
    let wide = 8 * STEP as usize;
    let one = STEP as usize;
    for (kind, protection) in [(RESERVE | PLACEHOLDER, 1), (RESERVE | PLACEHOLDER, 4), (RESERVE | COMMIT | PLACEHOLDER, 4), (PLACEHOLDER, 1), (RESERVE | PLACEHOLDER | REPLACE, 1), (RESERVE | REPLACE, 1)] {
        SetLastError(0);
        let base = VirtualAlloc2(process, 0, wide, kind, protection, 0, 0);
        out += &format!("new {kind:x} {protection}: {}{}\n", told(base != 0), if base != 0 { seen(base) } else { String::new() });
        VirtualFree(base, 0, RELEASE);
    }
    let old = VirtualAlloc(0, wide, RESERVE | PLACEHOLDER, 1);
    out += &format!("old call: {}\n", told(old != 0));
    VirtualFree(old, 0, RELEASE);

    let base = VirtualAlloc2(process, 0, wide, RESERVE | PLACEHOLDER, 1, 0, 0);
    let at = |step: u64| base + step * STEP;
    let mut rights = 0;
    let mut free = |name: &str, from: u64, size: usize, kind: u32| {
        SetLastError(0);
        out += &format!("{name}: {}", told(VirtualFree(at(from), size, kind) != 0));
        out += &(seen(base) + "\n");
    };
    free("whole again", 0, wide, RELEASE | PRESERVE);
    free("split the middle", 2, 2 * one, RELEASE | PRESERVE);
    free("split across two", 1, 2 * one, RELEASE | PRESERVE);
    free("split off the start", 4, one, RELEASE | PRESERVE);
    free("smaller than a step", 5, 0x1000, RELEASE | PRESERVE);
    free("join what fits", 5, one, RELEASE | COALESCE);
    free("join one", 0, 2 * one, RELEASE | COALESCE);
    free("join a part", 0, 3 * one, RELEASE | COALESCE);
    free("join two", 0, 4 * one, RELEASE | COALESCE);
    free("both at once", 0, 4 * one, RELEASE | COALESCE | PRESERVE);
    free("without release", 0, one, PRESERVE);
    free("size zero", 0, 0, RELEASE | PRESERVE);
    free("decommit", 0, one, DECOMMIT);
    SetLastError(0);
    out += &format!("commit into it: {}", told(VirtualAlloc(at(0), one, COMMIT, 4) != 0));
    SetLastError(0);
    out += &format!(", protect it: {}", told(VirtualProtect(at(0), one, 4, &mut rights) != 0));
    SetLastError(0);
    out += &format!(", reserve over it: {}\n", told(VirtualAlloc(at(0), one, RESERVE, 4) != 0));
    let mut replace = |name: &str, from: u64, size: usize, kind: u32, protection: u32| {
        SetLastError(0);
        let got = VirtualAlloc2(process, at(from), size, kind | REPLACE, protection, 0, 0);
        out += &format!("{name}: {} {}", told(got != 0), got == at(from));
        out += &(seen(base) + "\n");
    };
    replace("replace too little", 0, one, RESERVE | COMMIT, 4);
    replace("replace", 0, 4 * one, RESERVE | COMMIT, 4);
    (at(1) as *mut u32).write_volatile(7);
    replace("replace twice", 0, 4 * one, RESERVE | COMMIT, 4);
    replace("replace, only reserved", 4, one, RESERVE, 4);
    SetLastError(0);
    out += &format!("then commit: {}\n", told(VirtualAlloc(at(4) + 0x3000, 0x2000, COMMIT, 4) != 0));
    let mut free = |name: &str, from: u64, size: usize, kind: u32| {
        SetLastError(0);
        out += &format!("{name}: {}", told(VirtualFree(at(from), size, kind) != 0));
        out += &(seen(base) + "\n");
    };
    free("give back a part", 1, one, RELEASE | PRESERVE);
    free("give back", 4, one, RELEASE | PRESERVE);
    free("give back the rest", 2, 2 * one, RELEASE | PRESERVE);
    free("give back the start", 0, one, RELEASE | PRESERVE);
    free("join all", 0, wide, RELEASE | COALESCE);
    free("split again", 2, 2 * one, RELEASE | PRESERVE);
    // Views instead of memory
    let mapping = CreateFileMappingW(u64::MAX, 0, 4, 0, 4 * STEP as u32, 0);
    let mut view = |name: &str, from: u64, offset: u64, size: usize, kind: u32| {
        SetLastError(0);
        let got = MapViewOfFile3(mapping, process, at(from), offset, size, kind, 4, 0, 0);
        out += &format!("{name}: {} {}", told(got != 0), got == at(from));
        out += &(seen(base) + "\n");
    };
    view("view too small", 2, 0, one, REPLACE);
    view("view without the flag", 2, 0, 2 * one, 0);
    view("view", 2, STEP, 2 * one, REPLACE);
    (at(2) as *mut u32).write_volatile(0x1234);
    for (name, from, flags) in [("unmap the wrong one", 0, PRESERVE), ("unmap", 2, PRESERVE), ("unmap with an unknown flag", 2, 8)] {
        SetLastError(0);
        out += &format!("{name}: {}{}\n", told(UnmapViewOfFile2(process, at(from), flags) != 0), seen(base));
    }
    SetLastError(0);
    let got = MapViewOfFile3(mapping, process, at(2), STEP, 2 * one, REPLACE, 2, 0, 0);
    out += &format!("view again: {} {:x}, unmap: {}{}\n", got == at(2), if got != 0 { (got as *const u32).read_volatile() } else { 0 }, told(UnmapViewOfFile2(process, at(2), 0) != 0), seen(base));
    CloseHandle(mapping);
    for from in [0, 4] {
        SetLastError(0);
        out += &format!("free {from}: {}{}\n", told(VirtualFree(at(from), 0, RELEASE) != 0), seen(base));
    }
    // Memory that never was a placeholder
    let base = VirtualAlloc(0, wide, RESERVE | COMMIT, 4);
    SetLastError(0);
    out += &format!("ordinary memory, a part: {}{}\n", told(VirtualFree(base + STEP, one, RELEASE | PRESERVE) != 0), seen(base));
    SetLastError(0);
    out += &format!("ordinary memory: {}{}\n", told(VirtualFree(base, wide, RELEASE | PRESERVE) != 0), seen(base));
    VirtualFree(base, 0, RELEASE);
    out
}
