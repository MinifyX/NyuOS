// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Papierkorb, gemeinsam für `shell32` und den Dateimanager, auf dem Datenträger so aufgebaut wie bei Windows.
//!
//! Jedes Laufwerk hat einen, damit Löschen nie kopiert. Darin hat jeder Benutzer seinen Ordner unter `\$Recycle.Bin`, benannt nach seiner Kennung. Zu jedem Eintrag gehören
//! zwei Dateien: `$R…` ist das Gelöschte selbst, `$I…` sagt, woher es kam, wie groß es war und wann es verschwand.
//! Den Ordner legt der Kernel an, hinein kommen nur der Benutzer und Administratoren.
#![no_std]
#![allow(clippy::missing_safety_doc)] // Alles hier spricht mit Windows-Funktionen, verlangt aber nichts Besonderes.
extern crate alloc;

use alloc::{vec, vec::Vec};
use base::text::slice;
use client::{kernel32::*, last_error, Found, NO_HANDLE};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn OpenProcessToken(process: u64, access: u32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, buffer: *mut u8, length: u32, needed: *mut u32) -> i32;
    fn ConvertSidToStringSidW(sid: *const u8, text: *mut *mut u16) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimeAsFileTime(now: *mut nt::Full);
    fn QueryPerformanceCounter(count: *mut nt::Full) -> i32;
    fn LocalFree(memory: u64) -> u64;
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}

pub type Path = Vec<u16>;
/// Davor steht der Buchstabe des Laufwerks.
const ROOT: &str = r":\$Recycle.Bin\";
/// Was schon im Papierkorb liegt, kommt nicht noch einmal hinein.
pub const ALREADY_THERE: u32 = 50; // ERROR_NOT_SUPPORTED
const FOLDER: u32 = 0x10;
const LINK: u32 = 0x400;
/// So viel nennt der Kopf eines `$I`: Fassung, Größe, Zeit, Länge des Pfads
const HEAD: usize = 28;
const LETTERS: &[u8; 36] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// Ein Eintrag
#[derive(Clone)]
pub struct Item {
    /// Wo er jetzt liegt
    pub now: Path,
    /// Woher er kam
    pub from: Path,
    pub size: u64,
    /// Wann er gelöscht wurde, in 100 ns seit 1601
    pub when: u64,
    pub folder: bool,
    info: Path,
}

pub fn ended(path: &[u16]) -> Path {
    path.iter().copied().chain([0]).collect()
}
pub fn join(folder: &[u16], name: &[u16]) -> Path {
    let slash = if folder.last() == Some(&92) { None } else { Some(92) };
    folder.iter().copied().chain(slash).chain(name.iter().copied()).collect()
}
fn wide(text: &str) -> Path {
    text.encode_utf16().collect()
}
fn check(done: i32) -> Result<(), u32> {
    if done != 0 { Ok(()) } else { Err(last_error().max(1)) }
}
/// Was in einem Ordner liegt, ohne `.` und `..`. `pattern` darf Platzhalter haben.
pub unsafe fn search(pattern: &[u16]) -> Vec<Found> {
    let mut found = Found::EMPTY;
    let handle = FindFirstFileW(ended(pattern).as_ptr(), &mut found);
    let mut all = Vec::new();
    if handle == NO_HANDLE {
        return all;
    }
    loop {
        if !matches!(found.name(), [46] | [46, 46]) {
            all.push(found);
        }
        if FindNextFileW(handle, &mut found) == 0 {
            break;
        }
    }
    FindClose(handle);
    all
}
pub fn size_of(found: &Found) -> u64 {
    u64::from(found.size_high) << 32 | u64::from(found.size_low)
}
/// Größe einer Datei oder von allem in einem Ordner. In Verweise geht es nicht hinein.
pub unsafe fn size(path: &[u16]) -> u64 {
    let mut found = Found::EMPTY;
    let handle = FindFirstFileW(ended(path).as_ptr(), &mut found);
    if handle == NO_HANDLE {
        return 0;
    }
    FindClose(handle);
    if found.attributes & FOLDER == 0 {
        return size_of(&found);
    }
    let (mut all, mut folders) = (0u64, vec![path.to_vec()]);
    while let Some(folder) = folders.pop() {
        for one in search(&join(&folder, &[42])) {
            if one.attributes & (FOLDER | LINK) == FOLDER {
                folders.push(join(&folder, one.name()));
            } else {
                all = all.saturating_add(size_of(&one));
            }
        }
    }
    all
}
/// Löscht endgültig, Ordner mit allem darin. Ein Verweis verschwindet selbst, sein Ziel bleibt.
pub unsafe fn delete(path: &[u16]) -> Result<(), u32> {
    let attributes = GetFileAttributesW(ended(path).as_ptr());
    if attributes == u32::MAX {
        return Err(last_error().max(1));
    }
    if attributes & FOLDER == 0 {
        return check(DeleteFileW(ended(path).as_ptr()));
    }
    if attributes & LINK == 0 {
        for one in search(&join(path, &[42])) {
            delete(&join(path, one.name()))?;
        }
    }
    check(RemoveDirectoryW(ended(path).as_ptr()))
}

