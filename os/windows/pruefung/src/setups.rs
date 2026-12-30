// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Installer von Tauri und Go zum Starten verlangen. Läuft genauso auf echtem Windows, `setups.txt` ist von dort.
use alloc::{format, string::String, vec::Vec};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicU32, Ordering::Relaxed}};

type Handler = unsafe extern "system" fn(*const [*mut u8; 2]) -> i32;
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn AddVectoredExceptionHandler(first: u32, handler: usize) -> usize;
    fn RemoveVectoredExceptionHandler(handle: usize) -> u32;
    fn AddVectoredContinueHandler(first: u32, handler: usize) -> usize;
    fn RemoveVectoredContinueHandler(handle: usize) -> u32;
    fn RaiseException(code: u32, flags: u32, count: u32, values: *const nt::Word);
    fn SetProcessPriorityBoost(process: u64, off: i32) -> i32;
    fn GetProcessPriorityBoost(process: u64, off: *mut i32) -> i32;
    fn WerSetFlags(flags: u32) -> u32;
    fn WerGetFlags(process: u64, flags: *mut u32) -> u32;
    fn GlobalAlloc(flags: u32, size: usize) -> *mut u8;
    fn GetTickCount64() -> nt::Full;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
}
#[bridge::import]
#[link(name = "version", kind = "raw-dylib")]
extern "system" {
    fn GetFileVersionInfoSizeA(name: *const u8, unused: *mut u32) -> u32;
    fn GetFileVersionInfoA(name: *const u8, unused: u32, size: u32, target: *mut u8) -> i32;
    fn VerQueryValueA(block: *const u8, path: *const u8, value: *mut *const u8, length: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn SendMessageTimeoutA(window: u64, message: u32, first: u64, second: i64, flags: u32, milliseconds: u32, result: *mut u64) -> i64;
}
#[bridge::import]
#[link(name = "api-ms-win-core-realtime-l1-1-1", kind = "raw-dylib")]
extern "system" {
    fn QueryInterruptTime(time: *mut nt::Full);
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClipCursor(area: *mut [i32; 4]) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn CredEnumerateW(filter: *const u16, flags: u32, count: *mut u32, list: *mut nt::Word) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFolderPathW(owner: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> u32;
    fn SHGetPathFromIDListW(list: u64, path: *mut u16) -> i32;
    fn SHCreateShellItemArrayFromDataObject(data: u64, kind: *const [u8; 16], result: *mut u64) -> u32;
}
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-error-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn RoOriginateErrorW(error: u32, length: u32, message: *const u16) -> i32;
}

static ORDER: AtomicU32 = AtomicU32::new(0);
fn note(which: u32) {
    ORDER.store(ORDER.load(Relaxed) * 10 + which, Relaxed);
}
#[bridge::callback]
unsafe extern "system" fn goes_on(pointers: *const [*mut u8; 2]) -> i32 {
    let ours = (*pointers)[0].cast::<u32>().read() == 0xe000_0077;
    if ours { note(1) }
    if ours { -1 } else { 0 }
}
#[bridge::callback]
unsafe extern "system" fn afterwards(_: *const [*mut u8; 2]) -> i32 {
    note(2);
    0
}
#[bridge::callback]
unsafe extern "system" fn first(_: *const [*mut u8; 2]) -> i32 {
    note(3);
    0
}
#[bridge::callback]
unsafe extern "system" fn ends(_: *const [*mut u8; 2]) -> i32 {
    note(4);
    -1
}

/// Ein `IDataObject`, das nur zwei Dateien kennt
#[repr(C)]
struct Data {
    table: *const [*const (); 12],
}
#[bridge::callback]
unsafe extern "system" fn query(this: *mut Data, kind: *const [u8; 16], result: *mut u64) -> u32 {
    // IUnknown und IDataObject, sonst nichts
    let kind = kind.read();
    let known = matches!(kind[..2], [0, 0] | [0x0e, 1]) && kind[2..8] == [0; 6];
    result.write(if known { this as u64 } else { 0 });
    if known { 0 } else { 0x8000_4002 }
}
unsafe extern "system" fn hold(_: *mut Data) -> u32 {
    1
}
#[bridge::callback]
unsafe extern "system" fn has(_: *mut Data, format: *const u16) -> u32 {
    if format.read() == 15 { 0 } else { 0x8004_0064 }
}
#[bridge::callback]
unsafe extern "system" fn get(_: *mut Data, format: *const u16, medium: *mut nt::Word) -> u32 {
    if format.read() != 15 {
        return 0x8004_0064; // DV_E_FORMATETC
    }
    let mut names: Vec<u16> = Vec::new();
    for name in files() {
        names.extend(name.iter().chain(&[0]));
    }
    names.push(0);
    let memory = GlobalAlloc(0x40, 20 + names.len() * 2) as usize as u64;
    let list = client::sign(memory as nt::Word) as *mut u8;
    list.cast::<u32>().write(20);
    list.add(16).cast::<u32>().write(1);
    core::ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(), list.add(20), names.len() * 2);
    medium.cast::<u32>().write(1);
    medium.add(1).write(memory as nt::Word);
    medium.add(2).write(0);
    0
}
/// Der Ordner von Windows und `System32` darin, die gibt es überall.
unsafe fn files() -> [Vec<u16>; 2] {
    let mut name = [0u16; 260];
    let length = GetWindowsDirectoryW(name.as_mut_ptr(), 260) as usize;
    let folder = name[..length].to_vec();
    [folder.clone(), folder.into_iter().chain("\\System32".encode_utf16()).collect()]
}
unsafe extern "system" fn no() -> u32 {
    0x8000_4001
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    macro_rules! say { ($($part:tt)*) => { { out += &format!($($part)*); out.push('\n'); } } }
    // Erst wer die Ausnahme behandelt, dann alle, die wissen wollen, dass es weitergeht, bis einer genug hat
    let handler = AddVectoredExceptionHandler(1, goes_on as Handler as usize);
    let raise = || {
        ORDER.store(0, Relaxed);
        unsafe { RaiseException(0xe000_0077, 0, 0, null()) };
        ORDER.load(Relaxed)
    };
    say!("ohne: {}", raise());
    let two = AddVectoredContinueHandler(0, afterwards as Handler as usize);
    say!("danach: {}", raise());
    let three = AddVectoredContinueHandler(1, first as Handler as usize);
    say!("davor: {}", raise());
    let four = AddVectoredContinueHandler(1, ends as Handler as usize);
    say!("genug: {}", raise());
    say!("weg: {} {} {} {}", RemoveVectoredContinueHandler(four), RemoveVectoredContinueHandler(three), RemoveVectoredContinueHandler(two), raise());
    say!("wieder weg: {}", RemoveVectoredExceptionHandler(handler));

    ansi(&mut out);
    folders(&mut out);
    let mut area = [7; 4];
    let got = GetClipCursor(&mut area);
    let all = [76, 77, 78, 79].map(|index| GetSystemMetrics(index));
    say!("Maus: {got} {}", area == [all[0], all[1], all[0] + all[2], all[1] + all[3]]);
    SetLastError(0);
    say!("Maus ohne Platz: {} {}", GetClipCursor(null_mut()), GetLastError());

    let mut off = 7;
    say!("Vorrang: {} {} {off}", SetProcessPriorityBoost(u64::MAX, 1), GetProcessPriorityBoost(u64::MAX, &mut off));
    say!("  {off}");
    let mut flags = 7;
    say!("Berichte: {:x} {:x}", WerSetFlags(4), WerGetFlags(u64::MAX, &mut flags));
    say!("  {flags}");

    let filter: Vec<u16> = "NyuGibtEsNicht*\0".encode_utf16().collect();
    let (mut count, mut list) = (7, 7);
    SetLastError(0);
    say!("Kennwörter: {} {}", CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut list), GetLastError());

    let text: Vec<u16> = "Nyu\0".encode_utf16().collect();
    say!("Fehler mit Text: {} {}", RoOriginateErrorW(0x8000_4005, 3, text.as_ptr()), RoOriginateErrorW(0, 3, text.as_ptr()));

    let array = *b"\x6d\xa7\x3e\xb6\x85\x1f\x6f\x45\xa1\x9c\x48\x15\x9e\xfa\x85\x8b";
    let mut result = 7;
    say!("nichts: {:x}", SHCreateShellItemArrayFromDataObject(0, &array, &mut result));
    say!("  {result}");
    clocks(&mut out);
    out
}
/// Die Seite von Windows, aus der Programme die Zeit lesen, ohne zu fragen
unsafe fn clocks(out: &mut String) {
    const PLACE: usize = 0x7ffe_0000;
    // Erst die obere Hälfte, dann die untere, und das Ganze noch einmal, wenn sich dazwischen etwas änderte
    let read = |at: usize| loop {
        let part = |more: usize| ((PLACE + at + more) as *const u32).read_volatile();
        let (high, low) = (part(4), part(0));
        if high == part(8) {
            return u64::from(high) << 32 | u64::from(low);
        }
    };
    let near = |a: u64, b: u64| a.abs_diff(b) < 10_000_000;
    let (first, clock) = (read(8), read(0x14));
    let (mut since, mut now) = (nt::Full::default(), nt::Full::default());
    QueryInterruptTime(&mut since);
    GetSystemTimeAsFileTime(&mut now);
    let [since, now] = [since, now].map(u64::from);
    *out += &format!("Uhren: {} {}\n", near(first, since), near(clock, now));
    // Ohne den Kernel zu fragen, muss sie weitergehen.
    let mut turns = 0u64;
    while read(8) < first + 500_000 && turns < 2_000_000_000 {
        turns += 1;
        core::hint::spin_loop();
    }
    *out += &format!("  geht weiter: {} {}\n", read(8) >= first + 500_000, read(0x14) > clock);
    let ticks = ((PLACE + 0x320) as *const u32).read_volatile() as u64 * ((PLACE + 4) as *const u32).read_volatile() as u64 >> 24;
    *out += &format!("  Millisekunden: {}\n", near(ticks * 10_000, u64::from(GetTickCount64()) % (1 << 32) * 10_000));
    let root = core::slice::from_raw_parts((PLACE + 0x30) as *const u16, 11);
    *out += &format!("  {} {}\n", String::from_utf16_lossy(&root[..10]).to_uppercase(), root[10]);
}
/// Fassung einer Datei und Fenster, beides mit Texten in der alten Kodierung, wie es der Installer von Spotify macht
unsafe fn ansi(out: &mut String) {
    let file = b"kernel32.dll\0".as_ptr();
    let size = GetFileVersionInfoSizeA(file, null_mut());
    let mut data = alloc::vec![0u64; size as usize / 8 + 1];
    let block: *mut u8 = data.as_mut_ptr().cast();
    *out += &format!("Fassung: {} {}\n", size > 100, GetFileVersionInfoA(file, 0, size, block));
    let ask = |path: &str| {
        let (mut value, mut length) = (null(), 0);
        let path = format!("{path}\0");
        SetLastError(0);
        let found = VerQueryValueA(block, path.as_ptr(), &mut value, &mut length);
        (found, if found == 0 { GetLastError() } else { length }, value)
    };
    let (found, length, value) = ask("\\");
    *out += &format!("  oben: {found} {length} {:x}\n", value.cast::<u32>().read_unaligned());
    let (found, length, value) = ask(r"\VarFileInfo\Translation");
    let [language, page] = value.cast::<[u16; 2]>().read_unaligned();
    *out += &format!("  Sprachen: {found} {}\n", length >= 4);
    for name in ["ProductVersion", "OriginalFilename", "productversion"] {
        let (found, length, value) = ask(&format!(r"\StringFileInfo\{language:04x}{page:04x}\{name}"));
        let text = core::slice::from_raw_parts(value, length as usize);
        // Die Zahlen selbst sind auf jedem Windows andere.
        *out += &format!("  {name}: {found} {} {}\n", text.is_ascii() && length > 5, text.iter().position(|&c| c == 0) == Some(length as usize - 1));
    }
    let (found, error, _) = ask(r"\StringFileInfo\00000000\ProductVersion");
    *out += &format!("  falsch: {found} {error}\n");
    let mut answer = 7;
    SetLastError(0);
    *out += &format!("Frist: {} {} {answer}\n", SendMessageTimeoutA(0x7ffe_1234, 0, 0, 0, 2, 50, &mut answer), GetLastError());
}
/// So fragt NSIS nach Ordnern: über eine Bibliothek von früher und, wenn es die nicht gibt, ungeprüft über die Nummer 89.
unsafe fn folders(out: &mut String) {
    let library = |name: &str| LoadLibraryW(name.encode_utf16().chain([0]).collect::<Vec<_>>().as_ptr());
    let old = GetProcAddress(library("shfolder.dll"), c"SHGetFolderPathW".as_ptr().cast());
    let shell = library("shell32.dll");
    let clone = GetProcAddress(shell, 89 as *const u8);
    *out += &format!("Ordner: {} {} {}\n", old != 0, clone != 0, clone == GetProcAddress(shell, c"SHCloneSpecialIDList".as_ptr().cast()));
    if old == 0 || clone == 0 {
        return;
    }
    // Programme im Startmenü, Windows, System, Programme, AppData, eine erfundene
    for number in [0x02, 0x24, 0x25, 0x26, 0x1a, 0x7e] {
        let mut paths = [[0u16; 260]; 3];
        let [new, other, third] = &mut paths;
        let one = SHGetFolderPathW(0, number, 0, 0, new.as_mut_ptr());
        let two = bridge::call!(old as usize; unsafe extern "system" fn(u64, i32, u64, u32, *mut u16) -> u32; 0, number, 0, 0, other.as_mut_ptr());
        let list = bridge::call!(clone as usize; unsafe extern "system" fn(u64, i32, i32) -> u64; 0, number, 0);
        let three = if list == 0 { 0 } else { SHGetPathFromIDListW(list, third.as_mut_ptr()) };
        // Windows schreibt denselben Ordner mal groß und mal klein.
        let [new, other, third] = paths.map(|path| String::from_utf16_lossy(&path).to_ascii_lowercase());
        let same = new == other && other == third;
        *out += &format!("  {number:x}: {} {} {} {three} {}\n", one == 0, two == 0, list != 0, same);
    }
}
/// Dateien aus einem fremden `IDataObject`. Windows will dafür eine Liste seiner eigenen Kennungen sehen, uns reichen die Pfade.
pub unsafe fn dropped() {
    let refuse = no as *const ();
    let table = [query as *const (), hold as *const (), hold as *const (), get as *const (), refuse, has as *const (), refuse, refuse, refuse, refuse, refuse, refuse];
    let data = Data { table: &table };
    let array = *b"\x6d\xa7\x3e\xb6\x85\x1f\x6f\x45\xa1\x9c\x48\x15\x9e\xfa\x85\x8b";
    let mut result = 0;
    let status = SHCreateShellItemArrayFromDataObject(&data as *const Data as u64, &array, &mut result);
    assert!(status == 0 && result != 0, "{status:x}");
    let call = |which: usize| ((result as usize as *const *const usize).read()).add(which).read();
    let mut count = 0;
    let got = bridge::call!(call(7); unsafe extern "system" fn(u64, *mut u32) -> u32; result, &mut count);
    assert!((got, count) == (0, 2), "{got:x} {count}");
    bridge::call!(call(2); unsafe extern "system" fn(u64) -> u32; result);
}
