// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen aus Vorlagen zusammensetzen. Läuft genauso auf echtem Windows, `messages.txt` stammt von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FormatMessageW(flags: u32, source: *const u8, code: u32, language: u32, buffer: *mut u16, size: u32, arguments: *const u8) -> u32;
    fn FormatMessageA(flags: u32, source: *const u8, code: u32, language: u32, buffer: *mut u8, size: u32, arguments: *const u8) -> u32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn LocalFree(memory: *mut u8) -> *mut u8;
    fn GetProcessShutdownParameters(level: *mut u32, flags: *mut u32) -> i32;
    fn SetProcessShutdownParameters(level: u32, flags: u32) -> i32;
    fn GetModuleHandleW(name: *const u16) -> u64;
}
const IGNORE: u32 = 0x200;
const STRING: u32 = 0x400;
const MODULE: u32 = 0x800;
const SYSTEM: u32 = 0x1000;
const ARRAY: u32 = 0x2000;

unsafe fn wide_of(template: &str, flags: u32, arguments: &[Word]) -> String {
    let mut buffer = [0x2au16; 600];
    SetLastError(0);
    let place = arguments.as_ptr();
    // Als `va_list` kommt ein Zeiger auf den Zeiger.
    let list = if flags & ARRAY != 0 { place.cast::<u8>() } else { (&raw const place).cast() };
    let count = FormatMessageW(flags | STRING, crate::wide(template).as_ptr().cast(), 0, 0, buffer.as_mut_ptr(), 600, list);
    let error = GetLastError();
    format!("{count} {error} {:?}", String::from_utf16_lossy(&buffer[..count as usize]))
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let (one, two, thin) = (crate::wide("eins"), crate::wide("zwei"), b"schmal\0");
    let texts = [one.as_ptr() as Word, two.as_ptr() as Word, thin.as_ptr() as Word];
    for template in ["", "ohne", "%1", "%1 und %2", "%2 %1", "%1!s!", "%1!8s!|", "%1!-8s!|", "%1!.2s!|", "%3!S!", "%3!hs!", "%1!ls!", "%1!ws!", "%%", "100%% %1", "a%0b", "a%nb", "a%rb",
        "a%tb", "a% b", "a%.b", "a%!b", "a%\\b", "a%xb", "%", "a%", "%1!", "%1!s", "%1!!", "%0", "a\nb", "a\r\nb", "a\rb", "a\n\nb", "a\n", "a\r\n", "ä€%1😀", "%1%2", "%1x!s!", "a%bb", "%1 !s!"] {
        out += &format!("{template:?}: {}\n", wide_of(template, ARRAY, &texts));
        out += &format!("  ohne Einsetzen {}\n", wide_of(template, IGNORE, &[]));
    }
    let numbers = [255 as Word, 42, 7, 3, 65];
    for template in ["%1!d!", "%1!u! %2!x! %3!X!", "%1!08x!", "%1!#x!", "%1!5d!|", "%1!-5d!|", "%5!c!", "%1!i!", "%1!o!", "%1!*d!|", "%4!*d!|", "%1!*d! %2!d!", "%1!lu!", "%1!hd!",
        "%1!p!", "%1!I64x!", "%1!+d!", "%1!Iu!", "%1!hu!"] {
        // Die Breite eines Zeigers ist bei 32 Bit eine andere, und 64 Bit nehmen dort zwei Plätze.
        if size_of::<Word>() == 8 || !template.contains('p') && !template.contains("I64") {
            out += &format!("{template:?}: {} / {}\n", wide_of(template, ARRAY, &numbers), wide_of(template, 0, &numbers));
        }
    }
    let many: Vec<Word> = (1..=99).collect();
    for template in ["%10!d! %11!d! %99!d!", "%01!d!", "%1!d!0", "%12!d!3"] {
        out += &format!("{template:?}: {}\n", wide_of(template, ARRAY, &many));
    }
    // Umbrechen
    let long = "eins zwei drei\nvier fünf%nsechs sieben   acht\r\nneun\n\nzehn einganzlangeswortohnepause elf ";
    for width in [1, 5, 8, 10, 14, 15, 20, 40, 254, 255] {
        out += &format!("Breite {width}: {}\n", wide_of(long, IGNORE | width, &[]));
        out += &format!("  eingesetzt {}\n", wide_of("Das ist %1 und das hier ist %2 dazu.\nEnde%n", ARRAY | width, &texts));
        out += &format!("  Zeichen {}\n", wide_of("a%tb% c%.d", ARRAY | width, &texts));
    }
    let endless: String = (0..80).map(|i| format!("Wort{i} ")).collect();
    let (spaced, broken) = (crate::wide("mit leeren Stellen"), crate::wide("zwei\r\nZeilen\n"));
    let more = [spaced.as_ptr() as Word, broken.as_ptr() as Word];
    for width in [0, 12, 253, 254, 255] {
        out += &format!("Breite {width}: {}\n", wide_of(&endless, IGNORE | width, &[]));
        for template in ["a\r\n", "a\r\n\r\n", "a  ", "a%n%n", "a%bbcdef ghijklmn", "a%rbcdef ghijklmn", "%1 und mehr", "Text, dann %1", "Text, dann %2 weiter", "Gleich zwölf %%%%%% ja",
            "zusammen%!geschrieben%!lang"] {
            out += &format!("  {template:?} {}\n", wide_of(template, ARRAY | width, &more));
        }
    }
    // Ohne Liste, zu klein, geliehen
    let mut buffer = [0x2au16; 12];
    let template = crate::wide("Hallo %1.");
    for (name, flags, size) in [("ohne Liste", STRING, 12), ("ohne Feld", STRING | ARRAY, 12), ("Größe 0", STRING | IGNORE, 0), ("zu klein", STRING | IGNORE, 9), ("passt genau", STRING | IGNORE, 10),
        ("ohne Quelle", 0, 12), ("beide Quellen", STRING | SYSTEM | IGNORE, 12)] {
        SetLastError(0);
        buffer.fill(0x2a);
        let count = FormatMessageW(flags, template.as_ptr().cast(), 0, 0, buffer.as_mut_ptr(), size, null());
        out += &format!("{name}: {count} {} {:?}\n", GetLastError(), String::from_utf16_lossy(&buffer[..count as usize]));
    }
    let mut place: *mut u16 = null_mut();
    for size in [0, 200] {
        SetLastError(0);
        let count = FormatMessageW(0x100 | STRING | ARRAY, crate::wide("%1-%2").as_ptr().cast(), 0, 0, (&raw mut place).cast(), size, texts.as_ptr().cast());
        out += &format!("geliehen {size}: {count} {} {:?}\n", GetLastError(), String::from_utf16_lossy(core::slice::from_raw_parts(place, count as usize)));
        LocalFree(place.cast());
    }
    SetLastError(0);
    let count = FormatMessageW(0x100 | STRING, crate::wide("").as_ptr().cast(), 0, 0, (&raw mut place).cast(), 0, null());
    out += &format!("geliehen, leer: {count} {} {}\n", GetLastError(), place.is_null());
    // Mit einfachen Zeichen
    for (template, flags) in [("%3 da\0", ARRAY), ("%1!S! da\0", ARRAY), ("%1!ws!\0", ARRAY), ("%3!hs!\0", ARRAY), ("%3!10s!|\0", ARRAY), ("a%nb%0c\0", ARRAY), ("%1\0", IGNORE)] {
        let mut thin = [0u8; 40];
        SetLastError(0);
        let count = FormatMessageA(flags | STRING, template.as_ptr(), 0, 0, thin.as_mut_ptr(), 40, texts.as_ptr().cast());
        out += &format!("A {template:?}: {count} {} {:?}\n", GetLastError(), String::from_utf8_lossy(&thin[..count as usize]));
    }
    // Was es nicht gibt
    let own = GetModuleHandleW(null());
    for (name, flags, code) in [("Programm ohne Meldungen", MODULE | IGNORE, 5), ("Meldung fehlt", SYSTEM | IGNORE, 0x2fff_ffff), ("erst Programm, dann System", MODULE | SYSTEM | IGNORE, 5)] {
        SetLastError(0);
        let mut buffer = [0u16; 300];
        let count = FormatMessageW(flags, own as *const u8, code, 0, buffer.as_mut_ptr(), 300, null());
        out += &format!("{name}: {} {}\n", count != 0, GetLastError());
    }
    // Reihenfolge beim Herunterfahren
    let (mut level, mut kind) = (0, 0);
    for (wanted, flags) in [(0x100, 1), (0x3ff, 2), (0xffff, 0), (0x280, 0)] {
        GetProcessShutdownParameters(&mut level, &mut kind);
        SetLastError(0);
        let good = SetProcessShutdownParameters(wanted, flags);
        out += &format!("Reihenfolge {level:x} {kind}, dann {wanted:x} {flags}: {good} {}\n", GetLastError());
    }
    out
}
