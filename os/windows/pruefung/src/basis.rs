// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Helfer aus ntdll. Läuft genauso auf echtem Windows, `basis.txt` ist von dort.
use alloc::{format, string::String};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlLengthRequiredSid(parts: u32) -> u32;
    fn RtlLengthSid(sid: *const u8) -> u32;
    fn RtlSubAuthorityCountSid(sid: *mut u8) -> *mut u8;
    fn RtlSubAuthoritySid(sid: *mut u8, part: u32) -> *mut u32;
    fn RtlInitializeSid(sid: *mut u8, authority: *const [u8; 6], parts: u8) -> u32;
    fn RtlCopySid(room: u32, target: *mut u8, sid: *const u8) -> u32;
    fn RtlAllocateAndInitializeSid(authority: *const [u8; 6], parts: u8, a: u32, b: u32, c: u32, d: u32, e: u32, f: u32, g: u32, h: u32,
        sid: *mut *mut u8) -> u32;
    fn RtlFreeSid(sid: *mut u8) -> *mut u8;
    fn RtlAreAllAccessesGranted(granted: u32, wanted: u32) -> u8;
    fn RtlAreAnyAccessesGranted(granted: u32, wanted: u32) -> u8;
    fn RtlCreateUnicodeString(target: *mut Text, text: *const u16) -> u8;
    fn RtlCreateUnicodeStringFromAsciiz(target: *mut Text, text: *const u8) -> u8;
    fn RtlFreeUnicodeString(text: *mut Text);
    fn RtlImageNtHeader(image: *const u8) -> *const u8;
    fn RtlImageDirectoryEntryToData(image: *const u8, mapped: u8, which: u16, size: *mut u32) -> *const u8;
    fn RtlGetCurrentPeb() -> *mut u8;
    fn RtlTimeToTimeFields(time: *const [u32; 2], fields: *mut [u16; 8]);
    fn RtlComputeCrc32(start: u32, data: *const u8, length: u32) -> u32;
    fn RtlCompareMemoryUlong(data: *const u32, length: usize, pattern: u32) -> usize;
    fn RtlUniform(seed: *mut u32) -> u32;
    fn RtlDllShutdownInProgress() -> u8;
    fn RtlEncodePointer(pointer: u64) -> u64;
    fn RtlDecodePointer(pointer: u64) -> u64;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> u64;
}
/// UNICODE_STRING
#[repr(C)]
struct Text {
    length: u16,
    room: u16,
    start: *mut u16,
}

