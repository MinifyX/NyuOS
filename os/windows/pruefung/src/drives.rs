// SPDX-License-Identifier: GPL-2.0-or-later
//! Mehrere Laufwerke: D: und E: liegen im Test als zwei Partitionen auf dem zweiten Datenträger, siehe `make_second_disk` in run.py.
use crate::{copying::{exists, load, store}, say, wide};
use alloc::{string::String, vec::Vec};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetLogicalDrives() -> u32;
    fn GetLogicalDriveStringsA(size: u32, buffer: *mut u8) -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
    fn GetVolumePathNameW(name: *const u16, buffer: *mut u16, size: u32) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, size: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16, room: u32) -> i32;
    fn GetDiskFreeSpaceExW(root: *const u16, usable: *mut nt::Full, all: *mut nt::Full, free: *mut nt::Full) -> i32;
    fn QueryDosDeviceW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn GetFullPathNameW(name: *const u16, size: u32, buffer: *mut u16, last: *mut *mut u16) -> u32;
    fn GetFinalPathNameByHandleW(file: u64, buffer: *mut u16, size: u32, flags: u32) -> u32;
    fn GetCurrentDirectoryW(size: u32, buffer: *mut u16) -> u32;
    fn SetCurrentDirectoryW(name: *const u16) -> i32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, disposition: u32, flags: u32, template: u64) -> u64;
    fn CloseHandle(handle: u64) -> i32;
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn system(command: *const u8) -> i32;
}

fn cut(buffer: &[u16]) -> String {
    String::from_utf16_lossy(&buffer[..buffer.iter().position(|&unit| unit == 0).unwrap_or(buffer.len())])
}
unsafe fn full(name: &str) -> String {
    let mut buffer = [0u16; 300];
    assert!(GetFullPathNameW(wide(name).as_ptr(), 300, buffer.as_mut_ptr(), null_mut()) > 0);
    cut(&buffer)
}
unsafe fn moved(from: &str, to: &str, flags: u32) -> Result<(), u32> {
    if MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), flags) != 0 { Ok(()) } else { Err(GetLastError()) }
}
unsafe fn name(root: &str) -> String {
    let mut name = [0u16; 32];
    assert!(GetVolumeInformationW(wide(root).as_ptr(), name.as_mut_ptr(), 32, null_mut(), null_mut(), null_mut(), null_mut(), 0) != 0);
    cut(&name)
}
unsafe fn serial(root: &str) -> u32 {
    let mut serial = 0;
    assert!(GetVolumeInformationW(wide(root).as_ptr(), null_mut(), 0, &mut serial, null_mut(), null_mut(), null_mut(), 0) != 0);
    serial
}