/// Ordner des Benutzers in den Papierkörben aller Laufwerke
pub unsafe fn folders() -> Vec<Path> {
    let drives = GetLogicalDrives();
    (0..26u16).filter(|bit| drives >> bit & 1 != 0).filter_map(|bit| folder(65 + bit)).collect()
}
/// Ordner des Benutzers im Papierkorb dieses Laufwerks, `None` = er hat keinen
pub unsafe fn folder(drive: u16) -> Option<Path> {
    const REMOTE: u32 = 4;
    // Auf anderen Rechnern gibt es keinen, und fragen könnte dauern.
    if drive == 92 || GetDriveTypeW([drive, 58, 92, 0].as_ptr()) == REMOTE {
        return None;
    }
    let (mut token, mut data, mut needed, mut text) = (0, [0u64; 16], 0, null_mut());
    // TOKEN_QUERY, TokenUser
    if OpenProcessToken(u64::MAX, 8, &mut token) == 0 {
        return None;
    }
    let good = GetTokenInformation(token, 1, data.as_mut_ptr().cast(), 128, &mut needed) != 0 && ConvertSidToStringSidW(data[0] as *const u8, &mut text) != 0;
    CloseHandle(token);
    if !good {
        return None;
    }
    let path: Path = [drive].into_iter().chain(wide(ROOT)).chain(slice(text).iter().copied()).collect();
    LocalFree(text as u64);
    let attributes = GetFileAttributesW(ended(&path).as_ptr());
    (attributes != u32::MAX && attributes & FOLDER != 0).then_some(path)
}
fn is_same(a: u16, b: u16) -> bool {
    let low = |unit: u16| if (65..=90).contains(&unit) { unit + 32 } else { unit };
    low(a) == low(b)
}
/// Liegt der Pfad im Papierkorb, oder enthält er ihn?
fn touches_bin(path: &[u16]) -> bool {
    let (root, path) = (wide(ROOT), path.get(1..).unwrap_or(&[]));
    let count = path.len().min(root.len() - 1);
    path[..count].iter().zip(&root).all(|(&a, &b)| is_same(a, b)) && (path.len() >= root.len() - 1 || path.last() == Some(&92) || root[count] == 92)
}
unsafe fn store(path: &[u16], data: &[u8]) -> Result<(), u32> {
    // GENERIC_WRITE, CREATE_NEW
    let file = CreateFileW(ended(path).as_ptr(), 0x4000_0000, 0, 0, 1, 0x80, 0);
    if file == NO_HANDLE {
        return Err(last_error().max(1));
    }
    let mut count = 0;
    let done = check(WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0));
    CloseHandle(file);
    if done.is_err() {
        DeleteFileW(ended(path).as_ptr());
    }
    done
}
unsafe fn load(path: &[u16]) -> Option<Vec<u8>> {
    // GENERIC_READ, OPEN_EXISTING
    let file = CreateFileW(ended(path).as_ptr(), 0x8000_0000, 7, 0, 3, 0, 0);
    if file == NO_HANDLE {
        return None;
    }
    // 32.767 Zeichen ist die Grenze für einen Pfad.
    let (mut data, mut count) = (vec![0u8; HEAD + 2 * 32_768], 0);
    let good = ReadFile(file, data.as_mut_ptr(), data.len() as u32, &mut count, 0) != 0;
    CloseHandle(file);
    data.truncate(count as usize);
    good.then_some(data)
}

