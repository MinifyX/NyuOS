// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechte an Schlüsseln der Registry. Läuft genauso auf echtem Windows, `keyrights.txt` ist von dort.
use crate::wide;
use alloc::{format, string::String};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOpenKeyExW(key: u64, below: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCreateKeyExW(key: u64, below: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, action: *mut u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteValueW(key: u64, name: *const u16) -> u32;
    fn RegDeleteKeyW(key: u64, name: *const u16) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
    fn RegGetKeySecurity(key: u64, parts: u32, descriptor: *mut u8, size: *mut u32) -> u32;
    fn RegSetKeySecurity(key: u64, parts: u32, descriptor: *const u8) -> u32;
    fn GetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
        system: *mut *const u8, whole: *mut *mut u8) -> u32;
    fn SetNamedSecurityInfoW(name: *const u16, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
    fn GetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *mut *const u8, group: *mut *const u8, access: *mut *const u8,
        system: *mut *const u8, whole: *mut *mut u8) -> u32;
    fn SetSecurityInfo(handle: u64, kind: u32, parts: u32, owner: *const u8, group: *const u8, access: *const u8, system: *const u8) -> u32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut u8, size: *mut u32) -> i32;
    fn ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor: *const u8, revision: u32, parts: u32, text: *mut *mut u16, length: *mut u32) -> i32;
    fn GetSecurityDescriptorDacl(descriptor: *const u8, present: *mut i32, list: *mut *const u8, default: *mut i32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LocalFree(memory: *mut u8) -> *mut u8;
}
const USER: u64 = 0xffff_ffff_8000_0001;
const PLACE: &str = r"Software\NyuOS-Pruefung-Rechte";
const NAMED: &str = r"CURRENT_USER\Software\NyuOS-Pruefung-Rechte";
const KEY: u32 = 4;
const ACCESS: u32 = 4;
const PROTECTED: u32 = 0x8000_0000;

