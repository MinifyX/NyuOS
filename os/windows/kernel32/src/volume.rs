// SPDX-License-Identifier: GPL-2.0-or-later
//! Eindeutige Namen der Datenträger: `\\?\Volume{…}\`. Sie bestehen aus der Seriennummer und dem Buchstaben.
use crate::{profile::Wide, *};
use alloc::{boxed::Box, format, string::String};
use core::ptr::null_mut;

const INVALID_NAME: u32 = 123;
const TOO_LONG: u32 = 206;
const MORE_DATA: u32 = 234;
const NO_MORE_FILES: u32 = 18;
const START: &str = r"\\?\Volume{";
const LENGTH: usize = 49;

/// Ohne den Schrägstrich am Ende. Nichts, wenn dort kein Datenträger liegt
unsafe fn name_of(letter: u8) -> Option<String> {
    let root = [letter.into(), 58, 92, 0];
    let mut serial = 0;
    let found = change::GetVolumeInformationW(root.as_ptr(), null_mut(), 0, &mut serial, null_mut(), null_mut(), null_mut(), 0) != 0;
    found.then(|| format!("{START}{serial:08x}-0000-4000-80{letter:02x}-4e7975446973}}"))
}
unsafe fn letters() -> impl Iterator<Item = u8> {
    let drives = crate::drives();
    // Laufwerke im Netz haben so einen Namen nicht, und fragen würde vielleicht lange dauern.
    (b'A'..=b'Z').filter(move |&letter| drives >> (letter - b'A') & 1 != 0 && drive_kind(letter) != 4)
}
/// Steht am Anfang so ein Name? Dann der Buchstabe dazu und was dahinter kommt.
pub fn split(path: &[u16]) -> Option<(u8, &[u16])> {
    let is_same = |text: &[u16], name: &str| text.iter().map(|&unit| nt::upper(unit)).eq(name.encode_utf16().map(nt::upper));
    if path.len() < LENGTH - 1 || !is_same(&path[..START.len()], START) {
        return None;
    }
    let (name, rest) = path.split_at(LENGTH - 1);
    let letter = unsafe { letters().find(|&letter| name_of(letter).is_some_and(|known| is_same(name, &known)))? };
    Some((letter, rest))
}

#[bridge::export]
pub unsafe extern "system" fn GetVolumeNameForVolumeMountPointW(place: *const u16, buffer: *mut u16, size: u32) -> i32 {
    if place.is_null() || buffer.is_null() || size == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    buffer.write(0);
    let place = text::slice(place);
    if place.last() != Some(&92) {
        return fail(INVALID_NAME);
    }
    let (letter, rest) = match (split(place), place) {
        (Some((letter, rest)), _) => (letter, rest),
        (None, [letter, 58, rest @ ..]) => (nt::upper(*letter) as u8, rest),
        _ => return fail(INVALID_NAME),
    };
    if rest.len() != 1 {
        const NOT_A_REPARSE_POINT: u32 = 4390;
        let place: Vec<u16> = place.iter().copied().chain([0]).collect();
        return if file::GetFileAttributesW(place.as_ptr()) == u32::MAX { 0 } else { fail(NOT_A_REPARSE_POINT) };
    }
    let Some(name) = letters().find(|&known| known == letter).and_then(|letter| name_of(letter)) else { return fail(2) };
    let name: Vec<u16> = name.encode_utf16().chain([92]).collect();
    if give(&name, buffer, size) as usize == name.len() { 1 } else { fail(TOO_LONG) }
}
#[bridge::export]
pub unsafe extern "system" fn GetVolumeNameForVolumeMountPointA(place: *const u8, buffer: *mut u8, size: u32) -> i32 {
    if place.is_null() || buffer.is_null() || size == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut name = [0u16; LENGTH + 1];
    if GetVolumeNameForVolumeMountPointW(Wide::new(place).at(), name.as_mut_ptr(), name.len() as u32) == 0 {
        return 0;
    }
    if give(&narrow(&name[..LENGTH]), buffer, size) as usize == LENGTH { 1 } else { fail(TOO_LONG) }
}
/// Unter welchen Pfaden es den Datenträger gibt: bei uns immer genau einer, dahinter zwei Nullen
#[bridge::export]
pub unsafe extern "system" fn GetVolumePathNamesForVolumeNameW(name: *const u16, buffer: *mut u16, size: u32, needed: *mut u32) -> i32 {
    let name = if name.is_null() { &[] } else { text::slice(name) };
    let has_start = name.iter().copied().zip(START.encode_utf16()).filter(|(a, b)| nt::upper(*a) == nt::upper(*b)).count() == START.len();
    if name.last() != Some(&92) {
        return fail(INVALID_NAME);
    }
    if !has_start || name.len() != LENGTH {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let Some((letter, _)) = split(name) else { return fail(2) };
    let paths = [letter.into(), 58, 92, 0, 0];
    if !needed.is_null() {
        needed.write(paths.len() as u32);
    }
    if buffer.is_null() || (size as usize) < paths.len() {
        return fail(MORE_DATA);
    }
    core::ptr::copy_nonoverlapping(paths.as_ptr(), buffer, paths.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetVolumePathNamesForVolumeNameA(name: *const u8, buffer: *mut u8, size: u32, needed: *mut u32) -> i32 {
    let mut paths = [0u16; 5];
    let room = if buffer.is_null() { 0 } else { size.min(5) };
    let result = GetVolumePathNamesForVolumeNameW(Wide::new(name).at(), paths.as_mut_ptr(), room, needed);
    if result != 0 {
        core::ptr::copy_nonoverlapping(paths.map(|unit| unit as u8).as_ptr(), buffer, 5);
    }
    result
}

/// Namen, die noch kommen
pub struct Search(Vec<String>);
unsafe fn next(search: *mut Search, size: u32) -> Option<Vec<u16>> {
    if size as usize <= LENGTH {
        fail(TOO_LONG);
        return None;
    }
    let Some(name) = (*search).0.pop() else {
        fail(NO_MORE_FILES);
        return None;
    };
    Some(name.encode_utf16().chain([92]).collect())
}
unsafe fn first(size: u32) -> Option<(*mut Search, Vec<u16>)> {
    let mut names: Vec<String> = letters().filter_map(|letter| name_of(letter)).collect();
    names.reverse();
    let search = Box::into_raw(Box::new(Search(names)));
    let name = next(search, size);
    if name.is_none() {
        drop(Box::from_raw(search));
    }
    name.map(|name| (search, name))
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstVolumeW(buffer: *mut u16, size: u32) -> u64 {
    let Some((search, name)) = first(size) else { return INVALID_HANDLE };
    give(&name, buffer, size);
    search as u64
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstVolumeA(buffer: *mut u8, size: u32) -> u64 {
    let Some((search, name)) = first(size) else { return INVALID_HANDLE };
    give(&narrow(&name), buffer, size);
    search as u64
}
#[bridge::export]
pub unsafe extern "system" fn FindNextVolumeW(search: *mut Search, buffer: *mut u16, size: u32) -> i32 {
    next(search, size).map_or(0, |name| (give(&name, buffer, size) != 0).into())
}
#[bridge::export]
pub unsafe extern "system" fn FindNextVolumeA(search: *mut Search, buffer: *mut u8, size: u32) -> i32 {
    next(search, size).map_or(0, |name| (give(&narrow(&name), buffer, size) != 0).into())
}
#[bridge::export]
pub unsafe extern "system" fn FindVolumeClose(search: *mut Search) -> i32 {
    if search.is_null() || search as usize == usize::MAX {
        return fail(6);
    }
    drop(Box::from_raw(search));
    1
}
