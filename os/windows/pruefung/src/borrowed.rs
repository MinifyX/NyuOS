// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Programm wie eine Bibliothek laden. Die Sandbox der Browser sieht so nach, wo in ihrem Hilfsprogramm etwas liegt: Firefox bei
//! `plugin-container.exe`. Es kommt nur in den Speicher, verbunden und gestartet wird es nicht.
//! Auch das läuft unter Windows genauso und muss dort dasselbe ausgeben.
use alloc::{format, string::String, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LoadLibraryExW(name: *const u16, file: u64, flags: u32) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetModuleHandleW(name: *const u16) -> u64;
    fn GetModuleFileNameW(module: u64, name: *mut u16, size: u32) -> u32;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CopyFileW(from: *const u16, to: *const u16, keep_existing: i32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(nt::Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
}

#[bridge::callback]
unsafe extern "system" fn nothing(_: u64) -> u32 {
    0
}
unsafe fn number(base: u64, at: u32) -> u32 {
    ((base + u64::from(at)) as *const u32).read_unaligned()
}
/// Stehen in der Tabelle der ersten Bibliothek schon Adressen, oder noch das, was in der Datei steht?
unsafe fn is_connected(base: u64) -> bool {
    let optional = number(base, 0x3c) + 24;
    let imports = number(base, optional + if size_of::<nt::Word>() == 8 { 120 } else { 104 });
    let word = |at: u32| ((base + u64::from(at)) as *const nt::Word).read_unaligned();
    word(number(base, imports)) != word(number(base, imports + 16))
}

unsafe fn library() -> u64 {
    GetModuleHandleW("ntdll.dll\0".encode_utf16().collect::<Vec<_>>().as_ptr())
}
/// Startet `path` mit `mode` und wartet auf seine Antwort.
unsafe fn ask(path: &str, mode: &str) -> u32 {
    let mut line: Vec<u16> = format!("\"{path}\" {mode}\0").encode_utf16().collect();
    let (mut startup, mut made, mut code) = ([0u64; 13], [0u64; 3], 99);
    startup[0] = 104;
    let done = crate::api::CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &startup, &mut made);
    assert!(done != 0, "{path}: {}", GetLastError());
    assert!(WaitForSingleObject(made[0], 20_000) == 0 && GetExitCodeProcess(made[0], &mut code) != 0, "{path} antwortet nicht");
    CloseHandle(made[1]);
    CloseHandle(made[0]);
    code
}
pub unsafe fn child(rest: &str) -> u32 {
    match rest.split_once(' ') {
        // Gibt weiter, was der Nachbar über die eigene Stelle sagt.
        Some(("frage", path)) => ask(path, &format!("nachbar {:x}", library())),
        _ => (u64::from_str_radix(rest, 16) == Ok(library())).into(),
    }
}
/// Ein anderes Programm aus demselben Ordner findet die `ntdll` dort, wo sie auch beim Starter liegt. Die Sandbox der Browser rechnet
/// damit. Unter Windows liegt sie überall gleich, bei uns nicht: Aus einem fremden Ordner weiß niemand, wo sie beim Starter ist.
/// Liefert, wie viele Millisekunden es gedauert hat.
pub unsafe fn near() -> u64 {
    let since = crate::api::GetTickCount64();
    let (mut own, mut folder) = ([0u16; 300], [0u16; 300]);
    let length = GetModuleFileNameW(0, own.as_mut_ptr(), 300) as usize;
    let end = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let folder = format!("{}nachbarn", String::from_utf16_lossy(&folder[..end]));
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    let [one, other] = ["eins.exe", "zwei.exe"].map(|name| format!("{folder}\\{name}"));
    for path in [&one, &other] {
        assert!(CopyFileW(own[..=length].as_ptr(), wide(path).as_ptr(), 0) != 0, "{path}: {}", GetLastError());
    }
    // Oft genug, denn mit 32 Bit war der Platz nur manchmal schon vergeben.
    for round in 0..20 {
        assert!(ask(&one, &format!("nachbar frage {other}")) == 1, "die ntdll liegt beim Nachbarn woanders, Runde {round}");
    }
    assert!(ask(&one, &format!("nachbar {:x}", library())) == 0, "die ntdll liegt auch bei Fremden gleich");
    for path in [&one, &other] {
        DeleteFileW(wide(path).as_ptr());
    }
    RemoveDirectoryW(wide(&folder).as_ptr());
    (crate::api::GetTickCount64() - since) as u64
}

pub unsafe fn run() -> String {
    let mut seen = String::new();
    let (mut own, mut folder) = ([0u16; 300], [0u16; 300]);
    let length = GetModuleFileNameW(0, own.as_mut_ptr(), 300) as usize;
    let end = GetTempPathW(300, folder.as_mut_ptr()) as usize;
    let path = format!("{}geliehen.exe", String::from_utf16_lossy(&folder[..end]));
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let name = wide(&path);
    seen += &format!("Kopie {}\n", CopyFileW(own[..=length].as_ptr(), name.as_ptr(), 0));
    let main = GetModuleHandleW(core::ptr::null());
    // DONT_RESOLVE_DLL_REFERENCES ändert nichts mehr.
    for flags in [0, 1] {
        SetLastError(7);
        let base = LoadLibraryExW(name.as_ptr(), 0, flags);
        if base == 0 {
            seen += &format!("{flags}: Fehler {}\n", GetLastError());
            continue;
        }
        let mut found = [0u16; 300];
        let length = GetModuleFileNameW(base, found.as_mut_ptr(), 300) as usize;
        seen += &format!("{flags}: geladen {} {} {}\n", base & 0xffff == 0, base != main, String::from_utf16_lossy(&found[..length]).eq_ignore_ascii_case(&path));
        seen += &format!("  gefunden {} {}\n", GetModuleHandleW(wide("geliehen.exe").as_ptr()) == base, GetModuleHandleW(core::ptr::null()) == main);
        seen += &format!("  verbunden {} {}\n", is_connected(base), is_connected(main));
        seen += &format!("  gleicher Einstieg {}\n", number(base, number(base, 0x3c) + 40) == number(main, number(main, 0x3c) + 40));
        SetLastError(7);
        seen += &format!("  Funktion {} {}\n", GetProcAddress(base, c"gibtsnicht".as_ptr().cast()), GetLastError());
        // Von neuen Threads erfährt es nichts.
        let thread = CreateThread(0, 0, nothing, 0, 0, core::ptr::null_mut());
        seen += &format!("  Thread {}\n", WaitForSingleObject(thread, 20_000));
        CloseHandle(thread);
        seen += &format!("  noch einmal {}\n", LoadLibraryExW(name.as_ptr(), 0, flags) == base);
        seen += &format!("  los {} {}", FreeLibrary(base), GetModuleHandleW(name.as_ptr()) == base);
        seen += &format!(" {} {}\n", FreeLibrary(base), GetModuleHandleW(name.as_ptr()));
    }
    seen += &format!("gelöscht {}\n", DeleteFileW(name.as_ptr()));
    seen
}