pub unsafe fn run() -> String {
    let mut out = String::from("SID:");
    let (authority, mut place, mut other) = ([0, 0, 0, 0, 0, 5], [0xeeu8; 80], [0xddu8; 80]);
    for parts in [0u8, 2, 15, 16] {
        out += &format!(" {parts}: {:x} {}", RtlInitializeSid(place.as_mut_ptr(), &authority, parts), RtlLengthRequiredSid(parts.into()));
    }
    RtlInitializeSid(place.as_mut_ptr(), &authority, 2);
    for (part, value) in [(0, 32), (1, 544)] {
        RtlSubAuthoritySid(place.as_mut_ptr(), part).write_unaligned(value);
    }
    let count = RtlSubAuthorityCountSid(place.as_mut_ptr()).read();
    out += &format!(" {:?} Anzahl {count} Länge {}", &place[..18], RtlLengthSid(place.as_ptr()));
    let short = RtlCopySid(15, other.as_mut_ptr(), place.as_ptr());
    out += &format!(" kopiert {short:x} {}", other[0]);
    let whole = RtlCopySid(16, other.as_mut_ptr(), place.as_ptr());
    out += &format!(" {whole:x} {}\n", other[..17] == [&place[..16], &[0xdd]].concat());
    for parts in [0, 3, 8, 9] {
        let mut sid = null_mut();
        let status = RtlAllocateAndInitializeSid(&authority, parts, 1, 2, 3, 4, 5, 6, 7, 8, &mut sid);
        out += &format!("Neu {parts}: {status:x}");
        if status == 0 {
            out += &format!(" {:?}", core::slice::from_raw_parts(sid, RtlLengthSid(sid) as usize));
            out += &format!(" {}", RtlFreeSid(sid).is_null());
        }
        out.push('\n');
    }
    out += "Rechte:";
    for (granted, wanted) in [(7, 3), (7, 9), (7, 8), (7, 0), (0, 0)] {
        out += &format!(" {} {}", RtlAreAllAccessesGranted(granted, wanted), RtlAreAnyAccessesGranted(granted, wanted));
    }
    let mut text = Text { length: 7, room: 7, start: null_mut() };
    out += &format!("\nText: {}", RtlCreateUnicodeString(&mut text, [97, 98, 99, 0].as_ptr()));
    out += &format!(" {} {} {:?}", text.length, text.room, core::slice::from_raw_parts(text.start, 4));
    RtlFreeUnicodeString(&mut text);
    out += &format!(" danach {} {} {}", text.length, text.room, text.start.is_null());
    out += &format!(" {} {} {}", RtlCreateUnicodeStringFromAsciiz(&mut text, c"wort".as_ptr().cast()), text.length, text.room);
    RtlFreeUnicodeString(&mut text);

    let own = GetModuleHandleW(core::ptr::null()) as *const u8;
    let (head, mut size) = (RtlImageNtHeader(own), 77);
    out += &format!("\nAbbild: {} {:x}", head == own.add(own.add(60).cast::<u32>().read() as usize), head.cast::<u32>().read());
    out += &format!(" ohne {}", RtlImageNtHeader(core::ptr::null()).is_null());
    let imports = RtlImageDirectoryEntryToData(own, 1, 1, &mut size);
    out += &format!(" Importe {} {}", imports > own, size > 20);
    let flat = RtlImageDirectoryEntryToData(own.add(1), 1, 1, &mut size);
    out += &format!(" als Datei {}", !flat.is_null());
    size = 77;
    let none = RtlImageDirectoryEntryToData(own, 1, 7, &mut size);
    out += &format!(" fehlt {} {size}", none.is_null());
    size = 77;
    out += &format!(" zu groß {} {size}\n", RtlImageDirectoryEntryToData(own, 1, 16, &mut size).is_null());
    out += &format!("PEB: {}\n", RtlGetCurrentPeb().add(2 * size_of::<usize>()).cast::<usize>().read() == own as usize);

    for time in [0u64, 0x01da_0000_1234_5678, 116_444_736_000_000_000, 125_963_423_999_999_999, 125_964_287_999_999_999, 0x7fff_35f4_f06c_58f0] {
        let mut fields = [9u16; 8];
        RtlTimeToTimeFields(&[time as u32, (time >> 32) as u32], &mut fields);
        out += &format!("Zeit {fields:?}\n");
    }
    out += &format!("Summe {:x} {:x} {:x}", RtlComputeCrc32(0, b"123456789".as_ptr(), 9), RtlComputeCrc32(5, b"ab".as_ptr(), 2), RtlComputeCrc32(9, b"".as_ptr(), 0));
    let data = [4u32, 4, 4, 5, 4];
    out += &format!(" gleich {} {} {} {}\n", RtlCompareMemoryUlong(data.as_ptr(), 20, 4), RtlCompareMemoryUlong(data.as_ptr(), 11, 4),
        RtlCompareMemoryUlong(data.as_ptr(), 20, 5), RtlCompareMemoryUlong(data.as_ptr(), 3, 4));
    out += "Zufall";
    for start in [0u32, 1, 12345, 0x7fff_fffe, 0x7fff_ffff, 0x8000_0000, 0xffff_ffff] {
        let mut seed = start;
        let first = RtlUniform(&mut seed);
        let kept = seed;
        out += &format!(" {first:x} {kept:x} {:x}", RtlUniform(&mut seed));
    }
    let own = own as u64;
    out += &format!("\nZeiger {} {} endet {}\n", RtlDecodePointer(RtlEncodePointer(own)) == own, RtlEncodePointer(own) != own, RtlDllShutdownInProgress());
    out
}
