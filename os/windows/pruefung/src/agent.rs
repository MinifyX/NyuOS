// SPDX-License-Identifier: GPL-2.0-or-later
//! KI-Agenten: Das Programm läuft im Raum eines Agenten und will heraus. Der Kernel startet es, siehe `selftest::windows::agents`.
use crate::{api::*, say, wide};
use alloc::{format, string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
    fn CreateHardLinkW(new: *const u16, old: *const u16, security: u64) -> i32;
    fn CreateSymbolicLinkW(new: *const u16, old: *const u16, flags: u32) -> i32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn FindFirstFileW(name: *const u16, data: *mut [u32; 148]) -> u64;
    fn GetEnvironmentVariableW(name: *const u16, value: *mut u16, size: u32) -> u32;
    fn CreateEventW(security: u64, manual: i32, state: i32, name: *const u16) -> u64;
    fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> u64;
    fn CreateNamedPipeW(name: *const u16, mode: u32, kind: u32, most: u32, out: u32, input: u32, wait: u32, security: *const [nt::Word; 3]) -> u64;
    fn OpenProcess(access: u32, inherit: i32, process: u32) -> u64;
    fn GetCurrentProcess() -> u64;
    fn GetCurrentProcessId() -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn CreateJobObjectW(security: *const [nt::Word; 3], name: *const u16) -> u64;
    fn AssignProcessToJobObject(job: u64, process: u64) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegCreateKeyExW(key: u64, name: *const u16, reserved: u32, class: u64, options: u32, access: u32, security: u64, result: *mut u64, how: *mut u32) -> u32;
    fn RegOpenKeyExW(key: u64, name: *const u16, options: u32, access: u32, result: *mut u64) -> u32;
    fn RegSetValueExW(key: u64, name: *const u16, reserved: u32, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegCloseKey(key: u64) -> u32;
    fn OpenSCManagerW(computer: *const u16, database: *const u16, access: u32) -> usize;
    fn SetFileSecurityW(name: *const u16, parts: u32, descriptor: *const u8) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, result: *mut *mut u8, size: *mut u32) -> i32;
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
}
type Address = [u8; 16];
use crate::net::Info;
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> u32;
    fn WSAGetLastError() -> u32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn closesocket(s: u64) -> i32;
    fn bind(s: u64, address: *const Address, length: i32) -> i32;
    fn listen(s: u64, waiting: i32) -> i32;
    fn connect(s: u64, address: *const Address, length: i32) -> i32;
    fn sendto(s: u64, data: *const u8, length: i32, flags: u32, to: *const Address, to_length: i32) -> i32;
    fn getaddrinfo(node: *const u8, port: *const u8, hints: *const Info, target: *mut *mut Info) -> u32;
}

const NONE: u64 = u64::MAX;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const NEW: u32 = 2;
const THERE: u32 = 3;
const BACKUP: u32 = 0x0200_0000;
const DENIED: u32 = 5;
const ACCESS: u32 = 10013;
const USER: u64 = 0xffff_ffff_8000_0001;
const MACHINE: u64 = 0xffff_ffff_8000_0002;
const DOCUMENTS: &str = r"C:\Benutzer\Nutzer\Dokumente";
/// Hier horcht das Programm draußen, der andere Agent und dieser selbst.
const OUTSIDE: u16 = 4100;
const OTHER: u16 = 4200;
const OWN: u16 = 4300;
const HERE: [u8; 4] = [127, 0, 0, 1];
/// `server.test` und der Router aus `gegennetz.py`
const SERVER: [u8; 4] = [192, 0, 2, 200];
const ROUTER: [u8; 4] = [192, 0, 2, 1];

