// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles, was die Eingabezeile vom System braucht, mit Rust-Typen davor.
use client::{Started, Startup};
use alloc::{format, string::String, vec, vec::Vec};
use core::{mem::transmute, ptr::{null, null_mut}, sync::atomic::{AtomicBool, AtomicU32, Ordering::Relaxed}};

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn NtResumeProcess(process: u64) -> nt::Status;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
    fn GetEnvironmentStringsW() -> *mut u16;
    fn FreeEnvironmentStringsW(block: *mut u16) -> i32;
    fn GetFullPathNameW(name: *const u16, size: u32, buffer: *mut u16, last: *mut *mut u16) -> u32;
    fn GetFileAttributesW(name: *const u16) -> u32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
    fn FindFirstFileW(name: *const u16, data: *mut Found) -> u64;
    fn FindNextFileW(search: u64, data: *mut Found) -> i32;
    fn FindClose(search: u64) -> i32;
    fn GetCurrentDirectoryW(size: u32, buffer: *mut u16) -> u32;
    fn SetCurrentDirectoryW(name: *const u16) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const Security, disposition: u32, flags: u32, template: u64) -> u64;
    fn ReadFile(file: u64, buffer: *mut u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, method: u32) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn SetProcessAffinityMask(process: u64, cores: nt::Word) -> i32;
    fn GetStdHandle(which: u32) -> u64;
    fn SetStdHandle(which: u32, handle: u64) -> i32;
    fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32;
    fn WriteConsoleW(handle: u64, text: *const u16, length: u32, count: *mut u32, reserved: u64) -> i32;
    fn ReadConsoleW(handle: u64, text: *mut u16, length: u32, count: *mut u32, control: *mut Control) -> i32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn SetLastError(error: u32);
    fn Sleep(milliseconds: u32);
    fn GlobalMemoryStatusEx(status: *mut [nt::Full; 8]) -> i32;
    fn LoadLibraryW(name: *const u16) -> u64;
    fn GetProcAddress(library: u64, name: *const u8) -> Option<unsafe extern "system" fn()>;
    fn GetConsoleOutputCP() -> u32;
    fn MultiByteToWideChar(page: u32, flags: u32, bytes: *const u8, length: i32, units: *mut u16, room: i32) -> i32;
    fn WideCharToMultiByte(page: u32, flags: u32, units: *const u16, length: i32, bytes: *mut u8, room: i32, other: *const u8, used: *mut i32) -> i32;
    fn GetLastError() -> u32;
    fn CreatePipe(read: *mut u64, write: *mut u64, security: *const Security, size: u32) -> i32;
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64, directory: *const u16,
        startup: *const Startup, result: *mut Started) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetLocalTime(time: *mut [u16; 8]);
    fn FileTimeToLocalFileTime(time: *const nt::Full, local: *mut nt::Full) -> i32;
    fn FileTimeToSystemTime(time: *const nt::Full, parts: *mut [u16; 8]) -> i32;
    fn GetCommandLineW() -> *const u16;
    fn GetModuleFileNameW(module: u64, buffer: *mut u16, size: u32) -> u32;
    fn CreateDirectoryW(name: *const u16, security: u64) -> i32;
    fn RemoveDirectoryW(name: *const u16) -> i32;
    fn DeleteFileW(name: *const u16) -> i32;
    fn MoveFileExW(from: *const u16, to: *const u16, flags: u32) -> i32;
    fn CopyFileW(from: *const u16, to: *const u16, keep: i32) -> i32;
    fn GetDiskFreeSpaceExW(name: *const u16, free: *mut nt::Full, whole: *mut nt::Full, all: *mut nt::Full) -> i32;
    fn GetVolumeInformationW(root: *const u16, name: *mut u16, size: u32, serial: *mut u32, longest: *mut u32, flags: *mut u32, system: *mut u16, room: u32) -> i32;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn GetCurrentProcess() -> u64;
    fn FormatMessageW(flags: u32, source: u64, number: u32, language: u32, buffer: *mut u16, size: u32, arguments: u64) -> u32;
    fn GetTickCount64() -> nt::Full;
    fn SetConsoleTitleW(title: *const u16) -> i32;
}

