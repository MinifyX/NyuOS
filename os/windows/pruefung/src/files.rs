// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien, Ordner und Pfade. Den Inhalt von C:\Test legt `run.py` an.
use crate::{api::*, wide};
use alloc::vec;
use core::ptr::null_mut;

const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const NONE: u64 = u64::MAX;

unsafe fn open(name: &core::ffi::CStr, access: u32, disposition: u32) -> Result<u64, u32> {
    match CreateFileA(name.as_ptr().cast(), access, 1, 0, disposition, 0, 0) {
        NONE => Err(GetLastError()),
        file => Ok(file),
    }
}
unsafe fn count(pattern: &core::ffi::CStr) -> usize {
    let mut data = [0u32; 80];
    let search = FindFirstFileA(pattern.as_ptr().cast(), data.as_mut_ptr());
    if search == NONE {
        assert!(GetLastError() == 2);
        return 0;
    }
    let mut count = 1;
    while FindNextFileA(search, data.as_mut_ptr()) != 0 {
        count += 1;
    }
    assert!(GetLastError() == 18 && FindClose(search) == 1);
    count
}
unsafe fn full(name: &core::ffi::CStr) -> alloc::string::String {
    let mut buffer = [0u8; 200];
    let length = GetFullPathNameA(name.as_ptr().cast(), 200, buffer.as_mut_ptr(), null_mut()) as usize;
    assert!(buffer[length] == 0);
    alloc::string::String::from_utf8_lossy(&buffer[..length]).into_owned()
}

