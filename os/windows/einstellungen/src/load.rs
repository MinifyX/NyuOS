// SPDX-License-Identifier: GPL-2.0-or-later
//! Lädt ein Installationsprogramm vom Hersteller, prüft, ob es wirklich von ihm ist, und startet es.
//!
//! Ohne Ausnahme: nur die Adressen aus `defaults.rs`, nur HTTPS, Umleitungen nur zu Rechnern, die dort stehen. Gestartet wird nur, was
//! die genannte Firma unterschrieben hat, und ab der Prüfung kann niemand mehr in die Datei schreiben.
use crate::getting::{installed, Needs, News};
use alloc::{format, string::String, vec, vec::Vec};
use base::text::slice;
use ordner::names::units;
use client::{kernel32::*, ntdll::NtQuerySystemInformation, NO_HANDLE};
use core::ptr::{null, null_mut};
use gui::wide;
use nt::system::{DeviceUsage, SYSTEM_DEVICES};

#[bridge::import]
#[link(name = "winhttp", kind = "raw-dylib")]
extern "system" {
    fn WinHttpOpen(agent: *const u16, access: u32, proxy: *const u16, bypass: *const u16, flags: u32) -> u64;
    fn WinHttpConnect(session: u64, host: *const u16, port: u16, reserved: u32) -> u64;
    fn WinHttpOpenRequest(connect: u64, method: *const u16, path: *const u16, version: *const u16, referrer: *const u16, accept: *const u64, flags: u32) -> u64;
    fn WinHttpCloseHandle(handle: u64) -> i32;
    fn WinHttpSetOption(handle: u64, option: u32, buffer: *const u32, length: u32) -> i32;
    fn WinHttpSendRequest(request: u64, headers: *const u16, length: u32, optional: *const u8, optional_length: u32, total: u32, context: u64) -> i32;
    fn WinHttpReceiveResponse(request: u64, reserved: u64) -> i32;
    fn WinHttpQueryHeaders(request: u64, level: u32, name: *const u16, buffer: *mut u16, length: *mut u32, index: *mut u32) -> i32;
    fn WinHttpReadData(request: u64, buffer: *mut u8, length: u32, count: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForSingleObject(handle: u64, time: u32) -> u32;
    fn GetExitCodeProcess(process: u64, code: *mut u32) -> i32;
    fn GetTempPathW(length: u32, buffer: *mut u16) -> u32;
    fn CreateFileMappingW(file: u64, security: u64, protection: u32, high: u32, low: u32, name: *const u16) -> u64;
    fn MapViewOfFile(mapping: u64, access: u32, high: u32, low: u32, length: u64) -> *const u8;
    fn UnmapViewOfFile(view: *const u8) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut u64);
    fn GetFileSizeEx(file: u64, size: *mut u64) -> i32;
}
#[bridge::import]
#[link(name = "bcryptprimitives", kind = "raw-dylib")]
extern "system" {
    fn ProcessPrng(buffer: *mut u8, length: u64) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut [u64; 14]) -> i32;
}

/// Woher ein Programm kommt. Der erste Rechner gehört zur Adresse, die übrigen sind die, zu denen er umleiten darf.
pub struct Source {
    pub hosts: &'static [&'static str],
    pub path: &'static str,
    /// Firma im Zertifikat der Unterschrift
    pub maker: &'static str,
    /// Damit installiert es sich ohne Fragen.
    pub arguments: &'static str,
    /// So viel Platz braucht es beim Installieren, daran bemisst sich der Balken.
    pub needs: Needs,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Trouble {
    /// Der Benutzer will nicht mehr.
    Stopped,
    Connection,
    /// Keine sichere Verbindung, oder die Umleitung führt woandershin
    Unsafe,
    /// Der Server hat es nicht.
    Missing,
    Disk,
    /// Nicht vom Hersteller
    Forged,
    Refused,
    /// Der Benutzer gab ihm keine Administratorrechte.
    Denied,
}

const SECURE_FAILURE: u32 = 12175;
/// Größer ist kein Installationsprogramm eines Browsers.
const MOST: u64 = 600 << 20;

