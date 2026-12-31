// SPDX-License-Identifier: GPL-2.0-or-later
//! `SHStripMneumonic` nimmt das `&` aus Menütexten und sagt, welche Taste es meint. Läuft genauso auf echtem Windows, `mnemonic.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    fn SHStripMneumonicW(text: *mut u16) -> u32;
    fn SHStripMneumonicA(text: *mut u8) -> u32;
}
const TEXTS: &[&str] = &["", "a", "&", "&&", "&&&", "&&&&", "&Datei", "Datei", "D&atei", "Date&i", "Datei&", "Datei&&", "&Datei &öffnen", "Sichern && &beenden", "&Sichern && beenden",
    "a&&b", "a&&&b", "a&&b&c", "a&b&&c", "a&b&c", "a&b&c&d", "&a&&", "&&a", "&&a&b", "Datei(&D)", "Datei (&D)", "Datei(&D)...", "Datei (&D)...", "(&D)", "(&D", "&D)", "Datei(D&)", "(&D)Datei", "(&&)",
    "Datei(&Dx)", "Datei(&D)x", "Datei(&D)(&E)", "Datei(&D)\tStrg+D", "Datei(&D):", "ファイル(&F)", "ファイル(&F)...", "&ä", "&Ä", "&\t", "& ", "& a", "a& b", "a\t&b", "&1", "&😀", "&ファイル", "x&ß",
    "Neu\t&Strg+N", "&Neu\tStrg+N", "Hallo & Tschüss", "R&&B", "&R&&B", "...&", "(&)", "a(&)", "a(&)b"];

pub fn run() -> String {
    let mut out = String::new();
    for text in TEXTS {
        let mut wide: Vec<u16> = text.encode_utf16().chain([0, 0x23, 0x23]).collect();
        let answer = unsafe { SHStripMneumonicW(wide.as_mut_ptr()) } as u16;
        let end = wide.iter().position(|&unit| unit == 0).unwrap_or(0);
        out += &format!("{text:?}: {answer:x} {:?} {:x?}", String::from_utf16_lossy(&wide[..end]), &wide[end..]);
        if text.is_ascii() {
            let mut narrow: Vec<u8> = text.bytes().chain([0, 0x23, 0x23]).collect();
            let answer = unsafe { SHStripMneumonicA(narrow.as_mut_ptr()) } as u8;
            out += &format!(", schmal {answer:x} {narrow:x?}");
        }
        out += "\n";
    }
    out
}
