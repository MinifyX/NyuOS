// SPDX-License-Identifier: GPL-2.0-or-later
//! Was sonst noch in den Bibliotheken bis 2013 steht (`msvcr120.dll` und älter): andere Programme starten, Regionen,
//! Hilfen für den Anfang eines Programms und Kleinkram.
use crate::*;
use alloc::{string::String, vec::Vec};
use base::text::{self, slice};
use core::{ptr::{null, null_mut}, sync::atomic::{AtomicI32, AtomicU32, Ordering::*}};
use cpp::{load, Record};

fn refuse(error: i32) -> i32 {
    set_errno(error);
    -1
}
fn narrow(units: &[u16]) -> Vec<u8> {
    text::utf8(text::from_utf16(units)).collect()
}

// ---- Programme starten ----

const WAIT: i32 = 0;
const REPLACE: i32 = 2;
const APART: i32 = 4;
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateProcessW(name: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32,
        environment: *const u16, folder: *const u16, startup: *const client::Startup, result: *mut client::Started) -> i32;
    fn SearchPathW(folders: *const u16, name: *const u16, ending: *const u16, size: u32, target: *mut u16,
        last: *mut *mut u16) -> u32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetCurrentProcess() -> u64;
    fn GetEnvironmentVariableW(name: *const u16, buffer: *mut u16, size: u32) -> u32;
    fn GetStdHandle(which: u32) -> u64;
    fn DuplicateHandle(from: u64, handle: u64, to: u64, new: *mut u64, access: u32, inherit: i32, options: u32) -> i32;
    fn TerminateProcess(process: u64, code: u32) -> i32;
    fn UnhandledExceptionFilter(pointers: u64) -> i32;
    fn SetUnhandledExceptionFilter(filter: u64) -> u64;
    fn GetStartupInfoW(target: *mut client::Startup);
    fn Sleep(milliseconds: u32);
    fn Beep(frequency: u32, milliseconds: u32) -> i32;
    fn SetErrorMode(mode: u32) -> u32;
    fn LoadLibraryA(name: *const u8) -> u64;
    fn FreeLibrary(module: u64) -> i32;
    fn GetProcAddress(module: u64, name: *const u8) -> u64;
    fn GetLogicalDrives() -> u32;
    fn GetDiskFreeSpaceA(name: *const u8, sectors: *mut u32, bytes: *mut u32, free: *mut u32, all: *mut u32) -> i32;
    fn EncodePointer(value: u64) -> u64;
    fn HeapValidate(heap: u64, flags: u32, block: u64) -> i32;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub fn RtlUnwind(frame: u64, target: u64, record: u64, value: u64);
    fn NtQuerySystemInformation(class: u32, target: *mut u8, length: u32, used: *mut u32) -> nt::Status;
}

