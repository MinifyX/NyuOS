// SPDX-License-Identifier: GPL-2.0-or-later
//! Bibliotheken aus einem Unterordner, den das Manifest nennt (`packages` in run.py). Reihenfolge und Fehler sind auf echtem Windows gemessen.
use crate::wide;
use alloc::string::String;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetModuleFileNameW(module: u64, buffer: *mut u16, size: u32) -> u32;
    fn GetLastError() -> u32;
}

pub unsafe fn run() {
    // Neben dem Programm liegt eine Datei gleichen Namens, die keine Bibliothek ist.
    // Die anderen beiden Pakete sind je eine Bibliothek mit eigenem Manifest darin.
    for (name, wanted) in [("beipack.dll", r"C:\Programme\NyuPaket\beipack.dll"), ("BEIPACK", r"C:\Programme\NyuPaket\beipack.dll"),
        ("nyuallein.dll", r"C:\Programme\NyuAllein.dll"), ("nyutief.dll", r"C:\Programme\NyuTief\NyuTief.dll")] {
        let module = LoadLibraryExW(wide(name).as_ptr(), 0, 0);
        assert!(module != 0, "{name}: Fehler {}", GetLastError());
        let mut path = [0u16; 260];
        let length = GetModuleFileNameW(module, path.as_mut_ptr(), 260) as usize;
        let path = String::from_utf16_lossy(&path[..length]);
        assert!(path.eq_ignore_ascii_case(wanted), "{path}");
        FreeLibrary(module);
    }
    // Im Paket steht sie, dort fehlt sie. Die neben dem Programm zählt dann nicht.
    assert!(LoadLibraryExW(wide("weg.dll").as_ptr(), 0, 0) == 0 && GetLastError() == 126);
}
