// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Name des PCs: fragen, zu wenig Platz, ändern ohne Rechte. Läuft genauso auf echtem Windows, `named.txt` ist von dort. Wie der PC dort
//! heißt, kommt in keiner Zeile vor, und ändern kann das Modul ihn nicht: Mit Administratorrechten versucht es das gar nicht erst.
use crate::{say, wide};
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetComputerNameW(buffer: *mut u16, size: *mut u32) -> i32;
    fn GetComputerNameA(buffer: *mut u8, size: *mut u32) -> i32;
    fn GetComputerNameExW(kind: u32, buffer: *mut u16, size: *mut u32) -> i32;
    fn GetComputerNameExA(kind: u32, buffer: *mut u8, size: *mut u32) -> i32;
    fn SetComputerNameW(name: *const u16) -> i32;
    fn SetComputerNameA(name: *const u8) -> i32;
    fn SetComputerNameExW(kind: u32, name: *const u16) -> i32;
    fn SetComputerNameExA(kind: u32, name: *const u8) -> i32;
    fn DnsHostnameToComputerNameW(name: *const u16, buffer: *mut u16, size: *mut u32) -> i32;
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn IsUserAnAdmin() -> i32;
}

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn system(command: *const u8) -> i32;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn gethostname(buffer: *mut u8, size: i32) -> i32;
    fn GetHostNameW(buffer: *mut u16, size: i32) -> i32;
}

unsafe fn host_name() -> String {
    let (mut bytes, mut units) = ([1u8; 64], [1u16; 64]);
    assert!(gethostname(bytes.as_mut_ptr(), 64) == 0 && GetHostNameW(units.as_mut_ptr(), 64) == 0);
    let length = bytes.iter().position(|&byte| byte == 0).unwrap();
    assert!(text(&units).as_bytes() == &bytes[..length]);
    // Ohne Platz für die 0 am Ende geht es nicht.
    assert!(gethostname(bytes.as_mut_ptr(), length as i32) == -1 && GetHostNameW(units.as_mut_ptr(), length as i32) == -1);
    assert!(gethostname(bytes.as_mut_ptr(), length as i32 + 1) == 0);
    text(&units)
}
fn text(buffer: &[u16]) -> String {
    String::from_utf16_lossy(buffer.split(|&unit| unit == 0).next().unwrap_or(&[]))
}
/// Ergebnis und Fehler
unsafe fn tell(done: i32) -> String {
    let error = GetLastError();
    if done != 0 { format!("{done}") } else { format!("0 Fehler {error}") }
}
pub unsafe fn name(kind: u32) -> String {
    let (mut buffer, mut size) = ([0; 300], 300);
    assert!(GetComputerNameExW(kind, buffer.as_mut_ptr(), &mut size) != 0);
    text(&buffer)
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut say = |line: String| out += &format!("{line}\n");
    // Größen im Verhältnis zur Länge des Namens
    let ask = |room: i32, length: usize, call: &dyn Fn(*mut u32) -> i32| {
        SetLastError(0);
        let mut size = (length as i32 + room) as u32;
        let done = tell(call(&mut size));
        format!("{done} Länge{:+}", size as i32 - length as i32)
    };
    let (mut units, mut bytes) = ([0u16; 300], [0u8; 300]);
    let (units, bytes) = (units.as_mut_ptr(), bytes.as_mut_ptr());
    let short = name(0);
    for room in [-1, 0, 1, 2] {
        say(format!("W {room:+}: {}", ask(room, short.len(), &|size| GetComputerNameW(units, size))));
        say(format!("A {room:+}: {}", ask(room, short.len(), &|size| GetComputerNameA(bytes, size))));
    }
    for kind in 0..10 {
        let length = if kind < 8 { name(kind).len() } else { 5 };
        for room in [0, 1, 2] {
            say(format!("ExW {kind} {room:+}: {}", ask(room, length, &|size| GetComputerNameExW(kind, units, size))));
            say(format!("ExA {kind} {room:+}: {}", ask(room, length, &|size| GetComputerNameExA(kind, bytes, size))));
        }
        say(format!("ExW {kind} ohne Platz: {}", ask(-(length as i32), length, &|size| GetComputerNameExW(kind, null_mut(), size))));
    }
    // Der kurze Name ist der lange in Großbuchstaben, und so steht er auch in der Umgebung.
    let mut variable = [0; 300];
    GetEnvironmentVariableW(wide("COMPUTERNAME").as_ptr(), variable.as_mut_ptr(), 300);
    let from_long: String = name(1).to_uppercase().chars().take(15).collect();
    say(format!("gleich: {} {} {} {}", short == from_long, text(&variable) == short, name(4) == short, name(5) == name(1)));

    for long in ["wohnzimmer", "Workstation-Buero", "ein.punkt", "a b", "", "123", "-x-"] {
        let (mut buffer, mut size) = ([0; 64], 64);
        SetLastError(0);
        let done = tell(DnsHostnameToComputerNameW(wide(long).as_ptr(), buffer.as_mut_ptr(), &mut size));
        say(format!("kurz {long:?}: {done} {:?} {size}", text(&buffer)));
    }
    let mut size = 3;
    SetLastError(0);
    let done = tell(DnsHostnameToComputerNameW(wide("wohnzimmer").as_ptr(), vec![0; 64].as_mut_ptr(), &mut size));
    say(format!("kurz ohne Platz: {done} {size}"));

    if IsUserAnAdmin() == 0 {
        let long: String = core::iter::repeat_n('x', 64).collect();
        let names: Vec<&str> = vec!["", "a b", "a.b", "a/b", "a\\b", "a:b", "a*b", " ", "123", "-a", "a-", "a_b", "Büro", "sechzehn-zeichen", &long];
        for name in names {
            // Umlaute hängen bei der alten Schreibweise von der Sprache ab.
            let narrow: Vec<u8> = name.replace('ü', "u").bytes().chain([0]).collect();
            let shown = if name.len() > 20 { "zu lang" } else { name };
            for kind in [0, 4, 5, 6, 7, 8] {
                SetLastError(0);
                say(format!("setzen {kind} {shown:?}: {}", tell(SetComputerNameExW(kind, wide(name).as_ptr()))));
            }
            SetLastError(0);
            say(format!("setzen A 5 {shown:?}: {}", tell(SetComputerNameExA(5, narrow.as_ptr()))));
            SetLastError(0);
            say(format!("setzen W {shown:?}: {}", tell(SetComputerNameW(wide(name).as_ptr()))));
            SetLastError(0);
            say(format!("setzen A {shown:?}: {}", tell(SetComputerNameA(narrow.as_ptr()))));
        }
    }
    out
}

