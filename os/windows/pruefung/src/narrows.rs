// SPDX-License-Identifier: GPL-2.0-or-later
//! Konten und Rechte über die Funktionen auf „A“, und der Registry-Wert ohne Namen. Läuft genauso auf echtem Windows, `narrows.txt` ist von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn LookupPrivilegeNameA(system: *const u8, number: *const [u32; 2], name: *mut u8, size: *mut u32) -> i32;
    fn LookupPrivilegeNameW(system: *const u16, number: *const [u32; 2], name: *mut u16, size: *mut u32) -> i32;
    fn LookupAccountSidA(system: *const u8, sid: *const u8, name: *mut u8, name_size: *mut u32, domain: *mut u8, domain_size: *mut u32,
        kind: *mut u32) -> i32;
    fn LookupAccountNameA(system: *const u8, name: *const u8, sid: *mut u8, size: *mut u32, domain: *mut u8, domain_size: *mut u32,
        kind: *mut u32) -> i32;
    fn GetWindowsAccountDomainSid(sid: *const u8, target: *mut u8, size: *mut u32) -> i32;
    fn EqualDomainSid(first: *const u8, second: *const u8, equal: *mut i32) -> i32;
    fn GetFileSecurityA(name: *const u8, parts: u32, descriptor: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn GetNamedSecurityInfoA(name: *const u8, kind: u32, parts: u32, owner: *mut u64, group: *mut u64, access: *mut u64, system: *mut u64,
        whole: *mut *mut u8) -> u32;
    fn RegSetValueA(key: u64, below: *const u8, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegSetValueW(key: u64, below: *const u16, kind: u32, data: *const u16, size: u32) -> u32;
    fn RegQueryValueA(key: u64, below: *const u8, data: *mut u8, size: *mut i32) -> u32;
    fn RegQueryValueW(key: u64, below: *const u16, data: *mut u16, size: *mut i32) -> u32;
    fn RegDeleteKeyA(key: u64, below: *const u8) -> u32;
}
const USER: u64 = 0xffff_ffff_8000_0001;

fn shown(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if b == 0 { '|' } else if b.is_ascii_graphic() || b == b' ' { b.into() } else { '~' }).collect()
}
unsafe fn after(call: impl FnOnce() -> i32) -> (i32, u32) {
    SetLastError(7);
    let result = call();
    (result, if result == 0 { GetLastError() } else { 0 })
}
fn sid(parts: &[u32]) -> [u8; 32] {
    let mut sid = [0; 32];
    (sid[0], sid[1], sid[7]) = (1, parts.len() as u8, 5);
    for (i, part) in parts.iter().enumerate() {
        sid[8 + 4 * i..12 + 4 * i].copy_from_slice(&part.to_le_bytes());
    }
    sid
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    for (number, size) in [(20, 40), (20, 17), (20, 16), (20, 0), (2, 40), (35, 40), (1, 40), (99, 40)] {
        let (mut name, mut wide, mut sizes) = ([b'.'; 40], [b'.' as u16; 40], [size; 2]);
        let [first, second] = &mut sizes;
        let results = [after(|| LookupPrivilegeNameA(core::ptr::null(), &[number, 0], name.as_mut_ptr(), first)),
            after(|| LookupPrivilegeNameW(core::ptr::null(), &[number, 0], wide.as_mut_ptr(), second))];
        out += &format!("Privileg {number} {size}: {results:?} {sizes:?} {}\n", if results[0].0 != 0 { shown(&name[..sizes[0] as usize + 1]) } else { String::new() });
    }
    // Jeder: S-1-1-0
    let mut all = sid(&[0]);
    all[7] = 1;
    for (what, sid, room) in [("alle", all, 60), ("alle", all, 3), ("fremd", sid(&[21, 1, 2, 3, 4]), 60)] {
        let (mut name, mut domain, mut sizes, mut kind) = ([0u8; 60], [0u8; 60], [room; 2], 99);
        let [first, second] = &mut sizes;
        let result = after(|| LookupAccountSidA(core::ptr::null(), sid.as_ptr(), name.as_mut_ptr(), first, domain.as_mut_ptr(), second, &mut kind));
        let same = name[..sizes[0].min(59) as usize].iter().all(|&b| b != 0);
        out += &format!("Konto {what} {room}: {result:?} Länge passt {same} Bereich {} Art {kind}\n", sizes[1]);
        if result.0 != 0 {
            let (mut found, mut sizes) = ([0u8; 32], [32, 60]);
            let [first, second] = &mut sizes;
            let result = after(|| LookupAccountNameA(core::ptr::null(), name.as_ptr(), found.as_mut_ptr(), first, domain.as_mut_ptr(), second, &mut kind));
            out += &format!("  zurück {result:?} {} {sizes:?} {kind}\n", found == sid);
        }
    }
    let (mut found, mut sizes, mut kind) = ([0u8; 32], [32, 60], 99);
    let [first, second] = &mut sizes;
    let result = after(|| LookupAccountNameA(core::ptr::null(), c"gibt es wirklich nicht".as_ptr().cast(), found.as_mut_ptr(), first, core::ptr::null_mut(), second, &mut kind));
    out += &format!("  Name fehlt {result:?}\n");
    let list = [sid(&[21, 1, 2, 3, 500]), sid(&[21, 1, 2, 3]), sid(&[21, 1, 2, 4, 500]), sid(&[32, 544]), sid(&[18])];
    for (i, sid) in list.iter().enumerate() {
        for room in [0, 23, 24, 68] {
            let (mut domain, mut size) = ([0u8; 68], room);
            let result = after(|| GetWindowsAccountDomainSid(sid.as_ptr(), domain.as_mut_ptr(), &mut size));
            out += &format!("Bereich {i} {room}: {result:?} {size} {}\n", domain[..24] == list[1][..24]);
        }
        for (j, other) in list.iter().enumerate() {
            let mut equal = 9;
            let result = after(|| EqualDomainSid(sid.as_ptr(), other.as_ptr(), &mut equal));
            out += &format!("  {i}={j} {result:?} {}\n", if result.0 != 0 { equal } else { 0 });
        }
    }
    let (mut descriptor, mut needed) = ([0u8; 2000], 0);
    let result = after(|| GetFileSecurityA(c"C:\\Windows".as_ptr().cast(), 4, descriptor.as_mut_ptr(), 2000, &mut needed));
    out += &format!("Datei {result:?} {} fehlt {:?}", needed > 20, after(|| GetFileSecurityA(c"C:\\gibt es nicht".as_ptr().cast(), 4, descriptor.as_mut_ptr(), 2000, &mut needed)));
    let (mut owner, mut access, mut whole) = (0, 0, core::ptr::null_mut());
    let result = GetNamedSecurityInfoA(c"C:\\Windows".as_ptr().cast(), 1, 5, &mut owner, core::ptr::null_mut(), &mut access, core::ptr::null_mut(), &mut whole);
    out += &format!(" benannt {result} {}\n", owner != 0 && access != 0);
    LocalFree(whole);

    let (probe, below) = (c"Software\\NyuProbe".as_ptr().cast::<u8>(), c"Software\\NyuProbe\\Unten".as_ptr().cast::<u8>());
    out += &format!("Registry neu {}", RegSetValueA(USER, probe, 1, c"eins".as_ptr().cast(), 99));
    out += &format!(" falsche Art {} {}", RegSetValueA(USER, probe, 4, c"eins".as_ptr().cast(), 4), RegSetValueA(USER, probe, 3, c"eins".as_ptr().cast(), 4));
    out += &format!(" kurz {}\n", RegSetValueA(USER, below, 1, c"zweiter".as_ptr().cast(), 2));
    for (what, name) in [("eins", probe), ("zwei", below)] {
        for room in [0, 4, 5, 20] {
            let (mut data, mut size) = ([b'.'; 20], room);
            let error = RegQueryValueA(USER, name, data.as_mut_ptr(), &mut size);
            out += &format!("  {what} {room}: {error} {size} {}", if error == 0 { shown(&data[..size as usize]) } else { String::new() });
            let mut size = room;
            out += &format!(" ohne Ziel {} {size}\n", RegQueryValueA(USER, name, core::ptr::null_mut(), &mut size));
        }
    }
    let wide: alloc::vec::Vec<u16> = "Software\\NyuProbe\\Unten\\Leer".encode_utf16().chain([0]).collect();
    let text: alloc::vec::Vec<u16> = "drei".encode_utf16().chain([0]).collect();
    // Den Schlüssel in der Mitte legt der untere mit an, einen Wert hat er nicht.
    let deep: alloc::vec::Vec<u16> = "Software\\NyuProbe\\Unten\\Leer\\Tief".encode_utf16().chain([0]).collect();
    out += &format!("  tief {}", RegSetValueW(USER, deep.as_ptr(), 1, text.as_ptr(), 0));
    for room in [0, 1, 2, 10, 40] {
        let (mut data, mut size) = ([0x2eu16; 20], room);
        let error = RegQueryValueW(USER, deep.as_ptr(), data.as_mut_ptr(), &mut size);
        out += &format!(" {room}: {error} {size}");
        let (mut empty, mut size) = ([0x2eu16; 20], room);
        let error = RegQueryValueW(USER, wide.as_ptr(), empty.as_mut_ptr(), &mut size);
        out += &format!(" leer {error} {size} {}", empty[0]);
        let mut size = room;
        let error = RegQueryValueA(USER, c"Software\\NyuProbe\\Unten\\Leer".as_ptr().cast(), data.as_mut_ptr().cast(), &mut size);
        out += &format!(" A {error} {size}");
    }
    let mut size = 20;
    out += &format!("\n  fehlt {}\n", RegQueryValueA(USER, c"Software\\NyuProbe\\fehlt".as_ptr().cast(), descriptor.as_mut_ptr(), &mut size));
    for name in [c"Software\\NyuProbe\\Unten\\Leer\\Tief", c"Software\\NyuProbe\\Unten\\Leer", c"Software\\NyuProbe\\Unten", c"Software\\NyuProbe"] {
        out += &format!(" weg {}", RegDeleteKeyA(USER, name.as_ptr().cast()));
    }
    out + "\n"
}
