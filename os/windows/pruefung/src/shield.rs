// SPDX-License-Identifier: GPL-2.0-or-later
//! Geschützte Daten über `crypt32` und `advapi32`. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
//! Was mit Zufall entsteht, steht hier nur als Länge oder als „passt“ oder „passt nicht“.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

#[repr(C)]
struct Blob {
    size: u32,
    data: *mut u8,
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
    fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
    fn CryptProtectMemory(data: *mut u8, size: u32, flags: u32) -> i32;
    fn CryptUnprotectMemory(data: *mut u8, size: u32, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn SystemFunction040(data: *mut u8, size: u32, flags: u32) -> u32;
    fn SystemFunction041(data: *mut u8, size: u32, flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(block: *mut u8) -> *mut u8;
}

fn blob(bytes: &[u8]) -> Blob {
    Blob { size: bytes.len() as u32, data: bytes.as_ptr() as *mut u8 }
}
unsafe fn take(out: Blob) -> Vec<u8> {
    if out.data.is_null() {
        return Vec::new();
    }
    let bytes = core::slice::from_raw_parts(out.data, out.size as usize).to_vec();
    LocalFree(out.data);
    bytes
}
unsafe fn seal(data: &[u8], about: Option<&str>, more: Option<&[u8]>, flags: u32) -> Result<Vec<u8>, u32> {
    let (about, more, mut out) = (about.map(wide), more.map(blob), Blob { size: 77, data: null_mut() });
    SetLastError(0);
    let fine = CryptProtectData(&blob(data), about.as_ref().map_or(null(), |text| text.as_ptr()), more.as_ref().map_or(null(), |more| more), 0, 0, flags, &mut out);
    if fine != 0 { Ok(take(out)) } else { Err(GetLastError()) }
}
unsafe fn open(data: &[u8], more: Option<&[u8]>, flags: u32) -> Result<(Vec<u8>, String), u32> {
    let (more, mut out, mut about) = (more.map(blob), Blob { size: 77, data: null_mut() }, null_mut::<u16>());
    SetLastError(0);
    if CryptUnprotectData(&blob(data), &mut about, more.as_ref().map_or(null(), |more| more), 0, 0, flags, &mut out) == 0 {
        return Err(GetLastError());
    }
    let mut text = String::from("keine");
    if !about.is_null() {
        let length = (0..).take_while(|&at| *about.add(at) != 0).count();
        text = format!("„{}“", String::from_utf16_lossy(core::slice::from_raw_parts(about, length)));
        LocalFree(about.cast());
    }
    Ok((take(out), text))
}
fn number(bytes: &[u8], at: usize) -> usize {
    bytes.get(at..at + 4).map_or(0, |part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]) as usize)
}
/// Aufbau ohne das, was jedes Mal anders ist
fn form(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::from("nichts");
    }
    let hex = |part: &[u8]| part.iter().map(|byte| format!("{byte:02x}")).collect::<String>();
    let mut text = format!("{} Bytes: {} Schlüssel {} Schalter {:x}", bytes.len(), hex(&bytes[..20]), number(bytes, 20), number(bytes, 40));
    let about = number(bytes, 44);
    let mut at = 48 + about;
    text += &format!(" Text {about} {}", hex(&bytes[48..at]));
    let value = |at: &mut usize| {
        *at += 4;
        number(bytes, *at - 4)
    };
    text += &format!(" Verfahren {:x} {}", value(&mut at), value(&mut at));
    let mut part = |at: &mut usize, name: &str| {
        let length = value(at);
        *at += length;
        text += &format!(" {name} {length}");
    };
    part(&mut at, "Salz");
    part(&mut at, "leer");
    let (sum, bits) = (value(&mut at), value(&mut at));
    part(&mut at, "Summenschlüssel");
    part(&mut at, "Inhalt");
    part(&mut at, "Summe");
    format!("{text} Summe {sum:x} {bits} Rest {}", bytes.len() - at)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut line = |text: String| {
        out += &text;
        out.push('\n');
    };
    // Hin und zurück mit allem, was dazugehören kann
    for length in [0usize, 1, 15, 16, 17, 31, 32, 100, 5000] {
        let data: Vec<u8> = (0..length).map(|i| i as u8).collect();
        match seal(&data, None, None, 0) {
            Err(error) => line(format!("{length}: {error:x}")),
            Ok(sealed) => {
                let back = open(&sealed, None, 0);
                line(format!("{length}: {} Bytes, {}", sealed.len(), match back {
                    Ok((bytes, about)) => format!("{} Text {about}", if bytes == data { "passt" } else { "passt nicht" }),
                    Err(error) => format!("{error:x}"),
                }));
            }
        }
    }
    for (about, more, flags) in [(None, None, 0), (Some(""), None, 0), (Some("Kennwort für Ä"), None, 1), (None, Some(&b"dazu"[..]), 1), (None, Some(&[][..]), 1), (None, None, 4), (None, None, 5),
        (None, None, 8), (None, None, 0x10), (None, None, 0x20), (None, None, 0x40), (None, None, 2), (None, None, 0x100), (None, None, 0x8000_0000)] {
        let sealed = seal(b"geheim", about, more, flags);
        line(format!("Schützen {about:?} {more:?} {flags:x}: {}", match &sealed {
            Ok(sealed) => form(sealed),
            Err(error) => format!("Fehler {error:x}"),
        }));
        let Ok(sealed) = sealed else { continue };
        for (name, more, flags) in [("gleich", more, flags & 1), ("ohne", None, 0), ("anders", Some(&b"etwas"[..]), 1), ("leer", Some(&[][..]), 1), ("Rechner", more, 5), ("Prüfen", more, 0x41),
            ("unbekannt", more, 0x101)] {
            line(format!("  Öffnen {name}: {}", match open(&sealed, more, flags) {
                Ok((bytes, about)) => format!("{} Text {about} Fehler {}", if bytes == b"geheim" { "passt" } else { "passt nicht" }, GetLastError()),
                Err(error) => format!("Fehler {error:x}"),
            }));
        }
    }
    line(format!("Zweimal gleich: {}", seal(b"geheim", None, None, 0) == seal(b"geheim", None, None, 0)));
    // Jedes Byte einmal kaputt: Was fällt wie auf?
    let sealed = seal(b"geheim", Some("Text"), None, 1).unwrap();
    let mut last = (0, String::new());
    for at in 0..=sealed.len() {
        let mut broken = sealed.clone();
        let text = if at == sealed.len() {
            String::from("Ende")
        } else {
            broken[at] ^= 0x10;
            match open(&broken, None, 1) {
                Ok((bytes, about)) => format!("{} {about}", bytes == b"geheim"),
                Err(error) => format!("Fehler {error:x}"),
            }
        };
        if text != last.1 {
            if at > 0 {
                line(format!("Kaputt {}..{at}: {}", last.0, last.1));
            }
            last = (at, text);
        }
    }
    let mut last = (0, String::new());
    for length in 0..=sealed.len() + 1 {
        let mut cut = sealed.clone();
        cut.resize(length, 0);
        let text = match open(&cut, None, 1) {
            Ok((bytes, about)) => format!("{} {about}", bytes == b"geheim"),
            Err(error) => format!("Fehler {error:x}"),
        };
        if text != last.1 {
            if length > 0 {
                line(format!("Gekürzt auf {}..{length}: {}", last.0, last.1));
            }
            last = (length, text);
        }
    }
    line(format!("Gekürzt auf {}..: {}", last.0, last.1));
    // Fehlende Angaben
    let mut result = Blob { size: 77, data: null_mut() };
    SetLastError(0);
    line(format!("Ohne Daten: {} {:x}", CryptProtectData(null(), null(), null(), 0, 0, 0, &mut result), GetLastError()));
    SetLastError(0);
    line(format!("Ohne Ziel: {} {:x}", CryptProtectData(&blob(b"a"), null(), null(), 0, 0, 0, null_mut()), GetLastError()));
    SetLastError(0);
    line(format!("Länge ohne Zeiger: {} {:x}", CryptProtectData(&Blob { size: 5, data: null_mut() }, null(), null(), 0, 0, 0, &mut result), GetLastError()));
    SetLastError(0);
    line(format!("Nichts ohne Zeiger: {} {:x}", CryptProtectData(&Blob { size: 0, data: null_mut() }, null(), null(), 0, 0, 0, &mut result), GetLastError()));
    SetLastError(0);
    line(format!("Öffnen ohne Daten: {} {:x}", CryptUnprotectData(null(), null_mut(), null(), 0, 0, 0, &mut result), GetLastError()));
    SetLastError(0);
    line(format!("Öffnen ohne Ziel: {} {:x}", CryptUnprotectData(&blob(&sealed), null_mut(), null(), 0, 0, 1, null_mut()), GetLastError()));
    SetLastError(0);
    line(format!("Vorbehalten: {} {:x}", CryptProtectData(&blob(b"a"), null(), null(), 5, 0, 0, &mut result), GetLastError()));
    // Im Speicher
    for size in [0usize, 8, 15, 16, 24, 32, 160] {
        for flags in [0, 1, 2, 3, 4] {
            // Nur für das System: Windows verschließt es und öffnet es nicht mehr, NyuOS lehnt gleich ab.
            if flags == 4 && size % 8 == 0 && size > 0 {
                continue;
            }
            let start: Vec<u8> = (0..size).map(|i| i as u8 % 16).collect();
            let mut data = start.clone();
            SetLastError(0);
            let first = (CryptProtectMemory(data.as_mut_ptr(), size as u32, flags), GetLastError());
            let (hidden, repeats) = (data != start, size >= 32 && data[..16] == data[16..32]);
            SetLastError(0);
            let second = (CryptUnprotectMemory(data.as_mut_ptr(), size as u32, flags), GetLastError());
            line(format!("Speicher {size} {flags}: {} {:x} verändert {hidden} wiederholt {repeats}, zurück {} {:x} {}", first.0, first.1, second.0, second.1, data == start));
            let mut data = start.clone();
            let codes = (SystemFunction040(data.as_mut_ptr(), size as u32, flags), SystemFunction041(data.as_mut_ptr(), size as u32, flags));
            line(format!("  advapi32: {:x} {:x} {}", codes.0, codes.1, data == start));
        }
    }
    let mut data = vec![7u8; 16];
    CryptProtectMemory(data.as_mut_ptr(), 16, 0);
    let code = SystemFunction041(data.as_mut_ptr(), 16, 0);
    line(format!("Beide dieselben: {code:x} {}", data == [7; 16]));
    let mut data = vec![7u8; 16];
    CryptProtectMemory(data.as_mut_ptr(), 16, 0);
    let first = data.clone();
    CryptUnprotectMemory(data.as_mut_ptr(), 16, 2);
    line(format!("Mit anderem Schalter zurück: {}", data == [7; 16]));
    let mut data = vec![7u8; 16];
    CryptProtectMemory(data.as_mut_ptr(), 16, 0);
    line(format!("Jedes Mal gleich: {}", data == first));
    out
}
