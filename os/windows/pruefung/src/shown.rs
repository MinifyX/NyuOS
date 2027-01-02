// SPDX-License-Identifier: GPL-2.0-or-later
//! Pseudo consoles: one program shows what another writes, and types for it. Runs the same on real Windows, `shown.txt` is from there.
use alloc::{format, string::String, vec::Vec};
use nt::Word;

#[allow(clashing_extern_declarations)]
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreatePipe(read: *mut u64, write: *mut u64, security: u64, size: u32) -> i32;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn GetLastError() -> u32;
    fn CreatePseudoConsole(size: u32, input: u64, output: u64, flags: u32, console: *mut Word) -> u32;
    fn ResizePseudoConsole(console: u64, size: u32) -> u32;
    fn ClosePseudoConsole(console: u64);
    fn InitializeProcThreadAttributeList(list: *mut Word, count: u32, flags: u32, size: *mut Word) -> i32;
    fn UpdateProcThreadAttribute(list: *mut Word, flags: u32, kind: Word, value: u64, size: Word, old: u64, old_size: u64) -> i32;
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64,
        folder: *const u16, startup: *const Startup, result: *mut Started) -> i32;
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(Word) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn Sleep(time: u32);
    fn GetStdHandle(which: u32) -> u64;
    fn GetModuleFileNameW(module: u64, path: *mut u16, size: u32) -> u32;
    fn SetConsoleCtrlHandler(handler: Option<unsafe extern "system" fn(u32) -> i32>, add: i32) -> i32;
}
/// STARTUPINFOEXW
#[repr(C)]
struct Startup {
    size: u32,
    texts: [Word; 3],
    window: [u32; 8],
    show: u32,
    more: Word,
    standard: [Word; 3],
    list: *const Word,
}
/// PROCESS_INFORMATION
#[repr(C)]
#[derive(Default)]
struct Started {
    process: Word,
    thread: Word,
    ids: [u32; 2],
}
const PSEUDO_CONSOLE: Word = 0x2_0016;
const EXTENDED: u32 = 0x8_0000;
/// With none named it gets those of its console. Otherwise it would write where this program writes.
const USE_HANDLES: u32 = 0x100;
/// What the other side has read so far
static READ: spin::Lock = spin::Lock::new();
mod spin {
    use core::{cell::UnsafeCell, sync::atomic::{AtomicBool, Ordering::*}};
    pub struct Lock(AtomicBool, UnsafeCell<alloc::vec::Vec<u8>>);
    unsafe impl Sync for Lock {}
    impl Lock {
        pub const fn new() -> Self {
            Lock(AtomicBool::new(false), UnsafeCell::new(alloc::vec::Vec::new()))
        }
        pub fn with<T>(&self, work: impl FnOnce(&mut alloc::vec::Vec<u8>) -> T) -> T {
            while self.0.swap(true, Acquire) {
                core::hint::spin_loop();
            }
            let result = work(unsafe { &mut *self.1.get() });
            self.0.store(false, Release);
            result
        }
    }
}
/// Reads until the console is closed. That is the only way to keep it from waiting.
unsafe extern "system" fn reader(pipe: Word) -> u32 {
    let (mut piece, mut count) = ([0; 4096], 0);
    while ReadFile(pipe as u64, piece.as_mut_ptr(), 4096, &mut count, 0) != 0 {
        READ.with(|all| all.extend_from_slice(&piece[..count as usize]));
    }
    GetLastError()
}
/// The text without control sequences and without anything that depends on where it stands
fn text() -> String {
    let all = READ.with(|all| String::from_utf8_lossy(all).into_owned());
    let (mut out, mut rest) = (String::new(), &all[..]);
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if c == '\u{1b}' {
            let end = match rest.as_bytes().first() {
                Some(b'[') => rest[1..].find(|c: char| ('@'..='~').contains(&c)).map(|at| at + 2),
                Some(b']') => rest.find(['\u{7}', '\u{1b}']).map(|at| if rest.as_bytes()[at] == 7 { at + 1 } else { at + 2 }),
                _ => Some(1),
            };
            rest = &rest[end.unwrap_or(rest.len()).min(rest.len())..];
        } else if !c.is_control() && c != ' ' {
            out.push(c);
        }
    }
    out
}
/// Until this has been shown, at most 20 seconds
unsafe fn wait_for(wanted: &str) -> bool {
    (0..1000).any(|_| {
        let found = text().contains(wanted);
        if !found {
            Sleep(20);
        }
        found
    })
}
/// Says what it reads until it ends.
pub unsafe fn child() -> u32 {
    let (input, output) = (GetStdHandle(-10i32 as u32), GetStdHandle(-11i32 as u32));
    let (mut line, mut count) = ([0; 100], 0);
    WriteFile(output, b"liest".as_ptr(), 5, &mut count, 0);
    while ReadFile(input, line.as_mut_ptr(), 100, &mut count, 0) != 0 && count != 0 {
        let length = count;
        WriteFile(output, b"<".as_ptr(), 1, &mut count, 0);
        WriteFile(output, line.as_ptr(), length, &mut count, 0);
        WriteFile(output, b">".as_ptr(), 1, &mut count, 0);
    }
    Sleep(5000);
    5
}
struct Shown {
    console: u64,
    input: u64,
    thread: u64,
}
impl Shown {
    unsafe fn new(columns: u32, rows: u32) -> Self {
        READ.with(|all| all.clear());
        let (mut ends, mut console) = ([0u64; 4], 0);
        let [a, b, c, d] = &mut ends;
        assert!(CreatePipe(a, b, 0, 0) != 0 && CreatePipe(c, d, 0, 0) != 0);
        let result = CreatePseudoConsole(columns | rows << 16, ends[0], ends[3], 0, &mut console);
        assert!(result == 0 && console != 0, "{result:x}");
        // The console has its own.
        CloseHandle(ends[0]);
        CloseHandle(ends[3]);
        Shown { console: console as u64, input: ends[1], thread: CreateThread(0, 0, reader, ends[2], 0, core::ptr::null_mut()) }
    }
    unsafe fn start(&self, line: &str) -> u64 {
        let (mut list, mut size) = ([0 as Word; 64], size_of::<[Word; 64]>() as Word);
        assert!(InitializeProcThreadAttributeList(list.as_mut_ptr(), 1, 0, &mut size) != 0);
        assert!(UpdateProcThreadAttribute(list.as_mut_ptr(), 0, PSEUDO_CONSOLE, self.console, size_of::<Word>() as Word, 0, 0) != 0);
        let startup = Startup { size: size_of::<Startup>() as u32, texts: [0; 3], window: [0, 0, 0, 0, 0, 0, 0, USE_HANDLES], show: 0, more: 0, standard: [0; 3], list: list.as_ptr() };
        let (mut line, mut started) = (crate::wide(line), Started::default());
        assert!(CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, EXTENDED, 0, core::ptr::null(), &startup, &mut started) != 0, "{}", GetLastError());
        CloseHandle(started.thread as u64);
        started.process as u64
    }
    unsafe fn enter(&self, text: &str) {
        let mut count = 0;
        assert!(WriteFile(self.input, text.as_ptr(), text.len() as u32, &mut count, 0) != 0 && count == text.len() as u32);
    }
    /// Result of the program and how reading ended
    unsafe fn close(self, process: u64) -> String {
        ClosePseudoConsole(self.console);
        let waited = WaitForSingleObject(process, 20_000);
        CloseHandle(process);
        let read = WaitForSingleObject(self.thread, 20_000);
        CloseHandle(self.thread);
        CloseHandle(self.input);
        format!("zu: Programm {waited}, Leser {read}")
    }
}
unsafe fn result(process: u64) -> String {
    let (waited, mut code) = (WaitForSingleObject(process, 20_000), 0);
    GetExitCodeProcess(process, &mut code);
    format!("{waited} {code:x}")
}

