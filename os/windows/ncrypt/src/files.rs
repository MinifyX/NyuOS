// SPDX-License-Identifier: GPL-2.0-or-later
//! Schlüssel, die bleiben sollen: jeder in einer eigenen Datei, verschlossen mit `CryptProtectData`. Die des Benutzers liegen in seinem
//! Profil, die des Rechners unter `C:\ProgramData`, und dort kommen nur der Ersteller, das System und Administratoren an sie heran.
use crate::{EXISTS, INTERNAL, NOT_THERE, OTHER_STATE};
use alloc::{format, string::String, vec, vec::Vec};
use client::{kernel32::*, ntdll::RtlFreeHeap, Found, NO_HANDLE};
use core::ptr::{null, null_mut};
use krypto::{hash::{Hash, Sha256}, Secret};
use nt::CURRENT_PROCESS;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn FlushFileBuffers(file: u64) -> i32;
    fn GetSystemTimeAsFileTime(time: *mut nt::Full);
    fn LocalFree(block: *mut u8) -> *mut u8;
}
#[bridge::import]
#[link(name = "crypt32", kind = "raw-dylib")]
extern "system" {
    fn CryptProtectData(data: *const Blob, about: *const u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
    fn CryptUnprotectData(data: *const Blob, about: *mut *mut u16, more: *const Blob, reserved: u64, prompt: u64, flags: u32, out: *mut Blob) -> i32;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(text: *const u16, revision: u32, descriptor: *mut *mut u8, size: *mut u32) -> i32;
}
/// DATA_BLOB
#[repr(C)]
struct Blob {
    size: u32,
    data: *mut u8,
}
/// SECURITY_ATTRIBUTES
#[repr(C)]
struct Attributes {
    size: u32,
    descriptor: *mut u8,
    inherit: i32,
}

/// Damit niemand einen Schlüssel für gewöhnliche geschützte Daten hält
const PURPOSE: &[u8] = b"NyuOS ncrypt 1";
const LOCAL_MACHINE: u32 = 4;
/// Größer wird auch ein Schlüssel für RSA mit 16384 Bits nicht.
const MOST: u64 = 1 << 16;
const ALREADY: u32 = 183;
const FILE_EXISTS: u32 = 80;

pub fn now() -> u64 {
    let mut time = nt::Full::default();
    unsafe { GetSystemTimeAsFileTime(&mut time) };
    time
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
unsafe fn text(from: *const u16) -> String {
    let length = (0..).take_while(|&at| *from.add(at) != 0).count();
    String::from_utf16_lossy(core::slice::from_raw_parts(from, length))
}
/// Der Ordner, vor ihm fehlende gleich mit
fn folder(machine: bool) -> Option<String> {
    let name = wide(if machine { "ProgramData" } else { "APPDATA" });
    let mut place = [0u16; 300];
    let count = unsafe { GetEnvironmentVariableW(name.as_ptr(), place.as_mut_ptr(), 300) } as usize;
    let mut path = String::from_utf16(place.get(..count).filter(|place| !place.is_empty())?).ok()?;
    for part in ["Microsoft", "Crypto", "Keys"] {
        path = format!("{path}\\{part}");
        unsafe { CreateDirectoryW(wide(&path).as_ptr(), 0) };
    }
    Some(path)
}
/// Der Dateiname verrät nicht, wie der Schlüssel heißt. Groß und klein ist dabei gleich.
pub fn file_name(name: &str) -> String {
    let lower: Vec<u8> = name.chars().flat_map(char::to_lowercase).collect::<String>().into_bytes();
    Sha256::of(&[&lower]).iter().map(|byte| format!("{byte:02x}")).collect()
}
fn path_of(name: &str, machine: bool) -> Result<String, u32> {
    Ok(format!("{}\\{}", folder(machine).ok_or(INTERNAL)?, file_name(name)))
}
pub fn exists(name: &str, machine: bool) -> Result<bool, u32> {
    Ok(unsafe { GetFileAttributesW(wide(&path_of(name, machine)?).as_ptr()) } != u32::MAX)
}

/// Rechte für eine Datei des Rechners. Zurück kommt ein Block für `LocalFree`.
unsafe fn closed() -> Option<*mut u8> {
    const QUERY: u32 = 8;
    const USER: u32 = 1;
    let (mut token, mut found, mut needed) = (0, [0u64; 16], 0);
    if OpenProcessToken(CURRENT_PROCESS, QUERY, &mut token) == 0 {
        return None;
    }
    let good = GetTokenInformation(token, USER, found.as_mut_ptr().cast(), 128, &mut needed);
    CloseHandle(token);
    let (mut sid, mut out) = (null_mut(), null_mut());
    if good == 0 || ConvertSidToStringSidW(found.as_ptr().cast::<*const u8>().read(), &mut sid) == 0 {
        return None;
    }
    let rights = wide(&format!("D:P(A;;FA;;;SY)(A;;FA;;;BA)(A;;FA;;;{})", text(sid)));
    LocalFree(sid.cast());
    (ConvertStringSecurityDescriptorToSecurityDescriptorW(rights.as_ptr(), 1, &mut out, null_mut()) != 0).then_some(out)
}
unsafe fn put(path: &[u16], data: &[u8], machine: bool) -> Result<(), u32> {
    let descriptor = if machine { closed().ok_or(INTERNAL)? } else { null_mut() };
    let security = Attributes { size: size_of::<Attributes>() as u32, descriptor, inherit: 0 };
    // GENERIC_WRITE, CREATE_ALWAYS
    let file = CreateFileW(path.as_ptr(), 0x4000_0000, 0, if machine { &raw const security as u64 } else { 0 }, 2, 0, 0);
    let error = client::last_error();
    if machine {
        LocalFree(descriptor);
    }
    if file == NO_HANDLE {
        return Err(as_result(error));
    }
    let mut count = 0;
    let good = WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len() && FlushFileBuffers(file) != 0;
    let error = client::last_error();
    CloseHandle(file);
    if good { Ok(()) } else { Err(as_result(error)) }
}
/// Fehler von Windows als HRESULT
fn as_result(error: u32) -> u32 {
    if error == 0 { INTERNAL } else { 0x8007_0000 | error & 0xffff }
}
/// Speichert. Auch der Name kommt mit in den verschlossenen Teil, die Beschreibung von `CryptProtectData` stünde lesbar davor. Erst entsteht die ganze Datei daneben, so bleibt bei einem Stromausfall die alte heil.
pub fn save(name: &str, machine: bool, content: &[u8], replace: bool) -> Result<(), u32> {
    let path = path_of(name, machine)?;
    let mut whole = Secret::new(&(name.len() as u32).to_le_bytes());
    whole.extend(name.as_bytes());
    whole.extend(content);
    unsafe {
        let mut sealed = Blob { size: 0, data: null_mut() };
        let (data, more) = (Blob { size: whole.len() as u32, data: whole.as_ptr().cast_mut() }, Blob { size: PURPOSE.len() as u32, data: PURPOSE.as_ptr().cast_mut() });
        if CryptProtectData(&data, null(), &more, 0, 0, 1 | if machine { LOCAL_MACHINE } else { 0 }, &mut sealed) == 0 {
            return Err(as_result(client::last_error()));
        }
        let (target, beside) = (wide(&path), wide(&format!("{path}.{:x}", GetCurrentThreadId())));
        let written = put(&beside, core::slice::from_raw_parts(sealed.data, sealed.size as usize), machine);
        LocalFree(sealed.data);
        // MOVEFILE_WRITE_THROUGH und nur auf Wunsch MOVEFILE_REPLACE_EXISTING
        let moved = written.and_then(|()| if MoveFileExW(beside.as_ptr(), target.as_ptr(), 8 | u32::from(replace)) != 0 {
            Ok(())
        } else {
            Err(match client::last_error() {
                ALREADY | FILE_EXISTS => EXISTS,
                error => as_result(error),
            })
        });
        if moved.is_err() {
            DeleteFileW(beside.as_ptr());
        }
        moved
    }
}
/// Name und Inhalt. Heißt der Schlüssel anders als die Datei, hat jemand sie vertauscht.
unsafe fn open(path: &str) -> Result<(String, Secret), u32> {
    // GENERIC_READ, OPEN_EXISTING
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return Err(match client::last_error() {
            2 | 3 => NOT_THERE,
            error => as_result(error),
        });
    }
    let (mut size, mut count) = (0, 0);
    let mut sealed = if GetFileSizeEx(file, &mut size) != 0 && size <= MOST { vec![0u8; size as usize] } else { Vec::new() };
    let good = ReadFile(file, sealed.as_mut_ptr(), sealed.len() as u32, &mut count, 0) != 0 && count as usize == sealed.len();
    CloseHandle(file);
    let mut plain = Blob { size: 0, data: null_mut() };
    let (data, more) = (Blob { size: count, data: sealed.as_mut_ptr() }, Blob { size: PURPOSE.len() as u32, data: PURPOSE.as_ptr().cast_mut() });
    if !good || CryptUnprotectData(&data, null_mut(), &more, 0, 0, 1, &mut plain) == 0 {
        return Err(OTHER_STATE);
    }
    let bytes = core::slice::from_raw_parts_mut(plain.data, plain.size as usize);
    let found = split(bytes).filter(|(name, _)| path.ends_with(&file_name(name)));
    krypto::wipe(bytes);
    LocalFree(plain.data);
    found.ok_or(OTHER_STATE)
}
fn split(whole: &[u8]) -> Option<(String, Secret)> {
    let (length, rest) = whole.split_first_chunk()?;
    let (name, content) = rest.split_at_checked(u32::from_le_bytes(*length) as usize)?;
    Some((core::str::from_utf8(name).ok()?.into(), Secret::new(content)))
}
pub fn load(name: &str, machine: bool) -> Result<(String, Secret), u32> {
    unsafe { open(&path_of(name, machine)?) }
}
pub fn delete(name: &str, machine: bool) -> Result<(), u32> {
    if unsafe { DeleteFileW(wide(&path_of(name, machine)?).as_ptr()) } != 0 { Ok(()) } else { Err(as_result(client::last_error())) }
}
/// Alle, die dieses Programm lesen darf. Was sich nicht öffnen lässt, gehört jemand anderem oder ist kaputt.
pub fn all(machine: bool) -> Vec<(String, Secret)> {
    let (Some(folder), mut found, mut list) = (folder(machine), Found::EMPTY, Vec::new()) else { return Vec::new() };
    unsafe {
        let search = FindFirstFileW(wide(&format!("{folder}\\*")).as_ptr(), &mut found);
        if search == NO_HANDLE {
            return list;
        }
        loop {
            // Halb geschriebene haben hinten noch etwas dran.
            if let Ok(name) = String::from_utf16(found.name()) {
                if name.len() == 64 {
                    list.extend(open(&format!("{folder}\\{name}")).ok());
                }
            }
            if FindNextFileW(search, &mut found) == 0 {
                break;
            }
        }
        FindClose(search);
    }
    list
}
/// Ein Block für `NCryptFreeBuffer`
pub unsafe fn free(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
