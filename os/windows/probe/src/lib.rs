// SPDX-License-Identifier: GPL-2.0-or-later
//! Bibliothek mit einer COM-Klasse, nur für den Selbsttest: So sieht aus, was Installer mit `regsvr32` anmelden.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;
mod vulkan;
use alloc::{format, vec::Vec};
use client::kernel32::*;
use com::{guid, Guid, Table, NO_INTERFACE, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn RegSetKeyValueW(key: u64, path: *const u16, name: *const u16, kind: u32, data: *const u8, size: u32) -> u32;
    fn RegDeleteTreeW(key: u64, path: *const u16) -> u32;
}
const FACTORY: Guid = guid(1, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const CLASS: Guid = guid(0x6e79_756f, 0x7343, 0x5001, [0x9f, 0x4d, 0x54, 0x65, 0x73, 0x74, 0x4e, 0x79]);
const KEY: &str = "CLSID\\{6E79756F-7343-5001-9F4D-546573744E79}";
const ROOT: u64 = 0xffff_ffff_8000_0000;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn set(path: &str, name: &str, text: &[u16]) -> u32 {
    let name = wide(name);
    match RegSetKeyValueW(ROOT, wide(path).as_ptr(), name.as_ptr(), 1, text.as_ptr().cast(), 2 * text.len() as u32) {
        0 => OK,
        error => 0x8007_0000 | error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn DllRegisterServer() -> u32 {
    let mut own = [0u16; 1024];
    let length = GetModuleFileNameW(GetModuleHandleW(wide("probe.dll").as_ptr()), own.as_mut_ptr(), 1024) as usize;
    let key = format!(r"{KEY}\InprocServer32");
    match set(&key, "", &own[..length + 1]) {
        OK => set(&key, "ThreadingModel", &wide("Both")) | set(r"NyuOS.Probe\CLSID", "", &wide(&KEY[6..])),
        error => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn DllUnregisterServer() -> u32 {
    match RegDeleteTreeW(ROOT, wide(KEY).as_ptr()) | RegDeleteTreeW(ROOT, wide("NyuOS.Probe").as_ptr()) {
        0 => OK,
        error => 0x8007_0000 | error,
    }
}
/// Schreibt mit, was `regsvr32 /i` übergibt.
#[bridge::export]
pub unsafe extern "system" fn DllInstall(on: i32, text: *const u16) -> u32 {
    let length = (0..).take_while(|&i| *text.add(i) != 0).count();
    let text = [&wide(if on != 0 { "an" } else { "ab" })[..2], core::slice::from_raw_parts(text, length + 1)].concat();
    set("NyuOS.Probe", "Angaben", &text)
}
/// Für `rundll32`
#[bridge::export]
pub unsafe extern "system" fn ProbeW(_window: u64, _module: u64, text: *const u16, show: i32) {
    ExitProcess(if show == 10 { (0..).take_while(|&i| *text.add(i) != 0).map(|i| u32::from(*text.add(i))).sum() } else { 1 });
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}

#[bridge::import]
#[link(name = "msi", kind = "raw-dylib")]
extern "system" {
    fn MsiGetPropertyW(install: u32, name: *const u16, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiSetPropertyW(install: u32, name: *const u16, value: *const u16) -> u32;
    fn MsiGetActiveDatabase(install: u32) -> u32;
    fn MsiDatabaseOpenViewW(database: u32, query: *const u16, view: *mut u32) -> u32;
    fn MsiViewExecute(view: u32, record: u32) -> u32;
    fn MsiViewFetch(view: u32, record: *mut u32) -> u32;
    fn MsiRecordGetStringW(record: u32, field: u32, buffer: *mut u16, size: *mut u32) -> u32;
    fn MsiGetMode(install: u32, mode: i32) -> i32;
}
const FAILURE: u32 = 1603;
/// Eigene Aktion eines Pakets, bevor sich etwas ändert: liest über die Installation und setzt eine Eigenschaft.
#[bridge::export]
pub unsafe extern "system" fn MsiSetzen(install: u32) -> u32 {
    let (mut text, mut size) = ([0u16; 200], 200);
    if MsiGetPropertyW(install, wide("ProductName").as_ptr(), text.as_mut_ptr(), &mut size) != 0 {
        return FAILURE;
    }
    let (mut view, mut record, mut version, mut length) = (0, 0, [0u16; 50], 50);
    let query = wide("SELECT `Value` FROM `Property` WHERE `Property`='ProductVersion'");
    if MsiDatabaseOpenViewW(MsiGetActiveDatabase(install), query.as_ptr(), &mut view) | MsiViewExecute(view, 0) | MsiViewFetch(view, &mut record) | MsiRecordGetStringW(record, 1, version.as_mut_ptr(), &mut length) != 0 {
        return FAILURE;
    }
    let value = [&text[..size as usize], &[32], &version[..length as usize + 1]].concat();
    MsiSetPropertyW(install, wide("VON_AUSSEN").as_ptr(), value.as_ptr())
}
/// Aufgeschoben: Dann gibt es nur noch die eigenen Angaben.
#[bridge::export]
pub unsafe extern "system" fn MsiSpaeter(install: u32) -> u32 {
    const SCHEDULED: i32 = 16;
    const MACHINE: u64 = 0xffff_ffff_8000_0002;
    let (mut text, mut size) = ([0u16; 200], 200);
    if MsiGetPropertyW(install, wide("CustomActionData").as_ptr(), text.as_mut_ptr(), &mut size) != 0 || MsiGetMode(install, SCHEDULED) == 0 {
        return FAILURE;
    }
    // Wer nur für sich installiert, darf das nicht. Dann zählt es auch nicht.
    RegSetKeyValueW(MACHINE, wide("Software\\Nyu Einbau").as_ptr(), wide("Spaeter").as_ptr(), 1, text.as_ptr().cast(), 2 * (size + 1));
    0
}
#[bridge::export]
pub extern "system" fn MsiSchlecht(_install: u32) -> u32 {
    FAILURE
}

/// So viele Objekte sind noch in Gebrauch.
static LIVING: AtomicU32 = AtomicU32::new(0);
#[bridge::export]
pub extern "system" fn DllCanUnloadNow() -> u32 {
    u32::from(LIVING.load(SeqCst) != 0)
}
struct Thing(#[allow(dead_code)] &'static Table<5>);
static THING: Thing = Thing(&TABLE);
static TABLE: Table<5> = Table([query as *const (), hold as *const (), release as *const (), create as *const (), lock as *const ()]);
#[bridge::export]
pub unsafe extern "system" fn DllGetClassObject(class: *const Guid, kind: *const Guid, result: *mut u64) -> u32 {
    result.write(0);
    match *class {
        CLASS => wide_query(&raw const THING as u64, kind, result),
        COMMAND_CLASS => wide_query(&raw const MAKER as u64, kind, result),
        _ => 0x8004_0111,
    }
}
#[bridge::callback]
unsafe extern "system" fn query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, FACTORY].contains(&*kind);
    result.write(if known { this } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    wide_hold(this);
    OK
}
#[bridge::callback]
extern "system" fn hold(_this: u64) -> u32 {
    LIVING.fetch_add(1, SeqCst) + 1
}
#[bridge::callback]
extern "system" fn release(_this: u64) -> u32 {
    LIVING.fetch_sub(1, SeqCst) - 1
}
#[bridge::callback]
unsafe extern "system" fn create(this: u64, outer: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if outer != 0 { 0x8004_0110 } else { wide_query(this, kind, result) }
}
#[bridge::callback]
extern "system" fn lock(_this: u64, on: i32) -> u32 {
    LIVING.fetch_add(if on != 0 { 1 } else { u32::MAX }, SeqCst);
    OK
}

/// Eintrag im Rechtsklick (`IExplorerCommand`). Er nennt, wie viele Dateien er bekam, und hinterlässt neben der ersten eine Spur.
const COMMAND_CLASS: Guid = guid(0x6e79_756f, 0x7343, 0x5002, [0x9f, 0x4d, 0x54, 0x65, 0x73, 0x74, 0x4e, 0x79]);
const COMMAND: Guid = guid(0xa08c_e4d0, 0xfa25, 0x44ab, [0xb5, 0x7c, 0xc7, 0xb1, 0xc3, 0x23, 0xe0, 0xb9]);
struct Command(#[allow(dead_code)] &'static Table<11>);
static MAKER: Thing = Thing(&MAKER_TABLE);
static MAKER_TABLE: Table<5> = Table([query as *const (), hold as *const (), release as *const (), create_command as *const (), lock as *const ()]);
static ENTRY: Command = Command(&ENTRY_TABLE);
static ENTRY_TABLE: Table<11> = Table([entry_query as *const (), hold as *const (), release as *const (), entry_title as *const (), com::refuse::<3> as *const (),
    com::refuse::<3> as *const (), com::refuse::<2> as *const (), entry_state as *const (), entry_invoke as *const (), entry_flags as *const (), com::refuse::<2> as *const ()]);
#[bridge::callback]
unsafe extern "system" fn create_command(_this: u64, outer: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if outer != 0 { 0x8004_0110 } else { wide_entry_query(&raw const ENTRY as u64, kind, result) }
}
#[bridge::callback]
unsafe extern "system" fn entry_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, COMMAND].contains(&*kind);
    result.write(if known { this } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    wide_hold(this);
    OK
}
/// Zahl der Dateien und der Pfad der ersten
unsafe fn given(files: u64) -> (u32, Vec<u16>) {
    let (mut count, mut first) = (0, 0u64);
    com::method::<unsafe extern "system" fn(nt::Word, *mut u32) -> u32>(files, 7)(files as nt::Word, &mut count);
    com::method::<unsafe extern "system" fn(nt::Word, u32, *mut u64) -> u32>(files, 8)(files as nt::Word, 0, &mut first);
    let path = com::item_path(first).unwrap_or_default();
    com::release(first);
    (count, path)
}
fn ends(path: &[u16], ending: &str) -> bool {
    path.ends_with(&wide(ending)[..ending.len()])
}
#[bridge::callback]
unsafe extern "system" fn entry_title(_this: u64, files: u64, result: *mut *mut u16) -> u32 {
    com::give(&wide(&format!("&Prüfen: {}\t", given(files).0)), result)
}
#[bridge::callback]
unsafe extern "system" fn entry_state(_this: u64, files: u64, _slow: i32, state: *mut u32) -> u32 {
    let (_, path) = given(files);
    if ends(&path, ".absturz") {
        ExitProcess(3);
    }
    while ends(&path, ".haengt") {
        core::hint::spin_loop();
    }
    state.write(if ends(&path, ".versteckt") { 2 } else { ends(&path, ".grau").into() });
    OK
}
#[bridge::callback]
unsafe extern "system" fn entry_invoke(_this: u64, files: u64, _context: u64) -> u32 {
    let (count, path) = given(files);
    let name = format!("{}.{count}", alloc::string::String::from_utf16_lossy(&path));
    let file = CreateFileW(wide(&name).as_ptr(), 0x4000_0000, 0, 0, 2, 0, 0);
    CloseHandle(file);
    OK
}
#[bridge::callback]
unsafe extern "system" fn entry_flags(_this: u64, flags: *mut u32) -> u32 {
    flags.write(0);
    OK
}

/// Dasselbe für die Windows Runtime: Man fragt mit einem Namen, und die Fabrik kann sich selbst beschreiben.
#[bridge::export]
pub unsafe extern "system" fn DllGetActivationFactory(class: u64, result: *mut u64) -> u32 {
    let mut length = 0;
    let text = WindowsGetStringRawBuffer(class, &mut length);
    let known = core::slice::from_raw_parts(text, length as usize) == &wide("NyuOS.Probe.Klasse")[..18];
    result.write(if known { &raw const MODERN as u64 } else { 0 });
    if !known {
        return 0x8004_0154;
    }
    wide_hold(0);
    OK
}
#[bridge::import]
#[link(name = "api-ms-win-core-winrt-string-l1-1-0", kind = "raw-dylib")]
extern "system" {
    fn WindowsGetStringRawBuffer(string: u64, length: *mut u32) -> *const u16;
}
const ACTIVATION: Guid = guid(0x35, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
struct Modern(#[allow(dead_code)] &'static Table<7>);
static MODERN: Modern = Modern(&MODERN_TABLE);
static MODERN_TABLE: Table<7> = Table([modern_query as *const (), hold as *const (), release as *const (), com::refuse::<3> as *const (),
    com::refuse::<2> as *const (), com::refuse::<2> as *const (), modern_create as *const ()]);
#[bridge::callback]
unsafe extern "system" fn modern_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, ACTIVATION].contains(&*kind);
    result.write(if known { this } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    wide_hold(this);
    OK
}
#[bridge::callback]
unsafe extern "system" fn modern_create(this: u64, result: *mut u64) -> u32 {
    wide_hold(this);
    result.write(this);
    OK
}

/// Hängt an die Umgebungsvariable `PROBE` an, was der Lader meldet, dazu ein Buchstabe für den dritten Wert.
#[bridge::export]
unsafe extern "system" fn entry(_module: u64, reason: u32, more: u64) -> i32 {
    note(match reason {
        1 => "A",
        0 => "E",
        2 => "a",
        _ => "e",
    });
    note(if more != 0 { "!" } else { "." });
    let mut wish = [0u16; 8];
    let refused = reason == 1 && GetEnvironmentVariableW(wide("PROBE_NEIN").as_ptr(), wish.as_mut_ptr(), 8) != 0;
    (!refused).into()
}
#[bridge::callback]
unsafe extern "system" fn callback(_module: u64, reason: u32, _more: u64) {
    note(if reason == 1 { "t" } else { "" });
}
unsafe fn note(text: &str) {
    let mut old = [0u16; 200];
    let name = wide("PROBE");
    let length = GetEnvironmentVariableW(name.as_ptr(), old.as_mut_ptr(), 200) as usize;
    let new: Vec<u16> = old[..length.min(199)].iter().copied().chain(text.encode_utf16()).chain([0]).collect();
    SetEnvironmentVariableW(name.as_ptr(), new.as_ptr());
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetEnvironmentVariableW(name: *const u16, value: *const u16) -> i32;
}

/// Threadeigener Speicher, wie ihn der Übersetzer von C anlegt: Anfangswert, Platz für die Nummer, Rückrufe
#[repr(C)]
pub struct Local {
    start: *const u64,
    end: *const u64,
    index: *const AtomicU32,
    callbacks: *const [Option<unsafe extern "system" fn(nt::Word, u32, nt::Word)>; 2],
    zeros: [u32; 2],
}
unsafe impl Sync for Local {}
static FIRST: u64 = 40;
static INDEX: AtomicU32 = AtomicU32::new(0);
struct Callbacks([Option<unsafe extern "system" fn(nt::Word, u32, nt::Word)>; 2]);
static CALLBACKS: Callbacks = Callbacks([Some(callback), None]);
#[no_mangle]
#[used]
pub static _tls_used: Local = Local { start: &FIRST, end: (&raw const FIRST).wrapping_add(1), index: &INDEX, callbacks: &CALLBACKS.0, zeros: [0; 2] };
/// Zählt im Speicher des Threads und in dem der Bibliothek.
#[bridge::export]
pub unsafe extern "system" fn ProbeCount(shared: *mut u32) -> u64 {
    static SHARED: AtomicU32 = AtomicU32::new(0);
    shared.write(SHARED.fetch_add(1, SeqCst) + 1);
    let blocks: *const *mut u64;
    #[cfg(target_arch = "x86")]
    core::arch::asm!("mov {}, fs:[0x2c]", out(reg) blocks, options(nostack, readonly));
    #[cfg(target_arch = "x86_64")]
    core::arch::asm!("mov {}, gs:[0x58]", out(reg) blocks, options(nostack, readonly));
    let own = blocks.add(INDEX.load(SeqCst) as usize).read();
    own.write(own.read() + 1);
    own.read()
}
