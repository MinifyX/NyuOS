// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateisystem für `<experimental/filesystem>`. Das neue `<filesystem>` ruft das System selbst, das von 2013 kommt
//! über `old.rs` hierher.
#![cfg_attr(old, allow(dead_code))]
use crate::*;
use base::text::slice;
use client::{kernel32::*, last_error, Found, NO_HANDLE};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentDirectoryW(size: u32, buffer: *mut u16) -> u32;
    fn SetCurrentDirectoryW(name: *const u16) -> i32;
    fn GetTempPathW(size: u32, buffer: *mut u16) -> u32;
    fn CreateHardLinkW(name: *const u16, old: *const u16, security: u64) -> i32;
    fn CreateSymbolicLinkW(name: *const u16, target: *const u16, flags: u32) -> u8;
    fn GetFileInformationByHandle(file: u64, information: *mut [u32; 13]) -> i32;
    fn SetFilePointerEx(file: u64, offset: nt::FullSigned, new: *mut i64, way: u32) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn SetFileTime(file: u64, created: *const nt::Full, read: *const nt::Full, written: *const nt::Full) -> i32;
    fn GetFileAttributesExW(name: *const u16, level: u32, information: *mut [u32; 9]) -> i32;
    fn MultiByteToWideChar(page: u32, flags: u32, from: *const u8, count: i32, to: *mut u16, room: i32) -> i32;
    fn WideCharToMultiByte(page: u32, flags: u32, from: *const u16, count: i32, to: *mut u8, room: i32, default: u64, used: u64) -> i32;
}
/// So lang ist jeder Name höchstens, samt Ende.
const LONGEST: usize = 260;
const NOT_FOUND: i32 = -1;
const NONE: i32 = 0;
const REGULAR: i32 = 1;
const FOLDER: i32 = 2;
const READ_ONLY: u32 = 1;
const FOLDERS_TOO: u32 = 0x0200_0000;
const SHARE_ALL: u32 = 7;
const OPEN_EXISTING: u32 = 3;
const WRITE_DATA: u32 = 0x4000_0000;
const READ_ATTRIBUTES: u32 = 0x80;
const WRITE_ATTRIBUTES: u32 = 0x100;
/// Schritte von 100 ns zwischen 1601 und 1970
const EPOCH: i64 = 116_444_736_000_000_000;