pub unsafe fn run() {
    let mut place = [0u8; 40];
    assert!(GetCurrentDirectoryA(40, place.as_mut_ptr()) == 18 && place.starts_with(b"C:\\Benutzer\\Nutzer\0"));
    writing();
    assert!(SetCurrentDirectoryA(c"C:\\".as_ptr().cast()) == 1);
    let file = open(c"C:\\Test\\muster.bin", READ, 3).unwrap();
    let mut size = 0;
    assert!(GetFileSizeEx(file, &mut size) == 1 && size == 4 * 1024 * 1024 + 1234 && GetFileType(file) == 1);
    let mut buffer = vec![0u8; 100_000];
    let word = |i: u64| (i as u32).wrapping_mul(0x9e37_79b1).to_le_bytes();
    let (mut at, mut used) = (0u64, 0);
    loop {
        assert!(ReadFile(file, buffer.as_mut_ptr(), 100_000, &mut used, 0) == 1);
        if used == 0 {
            break;
        }
        let right = buffer[..used as usize].iter().zip(at..).all(|(&b, at)| b == word(at / 4)[at as usize % 4]);
        assert!(right, "falscher Inhalt ab {at}");
        at += u64::from(used);
    }
    assert!(at == size);
    let mut new = 0;
    assert!(SetFilePointerEx(file, -4, &mut new, 2) == 1 && new as u64 == size - 4);
    assert!(SetFilePointerEx(file, -8, &mut new, 1) == 1 && new as u64 == size - 12);
    assert!(ReadFile(file, buffer.as_mut_ptr(), 100, &mut used, 0) == 1 && used == 12);
    assert!(SetFilePointerEx(file, -1, &mut new, 0) == 0 && GetLastError() == 131);
    // Mit OVERLAPPED zählt die Stelle darin.
    let mut overlapped = order_at(4000);
    assert!(ReadFile(file, buffer.as_mut_ptr(), 4, &mut used, &raw mut overlapped as u64) == 1);
    assert!(buffer[..4] == word(1000) && overlapped[1] == 4);
    overlapped[2] = size as nt::Word;
    assert!(ReadFile(file, buffer.as_mut_ptr(), 4, &mut used, &raw mut overlapped as u64) == 0 && GetLastError() == 38);
    assert!(WriteFile(file, buffer.as_ptr(), 4, &mut used, 0) == 0 && GetLastError() == 5);
    assert!(CloseHandle(file) == 1 && CloseHandle(file) == 0);

    assert!(open(c"C:\\Test\\fehlt.txt", READ, 3) == Err(2));
    assert!(open(c"C:\\Fehlt\\fehlt.txt", READ, 3) == Err(3));
    assert!(open(c"C:\\Test", READ, 3) == Err(5));
    assert!(open(c"C:\\Test\\neu.txt", WRITE, 2) == Err(5));
    assert!(open(c"", READ, 3) == Err(3));

    let null = open(c"nul", READ | WRITE, 3).unwrap();
    assert!(WriteFile(null, buffer.as_ptr(), 5000, &mut used, 0) == 1 && used == 5000);
    assert!(ReadFile(null, buffer.as_mut_ptr(), 5000, &mut used, 0) == 1 && used == 0);
    assert!(GetFileType(null) == 2 && GetConsoleMode(null, &mut 0) == 0 && CloseHandle(null) == 1);

    assert!(GetFileAttributesA(c"C:\\Test\\".as_ptr().cast()) & 0x10 != 0);
    assert!(GetFileAttributesA(c"C:\\".as_ptr().cast()) & 0x10 != 0);
    assert!(GetFileAttributesA(c"c:/test/LEER.BIN".as_ptr().cast()) & 0x10 == 0);
    assert!(GetFileAttributesA(c"C:\\nix".as_ptr().cast()) == u32::MAX);

    // 300 Dateien, dazu `.` und `..`
    assert!(count(c"C:\\Test\\viele\\*") == 302 && count(c"C:\\Test\\viele\\*.*") == 302);
    assert!(count(c"C:\\Test\\viele\\DATEI00?.txt") == 10 && count(c"C:\\Test\\viele\\*9.t*t") == 30);
    assert!(count(c"C:\\Test\\viele\\*.exe") == 0 && count(c"C:\\Test\\muster.bin") == 1);
    let mut data = [0u32; 80];
    let search = FindFirstFileA(c"C:\\Test\\Ein*".as_ptr().cast(), data.as_mut_ptr());
    let name = base::text::slice(data.as_ptr().add(11).cast::<u8>());
    assert!(name == "Ein sehr langer Dateiname mit ÄÖÜß, der mehrere Einträge braucht.txt".as_bytes() && data[8] == 4);
    FindClose(search);
    assert!(FindFirstFileA(c"C:\\Fehlt\\*".as_ptr().cast(), data.as_mut_ptr()) == NONE && GetLastError() == 3);

    assert!(full(c"a/b\\..\\c.txt") == r"C:\a\c.txt" && full(c"C:\\..\\..\\x") == r"C:\x");
    assert!(full(c"\\y\\.\\z\\") == r"C:\y\z\" && full(c"name. .") == r"C:\name" && full(c"C:\\") == r"C:\");
    assert!(SetCurrentDirectoryA(c"Test\\viele".as_ptr().cast()) == 1);
    assert!(full(c"..\\k") == r"C:\Test\k" && full(c"c:q") == r"C:\Test\viele\q" && full(c"\\q") == r"C:\q");
    let mut place = [0u8; 40];
    assert!(GetCurrentDirectoryA(40, place.as_mut_ptr()) == 13 && place.starts_with(b"C:\\Test\\viele\0"));
    let file = open(c"datei007.txt", READ, 3).unwrap();
    assert!(ReadFile(file, buffer.as_mut_ptr(), 9, &mut used, 0) == 1 && &buffer[..used as usize] == b"007");
    assert!(SetCurrentDirectoryA(c"C:\\nix".as_ptr().cast()) == 0 && GetLastError() == 2);

    let output = GetStdHandle(-11i32 as u32);
    let text = wide("Konsole: Grüße 🚀\r\n");
    assert!(GetConsoleMode(output, &mut 0) == 1 && GetFileType(output) == 2);
    assert!(WriteConsoleW(output, text.as_ptr(), text.len() as u32 - 1, &mut used, 0) == 1);
    assert!(used as usize == text.len() - 1);
}

/// Im eigenen Ordner, der beim Start der aktuelle ist
unsafe fn writing() {
    let name = |name: &core::ffi::CStr| name.as_ptr().cast::<u8>();
    let mut used = 0;
    let mut write = |file, data: &[u8]| {
        assert!(WriteFile(file, data.as_ptr(), data.len() as u32, &mut used, 0) == 1 && used as usize == data.len());
    };
    let content = |path: &core::ffi::CStr| {
        let file = open(path, READ, 3).unwrap();
        let (mut buffer, mut used) = (vec![0u8; 1000], 0);
        assert!(ReadFile(file, buffer.as_mut_ptr(), 1000, &mut used, 0) == 1 && CloseHandle(file) == 1);
        buffer.truncate(used as usize);
        buffer
    };
    assert!(CreateDirectoryA(name(c"Neu"), 0) == 1, "{}", GetLastError());
    assert!(CreateDirectoryA(name(c"Neu"), 0) == 0 && GetLastError() == 183);
    assert!(CreateDirectoryA(name(c"fehlt\\Neu"), 0) == 0 && GetLastError() == 3);
    let path = c"Neu\\Ein Brief an Jürgen.txt";
    let file = open(path, READ | WRITE, 1).unwrap();
    assert!(open(path, READ | WRITE, 1) == Err(32) || GetLastError() == 80);
    write(file, b"Hallo Welt");
    assert!(SetFilePointerEx(file, 6, null_mut(), 0) == 1);
    write(file, b"NyuOS!");
    let mut size = 0;
    assert!(GetFileSizeEx(file, &mut size) == 1 && size == 12 && FlushFileBuffers(file) == 1);
    let times = [130_000_000_000_000_000u64, 0, 131_000_000_000_000_000];
    assert!(SetFileTime(file, &times[0], core::ptr::null(), &times[2]) == 1);
    let mut now = [0u64; 3];
    assert!(GetFileTime(file, &mut now[0], &mut now[1], &mut now[2]) == 1);
    // FAT kennt nur gerade Sekunden, beim Anlegen genauer.
    assert!(now[0].abs_diff(times[0]) < 20_000_000 && now[2].abs_diff(times[2]) < 20_000_000, "{now:?}");
    assert!(DeleteFileA(name(path)) == 0 && GetLastError() == 32);
    assert!(CloseHandle(file) == 1 && content(path) == b"Hallo NyuOS!");
    assert!(open(path, READ, 1) == Err(80) && RemoveDirectoryA(name(c"Neu")) == 0 && GetLastError() == 145);

    // Anlegen meldet, ob es die Datei schon gab.
    CloseHandle(open(path, READ, 4).unwrap());
    assert!(GetLastError() == 183);
    CloseHandle(open(c"Neu\\b.txt", WRITE, 4).unwrap());
    assert!(GetLastError() == 0);
    assert!(MoveFileA(name(path), name(c"Neu\\b.txt")) == 0 && GetLastError() == 183);
    assert!(MoveFileExA(name(path), name(c"Neu\\b.txt"), 1) == 1 && content(c"NEU\\B.TXT") == b"Hallo NyuOS!");
    assert!(GetFileAttributesA(name(path)) == u32::MAX);
    assert!(CopyFileA(name(c"Neu\\b.txt"), name(c"Neu\\c.txt"), 1) == 1);
    assert!(CopyFileA(name(c"Neu\\b.txt"), name(c"Neu\\c.txt"), 1) == 0 && GetLastError() == 80);
    assert!(CopyFileA(name(c"C:\\Test\\muster.bin"), name(c"Neu\\groß.bin"), 0) == 1);
    let file = open(c"Neu\\groß.bin", READ | WRITE, 3).unwrap();
    assert!(GetFileSizeEx(file, &mut size) == 1 && size == 4 * 1024 * 1024 + 1234);
    assert!(SetFilePointerEx(file, 100, null_mut(), 0) == 1 && SetEndOfFile(file) == 1);
    assert!(GetFileSizeEx(file, &mut size) == 1 && size == 100 && CloseHandle(file) == 1);
    assert!(MoveFileA(name(c"Neu"), name(c"Alt")) == 1 && content(c"Alt\\c.txt") == b"Hallo NyuOS!");
    assert!(MoveFileA(name(c"Alt"), name(c"Alt\\darin")) == 0);

    // Schreibgeschützt heißt: nicht ändern und nicht löschen.
    assert!(SetFileAttributesA(name(c"Alt\\c.txt"), 1) == 1 && GetFileAttributesA(name(c"Alt\\c.txt")) & 1 == 1);
    assert!(open(c"Alt\\c.txt", WRITE, 3) == Err(5) && DeleteFileA(name(c"Alt\\c.txt")) == 0 && GetLastError() == 5);
    assert!(SetFileAttributesA(name(c"Alt\\c.txt"), 0x80) == 1);
    for file in [c"Alt\\b.txt", c"Alt\\c.txt", c"Alt\\groß.bin"] {
        assert!(DeleteFileA(name(file)) == 1, "{file:?}: {}", GetLastError());
    }
    assert!(RemoveDirectoryA(name(c"Alt")) == 1 && GetFileAttributesA(name(c"Alt")) == u32::MAX);
    assert!(DeleteFileA(name(c"C:\\Windows\\System32\\kernel32.dll")) == 0 && matches!(GetLastError(), 5 | 32));

    // Ordner für Zwischendateien
    let (mut folder, mut file) = ([0u8; 260], [0u8; 260]);
    assert!(GetTempPathA(260, folder.as_mut_ptr()) == 38 && folder[37] == b'\\', "{:?}", core::str::from_utf8(&folder));
    assert!(GetTempFileNameA(folder.as_ptr(), name(c"abcd"), 0, file.as_mut_ptr()) != 0 && file[38..41] == *b"abc");
    assert!(GetFileAttributesA(file.as_ptr()) != u32::MAX && DeleteFileA(file.as_ptr()) == 1);
    let handle = CreateFileA(file.as_ptr(), WRITE, 0, 0, 2, 0x400_0000, 0);
    assert!(handle != NONE && CloseHandle(handle) == 1 && GetFileAttributesA(file.as_ptr()) == u32::MAX);
    let mut free = [0; 3];
    assert!(GetDiskFreeSpaceExA(core::ptr::null(), &mut free[0], &mut free[1], &mut free[2]) == 1);
    assert!(free[0] == free[2] && free[0] > 1 << 20 && free[1] > free[0], "{free:?}");
    CloseHandle(open(c"gepr\u{fc}ft.txt", WRITE, 2).unwrap());
}
