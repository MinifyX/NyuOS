// SPDX-License-Identifier: GPL-2.0-or-later
//! Skripte für die Eingabezeile. Was sie schreiben sollen, hat das echte Windows geschrieben.
use crate::api::CreateProcessW;
use crate::{copying::store, say, wide};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const [nt::Word; 3], size: u32) -> i32;
    fn SetHandleInformation(handle: u64, mask: u32, flags: u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn system(command: *const u8) -> i32;
    fn _popen(command: *const u8, mode: *const u8) -> *mut u8;
    fn _pclose(stream: *mut u8) -> i32;
    fn fgets(target: *mut u8, size: i32, stream: *mut u8) -> *mut u8;
    fn fputs(text: *const u8, stream: *mut u8) -> i32;
}

macro_rules! scripts {
    ($($name:literal $code:literal)*) => {
        &[$(($name, include_bytes!(concat!("befehle/", $name, ".bat")), include_bytes!(concat!("befehle/", $name, ".txt")), $code)),*]
    };
}
const SCRIPTS: &[(&str, &[u8], &[u8], i32)] = scripts! {
    "args" 3 "echo1" 0 "ende" 0 "exit" 4 "falsch2" 255 "for" 0 "gross" 0 "lokal" 0 "pfeife" 0 "rechnen" 0 "sprung" 7 "struktur" 0 "variablen" 0 "verbinden" 0 "wenn" 0 "zusatz" 0 "werkzeuge" 3 "umfehler" 0 "luecken" 0 "register" 5 "einlesen" 0
};

/// Startet eine Befehlszeile in diesem Ordner und liefert, was sie schreibt, und ihre Endzahl.
pub unsafe fn output(line: &str, folder: &str, input: &[u8]) -> (Vec<u8>, i32) {
    let security = [size_of::<[nt::Word; 3]>() as nt::Word, 0, 1];
    let ([mut in_read, mut in_write], [mut out_read, mut out_write]) = ([0; 2], [0; 2]);
    assert!(CreatePipe(&mut in_read, &mut in_write, &security, 0) != 0 && CreatePipe(&mut out_read, &mut out_write, &security, 0) != 0);
    assert!(SetHandleInformation(in_write, 1, 0) != 0 && SetHandleInformation(out_read, 1, 0) != 0);
    let (mut startup, mut result, mut line) = ([0u64; 13], [0u64; 3], wide(line));
    (startup[0], startup[7]) = (104, 0x100 << 32);
    (startup[10], startup[11], startup[12]) = (in_read, out_write, crate::api::GetStdHandle(-12i32 as u32));
    assert!(CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 1, 0, 0, wide(folder).as_ptr(), &startup, &mut result) != 0);
    let mut count = 0;
    WriteFile(in_write, input.as_ptr(), input.len() as u32, &mut count, 0);
    [in_read, in_write, out_write, result[1]].into_iter().for_each(|handle| _ = CloseHandle(handle));
    let (mut all, mut piece) = (Vec::new(), vec![0u8; 4096]);
    while ReadFile(out_read, piece.as_mut_ptr(), 4096, &mut count, 0) != 0 && count > 0 {
        all.extend_from_slice(&piece[..count as usize]);
    }
    let mut code = 0;
    assert!(WaitForSingleObject(result[0], 10_000) == 0 && GetExitCodeProcess(result[0], &mut code) != 0);
    CloseHandle(out_read);
    CloseHandle(result[0]);
    (all, code as i32)
}

