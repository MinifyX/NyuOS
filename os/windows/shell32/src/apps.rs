// SPDX-License-Identifier: GPL-2.0-or-later
//! `shell:AppsFolder`: every program with a shortcut in the Start menu, each under its AppUserModelID. Programs look in here to see
//! whether a shortcut of theirs has arrived. Firefox does it before it asks to be pinned to the taskbar.
//!
//! The folder exists nowhere on the disk. Every look into it reads the Start menu again.
use crate::{folder_path, read_link};
use alloc::vec::Vec;
use client::{kernel32::*, Found, Mutex, NO_HANDLE};
use com::{give, guid, kind, object::{Ref, This}, refuse, Guid, INVALID, NO, NOT_IMPLEMENTED, NULL_POINTER, OK, SHELL_ITEM};
use nt::Word;
use ordner::link::{is_link, TEXT};

/// FOLDERID_AppsFolder
pub const FOLDER: Guid = guid(0x1e87_508d, 0x89c2, 0x42f0, [0x8a, 0x7e, 0x64, 0x5a, 0x0f, 0x50, 0xca, 0x58]);
/// BHID_EnumItems
const LOOK_INSIDE: Guid = guid(0x94f6_0519, 0x2850, 0x4924, [0xaa, 0x5a, 0xd1, 0x5e, 0x84, 0x86, 0x80, 0x39]);
const SHELL_ITEM_2: Guid = guid(0x7e9f_b0d3, 0x919f, 0x4307, [0xab, 0x2e, 0x9b, 0x18, 0x60, 0x31, 0x0c, 0x93]);
const LIST: Guid = guid(0x7062_9033, 0xe363, 0x4a28, [0xa5, 0x67, 0x0d, 0xb7, 0x80, 0x06, 0xe6, 0xd7]);
/// PKEY_AppUserModel_ID, PKEY_ItemNameDisplay, PKEY_Link_TargetParsingPath
const NAME: (Guid, u32) = (guid(0x9f4c_2855, 0x9f79, 0x4b39, [0xa8, 0xd0, 0xe1, 0xd4, 0x2d, 0xe1, 0xd5, 0xf3]), 5);
const TITLE: (Guid, u32) = (guid(0xb725_f130, 0x47ef, 0x101a, [0xa5, 0xf1, 0x02, 0x60, 0x8c, 0x9e, 0xeb, 0xac]), 10);
const TARGET: (Guid, u32) = (guid(0xb9b4_b3fc, 0x2b51, 0x4a42, [0xb5, 0xd8, 0x32, 0x41, 0x46, 0xaf, 0xcf, 0x25]), 2);
const NO_ELEMENT: u32 = 0x8007_0490;
/// A folder below this many others is a mistake or a circle.
const DEEPEST: usize = 8;

#[derive(Clone)]
struct App {
    title: Vec<u16>,
    target: Vec<u16>,
    /// What its shortcut says. Without one Windows makes one up from the place of the program, here it is the place itself.
    name: Vec<u16>,
}
unsafe fn collect(folder: &[u16], depth: usize, all: &mut Vec<App>) {
    let join = |name: &[u16]| folder.iter().copied().chain([92]).chain(name.iter().copied()).collect::<Vec<u16>>();
    let pattern: Vec<u16> = join(&[42, 0]);
    let mut found = Found::EMPTY;
    let search = FindFirstFileW(pattern.as_ptr(), &mut found);
    if search == NO_HANDLE {
        return;
    }
    loop {
        let name = found.name();
        if found.is_folder() {
            if !matches!(name, [46] | [46, 46]) && depth < DEEPEST {
                collect(&join(name), depth + 1, all);
            }
        } else if is_link(name) {
            if let Some(link) = read_link(&join(name)).filter(|link| !link.target.is_empty()) {
                let own = link.properties.iter().find(|one| (one.set, one.number, one.kind) == (NAME.0, NAME.1, TEXT));
                let own: Option<Vec<u16>> = own.map(|one| one.value.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect());
                let app = App { title: name[..name.len() - 4].to_vec(), name: own.unwrap_or_else(|| link.target.clone()), target: link.target };
                // The same program for everybody and for this user is one.
                if !all.iter().any(|one| one.name == app.name) {
                    all.push(app);
                }
            }
        }
        if FindNextFileW(search, &mut found) == 0 {
            break;
        }
    }
    FindClose(search);
}
unsafe fn apps() -> Vec<App> {
    let mut all = Vec::new();
    // CSIDL_PROGRAMS and CSIDL_COMMON_PROGRAMS
    for mut folder in [2, 0x17].into_iter().filter_map(|number| folder_path(number)) {
        folder.pop();
        collect(&folder, 0, &mut all);
    }
    all
}

