// SPDX-License-Identifier: GPL-2.0-or-later
//! Placeholders: reserve a large range, split it and fill the parts with memory and views, without anybody else getting in between. V8 and
//! with it every Electron program sets up its tables that way. Runs the same on real Windows, `holders.txt` is from there.
use alloc::{format, string::String};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn VirtualFree(address: Word, size: usize, kind: u32) -> i32;
    fn VirtualAlloc(address: Word, size: usize, kind: u32, protection: u32) -> Word;
    fn VirtualQuery(address: Word, region: *mut Region, size: usize) -> usize;
    fn VirtualProtect(address: Word, size: usize, protection: u32, old: *mut u32) -> i32;
    fn CreateFileMappingW(file: Word, security: Word, protection: u32, high: u32, low: u32, name: *const u16) -> Word;
    fn CloseHandle(handle: Word) -> i32;
    fn GetCurrentProcess() -> Word;
}
#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernelbase", kind = "raw-dylib")]
extern "system" {
    fn VirtualAlloc2(process: Word, address: Word, size: usize, kind: u32, protection: u32, wishes: Word, count: u32) -> Word;
    fn MapViewOfFile3(mapping: Word, process: Word, address: Word, offset: nt::Full, size: usize, kind: u32, protection: u32, wishes: Word, count: u32) -> Word;
    fn UnmapViewOfFile2(process: Word, address: Word, flags: u32) -> i32;
}
/// MEMORY_BASIC_INFORMATION
#[repr(C)]
#[derive(Default)]
struct Region {
    start: Word,
    base: Word,
    first: u32,
    #[cfg(target_arch = "x86_64")]
    _gap: u32,
    size: Word,
    state: u32,
    protection: u32,
    kind: u32,
    #[cfg(target_arch = "x86_64")]
    _rest: u32,
}
const PAGE: Word = 0x1000;
/// The step of addresses
const STEP: Word = 0x1_0000;
const COMMIT: u32 = 0x1000;
const RESERVE: u32 = 0x2000;
/// Only with `VirtualAlloc2` and `MapViewOfFile3`, otherwise it gives back pages.
const REPLACE: u32 = 0x4000;
const HOLDER: u32 = 0x4_0000;
const RELEASE: u32 = 0x8000;
const COALESCE: u32 = 1;
const PRESERVE: u32 = 2;
const NO_ACCESS: u32 = 1;
const WRITE: u32 = 4;

