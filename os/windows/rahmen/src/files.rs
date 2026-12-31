// SPDX-License-Identifier: GPL-2.0-or-later
//! Dateien lesen, sicher schreiben und nach ihnen fragen. Geht etwas nicht, kommt die Nummer des Fehlers.
use alloc::{format, string::String, vec, vec::Vec};
use base::text::slice;
use client::{kernel32::*, Found};
use core::ptr::{null, null_mut};
use gui::wide;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn ReplaceFileW(old: *const u16, new: *const u16, backup: *const u16, flags: u32, exclude: u64, reserved: u64) -> i32;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Request) -> i32;
    fn GetSaveFileNameW(request: *mut Request) -> i32;
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn SHGetFolderPathW(window: u64, number: i32, token: u64, flags: u32, path: *mut u16) -> i32;
}
/// Ordner des Benutzers, in denen eine Frage anfangen kann. Unter NyuOS heißen sie deutsch.
#[derive(Clone, Copy)]
pub enum Place {
    Documents = 5,
    Pictures = 0x27,
    Music = 0xd,
}
/// OPENFILENAMEW
#[repr(C)]
struct Request {
    size: u32,
    owner: u64,
    instance: u64,
    filter: *const u16,
    custom: u64,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    title: [u64; 2],
    folder: *const u16,
    caption: *const u16,
    flags: u32,
    offsets: u32,
    ending: *const u16,
    rest: [u64; 5],
}
const _: () = assert!(size_of::<Request>() == 152);

