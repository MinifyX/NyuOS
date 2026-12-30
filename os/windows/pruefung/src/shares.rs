// SPDX-License-Identifier: GPL-2.0-or-later
//! Laufwerke im Netz, gegen den Dateiserver aus `gegensmb.py`. Nur in NyuOS, das Kennwort ist erfunden.
use crate::{api::{order_at, Overlapped, EVENT}, copying::{exists, store}, say, wide};
use alloc::{format, string::String, vec, vec::Vec};
use client::Found;
use core::ptr::{null, null_mut};
use nt::{net::SocketAddress, share::*, Status};

#[repr(C)]
struct Resource {
    scope: u32,
    kind: u32,
    shown: u32,
    usage: u32,
    local: *const u16,
    remote: *const u16,
    about: *const u16,
    provider: *const u16,
}
#[bridge::import]
#[link(name = "mpr", kind = "raw-dylib")]
extern "system" {
    fn WNetAddConnection2W(resource: *const Resource, password: *const u16, user: *const u16, flags: u32) -> u32;
    fn WNetCancelConnection2W(name: *const u16, flags: u32, force: i32) -> u32;
    fn WNetGetConnectionW(local: *const u16, remote: *mut u16, size: *mut u32) -> u32;
    fn WNetGetUserW(name: *const u16, user: *mut u16, size: *mut u32) -> u32;
    fn WNetGetUniversalNameW(path: *const u16, level: u32, buffer: *mut u8, size: *mut u32) -> u32;
    fn WNetRestoreConnectionW(window: u64, local: *const u16) -> u32;
    fn WNetOpenEnumW(scope: u32, kind: u32, usage: u32, below: *const Resource, handle: *mut u64) -> u32;
    fn WNetEnumResourceW(handle: u64, count: *mut u32, buffer: *mut u8, size: *mut u32) -> u32;
    fn WNetCloseEnum(handle: u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumePathNameW(name: *const u16, buffer: *mut u16, size: u32) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, size: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16, room: u32) -> i32;
    fn GetDiskFreeSpaceExW(root: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn GetFullPathNameW(name: *const u16, size: u32, buffer: *mut u16, last: *mut *mut u16) -> u32;
    fn GetFinalPathNameByHandleW(file: u64, buffer: *mut u16, size: u32, flags: u32) -> u32;
    fn SetCurrentDirectoryW(name: *const u16) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn GetOverlappedResult(file: u64, overlapped: *const Overlapped, count: *mut u32, wait: i32) -> i32;
    fn SetFilePointer(file: u64, low: i32, high: *mut i32, from: u32) -> u32;
    fn SetEndOfFile(file: u64) -> i32;
    fn LockFile(file: u64, low: u32, high: u32, length: u32, length_high: u32) -> i32;
    fn UnlockFile(file: u64, low: u32, high: u32, length: u32, length_high: u32) -> i32;
    fn FindFirstFileW(name: *const u16, data: *mut [u32; 148]) -> u64;
    fn FindNextFileW(search: u64, data: *mut Found) -> i32;
    fn FindClose(search: u64) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn CloseHandle(handle: u64) -> i32;
    fn GetTickCount64() -> nt::Full;
    fn Sleep(time: u32);
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegGetValueW(key: u64, below: *const u16, name: *const u16, flags: u32, kind: *mut u32, data: *mut u8, size: *mut u32) -> u32;
}
#[bridge::import]
#[link(name = "ws2_32", kind = "raw-dylib")]
extern "system" {
    fn WSAStartup(version: u16, data: *mut u8) -> u32;
    fn socket(family: i32, kind: i32, protocol: i32) -> u64;
    fn setsockopt(socket: u64, level: i32, name: i32, value: *const u32, length: i32) -> i32;
    fn sendto(socket: u64, bytes: *const u8, length: i32, flags: u32, to: *const [u8; 16], to_length: i32) -> i32;
    fn recv(socket: u64, bytes: *mut u8, length: i32, flags: u32) -> i32;
    fn closesocket(socket: u64) -> i32;
}
const USER: &str = "Nutzer";
const PASSWORD: &str = "Käsekuchen 7";
const SHARE: &str = r"\\nas.test\Daten";
const NO_HANDLE: u64 = u64::MAX;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;

/// Stellt den Dateiserver um und sagt, wie oft sich dort schon jemand angemeldet hat.
unsafe fn order(what: &str) -> u32 {
    WSAStartup(0x202, [0u8; 512].as_mut_ptr());
    let line = socket(2, 2, 17);
    let patience = 2000u32;
    setsockopt(line, 0xffff, 0x1006, &patience, 4); // SO_RCVTIMEO
    let to = [2, 0, 0x13, 0x88, 192, 0, 2, 200, 0, 0, 0, 0, 0, 0, 0, 0u8]; // Port 5000
    let (text, mut back) = (format!("smb {what}"), [0u8; 32]);
    for _ in 0..5 {
        sendto(line, text.as_ptr(), text.len() as i32, 0, &to, 16);
        let count = recv(line, back.as_mut_ptr(), 32, 0);
        if count > 0 {
            closesocket(line);
            return core::str::from_utf8(&back[..count as usize]).unwrap().parse().unwrap();
        }
    }
    panic!("Der Dateiserver nimmt „{what}“ nicht an");
}
unsafe fn connect(letter: Option<&str>, share: &str, user: &str, password: &str, flags: u32) -> u32 {
    let (letter, share) = (letter.map(wide), wide(share));
    let resource = Resource { scope: 0, kind: 1, shown: 0, usage: 0, local: letter.as_ref().map_or(null(), |letter| letter.as_ptr()), remote: share.as_ptr(), about: null(), provider: null() };
    WNetAddConnection2W(&resource, wide(password).as_ptr(), wide(user).as_ptr(), flags)
}
/// Der ganze Inhalt. Hier muss jede Datei da sein.
unsafe fn load(path: &str) -> Vec<u8> {
    crate::copying::load(path).unwrap_or_else(|| panic!("{path}: Fehler {}", GetLastError()))
}
fn cut(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len())])
}
/// Öffnen, das scheitern muss
unsafe fn trouble(path: &str) -> u32 {
    let file = CreateFileW(wide(path).as_ptr(), READ, 7, 0, 3, 0, 0);
    assert!(file == NO_HANDLE, "{path} ging auf");
    GetLastError()
}
unsafe fn open(path: &str, access: u32, share: u32, disposition: u32, flags: u32) -> u64 {
    let file = CreateFileW(wide(path).as_ptr(), access, share, 0, disposition, flags, 0);
    assert!(file != NO_HANDLE, "{path}: Fehler {}", GetLastError());
    file
}
fn good(done: i32, what: &str) {
    assert!(done != 0, "{what}: Fehler {}", unsafe { GetLastError() });
}
unsafe fn names(pattern: &str) -> Vec<String> {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(wide(pattern).as_ptr(), (&raw mut found).cast());
    assert!(search != NO_HANDLE, "{pattern}: Fehler {}", GetLastError());
    let mut all = Vec::new();
    loop {
        all.push(String::from_utf16_lossy(found.name()));
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    assert!(GetLastError() == 18);
    FindClose(search);
    all.retain(|name| name != "." && name != "..");
    all
}
unsafe fn resources(scope: u32, below: &str) -> Vec<(String, String)> {
    let below = wide(below);
    let resource = Resource { scope: 2, kind: 0, shown: 0, usage: 2, local: null(), remote: below.as_ptr(), about: null(), provider: null() };
    let mut handle = 0;
    assert_eq!(WNetOpenEnumW(scope, 1, 0, if below.len() > 1 { &resource } else { null() }, &mut handle), 0);
    let mut all = Vec::new();
    loop {
        // Einzeln, so zeigt sich auch, dass er sich die Stelle merkt.
        let (mut count, mut buffer, mut size) = (1, vec![0u64; 128], 1024);
        match WNetEnumResourceW(handle, &mut count, buffer.as_mut_ptr().cast(), &mut size) {
            0 => {}
            259 => break,
            error => panic!("WNetEnumResource: {error}"),
        }
        assert_eq!(count, 1);
        let one = &*buffer.as_ptr().cast::<Resource>();
        let text = |place: *const u16| if place.is_null() { String::new() } else { String::from_utf16_lossy(base::text::slice(place)) };
        all.push((text(one.local), text(one.remote)));
    }
    assert_eq!((WNetCloseEnum(handle), WNetCloseEnum(0)), (0, 6));
    all
}

pub unsafe fn run() {
    // Ein Pfad allein meldet niemanden an und schickt nichts hinaus.
    for path in [r"\\nas.test\Daten\Liesmich.txt", r"\\192.0.2.200\Daten\Liesmich.txt", r"\\?\UNC\nas.test\Daten\Liesmich.txt"] {
        assert_eq!(trouble(path), 53, "{path}");
    }
    assert_eq!(order("zahl"), 0);
    broken_calls();
    let mut buffer = [0u16; 300];
    let mut size = 300;
    assert_eq!(connect(Some("Z:"), r"\\gibtesnicht.test\Daten", USER, PASSWORD, 0), 53);
    assert_eq!(connect(Some("Z:"), SHARE, USER, "falsch", 0), 1326);
    assert_eq!(connect(Some("Z:"), SHARE, "Fremd", PASSWORD, 0), 1326);
    assert_eq!(connect(Some("Z:"), SHARE, "", "", 0), 1326);
    assert_eq!(connect(Some("Z:"), r"\\nas.test\Fehlt", USER, PASSWORD, 0), 67);
    assert_eq!(connect(Some("C:"), SHARE, USER, PASSWORD, 0), 85);
    assert_eq!(connect(Some("ZZ"), SHARE, USER, PASSWORD, 0), 1200);
    assert_eq!((WNetGetConnectionW(wide("Z:").as_ptr(), buffer.as_mut_ptr(), &mut size), GetDriveTypeW(wide("Z:\\").as_ptr())), (2250, 1));
    assert_eq!(trouble(r"Z:\Liesmich.txt"), 3);

    // Verbinden und merken
    assert_eq!(connect(Some("z:"), SHARE, USER, PASSWORD, 1), 0);
    let logons = order("zahl");
    assert!(GetLogicalDrives() >> 25 == 1 && GetDriveTypeW(wide("Z:\\").as_ptr()) == 4 && GetDriveTypeW(wide("Z:").as_ptr()) == 4);
    assert_eq!((WNetGetConnectionW(wide("Z:").as_ptr(), buffer.as_mut_ptr(), &mut size), &cut(&buffer)[..], size), (0, SHARE, 300));
    size = 5;
    assert_eq!((WNetGetConnectionW(wide("Z:").as_ptr(), buffer.as_mut_ptr(), &mut size), size), (234, SHARE.len() as u32 + 1));
    size = 300;
    assert_eq!((WNetGetUserW(wide("Z:").as_ptr(), buffer.as_mut_ptr(), &mut size), &cut(&buffer)[..]), (0, USER));
    let (mut space, mut room) = (vec![0u64; 100], 800);
    assert_eq!(WNetGetUniversalNameW(wide(r"Z:\Musik\Lied.bin").as_ptr(), 1, space.as_mut_ptr().cast(), &mut room), 0);
    assert_eq!(String::from_utf16_lossy(base::text::slice(*space.as_ptr().cast::<*const u16>())), r"\\nas.test\Daten\Musik\Lied.bin");
    assert_eq!(connect(Some("Y:"), r"\\nas.test\Archiv", "Andere", PASSWORD, 0), 1219);
    assert_eq!(connect(Some("Z:"), SHARE, USER, PASSWORD, 0), 85);
    // Ein falsches Kennwort danach stört die Verbindung nicht, die es schon gibt.
    assert_eq!(connect(Some("Y:"), r"\\nas.test\Archiv", USER, "falsch", 0), 1326);

    // Lesen, über den Buchstaben und über den Namen
    assert_eq!(load(r"Z:\Liesmich.txt"), b"Hallo vom NAS");
    assert_eq!(load(r"\\NAS.test\daten\liesmich.TXT"), b"Hallo vom NAS");
    assert_eq!(load(r"\\?\UNC\nas.test\Daten\Liesmich.txt"), b"Hallo vom NAS");
    let song = load(r"Z:\Musik\Lied.bin");
    assert!(song.len() == 200_000 && song.iter().enumerate().all(|(at, &byte)| byte as u64 == at as u64 * at as u64 % 251));
    assert_eq!([trouble(r"Z:\fehlt.txt"), trouble(r"Z:\fehlt\fehlt.txt"), trouble(r"\\nas.test\Fehlt\a"), trouble(r"\\anderer.test\Daten\a"), trouble(r"Z:\a:b")], [2, 3, 67, 53, 123]);
    assert!([123, 267].contains(&trouble("Z:\\Liesmich.txt\\")));
    let mut all = names(r"Z:\Viele\*");
    all.sort();
    all.dedup();
    assert_eq!(all.len(), 700);
    assert_eq!(names(r"\\nas.test\Daten\Lies*"), ["Liesmich.txt"]);

    // Pfade
    let mut full = |name: &str| {
        assert!(GetFullPathNameW(wide(name).as_ptr(), 300, buffer.as_mut_ptr(), null_mut()) > 0);
        cut(&buffer)
    };
    assert_eq!([full(r"\\nas.test\Daten\a\..\..\..\b"), full(r"//nas.test/Daten/c/."), full(r"\\nas.test\Daten")], [r"\\nas.test\Daten\b", r"\\nas.test\Daten\c", SHARE]);
    good(SetCurrentDirectoryW(wide(r"\\nas.test\Daten\Musik").as_ptr()), "Arbeitsordner");
    assert_eq!((load("Lied.bin").len(), load(r"..\Liesmich.txt").len(), load(r"\Liesmich.txt").len()), (200_000, 13, 13));
    good(SetCurrentDirectoryW(wide(r"C:\").as_ptr()), "Arbeitsordner zurück");
    let mut buffer = [0u16; 300];
    good(GetVolumePathNameW(wide(r"\\nas.test\Daten\Musik\Lied.bin").as_ptr(), buffer.as_mut_ptr(), 300), "GetVolumePathName");
    assert_eq!(cut(&buffer), r"\\nas.test\Daten\");
    let (mut usable, mut whole, mut free, mut system) = (0, 0, 0, [0u16; 32]);
    good(GetDiskFreeSpaceExW(wide("Z:\\").as_ptr(), &mut usable, &mut whole, &mut free), "Platz");
    assert!(free > 0 && whole >= free);
    good(GetVolumeInformationW(wide("Z:\\").as_ptr(), buffer.as_mut_ptr(), 300, null_mut(), null_mut(), null_mut(), system.as_mut_ptr(), 32), "Name des Laufwerks");
    let file = open(r"Z:\Musik\Lied.bin", READ, 7, 3, 0);
    assert!(GetFinalPathNameByHandleW(file, buffer.as_mut_ptr(), 300, 0) > 0);
    assert_eq!(cut(&buffer), r"\\?\UNC\nas.test\Daten\Musik\Lied.bin");
    CloseHandle(file);

    write();
    overlapped(&song);

    // Auflisten. Eine Verwaltungsfreigabe steht nicht da.
    assert_eq!(resources(1, ""), [("Z:".into(), SHARE.into())]);
    let mut shares: Vec<String> = resources(2, r"\\nas.test").into_iter().map(|one| one.1).collect();
    shares.sort();
    assert_eq!(shares, [r"\\nas.test\Archiv", SHARE, r"\\nas.test\Gäste"]);
    assert_eq!(order("zahl"), logons + 1, "Mehr Anmeldungen als nötig"); // die mit dem falschen Kennwort

    // Der Server legt auf. Was offen war, ist verloren, danach geht es von selbst weiter.
    let file = open(r"Z:\Liesmich.txt", READ, 7, 3, 0);
    order("auflegen");
    Sleep(300);
    let (mut byte, mut count) = ([0u8; 4], 0);
    assert!(ReadFile(file, byte.as_mut_ptr(), 4, &mut count, 0) == 0 && GetLastError() == 64, "Fehler {}", GetLastError());
    connect(None, SHARE, USER, PASSWORD, 0);
    assert_eq!(load(r"Z:\Liesmich.txt"), b"Hallo vom NAS");
    assert!(ReadFile(file, byte.as_mut_ptr(), 4, &mut count, 0) == 0, "Ein altes Handle liest aus einer neuen Verbindung");
    CloseHandle(file);
    order("auflegen");
    Sleep(300);
    assert_eq!(load(r"Z:\Liesmich.txt"), b"Hallo vom NAS"); // hier hat vorher niemand etwas gemerkt

    assert_eq!(WNetCancelConnection2W(wide(SHARE).as_ptr(), 0, 0), 0);
    remembered();
    say!("Freigaben: OK");
}

unsafe fn write() {
    let bytes: Vec<u8> = (0..300_000u32).map(|at| (at * 7 % 253) as u8).collect();
    store(r"C:\Benutzer\Nutzer\Dokumente\netz.bin", &bytes);
    good(CopyFileW(wide(r"C:\Benutzer\Nutzer\Dokumente\netz.bin").as_ptr(), wide(r"Z:\Kopie.bin").as_ptr(), 1), "Hinkopieren");
    assert!(CopyFileW(wide(r"C:\Benutzer\Nutzer\Dokumente\netz.bin").as_ptr(), wide(r"Z:\Kopie.bin").as_ptr(), 1) == 0 && GetLastError() == 80);
    good(CopyFileW(wide(r"Z:\Kopie.bin").as_ptr(), wide(r"C:\Benutzer\Nutzer\Dokumente\netz2.bin").as_ptr(), 0), "Zurückkopieren");
    assert!(load(r"C:\Benutzer\Nutzer\Dokumente\netz2.bin") == bytes, "Unterwegs hat sich etwas geändert");
    good(CreateDirectoryW(wide(r"Z:\Größe 1").as_ptr(), 0), "Ordner anlegen");
    good(MoveFileExW(wide(r"Z:\Kopie.bin").as_ptr(), wide(r"Z:\Größe 1\Neu.bin").as_ptr(), 0), "Umbenennen");
    assert!(!exists(r"Z:\Kopie.bin") && exists(r"Z:\Größe 1\Neu.bin"));
    // Auf ein anderes Laufwerk geht nur kopieren, das macht Windows mit diesem Schalter selbst.
    assert!(MoveFileExW(wide(r"Z:\Größe 1\Neu.bin").as_ptr(), wide(r"C:\Benutzer\Nutzer\Dokumente\netz3.bin").as_ptr(), 0) == 0 && GetLastError() == 17);
    good(MoveFileExW(wide(r"Z:\Größe 1\Neu.bin").as_ptr(), wide(r"C:\Benutzer\Nutzer\Dokumente\netz3.bin").as_ptr(), 2), "Verschieben auf C:");
    assert!(load(r"C:\Benutzer\Nutzer\Dokumente\netz3.bin") == bytes && !exists(r"Z:\Größe 1\Neu.bin"));

    let file = open(r"Z:\Größe 1\Text.txt", READ | WRITE, 0, 1, 0);
    let (mut count, mut back) = (0, [0u8; 32]);
    good(WriteFile(file, b"eins zwei drei".as_ptr(), 14, &mut count, 0), "Schreiben");
    assert_eq!((count, trouble(r"Z:\Größe 1\Text.txt")), (14, 32));
    SetFilePointer(file, 9, null_mut(), 0);
    good(SetEndOfFile(file), "Kürzen");
    SetFilePointer(file, 5, null_mut(), 0);
    good(ReadFile(file, back.as_mut_ptr(), 32, &mut count, 0), "Lesen");
    assert_eq!(&back[..count as usize], b"zwei");
    good(ReadFile(file, back.as_mut_ptr(), 32, &mut count, 0), "Lesen am Ende");
    assert_eq!(count, 0);
    CloseHandle(file);
    // Anhängen
    let file = open(r"Z:\Größe 1\Text.txt", 4, 7, 3, 0);
    good(WriteFile(file, b" vier".as_ptr(), 5, &mut count, 0), "Anhängen");
    CloseHandle(file);
    assert_eq!(load(r"Z:\Größe 1\Text.txt"), b"eins zwei vier");
    // Sperren gelten auch zwischen zwei Handles.
    let [one, other] = [0; 2].map(|_| open(r"Z:\Größe 1\Text.txt", READ | WRITE, 7, 3, 0));
    good(LockFile(one, 0, 0, 4, 0), "Sperren");
    assert!(LockFile(other, 2, 0, 4, 0) == 0 && GetLastError() == 33, "Fehler {}", GetLastError());
    good(UnlockFile(one, 0, 0, 4, 0), "Freigeben");
    good(LockFile(other, 2, 0, 4, 0), "Sperren danach");
    CloseHandle(one);
    CloseHandle(other);
    assert!(RemoveDirectoryW(wide(r"Z:\Größe 1").as_ptr()) == 0 && GetLastError() == 145);
    good(DeleteFileW(wide(r"Z:\Größe 1\Text.txt").as_ptr()), "Löschen");
    good(RemoveDirectoryW(wide(r"Z:\Größe 1").as_ptr()), "Ordner löschen");
    assert!(!exists(r"Z:\Größe 1"));
}
unsafe fn overlapped(song: &[u8]) {
    let file = open(r"Z:\Musik\Lied.bin", READ, 7, 3, 0x4000_0000);
    let event = CreateEventW(0, 1, 0, null());
    let mut over = order_at(100_000);
    over[EVENT] = event as nt::Word;
    let (mut back, mut count) = (vec![0u8; 5000], 0);
    assert!(ReadFile(file, back.as_mut_ptr(), 5000, null_mut(), (&raw mut over) as u64) != 0 || GetLastError() == 997, "Fehler {}", GetLastError());
    good(GetOverlappedResult(file, &mut over, &mut count, 1), "Lesen nebenher");
    assert!(count == 5000 && back == song[100_000..105_000]);
    CloseHandle(event);
    CloseHandle(file);
}
/// Trennen, wieder eintragen, vergessen
unsafe fn remembered() {
    let place = wide("Z:");
    let value = |name: &str| {
        let (mut data, mut size) = (vec![0u8; 2000], 2000);
        let error = RegGetValueW(0xffff_ffff_8000_0001, wide(r"Network\Z").as_ptr(), wide(name).as_ptr(), 0xffff, null_mut(), data.as_mut_ptr(), &mut size);
        data.truncate(size as usize);
        (error == 0).then_some(data)
    };
    let bytes = |text: &str| wide(text).into_iter().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    assert!(value("RemotePath") == Some(bytes(SHARE)) && value("UserName") == Some(bytes(USER)));
    let (sealed, plain) = (value("Kennwort").unwrap(), bytes(PASSWORD));
    assert!(sealed.len() > 40 && !sealed.windows(8).any(|part| part == &plain[..8] || part == &PASSWORD.as_bytes()[..8]), "Das Kennwort steht offen da");

    tools();
    let file = open(r"Z:\Liesmich.txt", READ, 7, 3, 0);
    assert_eq!(WNetCancelConnection2W(place.as_ptr(), 0, 0), 2401);
    assert_eq!(WNetCancelConnection2W(place.as_ptr(), 0, 1), 0);
    assert!(ReadFile(file, [0u8; 4].as_mut_ptr(), 4, &mut 0, 0) == 0);
    CloseHandle(file);
    assert_eq!((GetDriveTypeW(wide("Z:\\").as_ptr()), trouble(r"\\nas.test\Daten\Liesmich.txt")), (1, 53));
    let logons = order("zahl");
    let (mut buffer, mut size) = ([0u16; 100], 100);
    assert_eq!((WNetGetConnectionW(place.as_ptr(), buffer.as_mut_ptr(), &mut size), &cut(&buffer)[..]), (1201, SHARE));
    // Eintragen verbindet noch nicht, das tut erst der erste Zugriff.
    assert_eq!(WNetRestoreConnectionW(0, null()), 0);
    assert_eq!((GetDriveTypeW(wide("Z:\\").as_ptr()), order("zahl")), (4, logons));
    assert_eq!((load(r"Z:\Liesmich.txt").len(), order("zahl")), (13, logons + 1));
}
/// `net use` und `net view`. Z: ist schon verbunden und bleibt es.
unsafe fn tools() {
    let expect = |line: &str, code: i32, parts: &[&str]| {
        let (text, found) = crate::commands::output(line, "C:\\", b"");
        let text = String::from_utf8_lossy(&text);
        assert!(found == code && parts.iter().all(|part| text.contains(part)), "{line}: {found} statt {code}, {text}");
    };
    expect("net use", 0, &[r"Verbunden     Z:    \\nas.test\Daten"]);
    expect(r"net view \\nas.test", 0, &["Daten ", "Archiv "]);
    expect(r"net view \\anderer.test", 2, &[]);
    expect(r"net use X: \\nas.test\Archiv /persistent:no", 0, &[r"X: ist jetzt \\nas.test\Archiv."]);
    assert!(GetDriveTypeW(wide("X:\\").as_ptr()) == 4 && RegGetValueW(0xffff_ffff_8000_0001, wide(r"Network\X").as_ptr(), wide("RemotePath").as_ptr(), 0xffff, null_mut(), null_mut(), null_mut()) == 2);
    expect(r"net use X: \\nas.test\Archiv", 2, &[]);
    expect("net use X: /delete", 0, &["X: ist getrennt."]);
    expect("net use X: /delete", 2, &[]);
    expect(r"net use Y: \\nas.test\Fehlt", 2, &[]);
    expect(&format!(r#"net use Y: \\nas.test\Archiv "{PASSWORD}" /user:Andere"#), 2, &[]);
    expect("net use Y:", 1, &[]);
    assert!(GetLogicalDrives() >> 23 == 4);
}
/// Unsinn direkt an den Kernel
unsafe fn broken_calls() {
    use client::ntdll::{NyuChangeShare, NyuQueryShares};
    let address = SocketAddress::v4(0xc000_02c8, 445);
    let change = |action: u32, letter: u32, text: &str| {
        let text: Vec<u16> = text.encode_utf16().collect();
        NyuChangeShare(action, letter, &address, text.as_ptr(), text.len() as u64)
    };
    for (action, letter, text) in [(0, 90, "nas\0Daten\0Nutzer\0\0x"), (9, 90, "nas\0Daten\0Nutzer\0\0x"), (SHARE_CONNECT, 91, "nas\0Daten\0Nutzer\0\0x"), (SHARE_CONNECT, u32::MAX, "nas\0Daten\0Nutzer\0\0x"),
        (SHARE_CONNECT, 90, ""), (SHARE_CONNECT, 90, "nas"), (SHARE_CONNECT, 90, "n|as\0Daten\0Nutzer\0\0x"), (SHARE_CONNECT, 90, "nas\0Da\\ten\0Nutzer\0\0x"),
        (SHARE_CONNECT, 90, "..\0Daten\0Nutzer\0\0x"), (SHARE_CONNECT, 90, "nas\0Daten\0Nut|zer\0\0x"), (SHARE_REMEMBER, 90, "nas\0Daten\0Nutzer\0\0x\0"), (SHARE_REMEMBER, 90, "nas\0Daten\0Nutzer\0\0x\0kein netz")] {
        assert_eq!(change(action, letter, text), Status::INVALID_PARAMETER, "{action} {letter} {text:?}");
    }
    assert_eq!(change(SHARE_LEAVE, 90, ""), Status::OBJECT_NAME_NOT_FOUND);
    assert_eq!(NyuChangeShare(SHARE_CONNECT, 90, null(), null(), 4096), Status::INVALID_PARAMETER);
    assert_eq!(NyuChangeShare(SHARE_CONNECT, 90, null(), 8 as *const u16, 20), Status::ACCESS_VIOLATION);
    let mut needed = 0;
    assert_eq!((NyuQueryShares(null(), 0, null_mut(), 0, &mut needed), needed), (Status::SUCCESS, 0));
    assert_eq!(NyuQueryShares(null(), 0, null_mut(), 0, null_mut()), Status::ACCESS_VIOLATION);
    assert_eq!(NyuQueryShares(wide("nas.test").as_ptr(), 8, null_mut(), 0, &mut needed), Status::BAD_NETWORK_PATH);
    assert_eq!(NyuQueryShares(null(), 5000, null_mut(), 0, &mut needed), Status::INVALID_PARAMETER);
}

/// Der Server ist plötzlich still. Ein Zugriff wartet kurz, danach scheitern alle sofort, und „Dateien“ bleibt bedienbar.
pub unsafe fn silent() {
    let time = |work: &mut dyn FnMut()| {
        let begun = GetTickCount64();
        work();
        GetTickCount64() - begun
    };
    // Wer ausdrücklich verbindet, wartet die Pause nicht ab.
    let back = || {
        assert_eq!(connect(None, SHARE, USER, PASSWORD, 0), 0);
        assert_eq!(load(r"Z:\Liesmich.txt"), b"Hallo vom NAS");
        assert_eq!(WNetCancelConnection2W(wide(SHARE).as_ptr(), 0, 0), 0);
        assert_eq!(load(r"Z:\Liesmich.txt"), b"Hallo vom NAS"); // Z: gibt es noch.
    };
    assert_eq!(connect(Some("Z:"), SHARE, USER, PASSWORD, 0), 0);
    // Einer, der gar nicht da ist
    let took = time(&mut || assert_eq!(connect(None, r"\\stumm.test\Daten", USER, PASSWORD, 0), 53));
    assert!(took < 14_000, "Ein toter Server hält {took} ms auf");

    // Erst ohne „Dateien“: Schließt das gerade einen Ordner, gilt der Server schon nach zwei Sekunden als weg.
    order("still");
    let took = time(&mut || assert!([53, 64].contains(&trouble(r"Z:\Liesmich.txt"))));
    assert!((3_000..14_000).contains(&took), "Der erste Zugriff wartet {took} ms");
    order("laut");
    back();

    // Sein Fenster sieht nur der Kernel. Der schickt ihm immer wieder F5, misst, wie lange es braucht, und schließt es am Ende.
    let files = crate::manager::launch(r"Z:\Musik", 0, 0);
    Sleep(3000);
    order("still");
    let took = time(&mut || assert!([53, 64].contains(&trouble(r"Z:\Liesmich.txt"))));
    assert!(took < 14_000, "Neben „Dateien“ wartet der erste Zugriff {took} ms");
    let took = time(&mut || (0..20).for_each(|_| assert_eq!(trouble(r"Z:\Liesmich.txt"), 53)));
    assert!(took < 1_500, "Danach warten zwanzig {took} ms");
    let took = time(&mut || assert!(GetDriveTypeW(wide("Z:\\").as_ptr()) == 4 && GetLogicalDrives() >> 25 == 1 && resources(1, "").len() == 1));
    assert!(took < 1_000, "Das Ansehen der Laufwerke wartet {took} ms");
    assert_eq!(crate::api::WaitForSingleObject(files, 40_000), 0, "„Dateien“ geht nicht zu");
    CloseHandle(files);
    order("laut");
    back();
    say!("Freigaben, stiller Server: OK");
}