unsafe fn text(descriptor: *const u8) -> String {
    let (mut line, mut length) = (null_mut(), 0);
    if ConvertSecurityDescriptorToStringSecurityDescriptorW(descriptor, 1, ACCESS, &mut line, &mut length) == 0 {
        return "?".into();
    }
    let found = String::from_utf16_lossy(core::slice::from_raw_parts(line, (0..).position(|at| *line.add(at) == 0).unwrap()));
    LocalFree(line.cast());
    // Wie die Liste entstanden ist, merkt sich nur Windows.
    let list = found.find('(').map_or("", |at| &found[at..]);
    format!("D:{list}")
}
unsafe fn read(name: &str) -> String {
    let (mut list, mut whole) = (null(), null_mut());
    match GetNamedSecurityInfoW(wide(name).as_ptr(), KEY, ACCESS, null_mut(), null_mut(), &mut list, null_mut(), &mut whole) {
        0 => {
            let found = text(whole);
            LocalFree(whole);
            found
        }
        error => format!("{error}"),
    }
}
unsafe fn make(list: &str) -> (*mut u8, *const u8) {
    let (mut whole, mut found) = (null_mut(), null());
    assert!(ConvertStringSecurityDescriptorToSecurityDescriptorW(wide(list).as_ptr(), 1, &mut whole, null_mut()) != 0, "{list}");
    GetSecurityDescriptorDacl(whole, &mut 0, &mut found, &mut 0);
    (whole, found)
}
unsafe fn write(name: &str, list: &str) -> u32 {
    let (whole, found) = make(list);
    let error = SetNamedSecurityInfoW(wide(name).as_ptr(), KEY, ACCESS | PROTECTED, null(), null(), found, null());
    LocalFree(whole);
    error
}
unsafe fn open(below: &str, access: u32) -> (u32, u64) {
    let mut key = 0;
    (RegOpenKeyExW(USER, wide(&format!("{PLACE}{below}")).as_ptr(), 0, access, &mut key), key)
}
/// Was geht an diesem Schlüssel? Jeder Schritt nimmt ein Handle mit genau dem Recht, das er braucht.
unsafe fn tries(below: &str) -> String {
    let mut out = String::new();
    for access in [1, 2, 4, 8, 0x1_0000, 0x2_0000, 0x4_0000, 0x2_0019, 0x2_0006, 0xf_003f] {
        let (error, key) = open(below, access);
        out += &format!(" {access:x}:{error}");
        if error == 0 {
            RegCloseKey(key);
        }
    }
    let with = |access: u32, work: &dyn Fn(u64) -> u32| {
        let (error, key) = open(below, access);
        if error != 0 {
            return format!("({error})");
        }
        let error = work(key);
        RegCloseKey(key);
        format!("{error}")
    };
    let (old, new, child) = (wide("alt"), wide("neu"), wide("Enkel"));
    out += &format!(" lesen {}", with(1, &|key| RegQueryValueExW(key, old.as_ptr(), 0, null_mut(), null_mut(), null_mut())));
    out += &format!(" ändern {}", with(2, &|key| RegSetValueExW(key, old.as_ptr(), 0, 4, [1; 4].as_ptr(), 4)));
    out += &format!(" schreiben {}", with(2, &|key| RegSetValueExW(key, new.as_ptr(), 0, 4, [1; 4].as_ptr(), 4)));
    out += &format!(" löschen {}", with(2, &|key| RegDeleteValueW(key, new.as_ptr())));
    out += &format!(" anlegen {}", with(4, &|key| {
        let mut made = 0;
        let error = RegCreateKeyExW(key, child.as_ptr(), 0, 0, 0, 1, 0, &mut made, null_mut());
        RegCloseKey(made);
        error
    }));
    out + &format!(" wegnehmen {}\n", with(1, &|key| RegDeleteKeyW(key, child.as_ptr())))
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    for name in ["CURRENT_USER", "current_user\\software", "CURRENT_USER\\", "CURRENT_USER\\Software\\", "MACHINE\\SOFTWARE", "CLASSES_ROOT", "USERS",
        "HKEY_CURRENT_USER\\Software", "HKCU\\Software", "nix\\Software", "", "\\Software", "CURRENT_USER\\Software\\gibt es nicht"] {
        let found = read(name);
        out += &format!("{name:?}: {}\n", if found.starts_with("D:") { "0" } else { &found });
    }
    RegDeleteTreeW(USER, wide(PLACE).as_ptr());
    for list in ["D:(A;CI;KA;;;WD)", "D:(A;CI;KR;;;WD)", "D:(A;CI;KRKW;;;WD)", "D:(A;CI;KRKWSD;;;WD)", "D:(A;CI;CCSWRPDCRC;;;WD)", "D:(A;CI;CCSWRPLCRC;;;WD)",
        "D:(D;CI;DC;;;WD)(A;CI;KA;;;WD)", "D:(D;CI;LC;;;WD)(A;CI;KA;;;WD)", "D:(D;CI;SD;;;WD)(A;CI;KA;;;WD)", "D:(D;CI;CC;;;WD)(A;CI;KA;;;WD)",
        "D:(A;;KR;;;WD)(A;CI;KA;;;BA)", "D:(A;CI;GA;;;WD)", "D:(A;CI;GR;;;WD)", "D:(A;CI;KA;;;BA)(A;CIIO;KA;;;CO)(A;CI;KR;;;WD)", "D:",
        // Nur für das, was darunter liegt
        "D:(A;;KR;;;WD)(A;CIIO;KRKW;;;WD)", "D:(A;CIIO;KA;;;WD)", "D:(D;CIIO;DC;;;WD)(A;CI;KA;;;WD)", "D:(D;CIIO;CC;;;WD)(A;CI;KA;;;WD)"] {
        for place in ["", "\\Kind"] {
            let mut key = 0;
            RegCreateKeyExW(USER, wide(&format!("{PLACE}{place}")).as_ptr(), 0, 0, 0, 2, 0, &mut key, null_mut());
            RegSetValueExW(key, wide("alt").as_ptr(), 0, 4, [0; 4].as_ptr(), 4);
            RegCloseKey(key);
        }
        out += &format!("{list}: {}\n", write(NAMED, list));
        // Windows macht aus einem allgemeinen Recht zwei Einträge, und dem Ersteller setzt es seine Kennung ein.
        if !list.contains(";G") {
            out += &format!("  {}\n", read(NAMED));
            if !list.contains("CO)") {
                out += &format!("  {}\n", read(&format!("{NAMED}\\Kind")));
            }
        }
        out += &format!("  selbst{}", tries(""));
        if (list.contains("CI;") || list.contains("CIIO;")) && !list.contains("CO)") {
            out += &format!("  Kind{}", tries("\\Kind"));
        }
        // Der Besitzer kommt immer wieder an die Rechte.
        out += &format!("  zurück {}", write(NAMED, "D:(A;CI;KA;;;WD)"));
        out += &format!(" {}\n", RegDeleteTreeW(USER, wide(PLACE).as_ptr()));
    }
    // Dasselbe über Handles
    let mut key = 0;
    RegCreateKeyExW(USER, wide(PLACE).as_ptr(), 0, 0, 0, 0xf_003f, 0, &mut key, null_mut());
    let (whole, _) = make("D:(A;CI;KR;;;SY)(A;CI;KA;;;WD)");
    out += &format!("Handle: {} {}", RegSetKeySecurity(key, ACCESS, whole), read(NAMED));
    LocalFree(whole);
    let (whole, list) = make("D:(A;CI;KA;;;WD)");
    out += &format!(" {} {}\n", SetSecurityInfo(key, KEY, ACCESS | PROTECTED, null(), null(), list, null()), read(NAMED));
    LocalFree(whole);
    let (mut data, mut size) = ([0u32; 64], 0);
    out += &format!("Größe: {} {size}", RegGetKeySecurity(key, ACCESS, null_mut(), &mut size));
    size -= 1;
    out += &format!(" {} {size}", RegGetKeySecurity(key, ACCESS, data.as_mut_ptr().cast(), &mut size));
    size = 256;
    out += &format!(" {} {size}", RegGetKeySecurity(key, ACCESS, data.as_mut_ptr().cast(), &mut size));
    out += &format!(" {}\n", text(data.as_ptr().cast()));
    let (error, weak) = open("", 1);
    let mut list = null();
    out += &format!("Nur lesen: {error} {}", RegGetKeySecurity(weak, ACCESS, data.as_mut_ptr().cast(), &mut 256));
    out += &format!(" {}", RegSetKeySecurity(weak, ACCESS, data.as_ptr().cast()));
    out += &format!(" {}", GetSecurityInfo(weak, KEY, ACCESS, null_mut(), null_mut(), &mut list, null_mut(), null_mut()));
    out += &format!(" {}\n", SetSecurityInfo(weak, KEY, ACCESS, null(), null(), null(), null()));
    RegCloseKey(weak);
    RegCloseKey(key);
    out += &format!("Falsches Handle: {} {}\n", RegGetKeySecurity(0x1234_5678, ACCESS, data.as_mut_ptr().cast(), &mut 256), RegCloseKey(0));
    out + &format!("weg {}\n", RegDeleteTreeW(USER, wide(PLACE).as_ptr()))
}