#[repr(C)]
pub struct Security {
    size: u32,
    descriptor: nt::Word,
    inherit: i32,
}
const INHERITED: Security = Security { size: size_of::<Security>() as u32, descriptor: 0, inherit: 1 };
/// WIN32_FIND_DATAW
#[repr(C)]
struct Found {
    attributes: u32,
    times: [u32; 6],
    size: [u32; 2],
    reserved: [u32; 2],
    name: [u16; 260],
    short: [u16; 14],
}
pub const NONE: u64 = u64::MAX;
pub const FOLDER: u32 = 0x10;
pub const READ_ONLY: u32 = 1;
pub const HIDDEN: u32 = 2;
pub const SYSTEM: u32 = 4;
pub const FILE_NOT_FOUND: u32 = 2;
pub const PATH_NOT_FOUND: u32 = 3;

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub unsafe fn from_wide(start: *const u16) -> String {
    let mut length = 0;
    while *start.add(length) != 0 {
        length += 1;
    }
    String::from_utf16_lossy(core::slice::from_raw_parts(start, length))
}
fn ending(units: &[u16]) -> String {
    String::from_utf16_lossy(units.split(|&unit| unit == 0).next().unwrap_or(&[]))
}
/// Für Funktionen, die bei zu wenig Platz die nötige Größe nennen
fn grown(work: impl Fn(*mut u16, u32) -> u32) -> Option<String> {
    let mut buffer = vec![0u16; 300];
    loop {
        let used = work(buffer.as_mut_ptr(), buffer.len() as u32) as usize;
        if used < buffer.len() {
            return Some(String::from_utf16_lossy(&buffer[..used])).filter(|_| used > 0);
        }
        buffer = vec![0; used + 1];
    }
}
pub fn last_error() -> u32 {
    unsafe { GetLastError() }
}
/// Meldung des Systems zu einer Fehlernummer
pub fn message(error: u32) -> String {
    let mut buffer = [0u16; 512];
    let used = unsafe { FormatMessageW(0x1200, 0, error, 0, buffer.as_mut_ptr(), 512, 0) } as usize;
    let text = String::from_utf16_lossy(&buffer[..used.min(512)]);
    if text.trim().is_empty() { format!("Fehler {error}.") } else { text.trim().into() }
}

pub fn env(name: &str) -> Option<String> {
    let name = wide(name);
    // Ein leerer Wert zählt wie bei Windows als keiner.
    grown(|buffer, size| unsafe { GetEnvironmentVariableW(name.as_ptr(), buffer, size) })
}
pub fn set_env(name: &str, value: Option<&str>) -> bool {
    let value = value.map(wide);
    unsafe { SetEnvironmentVariableW(wide(name).as_ptr(), value.as_ref().map_or(null(), |value| value.as_ptr())) != 0 }
}
pub fn all_env() -> Vec<(String, String)> {
    let mut all = Vec::new();
    unsafe {
        let block = GetEnvironmentStringsW();
        let mut at = block.cast_const();
        while !at.is_null() && *at != 0 {
            let entry = from_wide(at);
            at = at.add(entry.encode_utf16().count() + 1);
            // Vorn steht manchmal ein `=`, das zum Namen gehört.
            if let Some(cut) = entry.char_indices().skip(1).find(|(_, c)| *c == '=').map(|(cut, _)| cut) {
                all.push((entry[..cut].into(), entry[cut + 1..].into()));
            }
        }
        FreeEnvironmentStringsW(block);
    }
    all
}