fn error_of(done: bool) -> i32 {
    if done { 0 } else { last_error() as i32 }
}
fn kind(attributes: u32) -> i32 {
    if attributes & 0x10 != 0 { FOLDER } else { REGULAR }
}
/// Verknüpfungen kennt das Dateisystem nicht, `_Lstat` sieht deshalb dasselbe.
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Stat(name: *const u16, permissions: *mut i32) -> i32 {
    let attributes = GetFileAttributesW(name);
    if attributes == u32::MAX {
        // Kein Zugriff oder unbekannt ist etwas anderes als „gibt es nicht“.
        return if matches!(last_error(), 2 | 3 | 15 | 53 | 67 | 123 | 161) { NOT_FOUND } else { NONE };
    }
    if !permissions.is_null() {
        permissions.write(if attributes & READ_ONLY != 0 { 0o555 } else { 0o777 });
    }
    kind(attributes)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Lstat(name: *const u16, permissions: *mut i32) -> i32 {
    _Stat(name, permissions)
}
/// Attribute, drei Zeiten, Größe
unsafe fn details(name: *const u16) -> Option<[u32; 9]> {
    let mut information = [0; 9];
    (GetFileAttributesExW(name, 0, &mut information) != 0).then_some(information)
}
fn whole(low: u32, high: u32) -> u64 {
    u64::from(high) << 32 | u64::from(low)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _File_size(name: *const u16) -> nt::Full {
    details(name).map_or(0, |found| whole(found[8], found[7]))
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Last_write_time(name: *const u16) -> nt::FullSigned {
    details(name).map_or(-1, |found| whole(found[5], found[6]) as i64 - EPOCH)
}
pub struct Open(u64);
impl Open {
    unsafe fn new(name: *const u16, access: u32) -> Option<Open> {
        let file = CreateFileW(name, access, SHARE_ALL, 0, OPEN_EXISTING, FOLDERS_TOO, 0);
        (file != NO_HANDLE).then_some(Open(file))
    }
}
impl Drop for Open {
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Set_last_write_time(name: *const u16, time: nt::FullSigned) -> i32 {
    let time = time.wrapping_add(EPOCH) as u64;
    Open::new(name, WRITE_ATTRIBUTES).is_some_and(|file| SetFileTime(file.0, core::ptr::null(), core::ptr::null(), &time) != 0).into()
}
/// Sind beide dieselbe Datei? -1, wenn es eine davon nicht gibt.
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Equivalent(one: *const u16, other: *const u16) -> i32 {
    let identity = |name| {
        let file = Open::new(name, READ_ATTRIBUTES)?;
        let mut information = [0; 13];
        // Nummer des Laufwerks und der Datei darauf
        (GetFileInformationByHandle(file.0, &mut information) != 0).then_some([information[7], information[11], information[12]])
    };
    match (identity(one), identity(other)) {
        (Some(one), Some(other)) => (one == other).into(),
        _ => -1,
    }
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Resize(name: *const u16, size: nt::Full) -> i32 {
    let Some(file) = Open::new(name, WRITE_DATA) else { return error_of(false) };
    error_of(SetFilePointerEx(file.0, size as i64, null_mut(), 0) != 0 && SetEndOfFile(file.0) != 0)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Copy_file(from: *const u16, to: *const u16) -> i32 {
    error_of(CopyFileW(from, to, 0) != 0)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Rename(from: *const u16, to: *const u16) -> i32 {
    const COPY_ALLOWED: u32 = 2;
    error_of(MoveFileExW(from, to, COPY_ALLOWED) != 0)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Unlink(name: *const u16) -> i32 {
    error_of(DeleteFileW(name) != 0)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Link(old: *const u16, new: *const u16) -> i32 {
    error_of(CreateHardLinkW(new, old, 0) != 0)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Symlink(target: *const u16, new: *const u16) -> i32 {
    error_of(CreateSymbolicLinkW(new, target, 0) != 0)
}
/// 1 neu, 0 gab es schon, -1 Fehler
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Make_dir(name: *const u16, _like: *const u16) -> i32 {
    match CreateDirectoryW(name, 0) {
        0 if last_error() == 183 => 0,
        0 => -1,
        _ => 1,
    }
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Remove_dir(name: *const u16) -> bool {
    RemoveDirectoryW(name) != 0
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Current_get(name: *mut u16) -> bool {
    let count = GetCurrentDirectoryW(LONGEST as u32, name) as usize;
    count != 0 && count < LONGEST
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Current_set(name: *const u16) -> bool {
    SetCurrentDirectoryW(name) != 0
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Temp_get(name: *mut u16) -> *mut u16 {
    let count = GetTempPathW(LONGEST as u32, name) as usize;
    if count == 0 || count >= LONGEST {
        name.write(0);
    }
    name
}

// ---- Inhalt eines Ordners ----

unsafe fn give(name: *mut u16, found: &Found, what: *mut i32) {
    let text = found.name();
    let count = text.len().min(LONGEST - 1);
    name.copy_from_nonoverlapping(text.as_ptr(), count);
    name.add(count).write(0);
    what.write(kind(found.attributes));
}
fn is_dots(found: &Found) -> bool {
    found.name() == [b'.'.into()] || found.name() == [b'.'.into(); 2]
}
/// Der erste Eintrag kommt gleich mit. Ein leerer Ordner liefert keinen, ist aber kein Fehler.
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Open_dir(name: *mut u16, folder: *const u16, error: *mut i32, what: *mut i32) -> u64 {
    name.write(0);
    let folder = slice(folder);
    error.write(3);
    if folder.is_empty() || folder.len() + 3 > LONGEST {
        return 0;
    }
    let pattern = [folder, &[b'\\'.into(), b'*'.into(), 0]].concat();
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(pattern.as_ptr(), &mut found);
    if search == NO_HANDLE {
        error.write(last_error() as i32);
        return 0;
    }
    error.write(0);
    while is_dots(&found) {
        if FindNextFileW(search, &mut found) == 0 {
            // 18: nichts mehr da
            error.write(if last_error() == 18 { 0 } else { last_error() as i32 });
            FindClose(search);
            return 0;
        }
    }
    give(name, &found, what);
    search
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Read_dir(name: *mut u16, search: u64, what: *mut i32) -> *mut u16 {
    let mut found = Found::EMPTY;
    loop {
        if FindNextFileW(search, &mut found) == 0 {
            name.write(0);
            what.write(NONE);
            return name;
        }
        if !is_dots(&found) {
            give(name, &found, what);
            return name;
        }
    }
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Close_dir(search: u64) {
    if search != 0 {
        FindClose(search);
    }
}

/// Zwischen der Codeseite des Systems und UTF-16
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _To_wide(from: *const u8, to: *mut u16) -> i32 {
    MultiByteToWideChar(0, 0, from, -1, to, LONGEST as i32)
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _To_byte(from: *const u16, to: *mut u8) -> i32 {
    WideCharToMultiByte(0, 0, from, -1, to, LONGEST as i32, 0, 0)
}
