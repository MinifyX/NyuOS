// SPDX-License-Identifier: GPL-2.0-or-later
//! Einzelne Schritte auf dem echten Datenträger, gemeinsam für den Dateimanager und den Umzug von Ordnern in den Einstellungen
use alloc::vec::Vec;
use client::{kernel32::*, last_error, Found, NO_HANDLE};
use ordner::{names::join, work::Info, Path};
use papierkorb::ended;

type Routine = unsafe extern "system" fn(u64, u64, u64, u64, u32, u32, u64, u64, u64) -> u32;
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CopyFileExW(from: *const u16, to: *const u16, routine: Option<Routine>, data: u64, cancel: u64, flags: u32) -> i32;
    fn SetFileAttributesW(name: *const u16, attributes: u32) -> i32;
}
const READ_ONLY: u32 = 1;
const FOLDER: u32 = 0x10;
const LINK: u32 = 0x400;

fn check(done: i32) -> Result<(), u32> {
    if done != 0 { Ok(()) } else { Err(last_error().max(1)) }
}
pub fn info_of(found: &Found) -> Info {
    let folder = found.attributes & FOLDER != 0;
    Info { folder, link: found.attributes & LINK != 0, size: if folder { 0 } else { papierkorb::size_of(found) },
        written: u64::from(found.times[5]) << 32 | u64::from(found.times[4]) }
}
unsafe extern "system" fn copied(_size: u64, bytes: u64, _: u64, _: u64, _: u32, _: u32, _: u64, _: u64, data: u64) -> u32 {
    let go = &mut *(data as *mut &mut dyn FnMut(u64) -> bool);
    u32::from(!go(bytes)) // PROGRESS_CANCEL
}
pub fn info(path: &[u16]) -> Result<Info, u32> {
    unsafe {
        if path.len() <= 3 {
            return check((GetFileAttributesW(ended(path).as_ptr()) != u32::MAX).into()).map(|()| Info { folder: true, ..Info::default() });
        }
        let mut found = Found::EMPTY;
        let search = FindFirstFileW(ended(path).as_ptr(), &mut found);
        if search == NO_HANDLE {
            return Err(last_error().max(1));
        }
        FindClose(search);
        Ok(info_of(&found))
    }
}
pub fn list(path: &[u16]) -> Result<Vec<(Path, Info)>, u32> {
    read(path).map(|all| all.iter().map(|found| (found.name().to_vec(), info_of(found))).collect())
}
pub fn make_folder(path: &[u16]) -> Result<(), u32> {
    check(unsafe { CreateDirectoryW(ended(path).as_ptr(), 0) })
}
pub fn copy(from: &[u16], to: &[u16], mut go: &mut dyn FnMut(u64) -> bool) -> Result<(), u32> {
    // COPY_FILE_FAIL_IF_EXISTS
    check(unsafe { CopyFileExW(ended(from).as_ptr(), ended(to).as_ptr(), Some(copied), &raw mut go as u64, 0, 1) })
}
pub fn rename(from: &[u16], to: &[u16]) -> Result<(), u32> {
    check(unsafe { MoveFileExW(ended(from).as_ptr(), ended(to).as_ptr(), 0) })
}
pub fn remove(path: &[u16], folder: bool) -> Result<(), u32> {
    unsafe {
        let name = ended(path);
        let attributes = GetFileAttributesW(name.as_ptr());
        if attributes != u32::MAX && attributes & READ_ONLY != 0 {
            SetFileAttributesW(name.as_ptr(), attributes & !READ_ONLY);
        }
        check(if folder { RemoveDirectoryW(name.as_ptr()) } else { DeleteFileW(name.as_ptr()) })
    }
}
/// Alles in einem Ordner, mit Fehlern, anders als `papierkorb::search`
pub fn read(path: &[u16]) -> Result<Vec<Found>, u32> {
    unsafe {
        let mut found = Found::EMPTY;
        let search = FindFirstFileW(ended(&join(path, &[42])).as_ptr(), &mut found);
        if search == NO_HANDLE {
            // ERROR_FILE_NOT_FOUND: ein leeres Laufwerk
            return if last_error() == 2 && path.len() <= 3 { Ok(Vec::new()) } else { Err(last_error().max(1)) };
        }
        let mut all = Vec::new();
        loop {
            if !matches!(found.name(), [46] | [46, 46]) {
                all.push(found);
            }
            if FindNextFileW(search, &mut found) == 0 {
                break;
            }
        }
        let error = last_error();
        FindClose(search);
        if error == 18 { Ok(all) } else { Err(error) }
    }
}
