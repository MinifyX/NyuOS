// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Registry über ntdll und wie sie zu der von advapi32 passt. `hive.txt` hält fest, was Windows dazu sagt.
//! Angefasst wird nur ein eigener Probeschlüssel, der am Ende wieder weg ist.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtCreateKey(key: *mut u64, access: u32, attributes: *const Attributes, title: u32, class: *const Text, options: u32, made: *mut u32) -> u32;
    fn NtOpenKey(key: *mut u64, access: u32, attributes: *const Attributes) -> u32;
    fn NtOpenKeyEx(key: *mut u64, access: u32, attributes: *const Attributes, options: u32) -> u32;
    fn NtSetValueKey(key: u64, name: *const Text, title: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn NtQueryValueKey(key: u64, name: *const Text, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> u32;
    fn NtEnumerateValueKey(key: u64, index: u32, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> u32;
    fn NtEnumerateKey(key: u64, index: u32, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> u32;
    fn NtQueryKey(key: u64, class: u32, data: *mut u8, size: u32, needed: *mut u32) -> u32;
    fn NtDeleteValueKey(key: u64, name: *const Text) -> u32;
    fn NtDeleteKey(key: u64) -> u32;
    fn NtFlushKey(key: u64) -> u32;
    fn NtQueryObject(handle: u64, class: u32, target: *mut u8, length: u32, needed: *mut u32) -> u32;
    fn NtClose(handle: u64) -> u32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyExW(key: u64, below: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, action: *mut u32) -> u32;
    fn RegOpenKeyExW(key: u64, below: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn DuplicateHandle(process: u64, handle: u64, target: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn GetHandleInformation(handle: u64, flags: *mut u32) -> i32;
}
#[repr(C)]
struct Text {
    length: u16,
    capacity: u16,
    start: *const u16,
}
#[repr(C)]
struct Attributes {
    length: u32,
    root: nt::Word,
    name: *const Text,
    flags: u32,
    security: nt::Word,
    quality: nt::Word,
}
const USER: u64 = 0xffff_ffff_8000_0001;
const CLASSES: u64 = 0xffff_ffff_8000_0000;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const PLACE: &str = r"Software\Nyu Probe";
const ALL: u32 = 0xf_003f;
const READ: u32 = 0x2_0019;

fn text(units: &[u16]) -> Text {
    Text { length: 2 * units.len() as u16, capacity: 2 * units.len() as u16, start: units.as_ptr() }
}
fn plain(name: &str) -> Vec<u16> {
    name.encode_utf16().collect()
}
unsafe fn with<R>(root: u64, name: &str, flags: u32, ask: impl FnOnce(*const Attributes) -> R) -> R {
    let units = plain(name);
    let name = text(&units);
    ask(&Attributes { length: size_of::<Attributes>() as u32, root: root as nt::Word, name: &name, flags, security: 0, quality: 0 })
}
unsafe fn open(root: u64, name: &str, access: u32) -> (u32, u64) {
    let mut key = 0;
    (with(root, name, 0x40, |attributes| NtOpenKey(&mut key, access, attributes)), key)
}
unsafe fn create(root: u64, name: &str, access: u32) -> (u32, u64, u32) {
    let (mut key, mut made) = (0, 9);
    (with(root, name, 0x40, |attributes| NtCreateKey(&mut key, access, attributes, 0, null(), 0, &mut made)), key, made)
}
/// Name, Art und Rechte eines Handles
unsafe fn name(key: u64) -> String {
    let mut data = [0u64; 512];
    let status = NtQueryObject(key, 1, data.as_mut_ptr().cast(), 4096, &mut 0);
    if status != 0 {
        return format!("{status:x}");
    }
    let start = data.as_ptr().cast::<u8>().add(2 * size_of::<nt::Word>()).cast::<u16>();
    String::from_utf16_lossy(core::slice::from_raw_parts(start, data[0] as u16 as usize / 2))
}
unsafe fn kind(key: u64) -> String {
    let mut data = [0u64; 64];
    let status = NtQueryObject(key, 2, data.as_mut_ptr().cast(), 512, &mut 0);
    let Text { length, start, .. } = data.as_ptr().cast::<Text>().read();
    if status != 0 { format!("{status:x}") } else { String::from_utf16_lossy(core::slice::from_raw_parts(start, length as usize / 2)) }
}
unsafe fn rights(key: u64) -> String {
    let mut data = [0u32; 14];
    let status = NtQueryObject(key, 0, data.as_mut_ptr().cast(), 56, &mut 0);
    format!("{status:x} {:x} {:x}", data[0], data[1])
}
/// Bytes einer Antwort, Zeiten ausgelassen
fn bytes(data: &[u8], skip: usize) -> String {
    data[skip..].iter().map(|byte| format!("{byte:02x}")).collect()
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($t:tt)*) => { out += &format!($($t)*); out.push('\n') }; }
    RegDeleteTreeW(USER, wide(PLACE).as_ptr());
    let mut top = 0;
    let made = RegCreateKeyExW(USER, wide(PLACE).as_ptr(), 0, 0, 0, ALL, 0, &mut top, null_mut());
    let own = name(top);
    let first = own.to_ascii_lowercase();
    say!("anlegen {made} vorn {} hinten {} Art {} Rechte {} Rest {}", first.starts_with(r"\registry\"), first.ends_with(r"\software\nyu probe"), kind(top), rights(top), top & 3);
    let mut other = 0;
    RegCreateKeyExW(USER, wide(r"Software\Classes\Nyu Probe").as_ptr(), 0, 0, 0, ALL, 0, &mut other, null_mut());
    RegCloseKey(other);
    for (root, below, access) in [(CLASSES, "Nyu Probe", READ), (MACHINE, "Software", READ), (USER, "", READ), (USER, "Software", 1), (USER, "Software", 0x101), (CLASSES, "", READ)] {
        let error = RegOpenKeyExW(root, wide(below).as_ptr(), 0, access, &mut other);
        say!("öffnen {:x} {below:?} {access:x}: {error} Rest {} Rechte {}", root as u32, other & 3, rights(other));
        if root == MACHINE { say!("  {}", name(other)); }
        RegCloseKey(other);
    }
    RegDeleteTreeW(USER, wide(r"Software\Classes\Nyu Probe").as_ptr());
    // Namen
    let long = format!(r"{own}\");
    let upper = own.to_ascii_uppercase();
    let below = format!(r"{own}\gibtesnicht");
    let deep = format!(r"{own}\gibtesnicht\auch nicht");
    let double = own.replace(r"\Software", r"\\Software");
    for (what, path) in [("voll", own.as_str()), ("Strich dahinter", &long), ("groß", &upper), ("fehlt", &below), ("fehlt tief", &deep), ("Strich doppelt", &double), ("leer", ""),
        ("Registry", r"\REGISTRY"), ("Maschine", r"\Registry\Machine"), ("Benutzer", r"\Registry\User"), ("ohne", "Software"), ("fremd", r"\Device\Null"), ("Unsinn", r"\Registry\Unsinn"),
        ("Datei", r"\??\C:\Windows")] {
        let (status, key) = open(0, path, READ);
        say!("NtOpenKey {what}: {status:x} {}", if status == 0 { kind(key) } else { String::new() });
        if status == 0 { NtClose(key); }
    }
    for path in ["", r"\Software", "gibtesnicht", r"gibt\esnicht"] {
        let (status, key) = open(top, path, READ);
        say!("NtOpenKey darunter {path:?}: {status:x} {}", status == 0 && name(key) == own);
        if status == 0 { NtClose(key); }
    }
    let mut key = 0;
    say!("falsches Handle {:x} {:x}", open(0x7770, "a", READ).0, open(u64::MAX, "a", READ).0);
    say!("genau geschrieben {:x}", with(0, &upper, 0, |attributes| NtOpenKey(&mut key, READ, attributes)));
    NtClose(key);
    say!("Ex {:x} {:x} {:x}", with(0, &own, 0x40, |a| NtOpenKeyEx(&mut key, READ, a, 0)), with(0, &own, 0x40, |a| NtOpenKeyEx(&mut key, READ, a, 8)), with(0, &own, 0x40, |a| NtOpenKeyEx(&mut key, READ, a, 0x100)));
    for access in [0, 1, 0x2000000, 0x8000_0000, 0x4000_0000, 0x1000_0000, 0x10_0000, 0x101, 0x40, 0x2_0000] {
        let (status, key) = open(0, &own, access);
        say!("Rechte {access:x}: {status:x} {}", if status == 0 { rights(key) } else { String::new() });
        if status == 0 { NtClose(key); }
    }
    // Anlegen
    for path in ["eins", "eins", r"zwei\drei", r"eins\zwei", r"\vier", "", r"eins\", "Prozent % und : Stern *", "Punkt."] {
        let (status, key, made) = create(top, path, ALL);
        let end = if status == 0 { let full = name(key); String::from(&full[own.len()..]) } else { String::new() };
        say!("NtCreateKey {path:?}: {status:x} {made} {end:?}");
        if status == 0 { NtClose(key); }
    }
    let (_, narrow_key, _) = create(top, "eins", READ);
    say!("ohne Recht anlegen {:x}", create(narrow_key, "neu", ALL).0);
    // Werte
    let set = |key: u64, value: &str, kind: u32, data: &[u8]| { let units = plain(value); let named = text(&units); NtSetValueKey(key, &named, 0, kind, data.as_ptr(), data.len() as u32) };
    say!("setzen {:x} {:x} {:x} ohne Recht {:x}", set(top, "Zahl", 4, &[1, 2, 3, 4]), set(top, "", 1, &[65, 0, 0, 0]), set(top, r"mit \ Strich", 77, &[]), set(narrow_key, "a", 4, &[1, 2, 3, 4]));
    for (value, class, size) in [("Zahl", 0u32, 64u32), ("Zahl", 1, 64), ("Zahl", 2, 64), ("zahl", 2, 64), ("Zahl", 2, 13), ("Zahl", 2, 12), ("Zahl", 2, 11), ("Zahl", 2, 0), ("Zahl", 1, 30), ("Zahl", 1, 20), ("Zahl", 1, 19),
        ("Zahl", 0, 11), ("Zahl", 0, 13), ("", 2, 64), (r"mit \ Strich", 2, 64), (r"mit \ Strich", 1, 64), ("fehlt", 2, 64), ("Zahl", 9, 64)] {
        let units = plain(value);
        let (mut data, mut needed) = ([0xeeu8; 64], 0xee);
        let status = NtQueryValueKey(top, &text(&units), class, data.as_mut_ptr(), size, &mut needed);
        let shown = if matches!(status, 0 | 0x8000_0005) { bytes(&data[..(needed.min(size) as usize).min(64)], 0) } else { String::new() };
        say!("NtQueryValueKey {value:?} {class} {size}: {status:x} {needed} {shown}");
    }
    for (index, class, size) in [(0u32, 0u32, 64u32), (1, 0, 64), (2, 0, 64), (3, 0, 64), (0, 2, 4)] {
        let (mut data, mut needed) = ([0u8; 64], 0xee);
        let status = NtEnumerateValueKey(top, index, class, data.as_mut_ptr(), size, &mut needed);
        say!("NtEnumerateValueKey {index} {class} {size}: {status:x} {}", if index < 3 { 0 } else { needed });
    }
    for (class, size, skip) in [(0u32, 128u32, 8), (1, 128, 8), (2, 128, 8), (0, 16, 8), (0, 15, 8), (0, 20, 8), (3, 4, 0), (3, 0, 0), (99, 64, 0)] {
        let (mut data, mut needed) = ([0u8; 128], 0xee);
        let status = NtQueryKey(top, class, data.as_mut_ptr(), size, &mut needed);
        let shown = if status == 0 || status == 0x8000_0005 && class == 0 { bytes(&data[..(needed.min(size)) as usize], skip) } else { String::new() };
        say!("NtQueryKey {class} {size}: {status:x} {} {shown}", if class == 3 { 0 } else { needed });
    }
    for (index, class, size) in [(0u32, 0u32, 128u32), (1, 0, 128), (2, 0, 128), (3, 0, 128), (0, 1, 128), (0, 0, 17), (0, 0, 3)] {
        let (mut data, mut needed) = ([0u8; 128], 0xee);
        let status = NtEnumerateKey(top, index, class, data.as_mut_ptr(), size, &mut needed);
        say!("NtEnumerateKey {index} {class} {size}: {status:x} {needed} {}", if status == 0 { bytes(&data[..needed as usize], 8) } else { String::new() });
    }
    // Zusammen mit advapi32
    let (mut size, mut value, mut found) = (4, [0u8; 4], 0);
    let mut copy = 0;
    say!("kopieren {}", DuplicateHandle(u64::MAX, top, u64::MAX, &mut copy, 1, 0, 0));
    say!("Kopie lesen {} {value:?} {found}", { let error = RegQueryValueExW(copy, wide("Zahl").as_ptr(), 0, &mut found, value.as_mut_ptr(), &mut size); error });
    say!("Kopie {value:?} schreiben {} Rechte {}", RegSetValueExW(copy, wide("Zahl").as_ptr(), 0, 4, value.as_ptr(), 4), rights(copy));
    say!("NtClose {:x}, danach {} {:x}", NtClose(copy), RegQueryValueExW(copy, wide("Zahl").as_ptr(), 0, &mut found, value.as_mut_ptr(), &mut size), NtFlushKey(copy));
    let (_, own_key) = open(0, &own, READ);
    let mut flags = 9;
    say!("Merkmale {} {flags}", GetHandleInformation(own_key, &mut flags));
    say!("RegCloseKey auf NtOpenKey {}, noch einmal {}", RegCloseKey(own_key), 0);
    say!("anderes Objekt {:x}", NtFlushKey(u64::MAX - 1));
    // Löschen
    let remove = |key: u64, value: &str| { let units = plain(value); NtDeleteValueKey(key, &text(&units)) };
    say!("Wert weg {:x} {:x} {:x}", remove(top, "Zahl"), remove(top, "Zahl"), remove(narrow_key, "Zahl"));
    let (_, one, _) = create(top, "eins", ALL);
    let (_, two, _) = create(one, "zwei", ALL);
    say!("löschen mit Inhalt {:x} ohne Recht {:x} Unterschlüssel {:x} noch einmal {:x}", NtDeleteKey(one), NtDeleteKey(narrow_key), NtDeleteKey(two), NtDeleteKey(two));
    say!("danach setzen {:x} öffnen {:x} Name {}", set(two, "a", 4, &[1; 4]), open(two, "x", READ).0, name(two).starts_with(&own));
    let (mut data, mut needed) = ([0u8; 64], 0);
    say!("danach fragen {:x} {:x}", NtQueryKey(two, 0, data.as_mut_ptr(), 64, &mut needed), NtEnumerateKey(two, 0, 0, data.as_mut_ptr(), 64, &mut needed));
    let (status, again, made) = create(one, "zwei", ALL);
    say!("neu {status:x} {made}, altes Handle {:x}", set(two, "a", 4, &[1; 4]));
    for key in [again, two, one, narrow_key] { NtClose(key); }
    // Über HKEY_USERS
    const USERS: u64 = 0xffff_ffff_8000_0003;
    let sid = own.split('\\').nth(3).unwrap_or("");
    for (kind, below) in [("eigener Zweig", format!("{sid}\\{PLACE}")), ("Klassen", format!("{sid}_Classes")), ("ganz", sid.into()), ("fremd", "S-1-5-21-1-2-3-4".into()),
        ("fehlt darunter", format!("{sid}\\Gibt es nicht")), ("Klassen fremd", "S-1-5-21-1-2-3-4_Classes".into())] {
        let mut key = 0;
        let error = RegOpenKeyExW(USERS, wide(&below).as_ptr(), 0, READ, &mut key);
        say!("HKEY_USERS {kind}: {error} {}", if key == 0 { false } else { name(key).to_lowercase().starts_with(&format!("\\registry\\user\\{sid}").to_lowercase()) });
        RegCloseKey(key);
    }
    // HKEY_USERS selbst
    let (mut all, mut same, mut made) = (0, 0, 9);
    let error = RegCreateKeyExW(USERS, wide("").as_ptr(), 0, 0, 0, 0x200_0000, 0, &mut all, &mut made);
    say!("HKEY_USERS selbst: {error} {made} {}", name(all));
    say!("öffnen: {} {}", RegOpenKeyExW(USERS, wide("").as_ptr(), 0, READ, &mut same), name(same));
    RegCloseKey(same);
    same = 0;
    say!("darunter: {} {}", RegOpenKeyExW(all, wide(&format!("{sid}\\{PLACE}")).as_ptr(), 0, READ, &mut same), name(same) == own);
    RegCloseKey(same);
    let (status, below) = open(all, sid, READ);
    say!("mit ntdll: {status:x} {}", name(below) == format!("\\REGISTRY\\USER\\{sid}"));
    for key in [below, all] { NtClose(key); }
    for _ in 0..2 {
        let (mut key, mut made) = (0, 9);
        let error = RegCreateKeyExW(USERS, wide(&format!("{sid}\\{PLACE}\\tief\\tiefer")).as_ptr(), 0, 0, 0, READ, 0, &mut key, &mut made);
        say!("HKEY_USERS anlegen: {error} {made} {}", name(key) == format!("{own}\\tief\\tiefer"));
        RegCloseKey(key);
    }
    say!("aufräumen {} {}", RegDeleteTreeW(USER, wide(PLACE).as_ptr()), RegCloseKey(top));
    out
}
