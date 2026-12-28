// SPDX-License-Identifier: GPL-2.0-or-later
//! Alte Funktionen, ohne die viele Programme nicht starten: Atome, Zeiger prüfen, Dateien wie unter 16 Bit, INI-Abschnitte.
//! Läuft genauso auf echtem Windows, `elder.txt` ist von dort.
use alloc::{format, string::String, vec, vec::Vec};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn GetModuleHandleA(name: *const u8) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn SetLastError(error: u32);
    fn AddAtomA(name: *const u8) -> u16;
    fn AddAtomW(name: *const u16) -> u16;
    fn FindAtomA(name: *const u8) -> u16;
    fn DeleteAtom(atom: u16) -> u16;
    fn GetAtomNameA(atom: u16, buffer: *mut u8, size: i32) -> u32;
    fn GetAtomNameW(atom: u16, buffer: *mut u16, size: i32) -> u32;
    fn VirtualAlloc(start: u64, size: u64, kind: u32, protection: u32) -> u64;
    fn VirtualProtect(start: u64, size: u64, protection: u32, old: *mut u32) -> i32;
    fn VirtualFree(start: u64, size: u64, kind: u32) -> i32;
    fn IsBadWritePtr(start: usize, length: usize) -> i32;
    fn IsBadCodePtr(start: usize) -> i32;
    fn IsBadStringPtrA(text: usize, most: usize) -> i32;
    fn IsBadStringPtrW(text: usize, most: usize) -> i32;
    fn GetTempPathA(size: u32, buffer: *mut u8) -> u32;
    fn DeleteFileA(name: *const u8) -> i32;
    fn GetVolumePathNameA(name: *const u8, buffer: *mut u8, size: u32) -> i32;
    fn GetLongPathNameA(name: *const u8, buffer: *mut u8, size: u32) -> u32;
    fn WritePrivateProfileStructA(section: *const u8, key: *const u8, data: *const u8, size: u32, file: *const u8) -> i32;
    fn GetPrivateProfileStructA(section: *const u8, key: *const u8, data: *mut u8, size: u32, file: *const u8) -> i32;
    fn GetPrivateProfileStringA(section: *const u8, key: *const u8, default: *const u8, buffer: *mut u8, size: u32, file: *const u8) -> u32;
    fn WritePrivateProfileSectionA(section: *const u8, lines: *const u8, file: *const u8) -> i32;
    fn GetPrivateProfileSectionA(section: *const u8, buffer: *mut u8, size: u32, file: *const u8) -> u32;
    fn GetPrivateProfileSectionNamesA(buffer: *mut u8, size: u32, file: *const u8) -> u32;
}
// Bei 32 Bit verlöre ein gewöhnlicher Import den Unterstrich.
macro_rules! old {
    ($($name:ident($($arg:ident: $kind:ty),*) -> $result:ty;)*) => { $(
        unsafe fn $name($($arg: $kind),*) -> $result {
            let at = GetProcAddress(GetModuleHandleA(c"kernel32.dll".as_ptr().cast()), concat!(stringify!($name), "\0").as_ptr()) as usize;
            assert!(at != 0, stringify!($name));
            core::mem::transmute::<usize, unsafe extern "system" fn($($kind),*) -> $result>(at)($($arg),*)
        }
    )* };
}
old! {
    _lcreat(name: *const u8, attributes: i32) -> i32;
    _lopen(name: *const u8, mode: i32) -> i32;
    _lclose(file: i32) -> i32;
    _lread(file: i32, buffer: *mut u8, length: u32) -> u32;
    _lwrite(file: i32, buffer: *const u8, length: u32) -> u32;
    _hread(file: i32, buffer: *mut u8, length: i32) -> i32;
    _hwrite(file: i32, buffer: *const u8, length: i32) -> i32;
    _llseek(file: i32, distance: i32, from: i32) -> i32;
}
/// Ergebnis und Fehler danach, 7 heißt: keiner gesetzt
unsafe fn after<T>(call: impl FnOnce() -> T) -> (T, u32) {
    SetLastError(7);
    let result = call();
    (result, GetLastError())
}
fn shown(bytes: &[u8]) -> String {
    bytes.iter().map(|&b| if b == 0 { '|' } else if b.is_ascii_graphic() || b == b' ' { b.into() } else { '~' }).collect()
}
unsafe fn atoms(out: &mut String) {
    let first = AddAtomA(c"NyuAtom eins".as_ptr().cast());
    *out += &format!("Atom {} {}\n", first >= 0xc000, AddAtomA(c"nyuatom EINS".as_ptr().cast()) == first);
    let long = |count: usize| -> Vec<u8> { core::iter::repeat_n(b'a', count).chain([0]).collect() };
    for name in ["", "#", "#12", "#0012", "#0", "#49151", "#49152", "#65536", "#1x", "NyuAtom fehlt"] {
        let text: Vec<u8> = name.bytes().chain([0]).collect();
        let (found, error) = after(|| FindAtomA(text.as_ptr()));
        let (atom, wrong) = after(|| AddAtomA(text.as_ptr()));
        let number = |atom: u16| if atom >= 0xc000 { "Atom".into() } else { format!("{atom}") };
        *out += &format!("  '{name}' finden {} {error} neu {} {wrong}\n", number(found), number(atom));
        DeleteAtom(atom);
    }
    for count in [255, 256] {
        let text = long(count);
        let (atom, error) = after(|| AddAtomA(text.as_ptr()));
        *out += &format!("  {count} Zeichen {} {error}\n", atom >= 0xc000);
        DeleteAtom(atom);
    }
    for number in [0usize, 5, 0xbfff, 0xc000] {
        let (atom, error) = after(|| AddAtomW(number as *const u16));
        *out += &format!("  Zahl {number:x}: {atom:x} {error}\n");
    }
    for (what, atom) in [("eins", first), ("12", 12), ("0", 0), ("falsch", 0xfff0)] {
        for size in [-1, 0, 1, 2, 3, 12, 13, 14] {
            let (mut narrow, mut wide) = ([b'x'; 16], [b'x' as u16; 16]);
            let (count, error) = after(|| GetAtomNameA(atom, narrow.as_mut_ptr(), size));
            let (units, wrong) = after(|| GetAtomNameW(atom, wide.as_mut_ptr(), size));
            // Hinter der 0 kann Windows schon Zeichen hinterlassen haben.
            let end = if count == 0 { 1 } else { count as usize + 1 };
            *out += &format!("  Name {what} {size}: {count} {error} {} {units} {wrong}\n", shown(&narrow[..end]));
        }
    }
    for (what, atom) in [("eins", first), ("eins", first), ("eins", first), ("12", 12), ("0", 0), ("falsch", 0xfff0)] {
        let (result, error) = after(|| DeleteAtom(atom));
        *out += &format!("  weg {what}: {result} {error}, da {}\n", FindAtomA(c"NyuAtom eins".as_ptr().cast()) != 0);
    }
}
unsafe fn pointers(out: &mut String) {
    const PAGE: usize = 0x1000;
    let start = VirtualAlloc(0, 4 * PAGE as u64, 0x2000, 1) as usize;
    VirtualAlloc(start as u64, 2 * PAGE as u64, 0x1000, 4);
    core::ptr::write_bytes(start as *mut u8, b'a', 2 * PAGE);
    let end = start + 2 * PAGE;
    ((end - 9) as *mut u8).write(0);
    let mut old = 0;
    let line = |out: &mut String, what: &str| {
        *out += &format!("Zeiger {what}: Code {} {}", IsBadCodePtr(start), IsBadCodePtr(end));
        for (at, length) in [(start, 0), (0, 0), (0, 1), (start, 2 * PAGE), (start, 2 * PAGE + 1), (end - 1, 1), (end, 0), (end, 1), (start, usize::MAX)] {
            *out += &format!(" {}", IsBadWritePtr(at, length));
        }
        *out += " Text";
        for (at, length) in [(0, 0), (0, 1), (start, 0), (start, 5), (start, 3 * PAGE), (end - 4, 4), (end - 4, 5), (end - 4, 2), (end - 4, 3)] {
            *out += &format!(" {}{}", IsBadStringPtrA(at, length), IsBadStringPtrW(at, length));
        }
        *out += "\n";
    };
    line(out, "frei");
    for protection in [2, 0x20, 0x40, 1] {
        VirtualProtect((start + PAGE) as u64, PAGE as u64, protection, &mut old);
        line(out, &format!("{protection:x}"));
    }
    VirtualFree(start as u64, 0, 0x8000);
}
unsafe fn files(out: &mut String, name: *const u8) {
    let mut data = [b'.'; 12];
    let (file, error) = after(|| _lopen(name, 0));
    *out += &format!("Datei fehlt {file} {error}\n");
    let file = _lcreat(name, 0);
    *out += &format!("  neu {} schreiben {} {} {}\n", file != -1, _lwrite(file, b"abcdefgh".as_ptr(), 8), _hwrite(file, b"ij".as_ptr(), 2), _llseek(file, 0, 1));
    *out += &format!("  Stelle {} lesen {}", _llseek(file, -3, 2), _lread(file, data.as_mut_ptr(), 12));
    *out += &format!(" {} kürzen {} {}", shown(&data), _llseek(file, 4, 0), _lwrite(file, data.as_ptr(), 0));
    *out += &format!(" Ende {}\n", _llseek(file, 0, 2));
    for mode in [0, 1, 2, 3, 0x10, 0x20, 0x30, 0x40, 0x50, 0x12] {
        let (other, error) = after(|| _lopen(name, mode));
        *out += &format!("  daneben {mode:x}: {} {error}\n", other != -1);
        _lclose(other);
    }
    *out += &format!("  zu {} {}", _lclose(file), _lclose(file));
    for mode in 0..4 {
        let file = _lopen(name, mode);
        let (count, wrong) = after(|| _hread(file, data.as_mut_ptr(), 2));
        let (written, bad) = after(|| _hwrite(file, b"zz".as_ptr(), 2));
        *out += &format!(" | {mode}: {} {count} {wrong} {written} {bad}", file != -1);
        _lclose(file);
    }
    *out += "\n";
}
unsafe fn profiles(out: &mut String, name: *const u8) {
    let (section, key, null) = (c"Teil".as_ptr().cast(), c"Daten".as_ptr().cast(), core::ptr::null());
    let mut data = [0u8; 64];
    *out += &format!("INI {}", WritePrivateProfileStructA(section, key, [1, 0xab, 0xff].as_ptr(), 3, name));
    let count = GetPrivateProfileStringA(section, key, null, data.as_mut_ptr(), 64, name) as usize;
    *out += &format!(" {count} {}\n", shown(&data[..count]));
    for size in [2, 3, 4] {
        data.fill(9);
        let (result, error) = after(|| GetPrivateProfileStructA(section, key, data.as_mut_ptr(), size, name));
        *out += &format!("  holen {size}: {result} {error} {:x?}\n", &data[..4]);
    }
    let (result, _) = after(|| WritePrivateProfileSectionA(c"Neu".as_ptr().cast(), b"a=1\0b = 2\0ohne\0c=\0\0".as_ptr(), name));
    *out += &format!("  Teil {result}\n");
    let _ = WritePrivateProfileSectionA(section, b"nur=dies\0\0".as_ptr(), name);
    for size in [0u32, 1, 2, 3, 6, 10, 19, 20, 21, 22, 23, 40] {
        let mut lists = [vec![b'.'; 40], vec![b'.'; 40]];
        let counts = [GetPrivateProfileSectionA(c"Neu".as_ptr().cast(), lists[0].as_mut_ptr(), size, name),
            GetPrivateProfileSectionNamesA(lists[1].as_mut_ptr(), size, name)];
        *out += &format!("  Liste {size}: {} {} {} {}\n", counts[0], shown(&lists[0][..26]), counts[1], shown(&lists[1][..12]));
    }
}
unsafe fn paths(out: &mut String) {
    for (name, size) in [(c"C:\\Windows\\System32", 9), (c"C:\\Windows\\System32", 4), (c"C:\\Windows\\System32", 3), (c"C:\\gibt es nicht\\x", 9), (c"", 9)] {
        let mut data = [b'.'; 12];
        let (result, error) = after(|| GetVolumePathNameA(name.as_ptr().cast(), data.as_mut_ptr(), size));
        let error = if result == 0 { error } else { 0 };
        *out += &format!("Laufwerk {} {size}: {result} {error} {}\n", name.to_str().unwrap_or_default(), if result != 0 { shown(&data[..4]) } else { String::new() });
    }
    for size in [0, 10, 11, 12] {
        let mut data = [b'.'; 12];
        let (result, error) = after(|| GetLongPathNameA(c"C:\\Windows".as_ptr().cast(), data.as_mut_ptr(), size));
        *out += &format!("lang {size}: {result} {error} {}\n", shown(&data).to_lowercase());
    }
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAddAtomA(name: *const u8) -> u16;
    fn GlobalFindAtomA(name: *const u8) -> u16;
    fn GlobalDeleteAtom(atom: u16) -> u16;
    fn GlobalGetAtomNameA(atom: u16, buffer: *mut u8, size: i32) -> u32;
}
/// Die gemeinsamen. Auf dem echten Windows bleiben sie aus dem Spiel, dort sähen sie alle anderen Programme.
pub unsafe fn shared() {
    let (name, same) = (c"Nyu gemeinsam".as_ptr().cast(), c"NYU GEMEINSAM".as_ptr().cast());
    assert!(after(|| GlobalFindAtomA(name)) == (0, 2) && FindAtomA(name) == 0);
    let atom = GlobalAddAtomA(name);
    assert!(atom >= 0xc000 && GlobalAddAtomA(same) == atom && GlobalFindAtomA(same) == atom && FindAtomA(name) == 0);
    let mut data = [b'x'; 20];
    assert!(GlobalGetAtomNameA(atom, data.as_mut_ptr(), 20) == 13 && data.starts_with(b"Nyu gemeinsam\0"));
    // Am echten Windows gemessen: Der Anfang kommt an, gemeldet wird trotzdem ein Fehler.
    assert!(after(|| GlobalGetAtomNameA(atom, data.as_mut_ptr(), 4)) == (0, 234) && data.starts_with(b"Nyu\0"));
    assert!(after(|| GlobalDeleteAtom(atom)) == (0, 7) && GlobalFindAtomA(name) == atom);
    assert!(after(|| GlobalDeleteAtom(atom)) == (0, 7) && GlobalFindAtomA(name) == 0);
    assert!(after(|| GlobalDeleteAtom(atom)) == (0, 6) && after(|| GlobalGetAtomNameA(atom, data.as_mut_ptr(), 9)) == (0, 6));
    assert!(GlobalAddAtomA(c"#77".as_ptr().cast()) == 77 && after(|| GlobalAddAtomA(c"".as_ptr().cast())) == (0, 123));
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    atoms(&mut out);
    pointers(&mut out);
    let mut folder = vec![0u8; 300];
    let length = GetTempPathA(300, folder.as_mut_ptr()) as usize;
    folder.truncate(length);
    for (last, act) in [("nyu-elder.tmp\0", files as unsafe fn(&mut String, *const u8)), ("nyu-elder.ini\0", profiles)] {
        let name = [&folder[..], last.as_bytes()].concat();
        DeleteFileA(name.as_ptr());
        act(&mut out, name.as_ptr());
        DeleteFileA(name.as_ptr());
    }
    paths(&mut out);
    out
}