pub fn full(path: &str) -> String {
    let name = wide(path);
    grown(|buffer, size| unsafe { GetFullPathNameW(name.as_ptr(), size, buffer, null_mut()) }).unwrap_or_else(|| path.into())
}
pub fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() || folder.ends_with(['\\', ':']) { format!("{folder}{name}") } else { format!("{folder}\\{name}") }
}
pub fn attributes(path: &str) -> Option<u32> {
    let found = unsafe { GetFileAttributesW(wide(path).as_ptr()) };
    (found != u32::MAX).then_some(found)
}
pub fn set_attributes(path: &str, attributes: u32) -> bool {
    unsafe { SetFileAttributesW(wide(path).as_ptr(), attributes) != 0 }
}
pub fn is_folder(path: &str) -> bool {
    attributes(path).is_some_and(|found| found & FOLDER != 0)
}
#[derive(Clone)]
pub struct Entry {
    pub name: String,
    pub attributes: u32,
    pub size: u64,
    pub written: u64,
}
impl Entry {
    pub fn is_folder(&self) -> bool {
        self.attributes & FOLDER != 0
    }
}
/// Alles, was auf dieses Muster passt, in der Reihenfolge des Laufwerks
pub fn find(pattern: &str) -> Vec<Entry> {
    let mut all = Vec::new();
    unsafe {
        let mut found: Found = core::mem::zeroed();
        let search = FindFirstFileW(wide(pattern).as_ptr(), &mut found);
        if search == NONE {
            return all;
        }
        loop {
            let written = u64::from(found.times[4]) | u64::from(found.times[5]) << 32;
            all.push(Entry { name: ending(&found.name), attributes: found.attributes, size: u64::from(found.size[0]) << 32 | u64::from(found.size[1]), written });
            if FindNextFileW(search, &mut found) == 0 {
                break;
            }
        }
        FindClose(search);
    }
    all
}
pub fn folder() -> String {
    grown(|buffer, size| unsafe { GetCurrentDirectoryW(size, buffer) }).unwrap_or_default()
}
pub fn set_folder(path: &str) -> bool {
    unsafe { SetCurrentDirectoryW(wide(path).as_ptr()) != 0 }
}
pub fn make_folder(path: &str) -> bool {
    unsafe { CreateDirectoryW(wide(path).as_ptr(), 0) != 0 }
}
pub fn remove_folder(path: &str) -> bool {
    unsafe { RemoveDirectoryW(wide(path).as_ptr()) != 0 }
}
pub fn delete(path: &str) -> bool {
    unsafe { DeleteFileW(wide(path).as_ptr()) != 0 }
}
/// Auch auf ein anderes Laufwerk. Mit `over` wird ersetzt, was dort liegt.
pub fn rename(from: &str, to: &str, over: bool) -> bool {
    unsafe { MoveFileExW(wide(from).as_ptr(), wide(to).as_ptr(), 2 | u32::from(over)) != 0 }
}
pub fn copy(from: &str, to: &str) -> bool {
    unsafe { CopyFileW(wide(from).as_ptr(), wide(to).as_ptr(), 0) != 0 }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Open {
    Read,
    Write,
    Append,
}
/// Öffnet so, dass gestartete Programme das Handle erben.
pub fn open(path: &str, how: Open) -> Result<u64, u32> {
    let (access, create) = match how {
        Open::Read => (0x8000_0000, 3),
        Open::Write => (0x4000_0000, 2),
        Open::Append => (0x4000_0000, 4),
    };
    unsafe {
        let handle = CreateFileW(wide(path).as_ptr(), access, 3, &INHERITED, create, 0x80, 0);
        if handle == NONE {
            return Err(GetLastError());
        }
        if how == Open::Append {
            SetFilePointerEx(handle, 0, null_mut(), 2);
        }
        Ok(handle)
    }
}
pub fn close(handle: u64) {
    unsafe { CloseHandle(handle) };
}
/// Zweites Handle auf dasselbe, das gestartete Programme erben
pub fn twin(handle: u64) -> Option<u64> {
    let mut new = 0;
    unsafe { DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &mut new, 0, 1, 2) != 0 }.then_some(new)
}
/// Dasselbe, aber nur für uns
pub fn private(handle: u64) -> u64 {
    let mut new = 0;
    let done = unsafe { DuplicateHandle(GetCurrentProcess(), handle, GetCurrentProcess(), &mut new, 0, 0, 3) != 0 };
    if done { new } else { handle }
}
/// Leitung: Leseende, Schreibende
pub fn pipe() -> Option<(u64, u64)> {
    let (mut read, mut write) = (0, 0);
    unsafe { CreatePipe(&mut read, &mut write, &INHERITED, 0) != 0 }.then_some((read, write))
}
pub fn read(handle: u64, buffer: &mut [u8]) -> usize {
    let mut used = 0;
    let done = unsafe { ReadFile(handle, buffer.as_mut_ptr(), buffer.len() as u32, &mut used, 0) } != 0;
    if done { used as usize } else { 0 }
}
pub fn read_rest(handle: u64) -> Vec<u8> {
    let (mut all, mut piece) = (Vec::new(), vec![0; 16384]);
    loop {
        match read(handle, &mut piece) {
            0 => return all,
            used => all.extend_from_slice(&piece[..used]),
        }
    }
}
pub fn read_file(path: &str) -> Result<Vec<u8>, u32> {
    let handle = open(path, Open::Read)?;
    let all = read_rest(handle);
    close(handle);
    Ok(all)
}
pub fn write_all(handle: u64, mut bytes: &[u8]) -> bool {
    while !bytes.is_empty() {
        let mut used = 0;
        if unsafe { WriteFile(handle, bytes.as_ptr(), bytes.len().min(1 << 20) as u32, &mut used, 0) } == 0 || used == 0 {
            return false;
        }
        bytes = &bytes[used as usize..];
    }
    true
}
/// 0 Eingabe, 1 Ausgabe, 2 Fehlermeldungen
pub fn standard(channel: usize) -> u64 {
    unsafe { GetStdHandle((-10 - channel as i32) as u32) }
}
pub fn set_standard(channel: usize, handle: u64) {
    unsafe { SetStdHandle((-10 - channel as i32) as u32, handle) };
}
pub fn is_console(handle: u64) -> bool {
    unsafe { GetConsoleMode(handle, &mut 0) != 0 }
}
fn page() -> u32 {
    match unsafe { GetConsoleOutputCP() } {
        0 => 65001,
        page => page,
    }
}
pub fn decode(bytes: &[u8]) -> String {
    if bytes.is_ascii() || page() == 65001 {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let mut units = vec![0u16; bytes.len()];
    let used = unsafe { MultiByteToWideChar(page(), 0, bytes.as_ptr(), bytes.len() as i32, units.as_mut_ptr(), units.len() as i32) };
    String::from_utf16_lossy(&units[..used.max(0) as usize])
}
fn encode(text: &str) -> Vec<u8> {
    if text.is_ascii() || page() == 65001 {
        return text.as_bytes().to_vec();
    }
    let units: Vec<u16> = text.encode_utf16().collect();
    let mut bytes = vec![0u8; units.len() * 4];
    let used = unsafe { WideCharToMultiByte(page(), 0, units.as_ptr(), units.len() as i32, bytes.as_mut_ptr(), bytes.len() as i32, null(), null_mut()) };
    bytes.truncate(used.max(0) as usize);
    bytes
}
/// Schreibt auf diesen Kanal. `wide` nimmt für Dateien und Leitungen UTF-16 (`cmd /u`).
pub fn write(channel: usize, text: &str, wide: bool) -> bool {
    let handle = standard(channel);
    if text.is_empty() {
        return true;
    }
    if is_console(handle) {
        let units: Vec<u16> = text.encode_utf16().collect();
        return units.chunks(8000).all(|units| unsafe { WriteConsoleW(handle, units.as_ptr(), units.len() as u32, &mut 0, 0) != 0 });
    }
    let bytes = if wide { text.encode_utf16().flat_map(u16::to_le_bytes).collect() } else { encode(text) };
    write_all(handle, &bytes)
}
/// Was bei der Eingabe herauskam
pub enum Typed {
    /// Ohne Zeilenende
    Line(String),
    /// Es kommt nichts mehr.
    End,
    /// Strg+C
    Broken,
}
impl Typed {
    pub fn line(self) -> Option<String> {
        if let Typed::Line(line) = self { Some(line) } else { None }
    }
}
static BROKEN: AtomicBool = AtomicBool::new(false);
unsafe extern "system" fn interrupted(event: u32) -> i32 {
    // Bei Strg+C hört der Befehl auf, nicht wir. Alles andere beendet uns.
    if event != 0 {
        return 0;
    }
    // Zweimal kurz hintereinander kommt vielleicht nur einmal an.
    let count = presses().unwrap_or(0);
    BROKEN.store(true, Relaxed);
    HEARD.store(count, Relaxed);
    1
}
/// Bis zum wievielten Strg+C `interrupted` schon Bescheid weiß
static HEARD: AtomicU32 = AtomicU32::new(0);
pub fn watch_break() {
    HEARD.store(presses().unwrap_or(0), Relaxed);
    unsafe { SetConsoleCtrlHandler(interrupted, 1) };
}
/// So oft wurde Strg+C für uns gedrückt. `None` unter dem echten Windows
fn presses() -> Option<u32> {
    let found = function("ntdll.dll", c"NyuWaitBreak")?;
    let mut count = 0;
    let query = unsafe { core::mem::transmute::<unsafe extern "system" fn(), unsafe extern "system" fn(*mut u32, u32) -> u32>(found) };
    (unsafe { query(&mut count, 0) } == 0).then_some(count)
}
/// Wartet, bis `interrupted` von jedem Strg+C weiß, das es schon gab.
fn settle() {
    if let Some(count) = presses() {
        (0..2000).take_while(|_| HEARD.load(Relaxed) != count).for_each(|_| unsafe { Sleep(5) });
    }
}
/// Wurde Strg+C gedrückt?
pub fn is_broken() -> bool {
    BROKEN.load(Relaxed)
}
pub fn take_broken() -> bool {
    BROKEN.swap(false, Relaxed)
}
/// CONSOLE_READCONSOLE_CONTROL: Größe, Zeichen, die schon dastehen, Steuerzeichen, die sofort zurückgeben, gedrückte Tasten
type Control = [u32; 4];
/// Liest eine Zeile der Konsole so, wie sie dasteht.
fn read_units(given: &str, control: &mut Option<Control>) -> Result<String, Typed> {
    const ROOM: usize = 8191;
    const ABORTED: u32 = 995;
    // Ein Strg+C von vorhin gilt dem, was war, und nicht der Zeile, die jetzt erst kommt.
    settle();
    if is_broken() {
        return Err(Typed::Broken);
    }
    let before = presses();
    let mut units: Vec<u16> = given.encode_utf16().take(ROOM).collect();
    units.resize(ROOM, 0);
    let mut used = 0;
    let done = unsafe {
        SetLastError(0);
        ReadConsoleW(standard(0), units.as_mut_ptr(), ROOM as u32, &mut used, control.as_mut().map_or(null_mut(), |control| control))
    };
    if done != 0 && used > 0 {
        // Kam Strg+C, kurz bevor das Lesen begann, dann ist diese Zeile danach getippt. Während des Lesens hätte es abgebrochen.
        if presses() != before {
            settle();
            take_broken();
        }
        return Ok(String::from_utf16_lossy(&units[..used as usize]));
    }
    if done == 0 || last_error() != ABORTED {
        return Err(Typed::End);
    }
    // `interrupted` läuft nebenher und kommt vielleicht erst noch dran.
    (0..200).take_while(|_| !is_broken()).for_each(|_| unsafe { Sleep(5) });
    BROKEN.store(true, Relaxed);
    Err(Typed::Broken)
}
/// Strg+Z beendet eine Datei. An der Eingabe zählt nur, was davor steht.
fn before_end(line: &str) -> String {
    line.split(['\r', '\n', '\u{1a}']).next().unwrap_or_default().into()
}
/// Liest eine Zeile, in der `given` schon steht. `Err`: Die Tabulatortaste kam dazwischen, `true` mit der Umschalttaste.
pub fn read_typed(given: &str) -> Result<Typed, (String, bool)> {
    const SHIFT: u32 = 0x10;
    if !is_console(standard(0)) {
        return Ok(read_line());
    }
    let mut control = Some([16, given.encode_utf16().count() as u32, 1 << 9, 0]);
    match read_units(given, &mut control) {
        Err(end) => Ok(end),
        Ok(line) => match line.strip_suffix('\t') {
            Some(line) => Err((line.into(), control.is_some_and(|control| control[3] & SHIFT != 0))),
            None => Ok(Typed::Line(before_end(&line))),
        },
    }
}
pub fn read_line() -> Typed {
    let handle = standard(0);
    if is_console(handle) {
        return match read_units("", &mut None) {
            Ok(line) => Typed::Line(before_end(&line)),
            Err(end) => end,
        };
    }
    // Zeichen für Zeichen, der Rest gehört dem nächsten Programm.
    let (mut line, mut one) = (Vec::new(), [0u8]);
    loop {
        if read(handle, &mut one) == 0 {
            return if line.is_empty() { Typed::End } else { Typed::Line(decode(&line)) };
        }
        match one[0] {
            b'\n' => break,
            byte => line.push(byte),
        }
    }
    if line.last() == Some(&b'\r') {
        line.pop();
    }
    Typed::Line(decode(&line))
}

/// Startet ein Programm mit unseren drei Kanälen. `name` ist sein Pfad.
pub fn start(name: Option<&str>, line: &str, folder: Option<&str>, flags: u32, show: Option<u16>) -> Result<u64, u32> {
    let handles = [0, 1, 2].map(standard);
    let mut startup = Startup { standard: handles.map(|handle| handle as nt::Word), ..Startup::EMPTY };
    startup.window[7] = 0x100;
    if let Some(show) = show {
        (startup.window[7], startup.show) = (0x101, show);
    }
    let (name, folder, mut line) = (name.map(wide), folder.map(wide), wide(line));
    let mut started = Started::default();
    let pointer = |text: &Option<Vec<u16>>| text.as_ref().map_or(null(), |text| text.as_ptr());
    unsafe {
        if CreateProcessW(pointer(&name), line.as_mut_ptr(), 0, 0, 1, flags, 0, pointer(&folder), &startup, &mut started) == 0 {
            return Err(GetLastError());
        }
        CloseHandle(client::sign(started.thread));
    }
    Ok(client::sign(started.process))
}
/// Wo ein Programm laut Registry liegt, zum Beispiel `msedge`
pub fn app_path(name: &str) -> Option<String> {
    if name.contains(['\\', '/', ':']) {
        return None;
    }
    let file = if name.contains('.') { name.into() } else { format!("{name}.exe") };
    unsafe { assoc::app_path(&file) }.map(|path| String::from_utf16_lossy(&path))
}
/// Wie `start`, aber es darf nur auf diesen Kernen laufen, ein Bit je Kern.
pub fn start_on(name: Option<&str>, line: &str, folder: Option<&str>, flags: u32, show: Option<u16>, cores: Option<u64>) -> Result<u64, u32> {
    const SUSPENDED: u32 = 4;
    let Some(cores) = cores else { return start(name, line, folder, flags, show) };
    let process = start(name, line, folder, flags | SUSPENDED, show)?;
    unsafe {
        if SetProcessAffinityMask(process, cores as nt::Word) == 0 {
            let error = GetLastError();
            TerminateProcess(process, 1);
            CloseHandle(process);
            return Err(error);
        }
        let _ = NtResumeProcess(process);
    }
    Ok(process)
}
/// Wartet auf das Ende eines Programms und liefert seine Zahl.
pub fn wait(process: u64) -> i32 {
    let mut code = 0;
    unsafe {
        WaitForSingleObject(process, u32::MAX);
        GetExitCodeProcess(process, &mut code);
        CloseHandle(process);
    }
    // Hat Strg+C das Programm beendet, steht `interrupted` vielleicht noch aus. Der Rest der Zeile darf dann nicht mehr laufen.
    settle();
    code as i32
}
/// Ist das ein Programm mit Fenstern? Auf die wartet die Eingabezeile nicht.
pub fn has_windows(path: &str) -> bool {
    let Ok(handle) = open(path, Open::Read) else { return false };
    let mut head = vec![0u8; 4096];
    let used = read(handle, &mut head);
    close(handle);
    let head = &head[..used];
    let start = head.get(0x3c..0x40).map_or(0, |at| u32::from_le_bytes([at[0], at[1], at[2], at[3]]) as usize);
    head.starts_with(b"MZ") && head.get(start..).is_some_and(|pe| pe.starts_with(b"PE\0\0") && pe.get(0x5c..0x5e) == Some(&[2, 0]))
}

pub fn command_line() -> String {
    unsafe { from_wide(GetCommandLineW()) }
}
pub fn own_path() -> String {
    grown(|buffer, size| unsafe { GetModuleFileNameW(0, buffer, size) }).unwrap_or_default()
}
/// Jahr, Monat, Wochentag, Tag, Stunde, Minute, Sekunde, Millisekunde
pub fn now() -> [u16; 8] {
    let mut now = [0; 8];
    unsafe { GetLocalTime(&mut now) };
    now
}
pub fn ticks() -> u64 {
    unsafe { GetTickCount64() }
}
pub fn parts(time: u64) -> [u16; 8] {
    let (mut local, mut parts) = (0, [0; 8]);
    unsafe {
        FileTimeToLocalFileTime(&time, &mut local);
        FileTimeToSystemTime(&local, &mut parts);
    }
    parts
}
/// Tag und Uhrzeit einer Datei: `24.12.2026 04:15`
pub fn moment(time: u64) -> String {
    let [year, month, _, day, hour, minute, ..] = parts(time);
    format!("{day:02}.{month:02}.{year:04} {hour:02}:{minute:02}")
}
/// Merkmale in der Reihenfolge von `~a`
pub fn marks(attributes: u32) -> String {
    [(FOLDER, 'd'), (READ_ONLY, 'r'), (0x20, 'a'), (HIDDEN, 'h'), (SYSTEM, 's'), (0x800, 'c'), (0x1000, 'o'), (0x100, 't'), (0x400, 'l')].iter()
        .map(|&(bit, c)| if attributes & bit != 0 { c } else { '-' }).collect()
}
/// Freier Platz für uns auf dem Laufwerk dieses Ordners
pub fn free_space(folder: &str) -> u64 {
    let mut free = 0;
    unsafe { GetDiskFreeSpaceExW(wide(folder).as_ptr(), &mut free, null_mut(), null_mut()) };
    free
}
/// Name und Nummer eines Laufwerks wie `C:\`
pub fn volume(root: &str) -> Option<(String, u32)> {
    let (mut name, mut serial) = ([0u16; 261], 0);
    let done = unsafe { GetVolumeInformationW(wide(root).as_ptr(), name.as_mut_ptr(), 261, &mut serial, null_mut(), null_mut(), null_mut(), 0) };
    (done != 0).then(|| (ending(&name), serial))
}
pub fn title(text: &str) {
    unsafe { SetConsoleTitleW(wide(text).as_ptr()) };
}

/// Funktion aus einer Bibliothek, die sonst nicht geladen sein müsste. `name` endet mit 0.
pub fn function(library: &str, name: &core::ffi::CStr) -> Option<unsafe extern "system" fn()> {
    unsafe { GetProcAddress(LoadLibraryW(wide(library).as_ptr()), name.as_ptr().cast()) }
}
pub fn lock() -> bool {
    let Some(found) = function("user32.dll", c"LockWorkStation") else { return false };
    unsafe { transmute::<unsafe extern "system" fn(), unsafe extern "system" fn() -> i32>(found)() != 0 }
}
/// Freier Arbeitsspeicher in Bytes
pub fn free_memory() -> u64 {
    let mut status = [64, 0, 0, 0, 0, 0, 0, 0];
    unsafe { GlobalMemoryStatusEx(&mut status) };
    status[2]
}
/// Startet mit den Rechten eines Administrators, wenn jemand zustimmt.
pub fn start_elevated(line: &str) -> Result<u64, u32> {
    /// Kennung der eigenen Erweiterung, `PS_ATTRIBUTE_ELEVATED`
    const ELEVATED: nt::Word = 0x2_4e01;
    const EXTENDED: u32 = 0x8_0000;
    // Liste von `kernel32`: Platz, belegt, dann Art, Größe und Wert. Dahinter steht STARTUPINFOEX mit dem Zeiger darauf.
    let list = [1, 1, ELEVATED, size_of::<nt::Word>() as nt::Word, 0];
    let mut startup = client::StartupMore { base: Startup { size: size_of::<client::StartupMore>() as u32, ..Startup::EMPTY }, list: list.as_ptr() as nt::Word };
    let (mut line, mut started) = (wide(line), Started::default());
    unsafe {
        if CreateProcessW(null(), line.as_mut_ptr(), 0, 0, 0, EXTENDED, 0, null(), &raw mut startup.base, &mut started) == 0 {
            return Err(GetLastError());
        }
        CloseHandle(client::sign(started.thread));
    }
    Ok(client::sign(started.process))
}
/// Wem eine Datei gehört und wer was damit darf, für Menschen
pub fn rights(path: &str) -> Result<Vec<String>, u32> {
    type Read = unsafe extern "system" fn(*const u16, u32, *mut u8, u32, *mut u32) -> i32;
    // Zuerst der Name eines Rechners, in 32 Bit nur halb so breit
    type Name = unsafe extern "system" fn(*const u16, *const u8, *mut u16, *mut u32, *mut u16, *mut u32, *mut u32) -> i32;
    const NOT_FOUND: u32 = 127;
    const TOO_SMALL: u32 = 122;
    let library = "advapi32.dll";
    let (Some(read), Some(name)) = (function(library, c"GetFileSecurityW"), function(library, c"LookupAccountSidW")) else { return Err(NOT_FOUND) };
    let (read, name) = unsafe { (transmute::<unsafe extern "system" fn(), Read>(read), transmute::<unsafe extern "system" fn(), Name>(name)) };
    let (path, mut needed) = (wide(path), 0);
    // Besitzer und Liste der Rechte
    if unsafe { read(path.as_ptr(), 5, null_mut(), 0, &mut needed) } == 0 && last_error() != TOO_SMALL {
        return Err(last_error());
    }
    let mut bytes = vec![0u8; needed as usize + 68]; // eine Kennung hat höchstens 68, so liest niemand darüber hinaus
    if unsafe { read(path.as_ptr(), 5, bytes.as_mut_ptr(), needed, &mut needed) } == 0 {
        return Err(last_error());
    }
    let number = |at: usize| bytes.get(at..at + 4).map_or(0, |part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
    let who = |at: usize| {
        let (mut text, mut size, mut domain, mut room, mut kind) = ([0u16; 256], 256, [0u16; 256], 256, 0);
        let known = at + 68 <= bytes.len()
            && unsafe { name(null(), bytes.as_ptr().add(at), text.as_mut_ptr(), &mut size, domain.as_mut_ptr(), &mut room, &mut kind) } != 0;
        if known { ending(&text) } else { "Unbekannt".into() }
    };
    let mut lines = vec![format!("Besitzer: {}", who(number(4) as usize))];
    let list = number(16) as usize;
    if list == 0 {
        lines.push("Jeder darf alles.".into());
        return Ok(lines);
    }
    let mut at = list + 8;
    for _ in 0..number(list + 4) & 0xffff {
        const ONLY_INHERIT: u32 = 8;
        const INHERITED: u32 = 16;
        let (head, mask) = (number(at), number(at + 4));
        let flags = head >> 8 & 0xff;
        if flags & ONLY_INHERIT == 0 {
            let what: Vec<&str> = [(1, "lesen"), (2, "schreiben"), (0x20, "ausführen"), (0x1_0000, "löschen"), (0x4_0000, "Rechte ändern")].iter()
                .filter(|(bit, _)| mask & bit != 0).map(|&(_, name)| name).collect();
            let kind = if head & 0xff == 0 { "darf" } else { "darf nicht" };
            lines.push(format!("{} {kind}: {}{}", who(at + 8), what.join(", "), if flags & INHERITED != 0 { " (geerbt)" } else { "" }));
        }
        at += ((head >> 16) as usize).max(8);
    }
    Ok(lines)
}