/// Sucht wie dokumentiert erst den Namen selbst, ohne Endung danach mit `.com` und `.exe`.
unsafe fn find(name: &[u16], everywhere: bool) -> Option<Vec<u16>> {
    let last = name.iter().rposition(|&c| c == 92 || c == 47).map_or(0, |at| at + 1);
    let endings: &[&str] = if name[last..].contains(&46) { &[""] } else { &[".com", ".exe"] };
    let mut path = alloc::vec![0u16; 32768];
    for ending in endings {
        let name: Vec<u16> = name.iter().copied().chain(ending.encode_utf16()).chain([0]).collect();
        if everywhere && last == 0 {
            let length = SearchPathW(null(), name.as_ptr(), null(), path.len() as u32, path.as_mut_ptr(), null_mut()) as usize;
            if (1..path.len()).contains(&length) {
                path.truncate(length + 1);
                return Some(path);
            }
        } else if GetFileAttributesExW(name.as_ptr(), 0, [0u32; 9].as_mut_ptr()) != 0 {
            return Some(name);
        }
    }
    None
}
/// Die Parameter kommen mit Leerzeichen dazwischen in eine Zeile. Anführungszeichen setzt auch Microsoft nicht dazu.
unsafe fn start(mode: i32, name: &[u16], values: &[Vec<u16>], environment: Option<Vec<u16>>, everywhere: bool) -> i64 {
    if !(WAIT..=APART).contains(&mode) || name.is_empty() || values.is_empty() {
        return refuse(code::EINVAL).into();
    }
    let Some(path) = find(name, everywhere) else { return refuse(code::ENOENT).into() };
    let mut line = values.join(&32);
    line.push(0);
    file::flush_all();
    let (startup, mut result) = (client::Startup::EMPTY, client::Started::default());
    let environment = environment.as_ref().map_or(null(), |all| all.as_ptr());
    const WIDE_ENVIRONMENT: u32 = 0x400;
    const DETACHED: u32 = 8;
    let flags = WIDE_ENVIRONMENT | if mode == APART { DETACHED } else { 0 };
    if CreateProcessW(path.as_ptr(), line.as_mut_ptr(), 0, 0, 1, flags, environment, null(), &startup, &mut result) == 0 {
        set_system_error();
        return -1;
    }
    let (process, thread) = (client::sign(result.process), client::sign(result.thread));
    CloseHandle(thread);
    match mode {
        WAIT => {
            let mut code = 0;
            WaitForSingleObject(process, u32::MAX);
            GetExitCodeProcess(process, &mut code);
            CloseHandle(process);
            i64::from(code as i32)
        }
        REPLACE => start::_exit(0), // Ersetzen kann Windows ein Programm nicht, das neue läuft daneben weiter.
        APART => {
            CloseHandle(process);
            0
        }
        _ => process as i64,
    }
}
trait Unit: Copy + Default + PartialEq {
    fn widen(text: &[Self]) -> Vec<u16>;
}
impl Unit for u8 {
    fn widen(text: &[u8]) -> Vec<u16> {
        text::utf16(text::from_utf8(text)).collect()
    }
}
impl Unit for u16 {
    fn widen(text: &[u16]) -> Vec<u16> {
        text.to_vec()
    }
}
/// Liste von Texten, null beendet sie
unsafe fn texts<T: Unit>(mut list: *const *const T) -> Vec<Vec<u16>> {
    let mut all = Vec::new();
    while !list.is_null() && !list.read().is_null() {
        all.push(T::widen(slice(list.read())));
        list = list.add(1);
    }
    all
}
unsafe fn launch<T: Unit>(mode: i32, name: *const T, values: *const *const T, environment: *const *const T,
    everywhere: bool) -> i64 {
    let environment = (!environment.is_null()).then(|| {
        let mut all: Vec<u16> = texts(environment).into_iter().flat_map(|entry| entry.into_iter().chain([0])).collect();
        if all.is_empty() {
            all.push(0);
        }
        all.push(0);
        all
    });
    start(mode, &T::widen(slice(name)), &texts(values), environment, everywhere)
}
macro_rules! launches {
    ($($kind:ty: $everywhere:literal $spawn:ident $spawn_with:ident $exec:ident $exec_with:ident
        $spawn_list:ident $spawn_list_with:ident $exec_list:ident $exec_list_with:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "C" fn $spawn(mode: i32, name: *const $kind, values: *const *const $kind) -> i64 {
            launch(mode, name, values, null(), $everywhere)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $spawn_with(mode: i32, name: *const $kind, values: *const *const $kind,
            environment: *const *const $kind) -> i64 {
            launch(mode, name, values, environment, $everywhere)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $exec(name: *const $kind, values: *const *const $kind) -> i64 {
            launch(REPLACE, name, values, null(), $everywhere)
        }
        #[bridge::export]
        pub unsafe extern "C" fn $exec_with(name: *const $kind, values: *const *const $kind,
            environment: *const *const $kind) -> i64 {
            launch(REPLACE, name, values, environment, $everywhere)
        }
        // Einzeln angegeben liegen die Texte schon genau so hintereinander wie in einer Liste.
        #[bridge::callback]
        unsafe extern "C" fn $spawn_list(mode: i32, name: *const $kind, values: *const *const $kind) -> i64 {
            launch(mode, name, values, null(), $everywhere)
        }
        #[bridge::callback]
        unsafe extern "C" fn $spawn_list_with(mode: i32, name: *const $kind, values: *const *const $kind) -> i64 {
            launch(mode, name, values, behind(values), $everywhere)
        }
        #[bridge::callback]
        unsafe extern "C" fn $exec_list(name: *const $kind, values: *const *const $kind) -> i64 {
            launch(REPLACE, name, values, null(), $everywhere)
        }
        #[bridge::callback]
        unsafe extern "C" fn $exec_list_with(name: *const $kind, values: *const *const $kind) -> i64 {
            launch(REPLACE, name, values, behind(values), $everywhere)
        }
    )* };
}
/// Die Umgebung steht hinter der null, die die Parameter beendet.
unsafe fn behind<T>(mut list: *const *const T) -> *const *const T {
    while !list.read().is_null() {
        list = list.add(1);
    }
    list.add(1).read().cast()
}
launches! {
    u8: false _spawnv _spawnve _execv _execve spawnl_at spawnle_at execl_at execle_at;
    u8: true _spawnvp _spawnvpe _execvp _execvpe spawnlp_at spawnlpe_at execlp_at execlpe_at;
    u16: false _wspawnv _wspawnve _wexecv _wexecve wspawnl_at wspawnle_at wexecl_at wexecle_at;
    u16: true _wspawnvp _wspawnvpe _wexecvp _wexecvpe wspawnlp_at wspawnlpe_at wexeclp_at wexeclpe_at;
}
format::variadic! {
    "_spawnl" spawnl_at "r8" 24;
    "_spawnle" spawnle_at "r8" 24;
    "_spawnlp" spawnlp_at "r8" 24;
    "_spawnlpe" spawnlpe_at "r8" 24;
    "_execl" execl_at "rdx" 16;
    "_execle" execle_at "rdx" 16;
    "_execlp" execlp_at "rdx" 16;
    "_execlpe" execlpe_at "rdx" 16;
    "_wspawnl" wspawnl_at "r8" 24;
    "_wspawnle" wspawnle_at "r8" 24;
    "_wspawnlp" wspawnlp_at "r8" 24;
    "_wspawnlpe" wspawnlpe_at "r8" 24;
    "_wexecl" wexecl_at "rdx" 16;
    "_wexecle" wexecle_at "rdx" 16;
    "_wexeclp" wexeclp_at "rdx" 16;
    "_wexeclpe" wexeclpe_at "rdx" 16;
}
#[bridge::export]
pub unsafe extern "C" fn _cwait(code: *mut i32, process: i64, _action: i32) -> i64 {
    let mut value = 0;
    if WaitForSingleObject(process as u64, u32::MAX) != 0 || GetExitCodeProcess(process as u64, &mut value) == 0 {
        return refuse(10).into(); // ECHILD
    }
    CloseHandle(process as u64);
    if !code.is_null() {
        code.write(value as i32);
    }
    process
}
/// Die Eingabezeile, mit der `system` und `_popen` arbeiten
unsafe fn interpreter() -> Vec<u16> {
    let mut path = alloc::vec![0u16; 1024];
    let used = GetEnvironmentVariableW("ComSpec\0".encode_utf16().collect::<Vec<_>>().as_ptr(), path.as_mut_ptr(), 1024) as usize;
    match (1..1024).contains(&used) {
        true => path.truncate(used),
        false => path = r"C:\Windows\System32\cmd.exe".encode_utf16().collect(),
    }
    path
}
/// Führt einen Befehl aus. `changed` ersetzt einen der drei Kanäle.
unsafe fn command(text: &[u16], changed: Option<(usize, u64)>) -> Option<u64> {
    let mut path = interpreter();
    let mut line = [&path[..], &" /c ".encode_utf16().collect::<Vec<_>>(), text, &[0]].concat();
    path.push(0);
    file::flush_all();
    let (mut startup, mut result) = (client::Startup::EMPTY, client::Started::default());
    if let Some((channel, handle)) = changed {
        startup.window[7] = 0x100; // STARTF_USESTDHANDLES
        for (at, which) in [-10i32, -11, -12].into_iter().enumerate() {
            startup.standard[at] = GetStdHandle(which as u32) as nt::Word;
        }
        startup.standard[channel] = handle as nt::Word;
    }
    if CreateProcessW(path.as_ptr(), line.as_mut_ptr(), 0, 0, 1, 0, null(), null(), &startup, &mut result) == 0 {
        set_system_error();
        return None;
    }
    CloseHandle(client::sign(result.thread));
    Some(client::sign(result.process))
}
unsafe fn result_of(process: u64) -> i32 {
    let mut code = 0;
    WaitForSingleObject(process, u32::MAX);
    GetExitCodeProcess(process, &mut code);
    CloseHandle(process);
    code as i32
}
/// Ohne Befehl: Gibt es eine Eingabezeile?
#[bridge::export]
pub unsafe extern "C" fn _wsystem(text: *const u16) -> i32 {
    if text.is_null() {
        return i32::from(find(&interpreter(), false).is_some());
    }
    command(slice(text), None).map_or(-1, |process| result_of(process))
}
/// Mit `_popen` geöffnete Ströme und das Programm am anderen Ende
static POPENED: client::Mutex<Vec<(usize, u64)>> = client::Mutex::new(Vec::new());
unsafe fn open_pipe(text: &[u16], mode: &[u8]) -> *mut file::File {
    let reads = match mode.first() {
        Some(b'r') => true,
        Some(b'w') => false,
        _ => {
            set_errno(code::EINVAL);
            return null_mut();
        }
    };
    const NO_INHERIT: i32 = 0x80;
    let mut ends = [0; 2];
    if file::_pipe(&mut ends, 0, NO_INHERIT | if mode.contains(&b'b') { 0x8000 } else { 0x4000 }) != 0 {
        return null_mut();
    }
    let (ours, theirs) = if reads { (ends[0], ends[1]) } else { (ends[1], ends[0]) };
    // Nur ihr Ende erbt das Programm, sonst käme bei keinem das Ende an.
    let mut handle = 0;
    let own = GetCurrentProcess();
    let copied = DuplicateHandle(own, file::_get_osfhandle(theirs), own, &mut handle, 0, 1, 2) != 0;
    file::_close(theirs);
    let process = if copied { command(text, Some((usize::from(reads), handle))) } else { None };
    if copied {
        CloseHandle(handle);
    }
    let stream = if process.is_some() { file::_fdopen(ours, if reads { c"r" } else { c"w" }.as_ptr().cast()) } else { null_mut() };
    match process {
        Some(process) if !stream.is_null() => POPENED.lock().push((stream as usize, process)),
        _ => {
            file::_close(ours);
            process.map(|process| CloseHandle(process));
        }
    }
    stream
}
#[bridge::export]
pub unsafe extern "C" fn _popen(text: *const u8, mode: *const u8) -> *mut file::File {
    if text.is_null() || mode.is_null() {
        set_errno(code::EINVAL);
        return null_mut();
    }
    open_pipe(&text::utf16(text::from_utf8(slice(text))).collect::<Vec<_>>(), slice(mode))
}
#[bridge::export]
pub unsafe extern "C" fn _wpopen(text: *const u16, mode: *const u16) -> *mut file::File {
    if text.is_null() || mode.is_null() {
        set_errno(code::EINVAL);
        return null_mut();
    }
    open_pipe(slice(text), &narrow(slice(mode)))
}
/// Schließt den Strom, wartet auf das Programm und liefert seine Zahl.
#[bridge::export]
pub unsafe extern "C" fn _pclose(stream: *mut file::File) -> i32 {
    let found = {
        let mut all = POPENED.lock();
        let at = all.iter().position(|&(other, _)| other == stream as usize);
        at.map(|at| all.swap_remove(at).1)
    };
    let Some(process) = found else { return refuse(code::EINVAL) };
    file::fclose(stream);
    result_of(process)
}
#[bridge::export]
pub unsafe extern "C" fn _loaddll(name: *const u8) -> u64 {
    LoadLibraryA(name)
}
#[bridge::export]
pub unsafe extern "C" fn _unloaddll(module: u64) -> i32 {
    if FreeLibrary(module) != 0 { 0 } else { GetLastError() as i32 }
}
#[bridge::export]
pub unsafe extern "C" fn _getdllprocaddr(module: u64, name: *const u8, number: i64) -> u64 {
    GetProcAddress(module, if name.is_null() { (number as u16 as usize) as *const u8 } else { name })
}

// ---- Regionen: Es gibt nur "C". ----

/// `_locale_t`: Zeiger auf die Angaben zur Region und zu den Zeichensätzen
#[repr(C)]
pub struct Region([*const [u64; 64]; 2]);
unsafe impl Sync for Region {}
static NOTHING: [u64; 64] = [0; 64];
static REGION: Region = Region([&NOTHING; 2]);
#[bridge::export]
pub extern "C" fn _get_current_locale() -> *const Region {
    &REGION
}
#[bridge::export]
pub unsafe extern "C" fn _create_locale(kind: i32, name: *const u8) -> *const Region {
    if name.is_null() || !(0..=5).contains(&kind) || chars::setlocale(kind, name).is_null() { null() } else { &REGION }
}
#[bridge::export]
pub unsafe extern "C" fn _wcreate_locale(kind: i32, name: *const u16) -> *const Region {
    if name.is_null() || !(0..=5).contains(&kind) || _wsetlocale(kind, name).is_null() { null() } else { &REGION }
}
#[bridge::export]
pub extern "C" fn _free_locale(_region: *const Region) {}
#[bridge::export]
pub unsafe extern "C" fn _wsetlocale(kind: i32, name: *const u16) -> *const u16 {
    static NAME: [u16; 2] = [b'C' as u16, 0];
    let mut bytes = if name.is_null() { Vec::new() } else { narrow(slice(name)) };
    bytes.push(0);
    if chars::setlocale(kind, bytes.as_ptr()).is_null() { null() } else { NAME.as_ptr() }
}
#[bridge::export]
pub extern "C" fn ___lc_collate_cp_func() -> u32 {
    0
}
#[bridge::export]
pub extern "C" fn ___lc_locale_name_func() -> *const usize {
    NOTHING.as_ptr().cast()
}
#[no_mangle]
pub static mut __setlc_active: i32 = 0;
#[no_mangle]
pub static mut __unguarded_readlc_active: i32 = 0;
#[bridge::export]
pub extern "C" fn ___setlc_active_func() -> i32 {
    0
}
#[bridge::export]
pub extern "C" fn ___unguarded_readlc_active_add_func() -> *mut i32 {
    &raw mut __unguarded_readlc_active
}

// ---- Anfang und Ende eines Programms ----

#[bridge::export]
pub unsafe extern "C" fn __crtSetUnhandledExceptionFilter(filter: u64) {
    SetUnhandledExceptionFilter(filter);
}
#[bridge::export]
pub unsafe extern "C" fn __crtTerminateProcess(code: u32) {
    TerminateProcess(GetCurrentProcess(), code);
}
#[bridge::export]
pub unsafe extern "C" fn __crtUnhandledException(pointers: u64) -> i32 {
    SetUnhandledExceptionFilter(0);
    UnhandledExceptionFilter(pointers)
}
#[bridge::export]
pub unsafe extern "C" fn __crtGetShowWindowMode() -> u16 {
    let mut startup = client::Startup::EMPTY;
    GetStartupInfoW(&mut startup);
    const SHOW_GIVEN: u32 = 1;
    const DEFAULT: u16 = 10;
    if startup.window[7] & SHOW_GIVEN != 0 { startup.show } else { DEFAULT }
}
#[bridge::export]
pub unsafe extern "C" fn __crtSleep(milliseconds: u32) {
    Sleep(milliseconds);
}
#[bridge::export]
pub unsafe extern "C" fn _sleep(milliseconds: u32) {
    Sleep(milliseconds.max(1));
}
#[bridge::export]
pub extern "C" fn _crt_debugger_hook(_reserved: i32) {}
/// Prüfhilfen für Debug-Fassungen, die es nicht gibt
#[bridge::export]
pub extern "C" fn _CRT_RTC_INIT(_: u64, _: u64, _: i32, _: i32, _: i32) -> u64 {
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_pgmptr(to: *mut *mut u8) -> i32 {
    to.write(start::_pgmptr);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_wpgmptr(to: *mut *mut u16) -> i32 {
    to.write(start::_wpgmptr);
    0
}
/// Verlässt einen Block mit `__finally` durch `return` oder `goto`: Aufräumen und bei `target` weitermachen.
#[cfg(not(target_arch = "x86"))]
#[bridge::export]
pub unsafe extern "C" fn _local_unwind(frame: u64, target: u64) {
    RtlUnwind(frame, target, 0, 0);
}
#[bridge::export]
pub extern "C" fn _get_terminate() -> usize {
    let old = cpp::set_terminate(0);
    cpp::set_terminate(old);
    old
}
/// Stelle eines Teils in einem Objekt: im Objekt selbst, Zeiger auf virtuelle Basen, Platz darin
#[bridge::export]
pub unsafe extern "C" fn __AdjustPointer(object: u64, place: *const [i32; 3]) -> u64 {
    let [direct, virtuals, inside] = *place;
    let at = object.wrapping_add_signed(direct.into());
    if virtuals < 0 {
        return at;
    }
    let table = object.wrapping_add_signed(virtuals.into());
    at.wrapping_add_signed(virtuals.into())
        .wrapping_add_signed(load::<i32>(load::<u64>(table).wrapping_add_signed(inside.into())).into())
}
#[bridge::export]
pub unsafe extern "C" fn __DestructExceptionObject(record: *const Record) {
    cpp::destroy(&*record);
}
#[bridge::export]
pub extern "C" fn __CxxQueryExceptionSize() -> i32 {
    size_of::<Record>() as i32
}

// ---- Fehlertexte ----

const COUNT: usize = 43;
pub struct Messages([*const u8; COUNT + 1]);
unsafe impl Sync for Messages {}
#[export_name = "_sys_errlist"]
pub static MESSAGES: Messages = Messages({
    let (mut all, mut i) = ([null(); COUNT + 1], 0);
    while i <= COUNT {
        all[i] = message(i as i32).as_ptr();
        i += 1;
    }
    all
});
#[no_mangle]
pub static _sys_nerr: i32 = COUNT as i32;
#[bridge::export]
pub extern "C" fn __sys_errlist() -> *const *const u8 {
    MESSAGES.0.as_ptr()
}
#[bridge::export]
pub extern "C" fn __sys_nerr() -> *const i32 {
    &_sys_nerr
}
fn last_message(before: &str) -> String {
    let text = message(own().errno).split_last().map_or(&[][..], |(_, text)| text);
    let text = String::from_utf8_lossy(text);
    if before.is_empty() { alloc::format!("{text}\n") } else { alloc::format!("{before}: {text}\n") }
}
#[bridge::export]
pub unsafe extern "C" fn _strerror(before: *const u8) -> *const u8 {
    let before = if before.is_null() { String::new() } else { String::from_utf8_lossy(slice(before)).into_owned() };
    let place = &mut own().digits;
    *place = last_message(&before).into_bytes();
    place.push(0);
    place.as_ptr()
}
unsafe fn wide_message(before: *const u16) -> Vec<u16> {
    let before: String = if before.is_null() { String::new() } else { text::from_utf16(slice(before)).collect() };
    last_message(&before).encode_utf16().chain([0]).collect()
}
#[bridge::export]
pub unsafe extern "C" fn __wcserror(before: *const u16) -> *const u16 {
    let place = &mut own().wide_message;
    *place = wide_message(before);
    place.as_ptr()
}
#[bridge::export]
pub unsafe extern "C" fn __wcserror_s(to: *mut u16, room: usize, before: *const u16) -> i32 {
    let mut text = wide_message(before);
    text.remove(text.len() - 2); // hier ohne das Zeilenende
    wide::wcscpy_s(to, room, text.as_ptr())
}
#[bridge::export]
pub unsafe extern "C" fn _wperror(before: *const u16) {
    let before = if before.is_null() { Vec::new() } else { narrow(slice(before)) };
    file::error_output(last_message(&String::from_utf8_lossy(&before)).as_bytes());
}

// ---- Einstellungen ----

static MOST_STREAMS: AtomicI32 = AtomicI32::new(512);
#[bridge::export]
pub extern "C" fn _getmaxstdio() -> i32 {
    MOST_STREAMS.load(Acquire)
}
#[bridge::export]
pub extern "C" fn _setmaxstdio(count: i32) -> i32 {
    if !(20..=file::MOST_FILES as i32).contains(&count) {
        return refuse(code::EINVAL);
    }
    MOST_STREAMS.store(count, Release);
    count
}
static FORBIDDEN: AtomicI32 = AtomicI32::new(0);
/// Welche Rechte neue Dateien nicht bekommen. Beachtet wird davon das Schreiben.
#[bridge::export]
pub extern "C" fn _umask(mode: i32) -> i32 {
    FORBIDDEN.swap(mode & 0o600, AcqRel)
}
pub fn allowed(mode: i32) -> i32 {
    mode & !FORBIDDEN.load(Acquire)
}
static TWO_DIGITS: AtomicU32 = AtomicU32::new(0);
/// 1 = Exponenten mit zwei statt drei Stellen
#[bridge::export]
pub extern "C" fn _set_output_format(format: u32) -> u32 {
    if format > 1 {
        set_errno(code::EINVAL);
        return _get_output_format();
    }
    TWO_DIGITS.swap(format, AcqRel)
}
#[bridge::export]
pub extern "C" fn _get_output_format() -> u32 {
    TWO_DIGITS.load(Acquire)
}
/// `%n` bleibt abgeschaltet, siehe `format.rs`.
#[bridge::export]
pub extern "C" fn _set_printf_count_output(_on: i32) -> i32 {
    0
}
#[bridge::export]
pub extern "C" fn _get_printf_count_output() -> i32 {
    0
}
#[bridge::export]
pub extern "C" fn _set_FMA3_enable(_on: i32) -> i32 {
    0
}
#[bridge::export]
pub unsafe extern "C" fn _seterrormode(mode: u32) {
    SetErrorMode(mode);
}
#[bridge::export]
pub unsafe extern "C" fn _beep(frequency: u32, milliseconds: u32) {
    Beep(frequency, milliseconds);
}

macro_rules! facts {
    ($($name:ident $kind:ty = $value:expr, $($place:ident)? $(| $get:ident)?;)*) => { $(
        #[no_mangle]
        pub static mut $name: $kind = $value;
        $(#[bridge::export]
        pub extern "C" fn $place() -> *mut $kind {
            &raw mut $name
        })?
        $(#[bridge::export]
        pub unsafe extern "C" fn $get(to: *mut $kind) -> i32 {
            to.write($name);
            0
        })?
    )* };
}
// Version wie bei `GetVersion`
facts! {
    _osplatform u32 = 2, | _get_osplatform;
    _osver u32 = 19045, __p__osver | _get_osver;
    _winver u32 = 0xa00, __p__winver;
    _winmajor u32 = 10, __p__winmajor | _get_winmajor;
    _winminor u32 = 0, __p__winminor | _get_winminor;
    _amblksiz u32 = 16, __p__amblksiz;
    __lc_codepage u32 = 0,;
    __lc_collate_cp u32 = 0,;
    __lc_handle [u32; 6] = [0; 6], ___lc_handle_func;
}
#[bridge::export]
pub unsafe extern "C" fn _get_environ(to: *mut *mut *mut u8) -> i32 {
    to.write(start::_environ);
    0
}
#[bridge::export]
pub unsafe extern "C" fn _get_wenviron(to: *mut *mut *mut u16) -> i32 {
    to.write(start::_wenviron);
    0
}
/// Ab welcher Größe Speicher von Windows statt aus dem eigenen Vorrat kommt: Es kommt immer alles vom System.
#[bridge::export]
pub extern "C" fn _get_sbh_threshold() -> usize {
    0
}
#[bridge::export]
pub extern "C" fn _set_sbh_threshold(size: usize) -> i32 {
    (size == 0).into()
}
#[bridge::export]
pub unsafe extern "C" fn _encoded_null() -> u64 {
    EncodePointer(0)
}
/// Sperre für `shared_ptr`-Zugriffe aus mehreren Threads
#[bridge::export]
pub unsafe extern "C" fn _Lock_shared_ptr_spin_lock() {
    start::_lock(62);
}
#[bridge::export]
pub unsafe extern "C" fn _Unlock_shared_ptr_spin_lock() {
    start::_unlock(62);
}

// ---- Laufwerke ----

#[bridge::export]
pub unsafe extern "C" fn _chdrive(drive: i32) -> i32 {
    if !(1..=26).contains(&drive) || GetLogicalDrives() >> (drive - 1) & 1 == 0 {
        return refuse(code::EACCES);
    }
    file::worked(SetCurrentDirectoryW([drive as u16 + 64, 58, 0].as_ptr()))
}
/// Ordner auf einem Laufwerk, 0 = das aktuelle
unsafe fn folder_on(drive: i32) -> Option<Vec<u16>> {
    let letter = if drive == 0 { paths::_getdrive() } else { drive };
    if !(1..=26).contains(&letter) || GetLogicalDrives() >> (letter - 1) & 1 == 0 {
        refuse(code::EACCES);
        return None;
    }
    let mut path = alloc::vec![0; 32768];
    let name = [letter as u16 + 64, 58, 46, 0];
    let length = GetFullPathNameW(name.as_ptr(), path.len() as u32, path.as_mut_ptr(), null_mut()) as usize;
    path.truncate(length.min(32767));
    Some(path)
}
#[bridge::export]
pub unsafe extern "C" fn _getdcwd(drive: i32, to: *mut u8, room: i32) -> *mut u8 {
    folder_on(drive).map_or(null_mut(), |path| {
        paths::give(&narrow(&path).into_iter().chain([0]).collect::<Vec<_>>(), to, room.max(0) as usize)
    })
}
#[bridge::export]
pub unsafe extern "C" fn _wgetdcwd(drive: i32, to: *mut u16, room: i32) -> *mut u16 {
    folder_on(drive).map_or(null_mut(), |mut path| {
        path.push(0);
        paths::give(&path, to, room.max(0) as usize)
    })
}
/// `_diskfree_t`: Einheiten insgesamt und frei, Sektoren je Einheit, Byte je Sektor. Ergebnis ist der Fehler.
#[bridge::export]
pub unsafe extern "C" fn _getdiskfree(drive: u32, to: *mut [u32; 4]) -> u32 {
    if drive > 26 {
        set_errno(code::EINVAL);
        return 87;
    }
    let root = [drive as u8 + 64, b':', b'\\', 0];
    let [all, free, sectors, bytes] = &mut *to;
    let name = if drive == 0 { null() } else { root.as_ptr() };
    if GetDiskFreeSpaceA(name, sectors, bytes, free, all) != 0 { 0 } else { GetLastError() }
}

// ---- Speicher ----

#[bridge::export]
pub unsafe extern "C" fn _heapchk() -> i32 {
    const FINE: i32 = -2;
    const BROKEN: i32 = -4;
    if HeapValidate(client::heap(), 0, 0) != 0 { FINE } else { BROKEN }
}
/// Den Speicher zu füllen oder zu durchlaufen lehnt auch Windows inzwischen ab.
#[bridge::export]
pub extern "C" fn _heapset(_fill: u32) -> i32 {
    refuse(code::ENOSYS)
}
#[bridge::export]
pub extern "C" fn _heapadd(_block: u64, _size: usize) -> i32 {
    refuse(code::ENOSYS)
}
#[bridge::export]
pub extern "C" fn _heapwalk(_entry: u64) -> i32 {
    refuse(code::ENOSYS)
}
/// Vergrößert nur an Ort und Stelle. Ob dahinter Platz ist, wissen wir nicht, also nur bis zur vorhandenen Größe.
#[bridge::export]
pub unsafe extern "C" fn _expand(block: *mut u8, size: usize) -> *mut u8 {
    if block.is_null() || size > memory::_msize(block) {
        set_errno(if block.is_null() { code::EINVAL } else { code::ENOMEM });
        return null_mut();
    }
    block
}
/// `offset` Byte hinter dem Anfang ist der Block ausgerichtet. Davor steht wie bei `_aligned_malloc` der echte Anfang.
#[bridge::export]
pub unsafe extern "C" fn _aligned_offset_malloc(size: usize, align: usize, offset: usize) -> *mut u8 {
    if !align.is_power_of_two() || offset != 0 && offset >= size {
        set_errno(code::EINVAL);
        return null_mut();
    }
    let align = align.max(16);
    let Some(start) = size.checked_add(align + 8).map(|whole| memory::malloc(whole)).filter(|start| !start.is_null()) else {
        set_errno(code::ENOMEM);
        return null_mut();
    };
    let block = (start as usize + 8 + offset).next_multiple_of(align) - offset;
    let block = start.add(block - start as usize);
    block.cast::<*mut u8>().sub(1).write_unaligned(start);
    block
}
#[bridge::export]
pub unsafe extern "C" fn _aligned_msize(block: *mut u8, align: usize, _offset: usize) -> usize {
    // Beim Ausrichten kommt immer gleich viel dazu.
    memory::_msize(block.cast::<*mut u8>().sub(1).read_unaligned()).saturating_sub(align.max(16) + 8)
}
#[bridge::export]
pub unsafe extern "C" fn _aligned_offset_realloc(block: *mut u8, size: usize, align: usize, offset: usize) -> *mut u8 {
    if block.is_null() {
        return _aligned_offset_malloc(size, align, offset);
    }
    if size == 0 {
        memory::_aligned_free(block);
        return null_mut();
    }
    let new = _aligned_offset_malloc(size, align, offset);
    if !new.is_null() {
        new.copy_from_nonoverlapping(block, size.min(_aligned_msize(block, align, offset)));
        memory::_aligned_free(block);
    }
    new
}
/// Was dazukommt, ist 0. Gemerkt ist nur die ungefähre alte Größe, dahinter lag nie etwas vom Programm.
#[bridge::export]
pub unsafe extern "C" fn _aligned_offset_recalloc(block: *mut u8, count: usize, size: usize, align: usize, offset: usize)
    -> *mut u8 {
    let Some(size) = count.checked_mul(size) else {
        set_errno(code::ENOMEM);
        return null_mut();
    };
    let old = if block.is_null() { 0 } else { _aligned_msize(block, align, offset) };
    let new = _aligned_offset_realloc(block, size, align, offset);
    if !new.is_null() && size > old {
        new.add(old).write_bytes(0, size - old);
    }
    new
}
#[bridge::export]
pub unsafe extern "C" fn _aligned_recalloc(block: *mut u8, count: usize, size: usize, align: usize) -> *mut u8 {
    _aligned_offset_recalloc(block, count, size, align, 0)
}
/// Richtet die Warnseite des Stapels nach einem Überlauf neu ein.
#[bridge::export]
pub unsafe extern "C" fn _resetstkoflw() -> i32 {
    const READWRITE_GUARD: u32 = 0x104;
    let (mut start, mut size) = (base::thread_block(nt::offset::TEB_STACK_LIMIT), 0x1000u64);
    i32::from(ntdll::NtProtectVirtualMemory(nt::CURRENT_PROCESS, &mut start, &mut size, READWRITE_GUARD, &mut 0) == nt::Status::SUCCESS)
}

// ---- Kleinkram ----

/// Kopiert bis einschließlich `c`, null = kam nicht vor
#[bridge::export]
pub unsafe extern "C" fn _memccpy(to: *mut u8, from: *const u8, c: i32, count: usize) -> *mut u8 {
    for i in 0..count {
        let byte = from.add(i).read();
        to.add(i).write(byte);
        if byte == c as u8 {
            return to.add(i + 1);
        }
    }
    null_mut()
}
/// Vertauscht je zwei Byte.
#[bridge::export]
pub unsafe extern "C" fn _swab(from: *const u8, to: *mut u8, count: i32) {
    for i in (0..(count.max(0) & !1) as usize).step_by(2) {
        let [a, b] = [from.add(i).read(), from.add(i + 1).read()];
        to.add(i).write(b);
        to.add(i + 1).write(a);
    }
}
type Same = unsafe extern "C" fn(*const u8, *const u8) -> i32;
#[bridge::export]
pub unsafe extern "C" fn _lsearch(key: *const u8, start: *mut u8, count: *mut u32, size: u32, order: Same) -> *const u8 {
    let found = ucrt::_lfind(key, start, count, size, order);
    if !found.is_null() {
        return found;
    }
    let new = start.add(count.read() as usize * size as usize);
    new.copy_from_nonoverlapping(key, size as usize);
    count.write(count.read() + 1);
    new
}
#[bridge::export]
pub unsafe extern "C" fn _lfind_s(key: *const u8, start: *const u8, count: *const u32, size: usize,
    order: unsafe extern "C" fn(usize, *const u8, *const u8) -> i32, context: usize) -> *const u8 {
    (0..count.read() as usize).map(|i| start.add(i * size)).find(|&at| order(context, key, at) == 0).unwrap_or(null())
}
#[bridge::export]
pub unsafe extern "C" fn _vacopy(to: *mut *const nt::Word, from: *const nt::Word) {
    to.write(from);
}
#[bridge::export]
pub unsafe extern "C" fn rand_s(to: *mut u32) -> i32 {
    if to.is_null() {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    if NtQuerySystemInformation(nt::SYSTEM_RANDOM, to.cast(), 4, null_mut()) == nt::Status::SUCCESS {
        return 0;
    }
    set_errno(code::ENOMEM);
    code::ENOMEM
}
/// Name lesbar machen. Klappt nur bei Typen, sonst kommt wie dokumentiert der Name selbst zurück.
#[bridge::export]
pub unsafe extern "C" fn __unDName(to: *mut u8, name: *const u8, room: i32, allocate: Option<unsafe extern "C" fn(usize)
    -> *mut u8>, _free: usize, _flags: u16) -> *mut u8 {
    let bytes = slice(name);
    let readable = names::readable(bytes).map(String::into_bytes).unwrap_or_else(|| bytes.to_vec());
    let (to, room) = match (to.is_null(), allocate) {
        (false, _) => (to, room.max(0) as usize),
        (true, Some(allocate)) => (allocate(readable.len() + 1), readable.len() + 1),
        (true, None) => (memory::malloc(readable.len() + 1), readable.len() + 1),
    };
    if to.is_null() || room == 0 {
        return null_mut();
    }
    string::put(to, &readable[..readable.len().min(room - 1)], Some(0));
    to
}
#[bridge::export]
pub unsafe extern "C" fn __unDNameEx(to: *mut u8, name: *const u8, room: i32, allocate: Option<unsafe extern "C" fn(usize)
    -> *mut u8>, free: usize, _parameter: usize, flags: u32) -> *mut u8 {
    __unDName(to, name, room, allocate, free, flags as u16)
}
#[bridge::export]
pub extern "C" fn __clean_type_info_names_internal(_list: u64) {}
/// Region für einen Bereich einer Datei sperren kann der Kernel noch nicht.
#[bridge::export]
pub extern "C" fn _locking(_number: i32, _mode: i32, _count: i32) -> i32 {
    refuse(code::EINVAL)
}
#[bridge::export]
pub unsafe extern "C" fn _creat(name: *const u8, mode: i32) -> i32 {
    file::_open(name, 0x302, mode) // lesen und schreiben, anlegen, leeren
}
#[bridge::export]
pub unsafe extern "C" fn _wcreat(name: *const u16, mode: i32) -> i32 {
    file::_wopen(name, 0x302, mode)
}
#[bridge::export]
pub unsafe extern "C" fn _putw(value: i32, stream: *mut file::File) -> i32 {
    if file::put(stream, &value.to_ne_bytes()) { value } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn _getw(stream: *mut file::File) -> i32 {
    let mut bytes = [0; 4];
    if file::fread(bytes.as_mut_ptr(), 1, 4, stream) == 4 { i32::from_ne_bytes(bytes) } else { -1 }
}
#[bridge::export]
pub unsafe extern "C" fn clearerr_s(stream: *mut file::File) -> i32 {
    if stream.is_null() {
        set_errno(code::EINVAL);
        return code::EINVAL;
    }
    file::clearerr(stream);
    0
}
/// Schließt Hilfsdateien. Das passiert hier erst mit dem Programm, also waren es keine.
#[bridge::export]
pub extern "C" fn _rmtmp() -> i32 {
    0
}
macro_rules! line_input {
    ($($plain:ident $checked:ident $read:ident $kind:ty: $end:expr, $stop:expr;)*) => { $(
        /// Eine Zeile ohne ihr Ende. Mit `room` ist sie zu lang ein Fehler.
        #[bridge::export]
        pub unsafe extern "C" fn $checked(to: *mut $kind, room: usize) -> *mut $kind {
            if to.is_null() || room == 0 {
                set_errno(code::EINVAL);
                return null_mut();
            }
            let mut used = 0;
            loop {
                let c = file::$read(file::__iob_func());
                if c == $end && used == 0 {
                    to.write(0);
                    return null_mut();
                }
                if c == $end || c == $stop {
                    break;
                }
                if used + 1 < room {
                    to.add(used).write(c as $kind);
                }
                used += 1;
            }
            if used >= room {
                to.write(0);
                set_errno(code::ERANGE);
                return null_mut();
            }
            to.add(used).write(0);
            to
        }
        #[bridge::export]
        pub unsafe extern "C" fn $plain(to: *mut $kind) -> *mut $kind {
            $checked(to, usize::MAX)
        }
    )* };
}
line_input! { gets gets_s fgetc u8: -1, 10; _getws _getws_s fgetwc u16: 0xffff, 10; }

// Umwandlungen mit Längenprüfung

#[bridge::export]
pub unsafe extern "C" fn wctomb_s(length: *mut i32, to: *mut u8, room: usize, c: u16) -> i32 {
    if to.is_null() {
        if !length.is_null() {
            length.write(0);
        }
        return 0;
    }
    let mut bytes = [0; 8];
    let used = wide::wctomb(bytes.as_mut_ptr(), c);
    if !length.is_null() {
        length.write(used);
    }
    let error = match usize::try_from(used) {
        Err(_) => code::EILSEQ,
        Ok(used) if used > room => code::ERANGE,
        Ok(used) => {
            to.copy_from_nonoverlapping(bytes.as_ptr(), used);
            return 0;
        }
    };
    if room > 0 {
        to.write(0);
    }
    set_errno(error);
    error
}
macro_rules! moving {
    ($($name:ident $convert:ident $to:ty, $from:ty;)*) => { $(
        /// Rückt `from` nicht weiter, wenn alles gepasst hat, sondern setzt es auf null.
        #[bridge::export]
        pub unsafe extern "C" fn $name(used: *mut usize, to: *mut $to, room: usize, from: *mut *const $from, count: usize,
            _state: usize) -> i32 {
            let result = wide::$convert(used, to, room, *from, count);
            if result == 0 && !to.is_null() {
                *from = null();
            }
            result
        }
    )* };
}
moving! { mbsrtowcs_s mbstowcs_s u16, u8; wcsrtombs_s wcstombs_s u8, u16; }
