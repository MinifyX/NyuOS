// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Virenschutz aus Sicht eines gewöhnlichen Programms. Nur für NyuOS. Das Muster ist harmlos und steht hier verfremdet, sonst wäre dieses
//! Programm selbst ein Fund.
use crate::{copying::{exists, load, store}, say, wide};
use alloc::{format, vec::Vec};
use client::{ntdll::*, Started, Startup, NO_HANDLE};
use nt::Status;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64, directory: *const u16,
        startup: *const Startup, result: *mut Started) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn SetFilePointerEx(file: u64, by: nt::FullSigned, now: *mut nt::FullSigned, from: u32) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn CloseHandle(handle: u64) -> i32;
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> u64;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn GetLastError() -> u32;
    fn GetTickCount64() -> nt::Full;
    fn Sleep(milliseconds: u32);
}
const HELLO: &str = r"C:\Programme\hallo.exe";
const FOLDER: &str = r"C:\Benutzer\Nutzer\Desktop";
const INFECTED: u32 = 225;

/// „NyuOS harmloses Pruefmuster 4711“, jedes Zeichen mit 0x55 verrechnet
fn pattern() -> Vec<u8> {
    const HIDDEN: [u8; 32] = [27, 44, 32, 26, 6, 117, 61, 52, 39, 56, 57, 58, 38, 48, 38, 117, 5, 39, 32, 48, 51, 56, 32, 38, 33, 48, 39, 117, 97, 98, 100, 100];
    HIDDEN.iter().map(|byte| byte ^ core::hint::black_box(0x55)).collect()
}
/// 0, wenn es startet, sonst der Fehler
unsafe fn start(path: &str) -> u32 {
    let mut child = Started::default();
    if CreateProcessW(wide(path).as_ptr(), wide(&format!("\"{path}\"")).as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &Startup::EMPTY, &mut child) == 0 {
        return GetLastError();
    }
    WaitForSingleObject(child.process.into(), 10_000);
    CloseHandle(child.process.into());
    CloseHandle(child.thread.into());
    0
}
unsafe fn gone(path: &str) -> bool {
    let limit = GetTickCount64() + 5000;
    while exists(path) {
        if GetTickCount64() > limit {
            return false;
        }
        Sleep(10);
    }
    true
}
pub fn run() {
    unsafe {
        // Beim Starten und beim Laden als Bibliothek
        assert_eq!(start(r"C:\Test\muster.exe"), INFECTED);
        assert_eq!((LoadLibraryW(wide(r"C:\Test\muster.dll").as_ptr()), GetLastError()), (0, INFECTED));
        let clean = LoadLibraryW(wide(r"C:\Test\probe.dll").as_ptr());
        assert_ne!(clean, 0);
        FreeLibrary(clean);
        // Nach dem Schreiben, ohne dass es jemand startet. Auch Text zählt.
        let place = |name: &str| format!("{FOLDER}\\{name}");
        let (clean, bad) = (load(HELLO).unwrap(), [load(HELLO).unwrap(), pattern()].concat());
        store(&place("notiz.txt"), &[&b"Hallo "[..], &pattern()].concat());
        assert!(gone(&place("notiz.txt")), "Nach dem Schreiben sieht niemand nach");
        store(&place("sauber.txt"), b"Hallo");
        // Erst sauber und geprüft, dann verändert, während die Datei offen bleibt
        let path = place("wandel.exe");
        store(&path, &clean);
        assert_eq!(start(&path), 0);
        let file = CreateFileW(wide(&path).as_ptr(), 0x4000_0000, 7, 0, 3, 0, 0);
        assert_ne!(file, NO_HANDLE);
        let mut count = 0;
        assert!(SetFilePointerEx(file, 0, &mut 0, 2) != 0 && WriteFile(file, pattern().as_ptr(), pattern().len() as u32, &mut count, 0) != 0);
        // Solange noch jemand hineinschreiben kann, startet sie wie bei Windows gar nicht.
        assert_eq!(start(&path), 32);
        CloseHandle(file);
        assert_eq!(start(&path), INFECTED, "Das alte Ergebnis galt nach dem Schreiben noch");
        assert!(gone(&path));
        // Unter dem Namen einer geprüften Datei
        let (other, path) = (place("anders.bin"), place("tausch.exe"));
        store(&path, &clean);
        assert_eq!(start(&path), 0);
        store(&other, &bad);
        if MoveFileExW(wide(&other).as_ptr(), wide(&path).as_ptr(), 1) != 0 {
            assert!([INFECTED, 2].contains(&start(&path)), "Umbenennen umgeht die Prüfung");
            assert!(gone(&path));
        }
        DeleteFileW(wide(&path).as_ptr());
        DeleteFileW(wide(&place("sauber.txt")).as_ptr());
        assert!(!exists(&other));
    }
    say!("Virenschutz: OK");
}
/// Läuft mit gewöhnlichen Rechten und mit denen eines Administrators. `guard`: die Nummer des Dienstes
pub fn stranger(guard: u32) {
    const QUERY: u32 = 0x1000;
    unsafe {
        let mut place = [0u8; 256];
        for action in 0..5 {
            for number in [0, 1, 2, 1000] {
                let status = NyuShieldWork(action, number, 0, place.as_mut_ptr(), 8, &mut [0; 2]);
                assert_eq!(status, Status::ACCESS_DENIED, "Auftrag {action}");
            }
        }
        for action in 0..9 {
            assert_eq!(NyuChangeShield(action, 0, b"C:\\Test".as_ptr(), 7), Status::ACCESS_DENIED, "Einstellung {action}");
        }
        // Beenden, anhalten, hineinschreiben, Threads anlegen, in einen Job stecken
        for access in [0x1, 0x800, 0x20, 0x8, 0x2, 0x100, 0x40, 0x1f_ffff] {
            assert_eq!(OpenProcess(access, 0, guard), 0, "Zugriff 0x{access:x} auf den Dienst");
        }
        let seen = OpenProcess(QUERY, 0, guard);
        if seen != 0 {
            assert_eq!(TerminateProcess(seen, 1), 0);
            CloseHandle(seen);
        }
        let mut needed = 0;
        let mut text = [0u8; 4096];
        assert_eq!(NyuQueryShield(text.as_mut_ptr(), 4096, &mut needed), Status::SUCCESS);
        assert!(text.starts_with(b"Stand\t2\t"));
        for folder in ["Virenschutz.txt", r"Virenschutz\neu.hdb", r"Virenschutz\Signaturen\neu.hdb", r"Virenschutz\Quarantäne\neu"] {
            let file = CreateFileW(wide(&format!(r"C:\Windows\{folder}")).as_ptr(), 0x4000_0000, 7, 0, 4, 0, 0);
            // Listen ablegen darf ein Administrator, alles andere niemand.
            assert!(file == NO_HANDLE || folder.ends_with(".hdb"), "{folder} lässt sich beschreiben");
            if file != NO_HANDLE {
                CloseHandle(file);
                DeleteFileW(wide(&format!(r"C:\Windows\{folder}")).as_ptr());
            }
        }
    }
    say!("Virenschutz, fremd: OK");
}

