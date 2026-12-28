// SPDX-License-Identifier: GPL-2.0-or-later
//! `RegOverridePredefKey`: Ein Installer leitet eine Wurzel der Registry für sich allein um. Läuft genauso auf echtem Windows,
//! `detours.txt` ist von dort. Fasst nur einen eigenen Schlüssel an.
use crate::wide;
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegOverridePredefKey(root: u64, new: u64) -> u32;
    fn RegCreateKeyW(key: u64, name: *const u16, result: *mut u64) -> u32;
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, new: *mut u64) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn RegDeleteTreeW(key: u64, name: *const u16) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegQueryValueExW(key: u64, name: *const u16, reserved: u64, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
const CLASSES: u64 = 0xffff_ffff_8000_0000;
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const USERS: u64 = 0xffff_ffff_8000_0003;
const CONFIG: u64 = 0xffff_ffff_8000_0005;
const OWN: &str = r"Software\NyuUmleitung";

unsafe fn there(root: u64, name: &str) -> String {
    let mut key = 0;
    match RegOpenKeyExW(root, wide(name).as_ptr(), 0, 0x2_0019, &mut key) {
        0 => {
            RegCloseKey(key);
            "da".into()
        }
        error => format!("{error}"),
    }
}
unsafe fn make(root: u64, name: &str) -> u64 {
    let mut key = 0;
    let error = RegCreateKeyW(root, wide(name).as_ptr(), &mut key);
    assert!(error == 0, "{name}: {error}");
    key
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say {
        ($($text:tt)*) => {{ out.push_str(&format!($($text)*)); out.push('\n'); }};
    }
    RegDeleteTreeW(USER, wide(OWN).as_ptr());
    let own = make(USER, OWN);
    let (one, two) = (make(own, "eins"), make(own, "zwei"));
    for name in [r"eins\Kind", r"zwei\Kind2", r"eins\Software\Classes\NyuKlasse"] {
        RegCloseKey(make(own, name));
    }
    let before = make(USER, "Software");

    // Eine Klasse, die es ohne Umleitung gibt. Windows hat sie, das kleine Testabbild von NyuOS nicht immer.
    let mut other = "Folder";
    for root in [USER, MACHINE] {
        if there(CLASSES, other) != "da" {
            other = "NyuAndere";
            RegCloseKey(make(root, r"Software\Classes\NyuAndere"));
        }
    }
    say!("falsch: {} {} {} {}", RegOverridePredefKey(0, one), RegOverridePredefKey(one, two), RegOverridePredefKey(CLASSES, 0x1234_5670), RegOverridePredefKey(CLASSES, 0));
    say!("Klassen: {}", RegOverridePredefKey(CLASSES, one));
    say!("  {} {} {}", there(CLASSES, "Kind"), there(CLASSES, "Kind2"), there(CLASSES, other));
    RegCloseKey(make(CLASSES, r"Neu\Tiefer"));
    say!("  angelegt {} {}", there(own, r"eins\Neu\Tiefer"), there(CLASSES, "Neu"));
    let (mut size, mut kind) = (4, 0);
    say!("  Wert {} {}", RegSetValueExW(CLASSES, wide("Zahl").as_ptr(), 0, 4, [7, 0, 0, 0].as_ptr(), 4), RegQueryValueExW(one, wide("Zahl").as_ptr(), 0, &mut kind, [0u8; 4].as_mut_ptr(), &mut size));
    say!("  Umleitung wechseln {} {} {}", RegOverridePredefKey(CLASSES, two), there(CLASSES, "Kind"), there(CLASSES, "Kind2"));
    RegCloseKey(two);
    say!("  Schlüssel zu {}", there(CLASSES, "Kind2"));
    say!("  Wurzel schließen {} {}", RegCloseKey(CLASSES), there(CLASSES, "Kind2"));
    say!("  zurück {} {} {}", RegOverridePredefKey(CLASSES, 0), there(CLASSES, "Kind2"), there(CLASSES, other));

    say!("Benutzer: {}", RegOverridePredefKey(USER, one));
    say!("  {} {} {}", there(USER, "Kind"), there(USER, OWN), there(USER, "Software"));
    say!("  schon offener {}", there(before, "NyuUmleitung"));
    say!("  Klassen darunter {} {}", there(CLASSES, "NyuKlasse"), there(CLASSES, other));
    say!("  auf sich selbst {} {}", RegOverridePredefKey(USER, USER), there(USER, "Kind"));
    say!("  zurück {} {}", RegOverridePredefKey(USER, 0), there(USER, OWN));
    say!("eine Wurzel als Ziel: {} {}", RegOverridePredefKey(CLASSES, USER), there(CLASSES, OWN));
    say!("  zurück {}", RegOverridePredefKey(CLASSES, 0));
    for root in [MACHINE, USERS, CONFIG] {
        say!("{:x}: {} {} {}", root as u32, RegOverridePredefKey(root, one), there(root, "Kind"), RegOverridePredefKey(root, 0));
    }
    say!("Rechner und Klassen: {} {} {}", RegOverridePredefKey(MACHINE, one), there(CLASSES, "NyuKlasse"), there(CLASSES, other));
    RegOverridePredefKey(MACHINE, 0);
    [one, before, own].into_iter().for_each(|key| { RegCloseKey(key); });
    if other == "NyuAndere" {
        [USER, MACHINE].into_iter().for_each(|root| { RegDeleteTreeW(root, wide(r"Software\Classes\NyuAndere").as_ptr()); });
    }
    say!("weg {}", RegDeleteTreeW(USER, wide(OWN).as_ptr()));
    out
}