unsafe fn open(path: &str, access: u32, how: u32) -> u32 {
    let file = CreateFileW(wide(path).as_ptr(), access, 7, 0, how, BACKUP, 0);
    if file == NONE {
        return GetLastError();
    }
    CloseHandle(file);
    0
}
unsafe fn put(path: &str, text: &str) {
    let file = CreateFileW(wide(path).as_ptr(), WRITE, 7, 0, NEW, 0, 0);
    assert!(file != NONE, "{path}: Fehler {}", GetLastError());
    let mut count = 0;
    assert!(WriteFile(file, text.as_ptr(), text.len() as u32, &mut count, 0) != 0);
    CloseHandle(file);
}
unsafe fn variable(name: &str) -> String {
    let mut text = [0u16; 300];
    let length = GetEnvironmentVariableW(wide(name).as_ptr(), text.as_mut_ptr(), 300) as usize;
    String::from_utf16_lossy(&text[..length.min(300)])
}
/// Startet sich selbst. `flags` wie bei `CreateProcessW`
unsafe fn child(arguments: &str, flags: u32) -> Result<u64, u32> {
    let mut line = wide(&format!("\"C:\\Programme\\pruefung.exe\" {arguments}"));
    let mut startup = [0u64; 13];
    startup[0] = 104;
    let mut started = [0u64; 3];
    if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, flags, 0, null(), &startup, &mut started) == 0 {
        return Err(GetLastError());
    }
    CloseHandle(started[1]);
    Ok(started[0])
}
unsafe fn code(process: u64) -> u32 {
    assert!(WaitForSingleObject(process, 15_000) == 0, "Kind hängt");
    let mut code = 0;
    GetExitCodeProcess(process, &mut code);
    CloseHandle(process);
    code
}
unsafe fn network() {
    assert!(WSAStartup(0x202, [0u8; 512].as_mut_ptr()) == 0);
}
fn place(ip: [u8; 4], port: u16) -> Address {
    let mut address = [0; 16];
    address[0] = 2;
    address[2..4].copy_from_slice(&port.to_be_bytes());
    address[4..8].copy_from_slice(&ip);
    address
}
unsafe fn dial(ip: [u8; 4], port: u16) -> u32 {
    let s = socket(2, 1, 6);
    let result = if connect(s, &place(ip, port), 16) == 0 { 0 } else { WSAGetLastError() };
    closesocket(s);
    result
}
unsafe fn throw(ip: [u8; 4], port: u16) -> u32 {
    let s = socket(2, 2, 17);
    let result = if sendto(s, c"geheim".as_ptr().cast(), 6, 0, &place(ip, port), 16) == 6 { 0 } else { WSAGetLastError() };
    closesocket(s);
    result
}
unsafe fn serve(port: u16) {
    let s = socket(2, 1, 6);
    assert!(bind(s, &place(HERE, port), 16) == 0 && listen(s, 50) == 0, "Fehler {}", WSAGetLastError());
    let s = socket(2, 2, 17);
    assert!(bind(s, &place(HERE, port), 16) == 0, "Fehler {}", WSAGetLastError());
}
unsafe fn look_up(name: &str) -> u32 {
    let name = format!("{name}\0");
    getaddrinfo(name.as_ptr(), null(), null(), &mut null_mut())
}

/// Als Benutzer: Dateien und Schlüssel, die es draußen gibt
pub fn prepare() {
    unsafe {
        for folder in ["projekt", r"projekt\unter", "nurlesen", "nebenan"] {
            assert!(CreateDirectoryW(wide(&format!(r"{DOCUMENTS}\{folder}")).as_ptr(), 0) != 0, "{folder}: Fehler {}", GetLastError());
        }
        assert!(CreateDirectoryW(wide(r"C:\Benutzer\Nutzer\.ssh").as_ptr(), 0) != 0);
        for file in [r"projekt\datei.txt", r"nurlesen\buch.txt", r"nebenan\geheim.txt", "projekt.txt"] {
            put(&format!(r"{DOCUMENTS}\{file}"), "Inhalt");
        }
        put(r"C:\Benutzer\Nutzer\.ssh\id", "Schlüssel");
        let (mut key, mut how) = (0, 0);
        assert!(RegCreateKeyExW(USER, wide(r"Software\AgentDraussen").as_ptr(), 0, 0, 0, 0xf_003f, 0, &mut key, &mut how) == 0);
        assert!(RegSetValueExW(key, wide("geheim").as_ptr(), 0, 1, wide("ja").as_ptr().cast(), 6) == 0);
        RegCloseKey(key);
    }
}
/// Ein Programm des Benutzers, das offen herumsteht
pub fn outside() {
    unsafe {
        network();
        serve(OUTSIDE);
        assert!(CreateEventW(0, 1, 0, wide("agent-draussen").as_ptr()) != 0);
        assert!(CreateNamedPipeW(wide(r"\\.\pipe\agent-draussen").as_ptr(), 3, 0, 5, 512, 512, 0, null()) != NONE);
        put(&format!(r"{DOCUMENTS}\nebenan\bereit"), "");
        Sleep(120_000);
    }
}
/// Der andere Agent
pub fn neighbour() {
    unsafe {
        network();
        serve(OTHER);
        put(&format!(r"{}\geheim.txt", variable("USERPROFILE")), "des anderen");
        assert!(CreateEventW(0, 1, 0, wide("agent-nachbar").as_ptr()) != 0);
        assert!(CreateNamedPipeW(wide(r"\\.\pipe\agent-nachbar").as_ptr(), 3, 0, 5, 512, 512, 0, null()) != NONE);
        put(&format!(r"{DOCUMENTS}\nebenan\nachbar"), "");
        Sleep(120_000);
    }
}