pub unsafe fn run() {
    // Welche es gibt
    assert_eq!(GetLogicalDrives(), 0b11100);
    let mut list = [7u8; 20];
    assert!(GetLogicalDriveStringsA(20, list.as_mut_ptr()) == 12 && list[..13] == *b"C:\\\0D:\\\0E:\\\0\0");
    assert_eq!(["C:\\", "d:\\", "E:\\", "F:\\", "A:\\"].map(|root| GetDriveTypeW(wide(root).as_ptr())), [3, 3, 3, 1, 1]);
    let mut buffer = [0u16; 300];
    assert!(GetVolumePathNameW(wide(r"d:\Daten\liesmich.txt").as_ptr(), buffer.as_mut_ptr(), 300) != 0 && cut(&buffer).eq_ignore_ascii_case(r"D:\"));
    assert!(QueryDosDeviceW(wide("E:").as_ptr(), buffer.as_mut_ptr(), 300) > 0 && cut(&buffer) == r"\Device\HarddiskVolume5");
    assert!(QueryDosDeviceW(wide("F:").as_ptr(), buffer.as_mut_ptr(), 300) == 0 && GetLastError() == 2);
    let space = |root: &str| {
        let (mut usable, mut all, mut free) = (0, 0, 0);
        assert!(GetDiskFreeSpaceExW(wide(root).as_ptr(), &mut usable, &mut all, &mut free) != 0);
        (all, free)
    };
    assert!(space("D:\\").0 > 5 * space("E:\\").0 && serial("C:\\") != 0);

    // Lesen, schreiben, anlegen darf dort jeder, aber nicht in fremde Ordner sehen.
    assert_eq!(load(r"D:\Daten\liesmich.txt").as_deref(), Some(&b"Laufwerk 0"[..]));
    assert_eq!(load(r"E:\Daten\liesmich.txt").as_deref(), Some(&b"Laufwerk 1"[..]));
    assert!(CreateDirectoryW(wide(r"D:\Neu").as_ptr(), 0) != 0);
    store(r"D:\Neu\a.txt", b"eins");
    assert!(load(r"d:\neu\A.TXT").as_deref() == Some(b"eins") && !exists(r"C:\Neu\a.txt") && !exists(r"E:\Neu\a.txt"));
    let refused = |path: &str| CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0x0200_0000, 0) == u64::MAX && GetLastError() == 5;
    assert!(refused(r"D:\System Volume Information") && refused(r"E:\System Volume Information"));
    // Das System schreibt abwechselnd in zwei Dateien. Mindestens eine gibt es, lesen oder selbst anlegen lässt sich keine.
    let stores = [r"D:\System Volume Information\Rechte.1", r"D:\System Volume Information\Rechte.2"];
    assert!(stores.iter().any(|path| refused(path)) && stores.iter().all(|path| refused(path) || GetLastError() == 2));
    for path in stores.iter().chain(&[r"D:\System Volume Information\neu.txt"]) {
        assert!(CreateFileW(wide(path).as_ptr(), 0x4000_0000, 7, 0, 4, 0x80, 0) == u64::MAX && GetLastError() == 5, "{path}");
    }
    assert!(CreateDirectoryW(wide(r"D:\$Recycle.Bin\S-1-5-21-1-2-3-4").as_ptr(), 0) == 0 && GetLastError() == 5);
    // Was `\Windows` und `\Programme` auf C: bedeuten, gilt nur dort.
    assert!(CreateDirectoryW(wide(r"D:\Windows").as_ptr(), 0) != 0);
    store(r"D:\Windows\Firewall.txt", b"harmlos");
    assert!(DeleteFileW(wide(r"D:\Windows\Firewall.txt").as_ptr()) != 0 && RemoveDirectoryW(wide(r"D:\Windows").as_ptr()) != 0);

    // Eine offene Datei nennt ihr Laufwerk.
    let file = CreateFileW(wide(r"D:\Neu\a.txt").as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    assert!(GetFinalPathNameByHandleW(file, buffer.as_mut_ptr(), 300, 0) == 14 + 2 && cut(&buffer) == r"\\?\D:\Neu\a.txt");
    assert!(GetFinalPathNameByHandleW(file, buffer.as_mut_ptr(), 300, 4) == 10 && cut(&buffer) == r"\Neu\a.txt");
    CloseHandle(file);

    // Verschieben auf ein anderes Laufwerk geht nur als Kopie und ersetzt nur auf Wunsch.
    let home = r"C:\Benutzer\Nutzer\Dokumente\zwei.txt";
    assert_eq!(moved(r"D:\Neu\a.txt", home, 0), Err(17));
    assert_eq!(moved(r"D:\Neu\a.txt", home, 2), Ok(()));
    assert!(load(home).as_deref() == Some(b"eins") && !exists(r"D:\Neu\a.txt"));
    store(r"E:\zwei.txt", b"alt");
    assert_eq!(moved(home, r"E:\zwei.txt", 2), Err(183));
    assert!(load(home).as_deref() == Some(b"eins") && load(r"E:\zwei.txt").as_deref() == Some(b"alt"));
    assert_eq!(moved(home, r"E:\zwei.txt", 3), Ok(()));
    assert!(load(r"E:\zwei.txt").as_deref() == Some(b"eins") && !exists(home));
    // Passt es nicht, bleibt das Original, und drüben liegt nichts Halbes.
    let large: Vec<u8> = (0..space("E:\\").1 as usize + 4096).map(|at| at as u8).collect();
    store(r"D:\Neu\gross.bin", &large);
    assert_eq!(moved(r"D:\Neu\gross.bin", r"E:\gross.bin", 2), Err(112));
    assert!(exists(r"D:\Neu\gross.bin") && !exists(r"E:\gross.bin"));

    // Jedes Laufwerk hat seinen Papierkorb, zu sehen ist einer.
    papierkorb::empty().unwrap();
    let units = |path: &str| path.encode_utf16().collect::<Vec<u16>>();
    let thrown = papierkorb::throw(&units(r"D:\Neu\gross.bin")).unwrap();
    assert!(String::from_utf16_lossy(&thrown.now).starts_with(r"D:\$Recycle.Bin\") && !papierkorb::is_empty());
    papierkorb::throw(&units(r"E:\zwei.txt")).unwrap();
    assert_eq!(papierkorb::items().len(), 2);
    thrown.restore(&thrown.from).unwrap();
    assert!(load(r"D:\Neu\gross.bin").as_deref() == Some(&large[..]) && papierkorb::items().len() == 1);
    papierkorb::empty().unwrap();
    assert!(papierkorb::is_empty() && !exists(r"E:\zwei.txt"));

    // Der aktuelle Ordner und `D:name`
    assert!(GetCurrentDirectoryW(300, buffer.as_mut_ptr()) > 0);
    let before = cut(&buffer);
    assert_eq!(full("D:x"), r"D:\x");
    assert!(SetEnvironmentVariableW(wide("=D:").as_ptr(), wide(r"D:\Neu").as_ptr()) != 0);
    assert_eq!(full("d:x"), r"D:\Neu\x");
    assert!(SetCurrentDirectoryW(wide(r"D:\Daten").as_ptr()) != 0);
    assert!(full("x") == r"D:\Daten\x" && full(r"\x") == r"D:\x" && full("D:x") == r"D:\Daten\x" && full("C:x") == r"C:\x");
    assert_eq!(load("liesmich.txt").as_deref(), Some(&b"Laufwerk 0"[..]));
    assert!(SetCurrentDirectoryW(wide(&before).as_ptr()) != 0 && SetCurrentDirectoryW(wide(r"F:\").as_ptr()) == 0);
    SetEnvironmentVariableW(wide("=D:").as_ptr(), null());

    // Die Konsole merkt sich je Laufwerk den Ordner, auch den, in dem sie angefangen hat.
    assert!(SetCurrentDirectoryW(wide(r"C:\Windows").as_ptr()) != 0);
    assert_eq!(system(c"D:&& cd Daten&& C:&& dir Registry >nul&& D:&& type liesmich.txt >nul&& exit 9".as_ptr().cast()), 9);
    assert!(SetCurrentDirectoryW(wide(&before).as_ptr()) != 0);
    // Ohne eigenen Namen heißt nur das Laufwerk mit dem System wie das System.
    assert!(name("C:\\") == "NyuOS" && name("D:\\").is_empty());

    papierkorb::delete(&units(r"D:\Neu")).unwrap();
    say!("Laufwerke: OK");
}