/// Nur unter NyuOS: Ohne Rechte ändert den Namen niemand, auch nicht über die Registry.
pub unsafe fn stranger() {
    assert_eq!((name(0).as_str(), name(1).as_str()), ("NYUOS", "nyuos"));
    assert!(SetComputerNameExW(5, wide("Fremd").as_ptr()) == 0 && GetLastError() == 5);
    assert!(SetComputerNameW(wide("Fremd").as_ptr()) == 0 && GetLastError() == 5);
    assert_eq!(system(c"reg add HKLM\\SYSTEM\\CurrentControlSet\\Services\\Tcpip\\Parameters /v \"NV Hostname\" /d Fremd /f >nul 2>nul".as_ptr().cast()), 1);
    assert_eq!(name(1), "nyuos");
}
/// Nur unter NyuOS, als Administrator: Der neue Name gilt sofort und überall.
pub unsafe fn change() {
    for bad in ["", "a b", "a.b", "-a", "a-", "123", "Büro", "a\\b", "ein-viel-zu-langer-name-mit-mehr-als-dreiundsechzig-zeichen-geht-nicht"] {
        assert!(SetComputerNameExW(5, wide(bad).as_ptr()) == 0 && GetLastError() == 87, "{bad}");
    }
    // Eine Domäne gibt es nicht, und den leeren Namen dafür darf man noch einmal setzen.
    assert!(SetComputerNameExW(6, wide("").as_ptr()) != 0 && SetComputerNameExW(6, wide("a.test").as_ptr()) == 0 && GetLastError() == 50);
    for (long, short) in [("Workstation-Buero", "WORKSTATION-BUE"), ("nyuos", "NYUOS")] {
        assert!(SetComputerNameExW(5, wide(long).as_ptr()) != 0);
        assert!(SetComputerNameExW(5, wide(long).as_ptr()) != 0, "noch einmal derselbe");
        for (kind, wanted) in [(0, short), (1, long), (2, ""), (3, long), (4, short), (5, long), (6, ""), (7, long)] {
            assert_eq!(name(kind), wanted);
        }
        let (mut buffer, mut size) = ([0; 16], 16);
        assert!(GetComputerNameW(buffer.as_mut_ptr(), &mut size) != 0 && text(&buffer) == short && size as usize == short.len());
        assert_eq!(host_name(), long);
        assert_eq!(crate::adapters::host(), long);
        // Ein neues Programm findet ihn in seiner Umgebung, die eigene bleibt wie bei Windows, wie sie beim Start war.
        for line in [format!("hostname | findstr /b /e {long} >nul"), format!("whoami | findstr /i /b {short}\\ >nul"),
            format!(r#"reg query HKLM\SYSTEM\CurrentControlSet\Control\ComputerName\ComputerName /v ComputerName | findstr {short} >nul"#),
            format!(r#"reg query HKLM\SYSTEM\CurrentControlSet\Control\ComputerName\ActiveComputerName /v ComputerName | findstr {short} >nul"#),
            format!(r#"reg query HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters /v "NV Hostname" | findstr {long} >nul"#),
            format!(r#"reg query HKLM\SYSTEM\CurrentControlSet\Services\Tcpip\Parameters /v Hostname | findstr {long} >nul"#)] {
            let line: Vec<u8> = line.bytes().chain([0]).collect();
            assert_eq!(system(line.as_ptr()), 0, "{}", String::from_utf8_lossy(&line));
        }
    }
    say!("PC-Name: OK");
}
