// SPDX-License-Identifier: GPL-2.0-or-later
//! `version.dll`: Angaben zu Hersteller und Fassung, die in Programmdateien stehen
//!
//! Die Datei wird nur gelesen, nie geladen. Ihr Inhalt kann beliebig falsch sein, deshalb prüft hier jeder
//! Zugriff seine Grenzen.
use alloc::vec::Vec;
use base::text::{from_ansi, from_utf16, slice, utf16, utf8};
use client::{kernel32::*, set_last_error, Mutex, NO_HANDLE};

const NO_DATA: u32 = 1812;
const NO_TYPE: u32 = 1813;
/// Größere Dateien liest hier niemand ganz.
const LIMIT: u64 = 512 << 20;

fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}
unsafe fn read(name: *const u16) -> Option<Vec<u8>> {
    const GENERIC_READ: u32 = 1 << 31;
    let mut file = CreateFileW(name, GENERIC_READ, 5, 0, 3, 0, 0);
    if file == NO_HANDLE {
        // Ohne Ordner ist eine Bibliothek des Systems gemeint.
        let mut path = [0u16; 260];
        let length = SearchPathW(core::ptr::null(), name, core::ptr::null(), 260, path.as_mut_ptr(), core::ptr::null_mut());
        if length == 0 || length >= 260 {
            return None;
        }
        file = CreateFileW(path.as_ptr(), GENERIC_READ, 5, 0, 3, 0, 0);
    }
    if file == NO_HANDLE {
        return None;
    }
    let (mut size, mut count) = (0, 0);
    let mut data = Vec::new();
    let fits = GetFileSizeEx(file, &mut size) != 0 && size <= LIMIT && data.try_reserve_exact(size as usize).is_ok();
    if fits {
        data.resize(size as usize, 0);
    } else {
        set_last_error(8);
    }
    let done = fits && ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) != 0;
    CloseHandle(file);
    data.truncate(count as usize);
    done.then_some(data)
}
fn short(data: &[u8], at: usize) -> Option<usize> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
fn long(data: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?) as usize)
}
/// Sucht die Angaben in den Ressourcen einer 64-Bit- oder 32-Bit-Datei.
fn find(data: &[u8]) -> Option<&[u8]> {
    let header = long(data, 0x3c)?;
    if short(data, 0)? != 0x5a4d || long(data, header)? != 0x4550 {
        return None;
    }
    let optional = header + 24;
    let directories = optional + if short(data, optional)? == 0x20b { 112 } else { 96 };
    let sections = optional + short(data, header + 20)?;
    let place = |address: usize| (0..short(data, header + 6)?).find_map(|i| {
        let section = sections + 40 * i;
        let (start, size, raw) = (long(data, section + 12)?, long(data, section + 16)?, long(data, section + 20)?);
        (start..start + size).contains(&address).then(|| raw + address - start)
    });
    let resources = place(long(data, directories + 16)?)?;
    let entries = |at: usize| -> Option<Vec<[usize; 2]>> {
        let count = short(data, at + 12)? + short(data, at + 14)?;
        (0..count).map(|i| Some([long(data, at + 16 + 8 * i)?, long(data, at + 20 + 8 * i)?])).collect()
    };
    const FOLDER: usize = 1 << 31;
    const VERSION: usize = 16;
    let kind = entries(resources)?.into_iter().find(|entry| entry[0] == VERSION)?[1];
    let name = entries(resources + (kind & !FOLDER))?.first()?[1];
    let language = entries(resources + (name & !FOLDER))?.first()?[1];
    let entry = resources + language;
    let start = place(long(data, entry)?)?;
    data.get(start..start.checked_add(long(data, entry + 4)?)?)
}
unsafe fn load(name: *const u16) -> Option<Vec<u8>> {
    let data = read(name)?;
    let found = find(&data).filter(|found| found.len() >= 6 && found.len() < 1 << 20);
    if found.is_none() {
        set_last_error(NO_TYPE);
    }
    found.map(Vec::from)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoSizeW(name: *const u16, unused: *mut u32) -> u32 {
    if !unused.is_null() {
        unused.write(0);
    }
    load(name).map_or(0, |found| found.len() as u32)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoW(name: *const u16, _unused: u32, size: u32, target: *mut u8) -> i32 {
    let Some(mut found) = load(name) else { return 0 };
    // Die erste Zahl ist die Länge. `VerQueryValueW` verlässt sich darauf, dass sie nicht zu groß ist.
    let length = found.len().min(size as usize);
    if length < 6 {
        return fail(122);
    }
    let claimed = short(&found, 0).unwrap_or(0).min(length);
    found[..2].copy_from_slice(&(claimed as u16).to_le_bytes());
    core::ptr::copy_nonoverlapping(found.as_ptr(), target, length);
    1
}

/// Ein Knoten: Länge, Länge des Werts, Art (1 = Text), Name, Wert, weitere Knoten. Alles liegt auf Vielfachen von vier.
struct Node {
    name: Vec<u16>,
    value: usize,
    value_length: usize,
    children: usize,
    end: usize,
    is_text: bool,
}
fn node(data: &[u8], at: usize, limit: usize) -> Option<Node> {
    let (length, count, kind) = (short(data, at)?, short(data, at + 2)?, short(data, at + 4)?);
    let end = at + length;
    if length < 6 || end > limit {
        return None;
    }
    let mut name = Vec::new();
    let mut next = at + 6;
    loop {
        let unit = short(data, next).filter(|_| next + 2 <= end)?;
        next += 2;
        if unit == 0 {
            break;
        }
        name.push(unit as u16);
    }
    let value = next.next_multiple_of(4).min(end);
    let bytes = (if kind == 1 { 2 * count } else { count }).min(end - value);
    Some(Node { name, value, value_length: if kind == 1 { bytes / 2 } else { bytes },
        children: (value + bytes).next_multiple_of(4).min(end), end, is_text: kind == 1 })
}
fn same(a: &[u16], b: &[u16]) -> bool {
    let lower = |c: &u16| if (65..=90).contains(c) { c + 32 } else { *c };
    a.iter().map(lower).eq(b.iter().map(lower))
}
/// `path` geht von Knoten zu Knoten, `\` allein meint den obersten.
unsafe fn search(block: *const u8, path: &[u16]) -> Result<Node, u32> {
    let data = core::slice::from_raw_parts(block, block.cast::<u16>().read_unaligned().into());
    let mut found = node(data, 0, data.len()).ok_or(NO_DATA)?;
    for part in path.split(|&c| c == 92).filter(|part| !part.is_empty()) {
        let mut at = found.children;
        found = loop {
            let child = node(data, at, found.end).ok_or(NO_TYPE)?;
            if same(&child.name, part) {
                break child;
            }
            at = child.end.next_multiple_of(4);
        };
    }
    Ok(found)
}
#[bridge::export]
pub unsafe extern "system" fn VerQueryValueW(block: *const u8, path: *const u16, value: *mut *const u8, length: *mut u32) -> i32 {
    if block.is_null() || path.is_null() || value.is_null() {
        return fail(87);
    }
    let found = match search(block, slice(path)) {
        Ok(found) => found,
        Err(error) => return fail(error),
    };
    value.write(block.add(found.value));
    if !length.is_null() {
        length.write(found.value_length as u32);
    }
    1
}
/// Texte in der alten Kodierung. Im Block selbst ist dafür kein Platz, und er darf schreibgeschützt sein. Jeder steht hier einmal und bleibt.
static TEXTS: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
#[bridge::export]
pub unsafe extern "system" fn VerQueryValueA(block: *const u8, path: *const u8, value: *mut *const u8, length: *mut u32) -> i32 {
    if block.is_null() || path.is_null() || value.is_null() {
        return fail(87);
    }
    let found = match search(block, &utf16(from_ansi(slice(path))).collect::<Vec<u16>>()) {
        Ok(found) => found,
        Err(error) => return fail(error),
    };
    let (mut start, mut size) = (block.add(found.value), found.value_length);
    if found.is_text {
        let units: Vec<u16> = (0..size).map(|i| start.cast::<u16>().add(i).read_unaligned()).collect();
        let mut text: Vec<u8> = utf8(from_utf16(&units)).collect();
        size = text.len();
        // Wer sich nicht auf die Länge verlässt, findet trotzdem ein Ende.
        text.push(0);
        let mut texts = TEXTS.lock();
        let at = texts.iter().position(|known| *known == text).unwrap_or_else(|| {
            texts.push(text);
            texts.len() - 1
        });
        start = texts[at].as_ptr();
    }
    value.write(start);
    if !length.is_null() {
        length.write(size as u32);
    }
    1
}
unsafe fn wide(name: *const u8) -> Vec<u16> {
    if name.is_null() { alloc::vec![0] } else { utf16(from_ansi(slice(name))).chain([0]).collect() }
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoSizeA(name: *const u8, unused: *mut u32) -> u32 {
    GetFileVersionInfoSizeW(wide(name).as_ptr(), unused)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoA(name: *const u8, unused: u32, size: u32, target: *mut u8) -> i32 {
    GetFileVersionInfoW(wide(name).as_ptr(), unused, size, target)
}
/// Sprachen einzeln laden müssen wir nicht, alles steht in der Datei selbst.
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoSizeExW(_flags: u32, name: *const u16, unused: *mut u32) -> u32 {
    GetFileVersionInfoSizeW(name, unused)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersionInfoExW(_flags: u32, name: *const u16, unused: u32, size: u32, target: *mut u8) -> i32 {
    GetFileVersionInfoW(name, unused, size, target)
}
