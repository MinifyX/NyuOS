// SPDX-License-Identifier: GPL-2.0-or-later
//! Pfade mit bekannter Pufferlänge verbinden und kürzen. Läuft genauso auf echtem Windows, die Zeilen sind dort dieselben.
use crate::wide;
use alloc::{format, string::String};

#[bridge::import]
#[link(name = "api-ms-win-core-path-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn PathCchAppend(path: *mut u16, room: usize, more: *const u16) -> u32;
    fn PathCchCanonicalize(to: *mut u16, room: usize, from: *const u16) -> u32;
    fn PathCchCombine(to: *mut u16, room: usize, start: *const u16, more: *const u16) -> u32;
    fn PathCchRemoveFileSpec(path: *mut u16, room: usize) -> u32;
}

unsafe fn after(start: &str, room: usize, act: impl FnOnce(*mut u16, usize) -> u32) -> String {
    let mut path = [0x23u16; 400];
    let start = wide(start);
    path[..start.len()].copy_from_slice(&start);
    let status = act(path.as_mut_ptr(), room);
    let end = path.iter().position(|&c| c == 0).unwrap_or(path.len());
    format!("{status:x} „{}“", String::from_utf16_lossy(&path[..end]))
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    for start in ["", "a", r"C:", r"C:\", r"C:\a", r"C:\a\", r"\a", r"\\r\f", r"\\r\f\", r"\\?\C:\a", r"\\?\UNC\r\f\a"] {
        for more in ["", "b", r"b\", r"\b", r"\\r\f\b", r"D:\b", "D:b", "..", r"..\..\b", ".", r".\b", r"\\?\D:\b", r"\\b", "b. .", "C:"] {
            out += &format!("{start}|{more}: {}\n", after(start, 300, |path, room| PathCchAppend(path, room, wide(more).as_ptr())));
        }
    }
    for room in [0, 1, 4, 5, 6, 7, 8, 260, 0x7fff, 0x8000, 0x8001, 1 << 20] {
        out += &format!(r"C:\a + bc in {room}: {}", after(r"C:\a", room, |path, room| PathCchAppend(path, room, wide("bc").as_ptr())));
        out += "\n";
    }
    out += &format!("ohne Zusatz {}\n", after("a", 300, |path, room| PathCchAppend(path, room, core::ptr::null())));
    for start in ["", "a", r"C:", r"C:\a", r"\a", r"\\r\f\a", r"\\?\C:\a", r"\\?\UNC\r\f\a"] {
        for more in ["", "b", r"\b", r"\", r"\\b", "D:b", r"/b"] {
            out += &format!("{start} und {more}: {}\n", after("#", 300, |to, room| PathCchCombine(to, room, wide(start).as_ptr(), wide(more).as_ptr())));
        }
    }
    let null = core::ptr::null();
    out += &format!("nur vorn {}, nur hinten {}, nichts {}\n", after("#", 300, |to, room| PathCchCombine(to, room, wide("a").as_ptr(), null)),
        after("#", 300, |to, room| PathCchCombine(to, room, null, wide("a").as_ptr())), after("#", 300, |to, room| PathCchCombine(to, room, null, null)));
    // Mehr als 260 Zeichen gibt es nur mit einem Schalter, den diese Fassung nicht hat.
    for more in [250, 254, 255, 256, 257, 258] {
        let long = "x".repeat(more);
        let text = after(r"C:\", 400, |path, room| PathCchAppend(path, room, wide(&long).as_ptr()));
        out += &format!("lang {more}: {} Zeichen, {}\n", text.chars().count(), text.chars().take(16).collect::<String>());
    }
    for path in ["", ".", "..", "...", r"\", r"\\", r"\..", r"\\..", r"\\r\..", r"\\r\f\..\..\..\b", r"C:", r"C:a\..", r"C:a\b\..", r"C:\a\\b", r"C:\\a", r"a\\b", r"\\r\\f", r"C:\a\...", r"C:\a...",
        r"C:\a.\b", r"C:\a*.", r"C:\a*..", r"C:\a\b\..\", r"C:\a\.\", r"C:\a\.b", r"C:\a\..b", r"C:\a\b..\c", r"a\..\b", r"a\b\..\..\..\c", r"a/../b", r"C:\a \b ", r"\\?\a\..\b", r"\\?\C:",
        r"\\.\C:\..\a", r"\\?\UNC\r\f\..\a", r"\\?\UNC", r"\\?\Volume{12345678-1234-1234-1234-123456789012}\..\a", r"1:\a\..", r"C:\a\..\\b", r"C:\..\\a"] {
        out += &format!("glatt {path}: {}\n", after("#", 300, |to, room| PathCchCanonicalize(to, room, wide(path).as_ptr())));
    }
    for path in ["", "a", r"a\", r"a\b", r"a\b\", r"a\\b", r"\", r"\a", r"\a\b", "C:", r"C:\", r"C:\a", r"C:\a\", r"C:\a\b", r"C:\a\b\", "C:a", r"C:\a\\b", r"C:\\a", r"\\", r"\\r", r"\\r\f",
        r"\\r\f\", r"\\r\f\a", r"\\r\f\a\b", r"\\?\C:\", r"\\?\C:\a", r"\\?\C:\a\b", r"\\?\UNC\r\f", r"\\?\UNC\r\f\a", r"\\?\a\b", "a/b", r"\\.\C:\a", r"\\?\Volume{12345678-1234-1234-1234-123456789012}\a"] {
        out += &format!("ohne Datei {path}: {}\n", after(path, 300, |path, room| PathCchRemoveFileSpec(path, room)));
    }
    for room in [0, 1, 6, 7, 0x8000, 0x8001] {
        out += &format!("ohne Datei in {room}: {}\n", after(r"C:\a\b", room, |path, room| PathCchRemoveFileSpec(path, room)));
    }
    out
}
