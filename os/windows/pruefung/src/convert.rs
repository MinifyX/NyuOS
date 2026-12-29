// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleinigkeiten, die Installationsprogramme brauchen: Werte umrechnen, Zeiten, Texte vergleichen, Sprachen, Datenströme.
//! Läuft genauso auf echtem Windows, `convert.txt` stammt von dort.
use crate::wide;
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(4)]
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    #[link_ordinal(7)]
    fn SysStringLen(text: *const u16) -> u32;
    #[link_ordinal(9)]
    fn VariantClear(variant: *mut crate::system::Variant) -> u32;
    #[link_ordinal(12)]
    fn VariantChangeType(target: *mut u16, source: *const u16, flags: u16, kind: u16) -> u32;
    #[link_ordinal(185)]
    fn VariantTimeToSystemTime(days: f64, time: *mut [u16; 8]) -> i32;
    #[link_ordinal(277)]
    fn VarUI4FromStr(text: *const u16, locale: u32, flags: u32, result: *mut u32) -> u32;
    #[link_ordinal(6)]
    fn SysFreeString(text: *mut u16);
    #[link_ordinal(149)]
    fn SysStringByteLen(text: *const u16) -> u32;
    #[link_ordinal(150)]
    fn SysAllocStringByteLen(text: *const u8, length: u32) -> *mut u16;
    #[link_ordinal(113)]
    fn VarBstrFromCy(money: nt::Full, locale: u32, flags: u32, result: *mut nt::Word) -> u32;
    #[link_ordinal(313)]
    fn VarBstrCat(one: *const u16, two: *const u16, result: *mut nt::Word) -> u32;
    #[link_ordinal(314)]
    fn VarBstrCmp(one: *const u16, two: *const u16, locale: u32, flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "shlwapi", kind = "raw-dylib")]