unsafe fn alloc(at: Word, size: Word, kind: u32, protection: u32) -> Word {
    SetLastError(0);
    VirtualAlloc2(0, at, size as usize, kind, protection, 0, 0)
}
/// What it said: where it lies, counted from `from`, or the error
unsafe fn said(got: Word, from: Word) -> String {
    if got == 0 { format!(" !{}", GetLastError()) } else { format!(" +{:x}", got - from) }
}
unsafe fn touch(at: Word, value: u8) {
    let mut region = Region::default();
    VirtualQuery(at, &mut region, size_of::<Region>());
    if region.protection == WRITE {
        *(at as *mut u8) = value;
    }
}
unsafe fn look(at: Word) -> String {
    let mut region = Region::default();
    VirtualQuery(at, &mut region, size_of::<Region>());
    if region.protection == WRITE { format!("{}", *(at as *const u8)) } else { "-".into() }
}
unsafe fn free(at: Word, size: Word, kind: u32) -> String {
    SetLastError(0);
    if VirtualFree(at, size as usize, kind) != 0 { " ja".into() } else { format!(" !{}", GetLastError()) }
}
/// Every part up to `size`: how long, what it belongs to, state, rights, kind
unsafe fn parts(start: Word, size: Word) -> String {
    let (mut out, mut at) = (String::new(), start);
    while at < start + size {
        let mut region = Region::default();
        VirtualQuery(at, &mut region, size_of::<Region>());
        let end = (region.start + region.size).min(start + size);
        let base = if region.base == 0 { String::from("-") } else { format!("{:x}", region.base.wrapping_sub(start)) };
        out += &format!(" [{:x}+{:x} {base} {:x} {:x} {:x}]", at - start, end - at, region.state, region.protection, region.kind);
        at = end;
    }
    out
}
pub fn run() -> String {
    unsafe { [made(), split(), filled(), views()].concat() }
}
unsafe fn made() -> String {
    let mut out = String::from("Anlegen:");
    let whole = 16 * STEP;
    let at = alloc(0, whole, RESERVE | HOLDER, NO_ACCESS);
    out += &format!(" {} {}{}", at != 0, at % STEP, parts(at, whole));
    // As if it were ordinary memory
    SetLastError(0);
    out += &format!("\nBelegen:{}{}", said(VirtualAlloc(at, PAGE as usize, COMMIT, WRITE), at), said(alloc(at, PAGE, COMMIT, WRITE), at));
    let mut old = 0;
    SetLastError(0);
    out += &format!(", schützen {} {}", VirtualProtect(at, PAGE as usize, WRITE, &mut old), GetLastError());
    out += &format!(", reservieren{}", said(alloc(at, STEP, RESERVE, WRITE), at));
    out += &format!("\nZurückgeben: Teil{} ganz{}{}", free(at, STEP, RELEASE), free(at, 0, RELEASE), parts(at, whole));
    out += "\nFalsch:";
    for (size, kind, protection) in [(STEP, RESERVE | HOLDER, WRITE), (STEP, HOLDER, NO_ACCESS), (STEP, RESERVE | COMMIT | HOLDER, NO_ACCESS), (STEP + 5, RESERVE | HOLDER, NO_ACCESS), (STEP + PAGE, RESERVE | HOLDER, NO_ACCESS),
        (STEP, RESERVE | HOLDER | REPLACE, NO_ACCESS), (STEP, RESERVE | REPLACE, NO_ACCESS), (0, RESERVE | HOLDER, NO_ACCESS)] {
        let got = alloc(0, size, kind, protection);
        out += &format!("{}", if got == 0 { said(0, 0) } else { format!(" ja{}", parts(got, size)) });
        VirtualFree(got, 0, RELEASE);
    }
    SetLastError(0);
    let got = VirtualAlloc(0, STEP as usize, RESERVE | HOLDER, NO_ACCESS);
    out += &format!(" alt{}", if got == 0 { said(0, 0) } else { " ja".into() });
    out + "\n"
}
unsafe fn split() -> String {
    let whole = 16 * STEP;
    let at = alloc(0, whole, RESERVE | HOLDER, NO_ACCESS);
    let keep = RELEASE | PRESERVE;
    let mut out = format!("Teilen: vorn{} mitten{} hinten{}", free(at, STEP, keep), free(at + 4 * STEP, 2 * STEP + PAGE, keep), free(at + 15 * STEP, STEP, keep));
    out += &parts(at, whole);
    out += &format!("\nFalsch: über die Grenze{} genau{} ohne Größe{} krumm{} {} zu groß{}", free(at + 2 * STEP, 4 * STEP, keep), free(at, STEP, keep), free(at, 0, keep),
        free(at + 8 * STEP + 5, STEP, keep), free(at + 8 * STEP, STEP + 5, keep), free(at + 15 * STEP, 2 * STEP, keep));
    out += &parts(at, whole);
    let join = RELEASE | COALESCE;
    out += &format!("\nVerbinden: halb{} einer{} zwei{}", free(at, 2 * STEP, join), free(at, STEP, join), free(at, 4 * STEP, join));
    out += &parts(at, whole);
    out += &format!("\nBeides{}", free(at, 4 * STEP, RELEASE | COALESCE | PRESERVE));
    out += &format!("\nEinzeln zurück: {} {}", free(at, 0, RELEASE), free(at + 4 * STEP, 0, RELEASE));
    out += &parts(at, whole);
    out += &format!("\nVerbinden mit Lücke{}", free(at, whole, join));
    let mut place = at;
    while place < at + whole {
        let mut region = Region::default();
        VirtualQuery(place, &mut region, size_of::<Region>());
        if region.state == RESERVE {
            VirtualFree(place, 0, RELEASE);
        }
        place = region.start + region.size;
    }
    out + "\n"
}
unsafe fn filled() -> String {
    let whole = 8 * STEP;
    let keep = RELEASE | PRESERVE;
    let at = alloc(0, whole, RESERVE | HOLDER, NO_ACCESS);
    let mut out = format!("Füllen: ungeteilt{}", said(alloc(at, STEP, RESERVE | COMMIT | REPLACE, WRITE), at));
    out += &format!(" ganz ohne Adresse{}", said(alloc(0, whole, RESERVE | COMMIT | REPLACE, WRITE), at));
    free(at, 2 * STEP, keep);
    free(at + 2 * STEP, 2 * STEP, keep);
    free(at + 4 * STEP, 3 * PAGE, keep);
    out += &format!(" belegt{}", said(alloc(at, 2 * STEP, RESERVE | COMMIT | REPLACE, WRITE), at));
    out += &format!(" reserviert{}", said(alloc(at + 2 * STEP, 2 * STEP, RESERVE | REPLACE, NO_ACCESS), at));
    out += &format!(" klein{}", said(alloc(at + 4 * STEP, 3 * PAGE, RESERVE | COMMIT | REPLACE, WRITE), at));
    out += &format!(" daneben{}", said(alloc(at + 4 * STEP + 3 * PAGE, whole - 4 * STEP - 3 * PAGE, RESERVE | COMMIT | REPLACE, WRITE), at));
    out += &parts(at, whole);
    touch(at + 100, 7);
    touch(at + 4 * STEP + 100, 7);
    out += &format!("\nNoch einmal{} nur belegen{}{}", said(alloc(at, 2 * STEP, RESERVE | COMMIT | REPLACE, WRITE), at), said(alloc(at + 2 * STEP, PAGE, COMMIT, WRITE), at),
        said(alloc(at + 3 * STEP, PAGE, COMMIT | REPLACE, WRITE), at));
    out += &parts(at, whole);
    out += &format!("\nLeeren: Teil{} ganz{} ohne Größe{}", free(at, STEP, keep), free(at, 2 * STEP, keep), free(at + 2 * STEP, 0, keep));
    out += &parts(at, whole);
    out += &format!("\nWieder eins: belegt darin{}", free(at, whole, RELEASE | COALESCE));
    out += &format!(" alle{}{}{}{}", free(at + 2 * STEP, 2 * STEP, keep), free(at + 4 * STEP, 3 * PAGE, keep), free(at + 4 * STEP + 3 * PAGE, whole - 4 * STEP - 3 * PAGE, keep), free(at, whole, RELEASE | COALESCE));
    out += &parts(at, whole);
    out += &format!("\nNeu darin:{}", said(alloc(at, whole, RESERVE | COMMIT | REPLACE, WRITE), at));
    out += &format!(" Inhalt {}, weg{}{}", look(at + 100), free(at, 0, RELEASE), parts(at, whole));
    out + "\n"
}
unsafe fn views() -> String {
    let whole = 8 * STEP;
    let section = CreateFileMappingW(!0, 0, WRITE, 0, 2 * STEP as u32, core::ptr::null());
    let at = alloc(0, whole, RESERVE | HOLDER, NO_ACCESS);
    free(at, 2 * STEP, RELEASE | PRESERVE);
    free(at + 2 * STEP, STEP, RELEASE | PRESERVE);
    let map = |place: Word, offset: u64, size: Word, kind: u32| {
        SetLastError(0);
        MapViewOfFile3(section, 0, place, offset, size as usize, kind, WRITE, 0, 0)
    };
    let mut out = format!("Ansichten: ohne Platz{} zu klein{}", said(map(at, 0, 2 * STEP, 0), at), said(map(at, 0, STEP, REPLACE), at));
    out += &format!(" ganz{} Teil{}", said(map(at, 0, 2 * STEP, REPLACE), at), said(map(at + 2 * STEP, STEP.into(), STEP, REPLACE), at));
    out += &parts(at, whole);
    touch(at + STEP + 3, 9);
    out += &format!("\nGemeinsam {}", look(at + 2 * STEP + 3));
    out += &format!("\nAls Speicher: Teil{} ganz{} alles{}", free(at, STEP, RELEASE | PRESERVE), free(at, 2 * STEP, RELEASE | PRESERVE), free(at, 0, RELEASE));
    SetLastError(0);
    out += &format!("\nWeg: bleibt {} {}", UnmapViewOfFile2(GetCurrentProcess(), at, PRESERVE), GetLastError());
    out += &format!(" ganz {}", UnmapViewOfFile2(GetCurrentProcess(), at + 2 * STEP, 0));
    SetLastError(0);
    out += &format!(" falsch {} {}", UnmapViewOfFile2(GetCurrentProcess(), at, 4), GetLastError());
    out += &parts(at, whole);
    out += &format!("\nAnschub {}", UnmapViewOfFile2(GetCurrentProcess(), map(0, 0, 0, 0), 1));
    // Not on a step of addresses, in the placeholder and in the section
    free(at + 4 * STEP + PAGE, PAGE, RELEASE | PRESERVE);
    for (place, offset) in [(4 * STEP + PAGE, PAGE), (4 * STEP + PAGE, 0)] {
        out += &format!(" krumm{}", said(map(at + place, offset as u64, PAGE, REPLACE), at));
        UnmapViewOfFile2(GetCurrentProcess(), at + place, PRESERVE);
    }
    free(at + 3 * STEP, 5 * STEP, RELEASE | COALESCE);
    let usual = map(0, 0, 0, 0);
    SetLastError(0);
    out += &format!("\nGewöhnliche: bleibt {} {}", UnmapViewOfFile2(GetCurrentProcess(), usual, PRESERVE), GetLastError());
    let mut region = Region::default();
    VirtualQuery(usual, &mut region, size_of::<Region>());
    out += &format!(" {:x}", region.state);
    VirtualFree(usual, 0, RELEASE);
    let usual = alloc(0, 2 * STEP, RESERVE | COMMIT, WRITE);
    out += &format!(", Speicher: Teil{} ganz{}{}", free(usual, STEP, RELEASE | PRESERVE), free(usual, 2 * STEP, RELEASE | PRESERVE), parts(usual, 2 * STEP));
    VirtualFree(usual, 0, RELEASE);
    for place in [at, at + 3 * STEP] {
        VirtualFree(place, 0, RELEASE);
    }
    CloseHandle(section);
    out + "\n"
}