/// Wirft eine Datei oder einen Ordner hinein. Der volle Pfad muss es sein.
pub unsafe fn throw(path: &[u16]) -> Result<Item, u32> {
    if touches_bin(path) {
        return Err(ALREADY_THERE);
    }
    let attributes = GetFileAttributesW(ended(path).as_ptr());
    if attributes == u32::MAX {
        return Err(last_error().max(1));
    }
    let bin = folder(*path.first().ok_or(ALREADY_THERE)?).ok_or(ALREADY_THERE)?;
    let (is_folder, size) = (attributes & FOLDER != 0, size(path));
    let name = path.rsplit(|&unit| unit == 92).next().unwrap_or(path);
    let ending = name.iter().rposition(|&unit| unit == 46).filter(|_| !is_folder).map_or(&[][..], |at| &name[at..]);
    let (mut when, mut seed) = (0, 0);
    GetSystemTimeAsFileTime(&mut when);
    QueryPerformanceCounter(&mut seed);
    seed ^= when.rotate_left(20) | 1;
    let mut data: Vec<u8> = [2, size, when].iter().flat_map(|value: &u64| value.to_le_bytes()).collect();
    data.extend((path.len() as u32 + 1).to_le_bytes());
    data.extend(ended(path).iter().flat_map(|unit| unit.to_le_bytes()));
    for _ in 0..20 {
        let code: Path = (0..6).map(|_| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            LETTERS[(seed >> 32) as usize % LETTERS.len()].into()
        }).collect();
        let place = |kind: &str| join(&bin, &[&wide(kind), &code[..], ending].concat());
        let (info, now) = (place("$I"), place("$R"));
        match store(&info, &data) {
            Err(80) => continue, // ERROR_FILE_EXISTS
            other => other?,
        }
        if MoveFileExW(ended(path).as_ptr(), ended(&now).as_ptr(), 0) == 0 {
            let error = last_error().max(1);
            DeleteFileW(ended(&info).as_ptr());
            if error == 183 {
                continue; // Ein altes $R ohne $I
            }
            return Err(error);
        }
        return Ok(Item { now, from: path.to_vec(), size, when, folder: is_folder, info });
    }
    Err(80)
}
/// Der Eintrag, dessen Inhalt hier liegt
pub unsafe fn find(now: &[u16]) -> Option<Item> {
    let bin = folder(*now.first()?)?;
    let name = now.strip_prefix(&bin[..])?.strip_prefix(&[92])?;
    if !name.starts_with(&wide("$R")) || name.contains(&92) {
        return None;
    }
    let mut info = now.to_vec();
    info[bin.len() + 2] = b'I'.into();
    let attributes = GetFileAttributesW(ended(now).as_ptr());
    if attributes == u32::MAX {
        return None;
    }
    let (size, when, from) = read(&load(&info)?)?;
    Some(Item { now: now.to_vec(), from, size, when, folder: attributes & FOLDER != 0, info })
}
/// Alles darin, das Neueste zuerst. Was unvollständig oder beschädigt ist, fehlt.
pub unsafe fn items() -> Vec<Item> {
    let mut all: Vec<Item> = Vec::new();
    for bin in folders() {
        all.extend(search(&join(&bin, &wide("$R*"))).iter().filter_map(|found| find(&join(&bin, found.name()))));
    }
    all.sort_by_key(|item| core::cmp::Reverse(item.when));
    all
}
/// Liegt etwas darin? Das reicht für sein Symbol und liest nicht alles.
pub unsafe fn is_empty() -> bool {
    folders().iter().all(|bin| {
        let mut found = Found::EMPTY;
        let handle = FindFirstFileW(ended(&join(bin, &wide("$R*"))).as_ptr(), &mut found);
        if handle != NO_HANDLE {
            FindClose(handle);
        }
        handle == NO_HANDLE
    })
}
/// Größe, Zeit und Pfad aus einem `$I`. Die ältere Fassung hat immer Platz für 260 Zeichen und nennt keine Länge.
pub fn read(data: &[u8]) -> Option<(u64, u64, Path)> {
    let number = |at: usize| data.get(at..at + 8).map(|part| u64::from_le_bytes(part.try_into().unwrap()));
    let start = match number(0)? {
        1 => 24,
        2 => HEAD,
        _ => return None,
    };
    let name: Path = data.get(start..)?.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).take_while(|&unit| unit != 0).collect();
    // Nur ein gewöhnlicher Pfad. Zurückgelegt wird genau dorthin, `..` hat darin nichts zu suchen.
    let good = name.len() > 3 && name[1..3] == [58, 92] && !name.split(|&unit| unit == 92 || unit == 47).any(|part| part == [46, 46]) && !touches_bin(&name);
    good.then_some((number(8)?, number(16)?, name))
}
impl Item {
    /// Legt es an eine Stelle zurück. Ist dort schon etwas, bleibt es liegen und der Fehler ist 80 oder 183.
    pub unsafe fn restore(&self, target: &[u16]) -> Result<(), u32> {
        // Den Ordner darüber gibt es vielleicht nicht mehr.
        for end in (3..target.len()).filter(|&at| target[at] == 92) {
            let folder = ended(&target[..end]);
            if GetFileAttributesW(folder.as_ptr()) == u32::MAX {
                check(CreateDirectoryW(folder.as_ptr(), 0))?;
            }
        }
        check(MoveFileExW(ended(&self.now).as_ptr(), ended(target).as_ptr(), 0))?;
        DeleteFileW(ended(&self.info).as_ptr());
        Ok(())
    }
    /// Löscht es endgültig.
    pub unsafe fn destroy(&self) -> Result<(), u32> {
        delete(&self.now)?;
        DeleteFileW(ended(&self.info).as_ptr());
        Ok(())
    }
}
/// Leert den Papierkorb, auch von Resten ohne Beschreibung.
pub unsafe fn empty() -> Result<(), u32> {
    folders().iter().fold(Ok(()), |result, bin| result.and(empty_one(bin)))
}
unsafe fn empty_one(bin: &[u16]) -> Result<(), u32> {
    let mut result = Ok(());
    // Erst das Gelöschte: Bricht es ab, steht noch da, woher der Rest kam.
    for kind in ["$R*", "$I*"] {
        for found in search(&join(bin, &wide(kind))) {
            let path = join(bin, found.name());
            if kind == "$I*" {
                let mut data = path.clone();
                data[bin.len() + 2] = b'R'.into();
                if GetFileAttributesW(ended(&data).as_ptr()) != u32::MAX {
                    continue;
                }
            }
            result = result.and(delete(&path));
        }
    }
    result
}