pub unsafe fn run() -> String {
    // Whoever started this may have switched off Ctrl+C, and new programs would inherit that.
    SetConsoleCtrlHandler(None, 0);
    let mut out = String::new();
    let (mut ends, mut console) = ([0u64; 2], 7);
    let [a, b] = &mut ends;
    CreatePipe(a, b, 0, 0);
    for (size, flags) in [(0, 0), (80, 0), (25 << 16, 0), (0x8000 | 25 << 16, 0)] {
        let result = CreatePseudoConsole(size, ends[0], ends[1], flags, &mut console);
        out += &format!("Größe {size:x}: {result:x} {}\n", console != 0);
        ClosePseudoConsole(core::mem::replace(&mut console, 7) as u64 & if result == 0 { u64::MAX } else { 0 });
    }
    out += &format!("Kein Ziel: {:x}\n", CreatePseudoConsole(80 | 25 << 16, ends[0], ends[1], 0, core::ptr::null_mut()));
    out += &format!("Keine Konsole: {:x}\n", ResizePseudoConsole(0, 80 | 25 << 16));
    ends.iter().for_each(|&end| _ = CloseHandle(end));

    // What it writes arrives, and its result is its own.
    let shown = Shown::new(80, 25);
    let process = shown.start("cmd.exe /c \"echo Hallo-Welt& exit 7\"");
    out += &format!("Ausgabe: {} {}\n", wait_for("Hallo-Welt"), result(process));
    out += &format!("Größe: {:x} {:x}\n", ResizePseudoConsole(shown.console, 0), ResizePseudoConsole(shown.console, 100 | 30 << 16));
    out += &format!("{}\n", shown.close(process));

    // What was typed is a line for the program, with everything that changes it on the way: backspace, left, home.
    let shown = Shown::new(80, 25);
    let process = shown.start("cmd.exe /v:on /c \"set /p x=Name? & echo [!x!]\"");
    out += &format!("Frage: {}\n", wait_for("Name?"));
    shown.enter("Minx\u{7f}i\u{1b}[Hx\u{1b}[3~\u{1b}[Da\r");
    let answer = (0..1000).find_map(|_| {
        let text = text();
        let found = text.rfind('[').and_then(|at| text[at..].find(']').map(|end| String::from(&text[at..=at + end])));
        if found.is_none() {
            Sleep(20);
        }
        found
    });
    out += &format!("Antwort: {} {}\n{}\n", answer.unwrap_or_default(), result(process), "");
    out += &format!("{}\n", shown.close(process));

    // Ctrl+C ends it, closing does as well.
    let shown = Shown::new(80, 25);
    let mut path = [0; 260];
    let length = GetModuleFileNameW(0, path.as_mut_ptr(), 260) as usize;
    let process = shown.start(&format!("\"{}\" pseudokonsole-liest", String::from_utf16_lossy(&path[..length])));
    let begun = wait_for("liest");
    shown.enter("zwei x\r");
    let answered = wait_for("<zweix>");
    shown.enter("\u{3}");
    out += &format!("Strg+C: {begun} {answered} {}\n", result(process));
    out += &format!("{}\n", shown.close(process));
    let shown = Shown::new(80, 25);
    let process = shown.start("cmd.exe /k echo bereit");
    out += &format!("Offen: {} {:x}\n", wait_for("bereit"), WaitForSingleObject(process, 200));
    out += &format!("{}\n", shown.close(process));
    out.lines().filter(|line| !line.is_empty()).map(|line| format!("{line}\n")).collect::<Vec<_>>().concat()
}
