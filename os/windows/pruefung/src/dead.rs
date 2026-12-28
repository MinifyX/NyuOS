// SPDX-License-Identifier: GPL-2.0-or-later
//! Tottasten: `ToUnicodeEx` mit deutscher Belegung.
//! Läuft genauso auf echtem Windows mit deutscher Tastatur, `dead.txt` stammt von dort.
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetKeyboardLayout(thread: u32) -> u64;
    fn MapVirtualKeyExW(code: u32, kind: u32, layout: u64) -> u32;
    fn VkKeyScanExW(c: u16, layout: u64) -> i16;
    fn ToUnicodeEx(code: u32, scan: u32, keys: *const u8, buffer: *mut u16, size: i32, flags: u32, layout: u64) -> i32;
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let layout = GetKeyboardLayout(0);
    for key in [0xdcu32, 0xdd, 0x45] {
        out += &format!("Taste {key:#x}: {:#x}\n", MapVirtualKeyExW(key, 2, layout));
    }
    for c in ['^', '´', '`', '°', 'e'] {
        out += &format!("Zeichen {c}: {:#x}\n", VkKeyScanExW(c as u16, layout));
    }
    // Nummer der Taste, mit Umschalttaste, Merker
    let mut press = |name: &str, all: &[(u32, bool, u32)]| {
        out += name;
        out += ":";
        for &(key, shift, flags) in all {
            let (mut keys, mut text) = ([0u8; 256], [0u16; 8]);
            keys[0x10] = if shift { 0x80 } else { 0 };
            let count = ToUnicodeEx(key, MapVirtualKeyExW(key, 0, layout), keys.as_ptr(), text.as_mut_ptr(), 8, flags, layout);
            out += &format!(" {count} {}", String::from_utf16_lossy(&text[..count.unsigned_abs().min(8) as usize]).replace('\u{8}', "<8>"));
        }
        out += "\n";
    };
    const ACUTE: u32 = 0xdd;
    const ROOF: u32 = 0xdc;
    press("Akut und e", &[(ACUTE, false, 0), (0x45, false, 0), (0x45, false, 0)]);
    press("Akut und E", &[(ACUTE, false, 0), (0x45, true, 0)]);
    press("Gravis und a", &[(ACUTE, true, 0), (0x41, false, 0)]);
    press("Dach und u", &[(ROOF, false, 0), (0x55, false, 0)]);
    press("Akut und Leertaste", &[(ACUTE, false, 0), (0x20, false, 0)]);
    press("Akut und x", &[(ACUTE, false, 0), (0x58, false, 0), (0x58, false, 0)]);
    press("Zweimal Dach", &[(ROOF, false, 0), (ROOF, false, 0), (0x55, false, 0)]);
    press("Akut und Dach", &[(ACUTE, false, 0), (ROOF, false, 0), (0x45, false, 0)]);
    press("Akut, Umschalt, e", &[(ACUTE, false, 0), (0x10, true, 0), (0x45, false, 0)]);
    press("Akut und Rücktaste", &[(ACUTE, false, 0), (0x08, false, 0)]);
    press("Ohne Spuren", &[(ACUTE, false, 4), (0x45, false, 0)]);
    press("Akut, e ohne Spuren, e", &[(ACUTE, false, 0), (0x45, false, 4), (0x45, false, 0)]);
    out
}
