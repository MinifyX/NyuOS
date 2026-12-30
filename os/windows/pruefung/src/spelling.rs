// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie der Pfad einer geladenen Bibliothek geschrieben ist. Spotify vergleicht ihn genau mit dem Ordner des Programms.
//! Läuft genauso auf echtem Windows, `spelling.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn K32GetModuleBaseNameW(process: u64, module: u64, name: *mut u16, size: u32) -> u32;
    fn GetTempPathW(size: u32, path: *mut u16) -> u32;
    fn GetSystemDirectoryW(path: *mut u16, size: u32) -> u32;
    fn CreateDirectoryW(path: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(path: *const u16) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
    fn DeleteFileW(path: *const u16) -> i32;
    fn SetDllDirectoryW(path: *const u16) -> i32;
    fn SetCurrentDirectoryW(path: *const u16) -> i32;
    fn GetLastError() -> u32;
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn told(ask: impl FnOnce(*mut u16) -> u32) -> String {
    let mut buffer = [0; 600];
    let length = ask(buffer.as_mut_ptr()) as usize;
    String::from_utf16_lossy(&buffer[..length])
}
/// Pfad ab dem Ordner des Tests. Der davor hängt vom Rechner ab, dort zählt nur, ob er wie verlangt geschrieben ist.
unsafe fn path(module: u64, place: &str) -> String {
    let whole = told(|buffer| GetModuleFileNameW(module, buffer, 600));
    let at = whole.to_lowercase().find("nyuschreibweise").unwrap_or(whole.rfind('\\').map_or(0, |at| at + 1));
    let start = if whole.starts_with(place) { "wie verlangt" } else if whole.to_lowercase().starts_with(&place.to_lowercase()) { "anders" } else { "woanders" };
    format!("{} ({start}) {}", &whole[at..], told(|buffer| K32GetModuleBaseNameW(u64::MAX, module, buffer, 600)))
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let place = told(|buffer| GetTempPathW(600, buffer));
    let system = told(|buffer| GetSystemDirectoryW(buffer, 600));
    let folder = format!("{place}NyuSchreibweise");
    let file = format!("{folder}\\Probe.Dll");
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    assert!(CopyFileW(wide(&format!("{system}\\taskschd.dll")).as_ptr(), wide(&file).as_ptr(), 0) != 0, "{}", GetLastError());
    let upper = place.to_uppercase();
    let mut test = |what: &str, name: &str, flags: u32, place: &str| {
        let module = LoadLibraryExW(wide(name).as_ptr(), 0, flags);
        if module == 0 {
            out += &format!("{what}: Fehler {}\n", GetLastError());
            return;
        }
        out += &format!("{what}: {}\n", path(module, place));
        let again = LoadLibraryExW(wide(&file).as_ptr(), 0, 0);
        out += &format!("  danach richtig: {} {}\n", again == module, path(again, place));
        for name in ["PROBE.dll", "probe", &file, &file.to_uppercase()] {
            out += &format!(" {}", GetModuleHandleW(wide(name).as_ptr()) == module);
        }
        out += "\n";
        FreeLibrary(again);
        FreeLibrary(module);
        out += &format!("  weg: {}\n", GetModuleHandleW(wide("probe.dll").as_ptr()) == 0);
    };
    test("wie die Datei", &file, 0, &place);
    test("groß", &file.to_uppercase(), 0, &upper);
    test("klein", &file.to_lowercase(), 0, &place.to_lowercase());
    test("gemischt", &format!("{place}nYUsCHREIBWEISE\\pRoBe.dLL"), 0, &place);
    test("ohne Endung", &format!("{folder}\\pRoBe"), 0, &place);
    test("mit 8", &file.to_uppercase(), 8, &upper);
    test("im Ordner der Bibliothek", &file.to_uppercase(), 0x1100, &upper);
    test("Schrägstriche", &file.replace('\\', "/"), 0, &place);
    test("Umweg", &format!("{place}Nirgends\\..\\NYUSchreibweise\\.\\Probe.dll"), 0, &place);
    test("lang", &format!(r"\\?\{file}"), 0, &place);
    SetCurrentDirectoryW(wide(&upper).as_ptr());
    test("vom Arbeitsordner aus", "NyuSCHREIBweise\\PrObE.dll", 0, &upper);
    SetCurrentDirectoryW(wide(&system).as_ptr());
    SetDllDirectoryW(wide(&format!("{upper}nyuSCHREIBWEISE")).as_ptr());
    test("nur der Name", "PRobe.DLL", 0, &upper);
    test("nur der Name ohne Endung", "PRobe", 0, &upper);
    SetDllDirectoryW(core::ptr::null());
    test("ohne Ordner", "Probe.dll", 0, &upper);
    let module = LoadLibraryExW(wide("TaSkScHd").as_ptr(), 0, 0);
    out += &format!("aus dem System: {}\n", told(|buffer| K32GetModuleBaseNameW(u64::MAX, module, buffer, 600)));
    FreeLibrary(module);
    DeleteFileW(wide(&file).as_ptr());
    out += &format!("aufgeräumt: {}\n", RemoveDirectoryW(wide(&folder).as_ptr()));
    out
}