/// Liest die ganze Datei, wenn sie kleiner als `most` ist.
pub unsafe fn read(path: &str, most: u64) -> Result<Vec<u8>, u32> {
    // FILE_FLAG_SEQUENTIAL_SCAN, und jeder darf sie weiter benutzen.
    let file = CreateFileW(wide(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0x800_0000, 0);
    if file == u64::MAX {
        return Err(GetLastError());
    }
    let mut size = 0u64;
    let mut data = Vec::new();
    let result = if GetFileSizeEx(file, (&raw mut size).cast()) == 0 {
        Err(GetLastError())
    } else if size >= most.min(u32::MAX.into()) {
        Err(223) // ERROR_FILE_TOO_LARGE
    } else if data.try_reserve_exact(size as usize).is_err() {
        Err(8) // ERROR_NOT_ENOUGH_MEMORY
    } else {
        data.resize(size as usize, 0u8);
        let mut count = 0;
        if ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) == 0 { Err(GetLastError()) } else { Ok(count) }
    };
    CloseHandle(file);
    data.truncate(result? as usize);
    Ok(data)
}
unsafe fn write_new(path: *const u16, data: &[u8]) -> Result<(), u32> {
    let file = CreateFileW(path, 0x4000_0000, 0, 0, 2, 0x80, 0);
    if file == u64::MAX {
        return Err(GetLastError());
    }
    let mut count = 0;
    let result = if WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) == 0 { Err(GetLastError()) } else if count as usize != data.len() { Err(112) } else { Ok(()) };
    CloseHandle(file);
    result
}
/// Schreibt erst daneben und tauscht dann, so bleibt nie eine halbe Datei zurück. Fehlende Ordner entstehen dabei.
pub unsafe fn write(path: &str, data: &[u8]) -> Result<(), u32> {
    let (to, spare) = (wide(path), wide(&format!("{path}.neu")));
    let there = GetFileAttributesW(to.as_ptr());
    // FILE_ATTRIBUTE_READONLY: Das will jemand so.
    if there != u32::MAX && there & 1 != 0 {
        return Err(5);
    }
    if there == u32::MAX {
        for (at, _) in path.match_indices('\\').skip(1) {
            CreateDirectoryW(wide(&path[..at]).as_ptr(), 0);
        }
    }
    if let Err(code) = write_new(spare.as_ptr(), data) {
        DeleteFileW(spare.as_ptr());
        // In manchen Ordnern darf man Dateien ändern, aber keine neuen anlegen.
        return if there != u32::MAX && code == 5 { write_new(to.as_ptr(), data) } else { Err(code) };
    }
    // Beim Ersetzen bleiben Rechte, Merkmale und was sonst noch an der alten Datei hängt.
    if there != u32::MAX && ReplaceFileW(to.as_ptr(), spare.as_ptr(), null(), 2, 0, 0) != 0 {
        return Ok(());
    }
    // MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH
    if MoveFileExW(spare.as_ptr(), to.as_ptr(), 9) != 0 {
        return Ok(());
    }
    let code = GetLastError();
    DeleteFileW(spare.as_ptr());
    Err(code)
}
/// Wann die Datei zuletzt geändert wurde, in Schritten von 100 ns
pub unsafe fn stamp(path: &str) -> Option<u64> {
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(wide(path).as_ptr(), &mut found);
    if search == u64::MAX {
        return None;
    }
    FindClose(search);
    Some(u64::from(found.times[5]) << 32 | u64::from(found.times[4]))
}
/// Die Namen in einem Ordner, auf die das Muster passt
pub unsafe fn names(pattern: &str) -> Vec<String> {
    let (mut found, mut names) = (Found::EMPTY, Vec::new());
    let search = FindFirstFileW(wide(pattern).as_ptr(), &mut found);
    if search != u64::MAX {
        loop {
            names.push(String::from_utf16_lossy(found.name()));
            if FindNextFileW(search, &mut found) == 0 {
                break;
            }
        }
        FindClose(search);
    }
    names
}
pub unsafe fn remove(path: &str) {
    DeleteFileW(wide(path).as_ptr());
}
/// Der ganze Pfad, denn ein anderer Prozess steht vielleicht in einem anderen Ordner.
pub unsafe fn full(path: &str) -> String {
    let (name, mut target) = (wide(path), vec![0u16; 1024]);
    let mut length = GetFullPathNameW(name.as_ptr(), target.len() as u32, target.as_mut_ptr(), null_mut()) as usize;
    if length > target.len() {
        target.resize(length + 1, 0);
        length = GetFullPathNameW(name.as_ptr(), target.len() as u32, target.as_mut_ptr(), null_mut()) as usize;
    }
    if length == 0 { path.into() } else { String::from_utf16_lossy(&target[..length.min(target.len())]) }
}
/// Ein Ordner des Benutzers
pub unsafe fn folder(place: Place) -> String {
    let mut folder = [0u16; 260];
    SHGetFolderPathW(0, place as i32, 0, 0, folder.as_mut_ptr());
    String::from_utf16_lossy(slice(folder.as_ptr()))
}
pub struct Ask<'a> {
    pub caption: &'a str,
    /// Paare aus Name und Muster, hinter jedem eine Null
    pub filter: &'a str,
    /// Welches davon zuerst gilt, ab 1
    pub index: u32,
    pub name: &'a str,
    /// Endung für eine neue Datei. Ohne sie wird nach einer vorhandenen gefragt.
    pub ending: Option<&'a str>,
    pub folder: Place,
}
pub unsafe fn ask(window: u64, ask: &Ask) -> Option<String> {
    let mut file = vec![0u16; 4096];
    file[..4095].iter_mut().zip(ask.name.encode_utf16()).for_each(|(to, from)| *to = from);
    let mut folder = [0u16; 260];
    SHGetFolderPathW(window, ask.folder as i32, 0, 0, folder.as_mut_ptr());
    let (filter, caption, extra) = (wide(ask.filter), wide(ask.caption), wide(ask.ending.unwrap_or("")));
    // OFN_PATHMUSTEXIST, OFN_HIDEREADONLY, dazu OFN_OVERWRITEPROMPT oder OFN_FILEMUSTEXIST
    let flags = 0x804 | if ask.ending.is_some() { 2 } else { 0x1000 };
    let mut request = Request { size: size_of::<Request>() as u32, owner: window, instance: 0, filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: ask.index,
        file: file.as_mut_ptr(), file_size: file.len() as u32, title: [0; 2], folder: folder.as_ptr(), caption: caption.as_ptr(), flags, offsets: 0, ending: extra.as_ptr(), rest: [0; 5] };
    let good = if ask.ending.is_some() { GetSaveFileNameW(&mut request) } else { GetOpenFileNameW(&mut request) };
    (good != 0).then(|| String::from_utf16_lossy(slice(file.as_ptr())))
}