pub fn run(name: &str) {
    unsafe {
        if name == "erbe" {
            assert!(crate::api::GetConsoleMode(crate::api::GetStdHandle(-12i32 as u32), &mut 0) != 0);
            let text = b"geerbt\r\n";
            assert!(WriteFile(crate::api::GetStdHandle(-11i32 as u32), text.as_ptr(), text.len() as u32, &mut 0, 0) != 0);
            return;
        }
        let mut buffer = [0u16; 300];
        let used = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
        let folder = format!("{}befehle-{name}", String::from_utf16_lossy(&buffer[..used]));
        CreateDirectoryW(wide(&folder).as_ptr(), 0);
        if name == "crt" {
            return library();
        }
        let (_, script, wanted, code) = SCRIPTS.iter().find(|script| script.0 == name).expect("Skript fehlt");
        for (name, value) in [("x", "wert"), ("lang", "Eins Zwei Drei")] {
            SetEnvironmentVariableW(wide(name).as_ptr(), wide(value).as_ptr());
        }
        store(&format!("{folder}\\{name}.bat"), script);
        let (text, found) = output(&format!("cmd /d /c {name}.bat"), &folder, b"antwort\r\nzweite\r\n");
        let (text, wanted) = (String::from_utf8_lossy(&text).replace(&folder[2..], "<HIER>"), String::from_utf8_lossy(wanted));
        for (at, (line, wanted)) in text.split('\n').zip(wanted.split('\n')).enumerate() {
            assert!(line == wanted, "{name}, Zeile {}: {line:?} statt {wanted:?}", at + 1);
        }
        assert!(text.len() == wanted.len() && found == *code, "{name}: {} statt {} Zeichen, Ende {found} statt {code}", text.len(), wanted.len());
        // Ein Skript lässt sich auch direkt starten.
        if name == "sprung" {
            assert!(output(&format!("{folder}\\sprung.bat x"), &folder, b"") == (text.into_bytes(), 7));
        }
        say!("Skript {name}: OK");
    }
}

/// `system` und `_popen` der C-Bibliothek
unsafe fn library() {
    let text = |text: &'static core::ffi::CStr| text.as_ptr().cast::<u8>();
    assert!(system(null()) != 0);
    assert!(system(text(c"exit 5")) == 5 && system(text(c"cd . && exit /b 0")) == 0);
    let stream = _popen(text(c"echo eins& echo zwei& exit 3"), text(c"r"));
    assert!(!stream.is_null());
    let mut line = [0u8; 32];
    for wanted in [&b"eins\n\0"[..], b"zwei\n\0"] {
        assert!(!fgets(line.as_mut_ptr(), 32, stream).is_null() && line.starts_with(wanted));
    }
    assert!(fgets(line.as_mut_ptr(), 32, stream).is_null() && _pclose(stream) == 3);
    let stream = _popen(text(c"find \"b\" >nul"), text(c"w"));
    assert!(!stream.is_null() && fputs(text(c"abc\n"), stream) >= 0 && _pclose(stream) == 0);
    assert!(_popen(text(c"echo x"), text(c"q")).is_null());
    // Die Konsole vererbt sich, auch wenn der Aufrufer die Handles selbst nennt.
    let (text, code) = output("C:\\Programme\\pruefung.exe befehle-erbe", "C:\\", b"");
    assert!(code == 0 && text == b"geerbt\r\n", "{code} {}", String::from_utf8_lossy(&text));
    // Ein eigener Befehl. Er holt seine Bibliothek erst beim Benutzen, mit `/n` wie an der Konsole.
    let (text, code) = output("cmd /d /n /c rechte C:\\Windows", "C:\\", b"");
    assert!(code == 0 && text.starts_with(b"Besitzer: "), "{code} {}", String::from_utf8_lossy(&text));
    crate::variables::run();
    // Installationen tragen so ohne Fenster ein. Ist etwas falsch, sagt das nur die Endzahl.
    let mut buffer = [0u16; 300];
    let used = GetTempPathW(300, buffer.as_mut_ptr()) as usize;
    let file = format!("{}nyu eintrag.reg", String::from_utf16_lossy(&buffer[..used]));
    for (value, wanted) in [("dword:5", 0), ("dword:zz", 1)] {
        store(&file, format!("REGEDIT4\r\n[HKEY_CURRENT_USER\\Software\\NyuStill]\r\n\"a\"={value}\r\n").as_bytes());
        let (_, code) = output(&format!("regedit /s \"{file}\""), "C:\\", b"");
        assert!(code == wanted, "{value}: {code}");
    }
    let (text, code) = output(r"reg query HKCU\Software\NyuStill /v a", "C:\\", b"");
    assert!(code == 0 && String::from_utf8_lossy(&text).contains("0x5"));
    assert!(output(r"reg delete HKCU\Software\NyuStill /f", "C:\\", b"").1 == 0);
    say!("system und _popen: OK");
}
