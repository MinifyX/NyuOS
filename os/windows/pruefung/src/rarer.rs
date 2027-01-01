// SPDX-License-Identifier: GPL-2.0-or-later
//! Seltenere Funktionen, ohne die Git, Node.js, VLC und Discord gar nicht erst starten. Läuft genauso auf echtem Windows,
//! `rarer.txt` stammt von dort.
use crate::wide;
use alloc::{format, string::String, vec, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

const ERROR: fn() -> u32 = || unsafe { GetLastError() };

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn CreateDirectoryW(name: *const u16, security: nt::Word) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn GetFileInformationByHandleEx(file: nt::Word, class: u32, data: *mut u8, length: u32) -> i32;
    fn VirtualAlloc(address: nt::Word, size: usize, kind: u32, protection: u32) -> *mut u8;
    fn VirtualProtect(address: *mut u8, size: usize, protection: u32, old: *mut u32) -> i32;
    fn GetModuleHandleW(name: *const u16) -> nt::Word;
    fn LoadLibraryW(name: *const u16) -> nt::Word;
    fn GetProcAddress(library: nt::Word, name: *const u8) -> nt::Word;
    fn SetLastError(error: u32);
    fn GetCurrentProcess() -> nt::Word;
    fn GetCurrentThread() -> nt::Word;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: nt::Word, action: u32, flags: u32, template: nt::Word) -> nt::Word;
    fn WriteFile(file: nt::Word, from: *const u8, size: u32, written: *mut u32, overlapped: nt::Word) -> i32;
    fn CloseHandle(handle: nt::Word) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, to: *mut u16) -> u32;
    fn GetSystemDirectoryW(to: *mut u16, size: u32) -> u32;
    fn GetSystemTimeAdjustment(change: *mut u32, each: *mut u32, off: *mut i32) -> i32;
    fn IsValidLocaleName(name: *const u16) -> i32;
    fn IsValidLanguageGroup(group: u32, flags: u32) -> i32;
    fn GetSystemDefaultLocaleName(name: *mut u16, size: i32) -> i32;
    fn GetProcessGroupAffinity(process: nt::Word, count: *mut u16, groups: *mut u16) -> i32;
    fn SetThreadGroupAffinity(thread: nt::Word, new: *const Group, old: *mut Group) -> i32;
    fn GetThreadIdealProcessorEx(thread: nt::Word, processor: *mut [u8; 4]) -> i32;
    fn SetThreadIdealProcessorEx(thread: nt::Word, new: *const [u8; 4], old: *mut [u8; 4]) -> i32;
    fn GetBinaryTypeW(name: *const u16, kind: *mut u32) -> i32;
    fn EnumSystemLocalesA(work: unsafe extern "system" fn(*const u8) -> i32, flags: u32) -> i32;
    fn EnumTimeFormatsEx(work: unsafe extern "system" fn(*const u16, nt::SignedWord) -> i32, name: *const u16, flags: u32, value: nt::SignedWord) -> i32;
    fn EnumDateFormatsExEx(work: unsafe extern "system" fn(*const u16, u32, nt::SignedWord) -> i32, name: *const u16, flags: u32, value: nt::SignedWord) -> i32;
    fn EnumCalendarInfoExEx(work: unsafe extern "system" fn(*const u16, u32, *const u16, nt::SignedWord) -> i32, name: *const u16, calendar: u32, reserved: nt::Word, kind: u32, value: nt::SignedWord) -> i32;
    fn EnumCalendarInfoW(work: unsafe extern "system" fn(*const u16) -> i32, locale: u32, calendar: u32, kind: u32) -> i32;
    fn FindStringOrdinal(how: u32, text: *const u16, length: i32, part: *const u16, part_length: i32, ignore: i32) -> i32;
    fn FindNLSStringEx(name: *const u16, flags: u32, text: *const u16, length: i32, part: *const u16, part_length: i32, found: *mut i32, version: nt::Word, reserved: nt::Word, handle: nt::SignedWord) -> i32;
    fn IdnToAscii(flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32;
    fn IdnToUnicode(flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32;
    fn VirtualAllocExNuma(process: nt::Word, address: nt::Word, size: usize, kind: u32, protection: u32, node: u32) -> *mut u8;
    fn VirtualFree(address: *mut u8, size: usize, kind: u32) -> i32;
    fn GetPackageFullName(process: nt::Word, length: *mut u32, name: *mut u16) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-path-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn PathCchRemoveExtension(path: *mut u16, room: usize) -> u32;
    fn PathCchRemoveBackslash(path: *mut u16, room: usize) -> u32;
}
#[bridge::import]
#[link(name = "dbghelp", kind = "raw-dylib")]
extern "system" {
    fn UnDecorateSymbolName(name: *const u8, to: *mut u8, size: u32, flags: u32) -> u32;
    fn ImageDirectoryEntryToData(module: nt::Word, mapped: u8, entry: u16, size: *mut u32) -> *const u8;
}
#[bridge::import]
#[link(name = "rpcrt4", kind = "raw-dylib")]
extern "system" {
    fn UuidFromStringA(text: *const u8, id: *mut [u8; 16]) -> u32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn CreateWindowExW(ex_style: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: nt::Word, menu: nt::Word, module: nt::Word, value: nt::Word) -> nt::Word;
    fn DestroyWindow(window: nt::Word) -> i32;
    fn GetWindowInfo(window: nt::Word, info: *mut Info) -> i32;
    fn GetWindowRect(window: nt::Word, area: *mut [i32; 4]) -> i32;
    fn GetClientRect(window: nt::Word, area: *mut [i32; 4]) -> i32;
    fn InternalGetWindowText(window: nt::Word, to: *mut u16, size: i32) -> i32;
}
#[repr(C)]
#[derive(Default)]
struct Info {
    size: u32,
    window: [i32; 4],
    client: [i32; 4],
    style: u32,
    ex_style: u32,
    active: u32,
    border: [u32; 2],
    class: u16,
    version: u16,
}
/// GROUP_AFFINITY
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Group {
    mask: nt::Word,
    number: u16,
    rest: [u16; 3],
}

unsafe fn text(at: *const u16) -> String {
    String::from_utf16_lossy(core::slice::from_raw_parts(at, (0..).take_while(|&i| *at.add(i) != 0).count()))
}
/// Sammelt, was eine Aufzählung meldet, die ersten `MOST` davon.
#[bridge::callback]
unsafe extern "system" fn first(picture: *const u16, list: nt::SignedWord) -> i32 {
    let list = &mut *(list as *mut Vec<String>);
    list.push(text(picture));
    0
}
#[bridge::callback]
unsafe extern "system" fn first_date(picture: *const u16, calendar: u32, list: nt::SignedWord) -> i32 {
    let list = &mut *(list as *mut Vec<String>);
    list.push(format!("{calendar} {}", text(picture)));
    0
}
#[bridge::callback]
unsafe extern "system" fn first_calendar(what: *const u16, calendar: u32, reserved: *const u16, list: nt::SignedWord) -> i32 {
    let list = &mut *(list as *mut Vec<String>);
    list.push(format!("{calendar} {} {}", reserved.is_null(), text(what)));
    0
}
static SEEN: AtomicU32 = AtomicU32::new(0);
#[bridge::callback]
unsafe extern "system" fn seen(name: *const u16) -> i32 {
    SEEN.fetch_add(u32::from(!name.is_null() && *name != 0), Relaxed);
    0
}
#[bridge::callback]
unsafe extern "system" fn german(name: *const u8) -> i32 {
    SEEN.fetch_add(u32::from(core::slice::from_raw_parts(name, 9) == b"00000407\0"), Relaxed);
    1
}

unsafe fn machine(out: &mut String) {
    let (mut change, mut each, mut off) = (0, 0, 7);
    let done = GetSystemTimeAdjustment(&mut change, &mut each, &mut off);
    *out += &format!("Takt der Uhr: {done} {each} {}\n", matches!(off, 0 | 1));
    for room in [0u16, 1, 4] {
        let (mut count, mut groups) = (room, [9u16; 4]);
        SetLastError(0);
        let done = GetProcessGroupAffinity(GetCurrentProcess(), &mut count, groups.as_mut_ptr());
        *out += &format!("Gruppen, Platz {room}: {done} {} {count} {}\n", ERROR(), groups[0]);
    }
    let thread = GetCurrentThread();
    for number in [0u16, 1] {
        let mut old = Group::default();
        SetLastError(0);
        let done = SetThreadGroupAffinity(thread, &Group { mask: 1, number, ..Group::default() }, &mut old);
        *out += &format!("Gruppe {number}: {done} {} {}\n", ERROR(), old.mask != 0);
        if done != 0 {
            let mut now = Group::default();
            SetThreadGroupAffinity(thread, &old, &mut now);
            *out += &format!("  vorher {} {}\n", now.mask, now.number);
        }
    }
    let mut ideal = [9; 4];
    let done = GetThreadIdealProcessorEx(thread, &mut ideal);
    *out += &format!("Lieblingsprozessor: {done} {} {}\n", ideal[0], ideal[3]);
    for new in [[0, 0, 0, 0], [0, 0, 200, 0], [1, 0, 0, 0]] {
        SetLastError(0);
        *out += &format!("  {new:?}: {} {}\n", SetThreadIdealProcessorEx(thread, &new, &mut ideal), ERROR());
    }
    let block = VirtualAllocExNuma(GetCurrentProcess(), 0, 100, 0x3000, 4, 0);
    *out += &format!("Speicher an einem Knoten: {} {}\n", !block.is_null() && *block == 0, VirtualFree(block, 0, 0x8000));
    let mut length = 0;
    *out += &format!("Paket: {} {length}\n", GetPackageFullName(GetCurrentProcess(), &mut length, core::ptr::null_mut()));
}
unsafe fn binaries(out: &mut String) {
    let mut folder = [0u16; 300];
    GetSystemDirectoryW(folder.as_mut_ptr(), 300);
    let program = text(folder.as_ptr()) + "\\cmd.exe";
    let library = text(folder.as_ptr()) + "\\kernel32.dll";
    GetTempPathW(300, folder.as_mut_ptr());
    let plain = text(folder.as_ptr()) + "nyuos-rarer.txt";
    let batch = text(folder.as_ptr()) + "nyuos-rarer.bat";
    for name in [&plain, &batch] {
        let file = CreateFileW(wide(name).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
        let mut count = 0;
        WriteFile(file, b"Hallo".as_ptr(), 5, &mut count, 0);
        CloseHandle(file);
    }
    for (what, name) in [("Programm", &program), ("Bibliothek", &library), ("Text", &plain), ("Befehle", &batch), ("fehlt", &String::from("C:\\gibt es nicht.exe"))] {
        let mut kind = 77;
        SetLastError(0);
        let done = GetBinaryTypeW(wide(name).as_ptr(), &mut kind);
        let kind = if what == "Programm" { u32::from(kind == if size_of::<usize>() == 8 { 6 } else { 0 }) } else { kind };
        *out += &format!("Art {what}: {done} {kind} {}\n", ERROR());
    }
    DeleteFileW(wide(&plain).as_ptr());
    DeleteFileW(wide(&batch).as_ptr());
}
unsafe fn languages(out: &mut String) {
    for name in ["de-DE", "DE-de", "de", "en-US", "xx-YY", "", "de-DE-1996", "zh-Hans-CN", "nix da"] {
        *out += &format!("Sprache „{name}“: {}\n", IsValidLocaleName(wide(name).as_ptr()));
    }
    *out += &format!("  nichts: {}\n", IsValidLocaleName(core::ptr::null()));
    for (group, flags) in [(1, 1), (1, 2), (17, 2), (18, 2), (0, 2), (1, 0), (1, 3)] {
        SetLastError(0);
        *out += &format!("Sprachgruppe {group} {flags}: {} {}\n", IsValidLanguageGroup(group, flags), ERROR());
    }
    let mut name = [0u16; 85];
    for size in [85, 3] {
        SetLastError(0);
        let count = GetSystemDefaultLocaleName(name.as_mut_ptr(), size);
        *out += &format!("System, Platz {size}: {count} {} {}\n", ERROR(), text(name.as_ptr()));
    }
    SEEN.store(0, Relaxed);
    *out += &format!("Alle: {} {}\n", EnumSystemLocalesA(german, 1), SEEN.load(Relaxed));
    for name in ["de-DE", "en-US", "fr-FR", "ja-JP", ""] {
        for flags in [0, 2, 1, 0x8000_0000] {
            let mut list: Vec<String> = Vec::new();
            SetLastError(0);
            let done = EnumTimeFormatsEx(first, wide(name).as_ptr(), flags, (&raw mut list) as nt::SignedWord);
            *out += &format!("Zeit „{name}“ {flags:x}: {done} {} {list:?}\n", ERROR());
        }
        for flags in [1, 2, 8, 0x80, 0x8000_0001, 3, 0x100] {
            let mut list: Vec<String> = Vec::new();
            SetLastError(0);
            let done = EnumDateFormatsExEx(first_date, wide(name).as_ptr(), flags, (&raw mut list) as nt::SignedWord);
            *out += &format!("Datum „{name}“ {flags:x}: {done} {} {list:?}\n", ERROR());
        }
        for (calendar, kind) in [(1, 1), (1, 5), (1, 6), (1, 7), (1, 0x15), (0xffff_ffff, 1), (77, 1), (1, 0x999)] {
            let mut list: Vec<String> = Vec::new();
            SetLastError(0);
            let done = EnumCalendarInfoExEx(first_calendar, wide(name).as_ptr(), calendar, 0, kind, (&raw mut list) as nt::SignedWord);
            *out += &format!("Kalender „{name}“ {calendar:x} {kind:x}: {done} {} {list:?}\n", ERROR());
        }
    }
    SEEN.store(0, Relaxed);
    *out += &format!("Kalender, alt: {} {}\n", EnumCalendarInfoW(seen, 0x407, 1, 7), SEEN.load(Relaxed));
}
unsafe fn searches(out: &mut String) {
    const FROM_START: u32 = 0x40_0000;
    const FROM_END: u32 = 0x80_0000;
    const AT_START: u32 = 0x10_0000;
    const AT_END: u32 = 0x20_0000;
    for (whole, part) in [("Hallo Welt, hallo", "hallo"), ("Hallo Welt, hallo", "HALLO"), ("Straße", "SS"), ("Ärger", "arg"), ("abc", ""), ("", "a"), ("abcabc", "abc"), ("a-b", "ab"), ("Größe", "öß")] {
        let (a, b) = (wide(whole), wide(part));
        let mut line = format!("„{part}“ in „{whole}“:");
        for how in [FROM_START, FROM_END, AT_START, AT_END] {
            for ignore in [0, 1] {
                line += &format!(" {}", FindStringOrdinal(how, a.as_ptr(), -1, b.as_ptr(), -1, ignore));
            }
        }
        line += " |";
        for how in [FROM_START, FROM_END, AT_START, AT_END] {
            for ignore in [0, 1, 0x10, 2] {
                let mut count = -1;
                let at = FindNLSStringEx(core::ptr::null(), how | ignore, a.as_ptr(), -1, b.as_ptr(), -1, &mut count, 0, 0, 0);
                line += &format!(" {at}+{}", if at < 0 { 0 } else { count });
            }
        }
        *out += &(line + "\n");
    }
    for (how, a) in [(0, "a"), (1, "a"), (FROM_START, "")] {
        SetLastError(0);
        let text = wide(a);
        let from = if a.is_empty() { core::ptr::null() } else { text.as_ptr() };
        *out += &format!("Suche {how:x}: {} {}\n", FindStringOrdinal(how, from, -1, from, -1, 0), ERROR());
    }
}
unsafe fn names(out: &mut String) {
    for name in ["bücher.de", "www.nyuos.de", "BÜCHER.De", "mañana.com", "你好.example", "ü", "a..b", "", ".de", "-a.de", "straße.de", "a b.de", "xn--bcher-kva.de", "faß.ελ", "über。de", "b_c.de"] {
        let mut line = format!("Adresse „{name}“:");
        for flags in [0, 1, 2] {
            let mut to = [0u16; 300];
            SetLastError(0);
            let count = IdnToAscii(flags, wide(name).as_ptr(), -1, to.as_mut_ptr(), 300);
            line += &format!(" {count} {} „{}“", if count == 0 { ERROR() } else { 0 }, text(to.as_ptr()));
        }
        *out += &(line + "\n");
    }
    for name in ["xn--bcher-kva.de", "XN--BCHER-KVA.de", "xn--6qq79v.example", "nyuos.de", "xn--", "xn--ü.de", "xn--a-.de", "Xn--tda"] {
        let mut to = [0u16; 300];
        SetLastError(0);
        let count = IdnToUnicode(0, wide(name).as_ptr(), -1, to.as_mut_ptr(), 300);
        *out += &format!("Zurück „{name}“: {count} {} „{}“\n", if count == 0 { ERROR() } else { 0 }, text(to.as_ptr()));
    }
    SetLastError(0);
    let from = wide("bücher.de");
    let needed = IdnToAscii(0, from.as_ptr(), 9, core::ptr::null_mut(), 0);
    let mut small = [0u16; 4];
    *out += &format!("Platz: {needed} {} {}\n", IdnToAscii(0, from.as_ptr(), -1, small.as_mut_ptr(), 4), ERROR());
}
unsafe fn paths(out: &mut String) {
    for path in ["", "a", "a.txt", "a.b.txt", r"C:\a.b\c", r"C:\a\", r"C:\", r"\", r"a\", r"\\r\f\", "a.", ".a", r"C:\x\a.b c", r"\\?\C:\", r"a\\"] {
        let run = |act: unsafe extern "system" fn(*mut u16, usize) -> u32, room: usize| {
            let mut to = [0u16; 64];
            let from = wide(path);
            to[..from.len()].copy_from_slice(&from);
            let answer = act(to.as_mut_ptr(), room);
            format!("{answer:x} „{}“", text(to.as_ptr()))
        };
        #[bridge::callback]
        unsafe extern "system" fn extension(path: *mut u16, room: usize) -> u32 {
            PathCchRemoveExtension(path, room)
        }
        #[bridge::callback]
        unsafe extern "system" fn slash(path: *mut u16, room: usize) -> u32 {
            PathCchRemoveBackslash(path, room)
        }
        *out += &format!("Pfad „{path}“: {} {} {} {}\n", run(extension, 64), run(slash, 64), run(extension, 2), run(slash, 2));
    }
}
unsafe fn symbols(out: &mut String) {
    for (name, size) in [("main", 100), ("main", 3), ("_plain@8", 100), ("", 100)] {
        let mut to = [0u8; 100];
        let count = UnDecorateSymbolName(format!("{name}\0").as_ptr(), to.as_mut_ptr(), size, 0);
        *out += &format!("Name „{name}“ {size}: {count} „{}“\n", String::from_utf8_lossy(&to[..to.iter().position(|&c| c == 0).unwrap_or(0)]));
    }
    extern "C" {
        static __ImageBase: u8;
    }
    let mut size = 0;
    let base = (&raw const __ImageBase) as nt::Word;
    let imports = ImageDirectoryEntryToData(base, 1, 1, &mut size);
    *out += &format!("Liste der Bibliotheken: {} {}\n", imports as nt::Word > base, size > 0);
    *out += &format!("Liste ohne Inhalt: {} {size}\n", ImageDirectoryEntryToData(base, 1, 15, &mut size).is_null());
    for text in ["6b29fc40-ca47-1067-b31d-00dd010662da\0", "6B29FC40-CA47-1067-B31D-00DD010662DA\0", "{6b29fc40-ca47-1067-b31d-00dd010662da}\0", "nein\0"] {
        let mut id = [0; 16];
        *out += &format!("Kennung „{}“: {} {id:x?}\n", text.trim_end_matches('\0'), UuidFromStringA(text.as_ptr(), &mut id));
    }
}
unsafe fn windows(out: &mut String) {
    const POPUP: u32 = 0x8000_0000;
    const OVERLAPPED: u32 = 0xcf_0000;
    for (what, style) in [("ohne Rahmen", POPUP), ("mit Rahmen", OVERLAPPED), ("dünner Rand", POPUP | 0x80_0000)] {
        let window = CreateWindowExW(0x80, wide("Static").as_ptr(), wide("Ein Titel").as_ptr(), style, 40, 50, 300, 200, 0, 0, 0, 0);
        let mut info = Info { size: size_of::<Info>() as u32, ..Info::default() };
        let done = GetWindowInfo(window, &mut info);
        let (mut frame, mut client) = ([0; 4], [0; 4]);
        GetWindowRect(window, &mut frame);
        GetClientRect(window, &mut client);
        let inside = [info.client[2] - info.client[0], info.client[3] - info.client[1]] == [client[2], client[3]];
        *out += &format!("Fenster {what}: {done} {} {inside} {:x} {:x} {} {} {}\n", info.window == frame, info.style, info.ex_style, info.active, info.class != 0,
            info.border.iter().all(|&side| side as i32 == info.client[0] - info.window[0]) || what == "mit Rahmen");
        let mut name = vec![0u16; 50];
        *out += &format!("  Titel: {} „{}“ {}\n", InternalGetWindowText(window, name.as_mut_ptr(), 50), text(name.as_ptr()), InternalGetWindowText(window, name.as_mut_ptr(), 4));
        DestroyWindow(window);
    }
    SetLastError(0);
    *out += &format!("Kein Fenster: {} {}\n", GetWindowInfo(0x1234_0000, &mut Info { size: size_of::<Info>() as u32, ..Info::default() }), ERROR());
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtQueryDirectoryFile(file: nt::Word, event: nt::Word, routine: nt::Word, context: nt::Word, result: *mut [nt::Word; 2], buffer: *mut u8, length: u32, class: u32,
        single: u8, pattern: nt::Word, restart: u8) -> u32;
}
/// Git liest Ordner gleich über die `ntdll`, mit mehr Angaben als die üblichen.
unsafe fn folders(out: &mut String) {
    let mut place = [0u16; 300];
    GetTempPathW(300, place.as_mut_ptr());
    let folder = format!("{}nyu-liste", text(place.as_ptr()));
    CreateDirectoryW(wide(&folder).as_ptr(), 0);
    let files = ["eins.txt", "zwei und noch viel länger.txt", "ü.dat"].map(|name| wide(&format!("{folder}\\{name}")));
    for (at, file) in files.iter().enumerate() {
        let file = CreateFileW(file.as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
        WriteFile(file, [7; 9].as_ptr(), 3 * at as u32, &mut 0, 0);
        CloseHandle(file);
    }
    let open = || CreateFileW(wide(&folder).as_ptr(), 0x10_0001, 7, 0, 3, 0x200_0000, 0);
    // Art, Anfang des Namens
    let read = |buffer: &[u64], start: usize| {
        let (mut names, mut at) = (Vec::new(), 0);
        loop {
            let head = buffer.as_ptr().cast::<u8>().add(at);
            let number = |place: usize| head.add(place).cast::<u32>().read_unaligned();
            let length = number(if start == 12 { 8 } else { 60 }) as usize;
            let name = String::from_utf16_lossy(&(0..length / 2).map(|i| head.add(start + 2 * i).cast::<u16>().read_unaligned()).collect::<Vec<_>>());
            let more = if start == 12 || name.starts_with('.') { String::new() } else { format!(" {} {:x}", number(40), number(56) & 0x10) };
            let id = match start { 80 => number(72) != 0, 104 => number(96) != 0, _ => true };
            names.push(format!("{name}{more} {id}"));
            match number(0) { 0 => break, next => at += next as usize }
        }
        names.sort();
        names.join("|")
    };
    for (class, start) in [(1, 64), (2, 68), (3, 94), (12, 12), (37, 104), (38, 80)] {
        let (handle, mut buffer, mut result) = (open(), vec![0u64; 300], [0; 2]);
        let status = NtQueryDirectoryFile(handle, 0, 0, 0, &mut result, buffer.as_mut_ptr().cast(), 2400, class, 0, 0, 0);
        *out += &format!("Liste {class}: {status:x} {}\n", read(&buffer, start));
        let after = NtQueryDirectoryFile(handle, 0, 0, 0, &mut result, buffer.as_mut_ptr().cast(), 2400, class, 0, 0, 0);
        let again = NtQueryDirectoryFile(handle, 0, 0, 0, &mut result, buffer.as_mut_ptr().cast(), 2400, class, 1, 0, 1);
        *out += &format!("  danach {after:x}, von vorn {again:x} {}\n", read(&buffer, start));
        CloseHandle(handle);
    }
    let handle = open();
    for (class, start) in [(10, 104), (10, 104), (11, 104), (15, 68), (14, 68)] {
        let mut buffer = vec![0u64; 300];
        SetLastError(0);
        let done = GetFileInformationByHandleEx(handle, class, buffer.as_mut_ptr().cast(), 2400);
        *out += &format!("Angaben {class}: {done} {} {}\n", if done == 0 { ERROR() } else { 0 }, if done == 0 { String::new() } else { read(&buffer, start) });
    }
    let mut facts = [0u32; 6];
    let done = GetFileInformationByHandleEx(handle, 9, facts.as_mut_ptr().cast(), 8);
    *out += &format!("Merkmale: {done} {:x} {}", facts[0] & 0x10, facts[1]);
    let done = GetFileInformationByHandleEx(handle, 18, facts.as_mut_ptr().cast(), 24);
    *out += &format!(", Nummer: {done} {}", facts[2..4] != [0; 2]);
    for (class, length) in [(9, 4), (18, 20)] {
        *out += &format!(", zu kurz {} {}", GetFileInformationByHandleEx(handle, class, facts.as_mut_ptr().cast(), length), ERROR());
    }
    out.push('\n');
    CloseHandle(handle);
    files.iter().for_each(|file| { DeleteFileW(file.as_ptr()); });
    RemoveDirectoryW(wide(&folder).as_ptr());
}
/// Node.js verlangt ausführbaren Speicher mit einem Zusatz für geprüfte Sprünge.
unsafe fn marked(out: &mut String) {
    for protection in [0x4000_0040, 0x4000_0020, 0x4000_0010, 0x4000_0004, 0x4000_0002] {
        SetLastError(0);
        let place = VirtualAlloc(0, 4096, 0x3000, protection);
        *out += &format!("Speicher {protection:x}: {} {}\n", !place.is_null(), ERROR());
        VirtualFree(place, 0, 0x8000);
    }
    let (place, mut old) = (VirtualAlloc(0, 4096, 0x3000, 4), 0);
    let done = VirtualProtect(place, 4096, 0x4000_0020, &mut old);
    *out += &format!("danach ausführbar: {done} {old:x}");
    let done = VirtualProtect(place, 4096, 4, &mut old);
    *out += &format!(", zurück: {done} {old:x}\n");
    VirtualFree(place, 0, 0x8000);
}
/// VLC hält Windows für ein anderes, wenn `WaitOnAddress` in der `kernel32` zu finden ist.
unsafe fn bases(out: &mut String) {
    let [kernel, base] = ["kernel32.dll", "kernelbase.dll"].map(|name| GetModuleHandleW(wide(name).as_ptr()));
    let group = LoadLibraryW(wide("api-ms-win-core-synch-l1-2-0.dll").as_ptr());
    *out += &format!("Zwei Bibliotheken: {} {}\n", kernel != 0 && base != 0, kernel != base);
    for name in ["WaitOnAddress\0", "WakeByAddressAll\0", "WakeByAddressSingle\0", "CreateFileW\0", "Sleep\0", "gibt es nicht\0"] {
        let found = [kernel, base, group].map(|library| GetProcAddress(library, name.as_ptr()) != 0);
        *out += &format!("{}: {found:?}\n", name.trim_end_matches('\0'));
    }
    for name in ["PathCchCombine\0", "PathCchAppend\0", "CompareObjectHandles\0", "QueryInterruptTime\0", "CreateAppContainerToken\0"] {
        let found = [kernel, base].map(|library| GetProcAddress(library, name.as_ptr()) != 0);
        *out += &format!("{}: {found:?}\n", name.trim_end_matches('\0'));
    }
}
pub unsafe fn run() -> String {
    let mut out = String::new();
    bases(&mut out);
    folders(&mut out);
    marked(&mut out);
    machine(&mut out);
    binaries(&mut out);
    languages(&mut out);
    searches(&mut out);
    names(&mut out);
    paths(&mut out);
    symbols(&mut out);
    windows(&mut out);
    out
}