/// The folder itself
struct Folder;
kind!(Folder, [SHELL_ITEM], 8, [open, refuse::<2>, folder_name, refuse::<3>, refuse::<4>]);
pub unsafe fn folder(kind: *const Guid, result: *mut u64) -> u32 {
    let mut object = core::ptr::null_mut();
    let answer = Ref::new(Folder).query(kind, &mut object);
    result.write(object as u64);
    answer
}
unsafe extern "system" fn open(_this: This<Folder>, _context: Word, way: *const Guid, kind: *const Guid, result: *mut *mut ()) -> u32 {
    if way.is_null() || kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    if *way != LOOK_INSIDE {
        return NOT_IMPLEMENTED;
    }
    Ref::new(List { all: apps(), at: Mutex::new(0) }).query(kind, result)
}
unsafe extern "system" fn folder_name(_this: This<Folder>, form: u32, result: *mut *mut u16) -> u32 {
    let text: Vec<u16> = match form {
        0 => "Programme",
        0x8002_8000 => "shell:AppsFolder",
        _ => return if result.is_null() { NULL_POINTER } else { no_text(result) },
    }.encode_utf16().collect();
    give(&text, result)
}
/// It has no path, so there is no such name either.
unsafe fn no_text(result: *mut *mut u16) -> u32 {
    result.write(core::ptr::null_mut());
    INVALID
}

/// `IEnumShellItems`
struct List {
    all: Vec<App>,
    at: Mutex<usize>,
}
kind!(List, [LIST], 7, [next, skip, reset, copy]);
unsafe extern "system" fn next(this: This<List>, count: u32, result: *mut *mut (), got: *mut u32) -> u32 {
    if result.is_null() || got.is_null() && count != 1 {
        return INVALID;
    }
    let list = &(*this).inner;
    let mut at = list.at.lock();
    let some = list.all.iter().skip(*at).take(count as usize);
    let mut given = 0;
    for app in some {
        Ref::new(app.clone()).give(result.add(given));
        given += 1;
    }
    *at += given;
    if !got.is_null() {
        got.write(given as u32);
    }
    // What stays empty is left alone, like in Windows.
    if given == count as usize { OK } else { NO }
}
unsafe extern "system" fn skip(this: This<List>, count: u32) -> u32 {
    let list = &(*this).inner;
    let mut at = list.at.lock();
    let left = list.all.len() - *at;
    *at += left.min(count as usize);
    if left >= count as usize { OK } else { NO }
}
unsafe extern "system" fn reset(this: This<List>) -> u32 {
    *(*this).inner.at.lock() = 0;
    OK
}
unsafe extern "system" fn copy(this: This<List>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let list = &(*this).inner;
    let at = *list.at.lock();
    Ref::new(List { all: list.all.clone(), at: Mutex::new(at) }).give(result)
}

// `IShellItem2`. `refuse` names the count of values with the object.
kind!(App, [SHELL_ITEM, SHELL_ITEM_2], 21, [refuse::<5>, parent, app_name, refuse::<3>, refuse::<4>, refuse::<4>, refuse::<5>, refuse::<6>, refuse::<4>,
    refuse::<2>, refuse::<3>, refuse::<3>, refuse::<3>, refuse::<3>, property, refuse::<3>, refuse::<3>, refuse::<3>]);
unsafe extern "system" fn parent(_this: This<App>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    Ref::new(Folder).give(result)
}
unsafe extern "system" fn app_name(this: This<App>, form: u32, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let app = &(*this).inner;
    match form {
        0 | 0x8003_1001 | 0x8008_0001 => give(&app.title, result),
        0x8001_8001 => give(&app.name, result),
        0x8002_8000 => give(&"shell:AppsFolder\\".encode_utf16().chain(app.name.iter().copied()).collect::<Vec<_>>(), result),
        _ => no_text(result),
    }
}
/// PROPERTYKEY
#[repr(C)]
struct Key {
    set: Guid,
    number: u32,
}
unsafe extern "system" fn property(this: This<App>, key: *const Key, result: *mut *mut u16) -> u32 {
    if key.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let app = &(*this).inner;
    match ((*key).set, (*key).number) {
        NAME => give(&app.name, result),
        TITLE => give(&app.title, result),
        TARGET => give(&app.target, result),
        _ => {
            result.write(core::ptr::null_mut());
            NO_ELEMENT
        }
    }
}