extern "system" {
    #[link_ordinal(12)]
    fn SHCreateMemStream(data: *const u8, length: u32) -> u64;
    fn StrCmpIW(one: *const u16, two: *const u16) -> i32;
    fn PathAppendA(path: *mut u8, more: *const u8) -> i32;
    fn PathIsDirectoryEmptyW(path: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn ReadClassStm(stream: u64, class: *mut [u8; 16]) -> u32;
    fn WriteClassStm(stream: u64, class: *const [u8; 16]) -> u32;
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptHashCertificate(provider: u64, kind: u32, flags: u32, data: *const u8, length: u32, target: *mut u8, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetThreadPreferredUILanguages(flags: u32, count: *mut u32, names: *mut u16, size: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> u64;
    fn PtInRegion(region: u64, x: i32, y: i32) -> i32;
    fn GetRgnBox(region: u64, rect: *mut [i32; 4]) -> i32;
    fn DeleteObject(object: u64) -> i32;
}

/// VARIANT: Art, ab Byte 8 der Wert
type Value = [u16; 12];
unsafe fn text(text: &str) -> Value {
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut value = [0; 12];
    value[0] = 8;
    value.as_mut_ptr().add(4).cast::<*mut u16>().write_unaligned(SysAllocStringLen(units.as_ptr(), units.len() as u32));
    value
}
unsafe fn number(kind: u16, bits: u64) -> Value {
    let mut value = [0; 12];
    value[0] = kind;
    value.as_mut_ptr().add(4).cast::<u64>().write_unaligned(bits);
    value
}
unsafe fn change(name: &str, mut from: Value, kind: u16, size: usize) -> String {
    let mut to = [0u16; 12];
    let status = VariantChangeType(to.as_mut_ptr(), from.as_ptr(), 0, kind);
    let shown = if status != 0 {
        String::new()
    } else if kind == 8 {
        let text = to.as_ptr().add(4).cast::<*const u16>().read_unaligned();
        String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize))
    } else {
        format!("{:x}", to.as_ptr().add(4).cast::<u64>().read_unaligned() & u64::MAX >> (64 - 8 * size))
    };
    let line = format!("{name} → {kind}: {status:x} Art {} „{shown}“\n", to[0]);
    VariantClear(to.as_mut_ptr().cast());
    VariantClear(from.as_mut_ptr().cast());
    line
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    for (kind, size) in [(2, 2), (3, 4), (8, 8), (11, 2), (16, 1), (17, 1), (18, 2), (19, 4), (20, 8), (21, 8)] {
        for word in ["", "0", " 42 ", "-1", "+7", "300", "70000", "4294967295", "99999999999999999999", "true", "False", "abc", "12x", "-"] {
            out += &change(&format!("„{word}“"), text(word), kind, size);
        }
        for (from, bits) in [(0, 0), (2, 0xffff), (3, 42), (3, 0xffff_ffff), (3, 70000), (11, 0xffff), (11, 0), (17, 200), (19, 0xffff_ffff), (20, 1 << 40), (21, u64::MAX)] {
            out += &change(&format!("Art {from} {bits:x}"), number(from, bits), kind, size);
        }
    }
    for days in [0.0f64, 1.0, -1.0, 1.25, -1.25, 46381.5, 46381.999_999, 2.0 / 86400.0, 0.4 / 86400.0, 0.6 / 86400.0, 60.0, 61.0, 45351.0, -657_434.0, -657_434.5, -657_435.0,
        2_958_465.0, 2_958_465.999, 2_958_466.0] {
        let mut time = [9; 8];
        let status = VariantTimeToSystemTime(days, &mut time);
        out += &format!("Tag {days}: {status} {:?}\n", if status == 0 { [0; 8] } else { time });
    }
    for word in ["", "0", " 7", "7 ", "4294967295", "4294967296", "-1", "x", "+3"] {
        let mut value = 9;
        let status = VarUI4FromStr(wide(word).as_ptr(), 0x407, 0, &mut value);
        out += &format!("Zahl „{word}“: {status:x} {value}\n");
    }
    for (one, two, flags) in [("a", "b", 0), ("b", "a", 0), ("a", "A", 0), ("a", "A", 1), ("", "", 0), ("", "a", 0), ("a", "", 0), ("Äpfel", "Apfel", 0)] {
        let (mut a, mut b) = (text(one), text(two));
        let of = |value: &Value| value.as_ptr().add(4).cast::<*const u16>().read_unaligned();
        out += &format!("„{one}“ gegen „{two}“ {flags}: {}\n", VarBstrCmp(of(&a), of(&b), 0x407, flags));
        VariantClear(a.as_mut_ptr().cast());
        VariantClear(b.as_mut_ptr().cast());
    }
    for (one, two) in [(b"ab".as_slice(), b"cde".as_slice()), (b"", b"x"), (b"", b"")] {
        let [one, two] = [one, two].map(|text| SysAllocStringByteLen(text.as_ptr(), text.len() as u32));
        for (one, two) in [(one.cast_const(), two.cast_const()), (null(), two), (one, null())] {
            let mut both: nt::Word = 1;
            let error = VarBstrCat(one, two, &mut both);
            let text = both as usize as *mut u16;
            let bytes = if text.is_null() { &[] } else { core::slice::from_raw_parts(text.cast::<u8>(), SysStringByteLen(text) as usize + 2) };
            out += &format!("Aneinander: {error:x} {bytes:?}\n");
            SysFreeString(text);
        }
        SysFreeString(one);
        SysFreeString(two);
    }
    out += &format!("Kein Text: {} {}\n", VarBstrCmp(null(), null(), 0x407, 0), StrCmpIW(wide("x").as_ptr(), wide("X").as_ptr()));
    out += &format!("Ohne Groß und klein: {} {}\n", StrCmpIW(wide("abc").as_ptr(), wide("ABD").as_ptr()).signum(), StrCmpIW(wide("b").as_ptr(), wide("A").as_ptr()).signum());
    for (path, more) in [("C:\\Ordner", "Datei.txt"), ("C:\\Ordner\\", "\\Datei.txt"), ("C:\\Ordner\\tief", "..\\Datei.txt"), ("", "Datei.txt")] {
        let mut buffer = [0u8; 260];
        buffer[..path.len()].copy_from_slice(path.as_bytes());
        let done = PathAppendA(buffer.as_mut_ptr(), format!("{more}\0").as_ptr());
        let end = buffer.iter().position(|&c| c == 0).unwrap_or(0);
        out += &format!("„{path}“ und „{more}“: {} {}\n", done != 0, String::from_utf8_lossy(&buffer[..end]));
    }
    out += &format!("Leerer Ordner: {} {} {}\n", PathIsDirectoryEmptyW(wide("C:\\").as_ptr()), PathIsDirectoryEmptyW(wide("C:\\Windows\\").as_ptr()), PathIsDirectoryEmptyW(wide("C:\\gibt es nicht").as_ptr()));
    // Eine Klasse durch einen Strom schicken. Neu geschrieben wird ab der Stelle, an der er gerade steht.
    let class: [u8; 16] = core::array::from_fn(|i| i as u8 + 1);
    let mut back = [0; 16];
    let stream = SHCreateMemStream(class.as_ptr(), 16);
    let status = ReadClassStm(stream, &mut back);
    out += &format!("Klasse lesen: {status:x} {}\n", back == class);
    out += &format!("Am Ende: {:x}, schreiben {:x}\n", ReadClassStm(stream, &mut back), WriteClassStm(stream, &class));
    for kind in [0, 0x8003, 0x8004, 0x800c, 0x800d, 0x800e, 0x1234] {
        let (mut sum, mut size, mut short) = ([0u8; 64], 64, 3);
        let done = CryptHashCertificate(0, kind, 0, b"abc".as_ptr(), 3, sum.as_mut_ptr(), &mut size);
        let error = if done == 0 { GetLastError() } else { 0 };
        out += &format!("Summe {kind:x}: {done} {error:x}");
        if done != 0 {
            let small = CryptHashCertificate(0, kind, 0, b"abc".as_ptr(), 3, sum.as_mut_ptr().add(60), &mut short);
            out += &format!(" {size} {:02x?} zu klein {small} {short}", &sum[..4]);
        }
        out += "\n";
    }
    // Welche Sprachen der Benutzer noch mag, ist überall anders. Diese Fragen hängen nur von der ersten ab.
    for flags in [0x10, 0x14, 0x18, 0x40, 0x48, 0x78, 0xc, 0x80] {
        let (mut count, mut size, mut names) = (99, 0, [0u16; 200]);
        let first = GetThreadPreferredUILanguages(flags, &mut count, null_mut(), &mut size);
        let mut room = 200;
        let done = GetThreadPreferredUILanguages(flags, &mut count, names.as_mut_ptr(), &mut room);
        let error = if done == 0 { GetLastError() } else { 0 };
        out += &format!("Sprachen {flags:x}: {first} {size}, {done} {error} {count} {room} „{}“\n", String::from_utf16_lossy(&names[..room.min(200) as usize]).replace('\0', "|"));
    }
    for money in [0i64, 1, -5, 12345, 15000, -10000, 12345678, i64::MAX, i64::MIN] {
        let mut result = 0;
        let status = VarBstrFromCy(money as nt::Full, 0x407, 0, &mut result);
        let text = result as usize as *mut u16;
        out += &format!("Geld {money}: {status} „{}“\n", String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize)));
        SysFreeString(text);
    }
    for (width, height) in [(20, 20), (11, 6), (1, 1), (60, 60), (0, 0), (200, 10)] {
        let region = CreateRoundRectRgn(2, 3, 52, 43, width, height);
        let mut bounds = [0; 4];
        GetRgnBox(region, &mut bounds);
        // Ganz außen kann es um ein paar Punkte anders sein, ab der zweiten Zeile um höchstens einen.
        let row = |y| (2..52).find(|&x| PtInRegion(region, x, y) != 0).unwrap_or(-1);
        out += &format!("Rund {width}×{height}: {bounds:?} Mitte {} Ecke {} unten {}\n", row(22), PtInRegion(region, 2, 3), row(42));
        DeleteObject(region);
    }
    out
}