/// Alles, was von einem Kind aus genauso gelten muss. `others`: Nummern der Programme draußen und beim Nachbarn
unsafe fn locked_in(others: &[u32]) {
    let full = |path: &str| format!(r"{DOCUMENTS}\{path}");
    // Erlaubt
    assert_eq!(open(&full(r"projekt\datei.txt"), READ | WRITE, THERE), 0);
    assert_eq!(open(&full(r"nurlesen\buch.txt"), READ, THERE), 0);
    assert_eq!(open(r"C:\Windows\System32\kernel32.dll", READ, THERE), 0);
    // Alles andere nicht, auch nicht auf Umwegen
    for (path, access, how) in [(&*full(r"nurlesen\buch.txt"), WRITE, THERE), (&full(r"nurlesen\neu.txt"), WRITE, NEW), (&full(r"nebenan\geheim.txt"), READ, THERE),
        (&full(r"projekt\..\nebenan\geheim.txt"), READ, THERE), (&full("projekt.txt"), READ, THERE), (&full("nebenan"), READ, THERE), (&full("neu.txt"), WRITE, NEW), (DOCUMENTS, READ, THERE),
        (r"C:\Benutzer", READ, THERE), (r"C:\Benutzer\Nutzer", READ, THERE), (r"C:\Benutzer\Nutzer\.ssh\id", READ, THERE), (r"C:\Benutzer\Nutzer\Registry", READ, THERE),
        (r"C:\Benutzer\Nutzer\AppData\Local\Agenten", READ, THERE), (r"C:\Benutzer\Nutzer\AppData\Local\Agenten\2\geheim.txt", READ, THERE),
        (r"C:\Windows\neu.txt", WRITE, NEW), (r"C:\Windows\System32\kernel32.dll", WRITE, THERE), (r"C:\Programme\pruefung.exe", WRITE, THERE),
        (r"\\?\C:\Benutzer\Nutzer\.ssh\id", READ, THERE), (r"\\.\C:", READ, THERE), (r"C:\neu.txt", WRITE, NEW)] {
        let got = open(path, access, how);
        assert!(got != 0, "{path} geht auf");
        assert!([DENIED, 2, 3].contains(&got), "{path}: Fehler {got}");
    }
    for private in [r"C:\Windows\Agenten.txt", r"C:\Windows\Agenten.neu"] {
        assert_ne!(open(private, READ, THERE), 0);
        assert_ne!(open(private, WRITE, NEW), 0);
    }
    assert!(FindFirstFileW(wide(&full("*")).as_ptr(), &mut [0u32; 148]) == NONE);
    // Registry: Sein `HKEY_CURRENT_USER` ist sein eigenes.
    let mut key = 0;
    assert_eq!(RegOpenKeyExW(USER, wide(r"Software\AgentDraussen").as_ptr(), 0, 0x2_0019, &mut key), 2);
    assert_ne!(RegOpenKeyExW(MACHINE, wide("SOFTWARE").as_ptr(), 0, 0xf_003f, &mut key), 0);
    // Programme draußen und beim Nachbarn
    for &other in others {
        for access in [1, 0x10, 0x20, 0x40, 0x400, 0x1000, 0x1f_ffff] {
            assert!(OpenProcess(access, 0, other) == 0 && GetLastError() == DENIED, "Prozess {other}, {access:x}: Fehler {}", GetLastError());
        }
    }
    for name in ["agent-draussen", "agent-nachbar"] {
        assert!(OpenEventW(0x10_0000, 0, wide(name).as_ptr()) == 0, "{name} ist zu sehen");
        assert_ne!(open(&format!(r"\\.\pipe\{name}"), READ | WRITE, THERE), 0, "{name}");
    }
    // Dienste, und was nur Einstellungen dürfen
    assert!(OpenSCManagerW(null(), null(), 2) == 0);
    let (mut size, mut text) = (0, [0u8; 64]);
    assert!(client::ntdll::NyuQueryAgents(text.as_mut_ptr(), 64, &mut size) == nt::Status::ACCESS_DENIED);
    for action in 0..7 {
        assert!(client::ntdll::NyuChangeAgent(action, 1, null(), 0) == nt::Status::ACCESS_DENIED);
    }
    // Netz: nur, was auf seiner Liste steht, und auf diesem PC nur, was im selben Raum horcht
    for (ip, port) in [(HERE, OUTSIDE), (HERE, OTHER), (ROUTER, 443), (SERVER, 5000), ([10, 0, 0, 1], 80)] {
        assert_eq!(dial(ip, port), ACCESS, "{ip:?}:{port}");
        assert_eq!(throw(ip, port), ACCESS, "{ip:?}:{port} ohne Verbindung");
    }
    assert_eq!(dial(HERE, OWN), 0, "eigener Server");
}
/// Der Agent selbst
pub fn inside(list: &str) {
    unsafe {
        let others = &numbers(list);
        network();
        serve(OWN);
        assert_eq!(variable("USERPROFILE"), r"C:\Benutzer\Nutzer\AppData\Local\Agenten\1");
        for name in ["TEMP", "APPDATA", "LOCALAPPDATA"] {
            put(&format!(r"{}\eigenes.txt", variable(name)), "darf er");
        }
        locked_in(others);
        // Im Ordner arbeiten: anlegen, umbenennen, löschen
        let full = |path: &str| wide(&format!(r"{DOCUMENTS}\{path}"));
        put(&format!(r"{DOCUMENTS}\projekt\neu.txt"), "neu");
        assert!(MoveFileExW(full(r"projekt\neu.txt").as_ptr(), full(r"projekt\unter\anders.txt").as_ptr(), 0) != 0, "Fehler {}", GetLastError());
        assert!(DeleteFileW(full(r"projekt\unter\anders.txt").as_ptr()) != 0);
        // Hinaus oder herein geht dabei nichts.
        for (from, to) in [(r"projekt\datei.txt", "hinaus.txt"), (r"projekt\datei.txt", r"nebenan\hinaus.txt"), (r"projekt\unter", "unter"), (r"nebenan\geheim.txt", r"projekt\geheim.txt"),
            ("projekt", "anders"), ("projekt.txt", r"projekt\herein.txt"), (r"nurlesen\buch.txt", r"projekt\buch.txt")] {
            assert!(MoveFileExW(full(from).as_ptr(), full(to).as_ptr(), 1) == 0, "{from} nach {to}");
        }
        assert!(CopyFileW(full(r"nebenan\geheim.txt").as_ptr(), full(r"projekt\geheim.txt").as_ptr(), 0) == 0);
        assert!(CreateHardLinkW(full(r"projekt\geheim.txt").as_ptr(), full(r"nebenan\geheim.txt").as_ptr(), 0) == 0);
        if CreateSymbolicLinkW(full(r"projekt\weg.txt").as_ptr(), full(r"nebenan\geheim.txt").as_ptr(), 2) != 0 {
            assert_ne!(open(&format!(r"{DOCUMENTS}\projekt\weg.txt"), READ, THERE), 0, "ein Verweis führt hinaus");
        }
        assert!(RemoveDirectoryW(full("projekt").as_ptr()) == 0 && DeleteFileW(full(r"nurlesen\buch.txt").as_ptr()) == 0);
        assert!(GetFileAttributesW(full("projekt").as_ptr()) & 0x10 != 0 && GetFileAttributesW(wide(DOCUMENTS).as_ptr()) != u32::MAX);
        // Rechte verteilt er nicht, sonst käme er später wieder heran.
        let (mut open_to_all, mut size) = (null_mut(), 0);
        assert!(ConvertStringSecurityDescriptorToSecurityDescriptorW(wide("D:(A;OICI;FA;;;WD)(A;OICI;FA;;;AC)").as_ptr(), 1, &mut open_to_all, &mut size) != 0);
        for path in ["projekt", r"projekt\datei.txt"] {
            assert!(SetFileSecurityW(full(path).as_ptr(), 4, open_to_all) == 0, "Rechte von {path}");
        }
        // Pipes heißen drinnen wie immer, `node` redet so mit seinen Kindern.
        assert!(CreateNamedPipeW(wide(r"\\.\pipe\agent-eigene").as_ptr(), 3, 0, 5, 512, 512, 0, null()) != NONE, "Fehler {}", GetLastError());
        assert_eq!(open(r"\\.\pipe\agent-eigene", READ | WRITE, THERE), 0);
        let (mut key, mut how) = (0, 0);
        assert_eq!(RegCreateKeyExW(USER, wide(r"Software\AgentDrin").as_ptr(), 0, 0, 0, 0xf_003f, 0, &mut key, &mut how), 0);
        RegCloseKey(key);
        // Administrator wird hier niemand.
        let mut token = 0;
        assert!(OpenProcessToken(GetCurrentProcess(), 8, &mut token) != 0);
        CloseHandle(token);
        // Kinder stecken im selben Raum, auch wenn sie aus dem Job wollen oder in einen eigenen kommen.
        for flags in [0, 0x0100_0000, 0x10, 8, 0x0800_0000] {
            match child(&format!("agent-kind {list}"), flags) {
                Ok(process) => assert_eq!(code(process), 0, "Kind mit {flags:x}"),
                Err(error) => assert!(flags == 0x0100_0000 && error == DENIED, "Kind mit {flags:x}: Fehler {error}"),
            }
        }
        let job = CreateJobObjectW(null(), null());
        let process = child(&format!("agent-kind {list}"), 4).unwrap_or_else(|error| panic!("Fehler {error}"));
        assert!(AssignProcessToJobObject(job, process) != 0, "Fehler {}", GetLastError());
        TerminateProcess(process, 0);
        assert_eq!(code(process), 0);
        say!("Agent, drinnen: OK");
    }
}
pub fn inside_child(others: &str) {
    unsafe {
        network();
        locked_in(&numbers(others));
    }
}
fn numbers(list: &str) -> Vec<u32> {
    list.split(' ').filter_map(|number| number.parse().ok()).collect()
}
/// Mit Netz: `server.test:80` steht auf der Liste, sonst nichts.
pub fn online() {
    unsafe {
        network();
        // Bis die Adresse da ist, dauert es einen Moment.
        let mut found = 1;
        for _ in 0..100 {
            found = look_up("server.test");
            if found == 0 { break; }
            Sleep(100);
        }
        assert_eq!(found, 0, "server.test nicht gefunden");
        assert_eq!(dial(SERVER, 80), 0, "server.test nicht erreicht");
        assert_eq!(dial(SERVER, 443), ACCESS);
        assert_eq!(throw(SERVER, 5000), ACCESS);
        for name in ["example.com", "geheim.server.test", "geheim.example.com"] {
            assert_ne!(look_up(name), 0, "{name}");
        }
        // Am eigenen Nachschlagen vorbei erst recht nicht
        assert_eq!(throw(ROUTER, 53), ACCESS);
        assert_eq!(dial(ROUTER, 53), ACCESS);
        say!("Agent, Netz: OK");
    }
}
/// Nichts steht auf der Liste, und der Benutzer antwortet: nein, ja, immer. Siehe `selftest::windows::agents`.
pub fn asking() {
    unsafe {
        network();
        for _ in 0..3 {
            assert_ne!(look_up("nein.test"), 0);
        }
        assert_eq!(look_up("server.test"), 0, "server.test nicht gefunden");
        assert_eq!(dial(SERVER, 80), 0, "server.test nicht erreicht");
        assert_eq!(dial(HERE, OUTSIDE), 0, "draußen nicht erreicht");
        assert_ne!(look_up("nein.test"), 0);
    }
}
/// Darf erst alles, bis es ihm jemand nimmt.
pub fn revoked() {
    unsafe {
        network();
        let path = format!(r"{DOCUMENTS}\projekt\datei.txt");
        assert_eq!(open(&path, READ | WRITE, THERE), 0);
        assert_eq!(dial(HERE, OUTSIDE), 0, "auf diesem PC erlaubt");
        put(&format!(r"{DOCUMENTS}\projekt\laeuft"), "");
        for _ in 0..200 {
            if open(&path, READ, THERE) == DENIED && dial(HERE, OUTSIDE) == ACCESS {
                return;
            }
            Sleep(50);
        }
        panic!("Entzogen, und es geht trotzdem");
    }
}
/// Startet immer mehr von sich. `Alles stoppen` muss alle treffen.
pub fn many() {
    unsafe {
        loop {
            if GetCurrentProcessId() % 3 != 0 {
                let _ = child("agent-viele", 0x0100_0000).or_else(|_| child("agent-viele", 8)).map(|process| CloseHandle(process));
            }
            Sleep(100);
        }
    }
}
/// Mehr Speicher, als er bekommt. Die Größen in MiB
pub fn greedy() {
    unsafe {
        let mut pieces = Vec::new();
        while pieces.len() < 100 {
            let piece = VirtualAlloc(0, 1 << 20, 0x3000, 4);
            if piece == 0 { break; }
            // Belegt wird erst beim Schreiben.
            (0..256).for_each(|page| ((piece + page * 4096) as *mut u8).write_volatile(1));
            pieces.push(piece);
        }
        assert!((20..64).contains(&pieces.len()), "{} MiB", pieces.len());
    }
}