const TEXTS: &str = r"C:\Benutzer\Nutzer\Dokumente\Probe";
/// Sieht wie verschlüsselt aus, ist aber nur eine einfache Zahlenfolge.
fn noise(count: usize) -> Vec<u8> {
    let mut state = 4711u32;
    (0..count).map(|_| {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as u8
    }).collect()
}
/// Ändert die 40 Textdateien im Testordner, so wie es ein Schädling täte, oder so wie es ganz gewöhnliche Programme tun.
pub fn change(how: &str) {
    let name = |at: usize| format!("{TEXTS}\\{at}.txt");
    let other = |at: usize| format!("{TEXTS}\\{at}.neu");
    unsafe {
        if how == "packen" {
            // Alles lesen, ein Archiv schreiben, die Vorlagen löschen
            let all: Vec<u8> = (0..40).flat_map(|at| load(&name(at)).unwrap()).collect();
            store(&format!("{TEXTS}\\alles.archiv"), &noise(all.len() / 2));
        }
        for at in 0..40 {
            let (name, other) = (name(at), other(at));
            match how {
                "ueberschreiben" => store(&name, &noise(5000)),
                "ersetzen" => {
                    store(&other, &noise(5000));
                    assert!(DeleteFileW(wide(&name).as_ptr()) != 0);
                }
                "umbenennen" => assert!(MoveFileExW(wide(&name).as_ptr(), wide(&format!("{name}.gesperrt")).as_ptr(), 0) != 0),
                "tauschen" => {
                    store(&other, &noise(5000));
                    assert!(MoveFileExW(wide(&other).as_ptr(), wide(&name).as_ptr(), 1) != 0);
                }
                "packen" => assert!(DeleteFileW(wide(&name).as_ptr()) != 0),
                "kopieren" => {
                    store(&other, &load(&name).unwrap());
                    assert!(MoveFileExW(wide(&other).as_ptr(), wide(&format!("{TEXTS}\\Kopie {at}.txt")).as_ptr(), 1) != 0);
                }
                "bearbeiten" => store(&name, &[&b"Neu: "[..], &load(&name).unwrap()].concat()),
                // Zwischenstände, die es selbst angelegt hat, darf es unlesbar machen und löschen.
                _ => {
                    store(&other, b"Zwischenstand. ".repeat(100).as_slice());
                    store(&other, &noise(5000));
                    assert!(DeleteFileW(wide(&other).as_ptr()) != 0);
                }
            }
        }
        // Wer angehalten wird, kommt hier nicht mehr an. Die anderen sind fertig, bevor der Kernel nachsieht.
        Sleep(if matches!(how, "packen" | "kopieren" | "bearbeiten" | "eigene") { 300 } else { 100 });
    }
}
/// Darf dieses Programm im Testordner etwas ändern? Lesen darf es immer.
pub fn guarded(free: bool) {
    unsafe {
        let (file, new, moved) = (format!("{TEXTS}\\0.txt"), format!("{TEXTS}\\neu.txt"), format!("{TEXTS} 2"));
        assert!(load(&file).is_some());
        let expect = |done: bool, what: &str| {
            let error = GetLastError();
            assert!(done == free && (free || error == 5), "{what}: {done}, Fehler {error}");
        };
        // Schreiben, anhängen, Attribute, löschen beim Schließen, Rechte ändern
        for access in [0x4000_0000, 4, 0x100, 0x1_0000, 0x4_0000] {
            let handle = CreateFileW(wide(&file).as_ptr(), access, 7, 0, 3, 0, 0);
            expect(handle != NO_HANDLE, "Öffnen");
            if handle != NO_HANDLE {
                CloseHandle(handle);
            }
        }
        let handle = CreateFileW(wide(&new).as_ptr(), 0x4000_0000, 7, 0, 1, 0, 0);
        expect(handle != NO_HANDLE, "Anlegen");
        if handle != NO_HANDLE {
            CloseHandle(handle);
        }
        // Hinein, heraus und den Ordner beiseite
        let outside = format!("{FOLDER}\\hinein.txt");
        store(&outside, b"Hallo");
        expect(MoveFileExW(wide(&outside).as_ptr(), wide(&new).as_ptr(), 1) != 0, "Hinein");
        if free {
            assert!(DeleteFileW(wide(&new).as_ptr()) != 0);
        } else {
            DeleteFileW(wide(&outside).as_ptr());
            expect(DeleteFileW(wide(&file).as_ptr()) != 0, "Löschen");
            expect(MoveFileExW(wide(&file).as_ptr(), wide(&outside).as_ptr(), 1) != 0, "Heraus");
        }
        let gone = MoveFileExW(wide(TEXTS).as_ptr(), wide(&moved).as_ptr(), 0) != 0;
        expect(gone, "Beiseite");
        if gone {
            assert!(MoveFileExW(wide(&moved).as_ptr(), wide(TEXTS).as_ptr(), 0) != 0);
        }
        if !free {
            let above = r"C:\Benutzer\Nutzer\Dokumente";
            assert!(MoveFileExW(wide(above).as_ptr(), wide(&format!("{above} 2")).as_ptr(), 0) == 0, "Der Ordner darüber ließ sich wegschieben");
        }
    }
}