struct Web(u64);
impl Drop for Web {
    fn drop(&mut self) {
        unsafe { WinHttpCloseHandle(self.0) };
    }
}
struct Handle(u64);
impl Drop for Handle {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
/// Eigener Ordner für die Datei, damit nichts anderes daneben liegt, was sie mitladen könnte. Am Ende verschwindet beides.
struct Place {
    folder: Vec<u16>,
    file: Vec<u16>,
}
impl Place {
    unsafe fn new() -> Option<Place> {
        let mut home = [0u16; 300];
        let length = GetTempPathW(300, home.as_mut_ptr()) as usize;
        let mut number = [0u8; 8];
        if !(1..300).contains(&length) || ProcessPrng(number.as_mut_ptr(), 8) == 0 {
            return None;
        }
        let folder = [&home[..length], &units(&format!("Laden-{:016x}", u64::from_le_bytes(number)))].concat();
        let place = Place { file: [&folder[..], &wide(r"\Setup.exe")].concat(), folder: [&folder[..], &[0]].concat() };
        (CreateDirectoryW(place.folder.as_ptr(), 0) != 0).then_some(place)
    }
}
impl Drop for Place {
    fn drop(&mut self) {
        unsafe {
            DeleteFileW(self.file.as_ptr());
            RemoveDirectoryW(self.folder.as_ptr());
        }
    }
}

fn fault() -> Trouble {
    if client::last_error() == SECURE_FAILURE { Trouble::Unsafe } else { Trouble::Connection }
}
/// Rechner und Pfad einer Umleitung. Alles, was nicht genau so aussieht wie erwartet, gilt nicht.
fn split(url: &str) -> Option<(&str, &str)> {
    let rest = url.strip_prefix("https://")?;
    let at = rest.find('/')?;
    Some(rest.split_at(at))
}
unsafe fn header(request: u64, which: u32) -> Option<String> {
    let mut text = [0u16; 2100];
    let mut length = size_of_val(&text) as u32 - 2;
    (WinHttpQueryHeaders(request, which, null(), text.as_mut_ptr(), &mut length, null_mut()) != 0).then(|| String::from_utf16_lossy(slice(text.as_ptr())))
}
/// Fragt an, folgt Umleitungen und liefert die Antwort mit dem Inhalt, dazu alles, was dafür offen bleiben muss.
unsafe fn ask(session: &Web, source: &Source) -> Result<(Web, Web), Trouble> {
    const LOCATION: u32 = 33;
    const REDIRECTS: u32 = 88;
    let (mut host, mut path) = (String::from(source.hosts[0]), String::from(source.path));
    for _ in 0..6 {
        let connect = Web(WinHttpConnect(session.0, wide(&host).as_ptr(), 443, 0));
        let request = Web(WinHttpOpenRequest(connect.0, null(), wide(&path).as_ptr(), null(), null(), null(), 0x80_0000));
        if request.0 == 0 || WinHttpSetOption(request.0, REDIRECTS, &0, 4) == 0 || WinHttpSendRequest(request.0, null(), 0, null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, 0) == 0 {
            return Err(fault());
        }
        match header(request.0, 19).as_deref() {
            Some("200") => return Ok((connect, request)),
            Some("301" | "302" | "303" | "307" | "308") => {}
            _ => return Err(Trouble::Missing),
        }
        let next = header(request.0, LOCATION).ok_or(Trouble::Missing)?;
        let (to, rest) = split(&next).filter(|next| source.hosts.contains(&next.0)).ok_or(Trouble::Unsafe)?;
        (host, path) = (to.into(), rest.into());
    }
    Err(Trouble::Missing)
}
unsafe fn load(source: &Source, place: &Place, tell: &dyn Fn(News) -> bool) -> Result<(), Trouble> {
    // Der Name des Systems genügt, mehr soll der Hersteller nicht erfahren.
    let session = Web(WinHttpOpen(wide("NyuOS").as_ptr(), 0, null(), null(), 0));
    let (_connect, request) = ask(&session, source)?;
    let all = header(request.0, 5).and_then(|text| text.parse::<u64>().ok());
    if all.is_some_and(|all| all > MOST) {
        return Err(Trouble::Missing);
    }
    let file = Handle(CreateFileW(place.file.as_ptr(), 0x4000_0000, 0, 0, 1, 0x80, 0));
    if file.0 == NO_HANDLE {
        return Err(Trouble::Disk);
    }
    let (mut part, mut done, mut percent) = (vec![0u8; 1 << 17], 0u64, 0);
    loop {
        let (mut count, mut written) = (0, 0);
        if WinHttpReadData(request.0, part.as_mut_ptr(), part.len() as u32, &mut count) == 0 {
            return Err(fault());
        }
        if count == 0 {
            break;
        }
        done += u64::from(count);
        if done > MOST {
            return Err(Trouble::Missing);
        }
        if WriteFile(file.0, part.as_ptr(), count, &mut written, 0) == 0 || written != count {
            return Err(Trouble::Disk);
        }
        percent = all.map_or(percent, |all| (done * 100 / all.max(1)).min(100) as u32);
        if !tell(News::Percent(percent)) {
            return Err(Trouble::Stopped);
        }
    }
    // Bricht die Verbindung ab, sieht das hier aus wie das Ende.
    if all.is_some_and(|all| all != done) { Err(Trouble::Connection) } else { Ok(()) }
}
/// Zeigt `work` den ganzen Inhalt einer Datei.
unsafe fn with_bytes<T>(file: &Handle, work: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let mut size = 0;
    if GetFileSizeEx(file.0, &mut size) == 0 || size == 0 {
        return None;
    }
    let mapping = Handle(CreateFileMappingW(file.0, 0, 2, 0, 0, null()));
    let view = MapViewOfFile(mapping.0, 4, 0, 0, 0);
    if view.is_null() {
        return None;
    }
    let result = work(core::slice::from_raw_parts(view, size as usize));
    UnmapViewOfFile(view);
    Some(result)
}
/// Die Firma, die dieses Programm unterschrieben hat. `None`, wenn das niemand getan hat oder es nicht stimmt. Mit einem zurückgezogenen Zertifikat gilt es auch nicht.
unsafe fn signer(bytes: &[u8]) -> Option<String> {
    let mut ticks = 0;
    GetSystemTimeAsFileTime(&mut ticks);
    let now = (ticks / 10_000_000).saturating_sub(11_644_473_600);
    let roots = zert::Roots::for_programs(secure::program_roots()).with_blocked(secure::blocked());
    zert::signer(bytes, &roots, now, &mut |path| zert::revoked::worst(&secure::revoked(path, false))).ok()
}
/// Ist die Datei von dieser Firma? Das Handle erlaubt niemandem zu schreiben, solange es offen ist.
unsafe fn is_from(file: &Handle, maker: &str) -> bool {
    with_bytes(file, |bytes| signer(bytes)).flatten().is_some_and(|name| name == maker)
}
/// Prüfsumme einer Datei und wer sie unterschrieben hat. `None`, wenn sie sich nicht lesen lässt
pub unsafe fn examine(path: &str) -> Option<([u8; 32], Option<String>)> {
    // Solange sie offen ist, kann niemand hineinschreiben, wegräumen darf man sie.
    let file = Handle(CreateFileW(wide(path).as_ptr(), 0x8000_0000, 5, 0, 3, 0x80, 0));
    if file.0 == NO_HANDLE {
        return None;
    }
    with_bytes(&file, |bytes| {
        let mut hash = krypto::hash::Sha256::default();
        hash.add(bytes);
        (hash.finish(), signer(bytes))
    })
}
/// So viele Bytes las und schrieb der Datenträger seit dem Start. Der freie Platz taugt nicht als Maß: Installer löschen zwischendurch und
/// schreiben dann neu, da stünde der Balken still.
unsafe fn moved() -> u64 {
    let (mut usage, mut needed) = (DeviceUsage::default(), 0);
    NtQuerySystemInformation(SYSTEM_DEVICES, (&raw mut usage).cast(), size_of::<DeviceUsage>() as u32, &mut needed);
    usage.disk_read + usage.disk_written
}
/// Startet das Programm, wartet, bis es fertig ist, und liefert, was es am Ende meldet. Will der Benutzer nicht mehr, installiert es sich trotzdem zu Ende.
unsafe fn install(place: &Place, source: &Source, size: u64, tell: &dyn Fn(News) -> bool) -> Result<u32, Trouble> {
    const KEEP_PROCESS: u64 = 0x40;
    const NO_MESSAGES: u64 = 0x400;
    const CANCELLED: u32 = 1223;
    // Sie installieren sich für alle, das braucht Administratorrechte. Ohne Fragen holen sie sich die nicht selbst.
    let (verb, arguments) = (wide("runas"), wide(source.arguments));
    let (before, expected) = (moved(), source.needs.bytes(size));
    let mut order = [0u64; 14];
    (order[0], order[2], order[3], order[4], order[6]) = (112 | (KEEP_PROCESS | NO_MESSAGES) << 32, verb.as_ptr() as u64, place.file.as_ptr() as u64, arguments.as_ptr() as u64, 1);
    if ShellExecuteExW(&mut order) == 0 {
        return Err(if client::last_error() == CANCELLED { Trouble::Denied } else { Trouble::Refused });
    }
    let process = Handle(order[13]);
    while process.0 != 0 && WaitForSingleObject(process.0, 500) != 0 {
        tell(News::Installing(installed(moved().saturating_sub(before), expected)));
    }
    let mut code = 0;
    if process.0 != 0 {
        GetExitCodeProcess(process.0, &mut code);
    }
    Ok(code)
}
pub unsafe fn get(source: &Source, tell: &dyn Fn(News) -> bool) -> Result<u32, Trouble> {
    let place = Place::new().ok_or(Trouble::Disk)?;
    load(source, &place, tell)?;
    let file = Handle(CreateFileW(place.file.as_ptr(), 0x8000_0000, 1, 0, 3, 0x80, 0));
    if file.0 == NO_HANDLE || !is_from(&file, source.maker) {
        return Err(Trouble::Forged);
    }
    if !tell(News::Installing(0)) {
        return Err(Trouble::Stopped);
    }
    let mut size = 0;
    GetFileSizeEx(file.0, &mut size);
    let result = install(&place, source, size, tell);
    drop(file);
    result
}
