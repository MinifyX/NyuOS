// SPDX-License-Identifier: GPL-2.0-or-later
//! Welche Laufzeiten es gibt: `ICLRMetaHost`, `ICLRMetaHostPolicy` und `ICLRRuntimeInfo`
use crate::{give, host, mono, old, put, settings, text, GetProcessId, NO_RUNTIME};
use alloc::{format, string::String, vec::Vec};
use client::{kernel32::*, Mutex};
use com::{guid, kind, object::{Ref, This}, Guid, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use nt::Word;

const META_HOST_CLASS: Guid = guid(0x9280_188d, 0x0e8e, 0x4867, [0xb3, 0x0c, 0x7f, 0xa8, 0x38, 0x84, 0xe8, 0xde]);
const META_HOST: Guid = guid(0xd332_db9e, 0xb9b3, 0x4125, [0x82, 0x07, 0xa1, 0x48, 0x84, 0xf5, 0x32, 0x16]);
const POLICY_CLASS: Guid = guid(0x2ebc_d49a, 0x1b47, 0x4a61, [0xb1, 0x3a, 0x4a, 0x03, 0x70, 0x1e, 0x59, 0x4b]);
const POLICY: Guid = guid(0xe219_0695, 0x77b2, 0x492e, [0x8e, 0x14, 0xc4, 0xb3, 0xa7, 0xfd, 0xd5, 0x93]);
const RUNTIME_INFO: Guid = guid(0xbd39_d1d2, 0xba2f, 0x486a, [0x89, 0xb0, 0xb4, 0xb0, 0xcb, 0x46, 0x68, 0x91]);
const ENUM_UNKNOWN: Guid = guid(0x100, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

/// Mono führt auch Programme aus, die für 2.0 bis 3.5 gebaut sind.
const VERSIONS: [&str; 2] = ["v2.0.50727", mono::VERSION];
/// Diese Laufzeit, wenn es sie gibt
pub fn find(version: &str) -> Option<&'static str> {
    VERSIONS.into_iter().find(|known| known.eq_ignore_ascii_case(version)).filter(|_| mono::is_installed())
}
/// Dieselbe oder die nächste neuere
pub fn find_newer(version: &str) -> Option<&'static str> {
    let number = |version: &str| -> Option<Vec<u32>> { version.strip_prefix(['v', 'V'])?.split('.').map(|part| part.parse().ok()).collect() };
    let wanted = number(version)?;
    VERSIONS.into_iter().find(|known| number(known).is_some_and(|known| known >= wanted)).filter(|_| mono::is_installed())
}
/// Hier stehen alle Fassungen. Der Schrägstrich am Ende gehört dazu.
pub fn folder() -> String {
    format!(r"{}\Microsoft.NET\Framework{}\", mono::windows(), if size_of::<Word>() == 8 { "64" } else { "" })
}

pub unsafe fn create(class: &Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    result.write(core::ptr::null_mut());
    match *class {
        META_HOST_CLASS => Ref::new(MetaHost).query(interface, result),
        POLICY_CLASS => Ref::new(Policy).query(interface, result),
        _ => NO_INTERFACE,
    }
}
pub fn info(version: &'static str) -> Ref<Info> {
    Ref::new(Info { version, start: Mutex::new((1, Vec::new())) })
}

struct MetaHost;
kind!(MetaHost, [META_HOST], 10, [get_runtime, version_from_file, installed, loaded, com::refuse::<2>, com::refuse::<3>, exit]);
#[bridge::callback]
unsafe extern "system" fn get_runtime(_: This<MetaHost>, version: *const u16, interface: *const Guid, result: *mut *mut ()) -> u32 {
    if version.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    find(&text(version)).map_or(NO_RUNTIME, |version| info(version).query(interface, result))
}
#[bridge::callback]
unsafe extern "system" fn version_from_file(_: This<MetaHost>, path: *const u16, buffer: *mut u16, room: *mut u32) -> u32 {
    if path.is_null() || room.is_null() {
        return NULL_POINTER;
    }
    match mono::wanted(&text(path)) {
        Ok(version) => give(&version, buffer, room.read(), room),
        Err(error) => error,
    }
}
#[bridge::callback]
unsafe extern "system" fn installed(_: This<MetaHost>, result: *mut *mut ()) -> u32 {
    list(if mono::is_installed() { &VERSIONS } else { &[] }, result)
}
#[bridge::callback]
unsafe extern "system" fn loaded(_: This<MetaHost>, process: u64, result: *mut *mut ()) -> u32 {
    // In fremde Prozesse sehen wir nicht hinein.
    if GetProcessId(process) != GetCurrentProcessId() {
        return com::NOT_IMPLEMENTED;
    }
    list(if mono::running().is_some() { &[mono::VERSION] } else { &[] }, result)
}
unsafe fn list(versions: &[&'static str], result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    Ref::new(List { versions: versions.to_vec(), at: Mutex::new(0) }).give(result)
}
#[bridge::callback]
unsafe extern "system" fn exit(_: This<MetaHost>, code: i32) -> u32 {
    mono::quit(code as u32)
}

/// `IEnumUnknown` über Laufzeiten
struct List {
    versions: Vec<&'static str>,
    at: Mutex<usize>,
}
kind!(List, [ENUM_UNKNOWN], 7, [next, skip, reset, copy]);
#[bridge::callback]
unsafe extern "system" fn next(this: This<List>, count: u32, objects: *mut Word, done: *mut u32) -> u32 {
    if objects.is_null() || done.is_null() && count != 1 {
        return NULL_POINTER;
    }
    let list = &(*this).inner;
    let mut at = list.at.lock();
    let mut given = 0;
    for version in list.versions.iter().skip(*at).take(count as usize) {
        let mut object = core::ptr::null_mut();
        info(version).query(&UNKNOWN, &mut object);
        objects.add(given).write(object as usize as Word);
        given += 1;
    }
    *at += given;
    if !done.is_null() {
        done.write(given as u32);
    }
    if given == count as usize { OK } else { com::NO }
}
#[bridge::callback]
unsafe extern "system" fn skip(this: This<List>, count: u32) -> u32 {
    let list = &(*this).inner;
    let mut at = list.at.lock();
    let left = list.versions.len() - *at;
    *at += left.min(count as usize);
    if left >= count as usize { OK } else { com::NO }
}
#[bridge::callback]
unsafe extern "system" fn reset(this: This<List>) -> u32 {
    *(*this).inner.at.lock() = 0;
    OK
}
#[bridge::callback]
unsafe extern "system" fn copy(this: This<List>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let list = &(*this).inner;
    let at = *list.at.lock();
    Ref::new(List { versions: list.versions.clone(), at: Mutex::new(at) }).give(result)
}

/// Sucht die passende Laufzeit zu einer Datei. Nennen die Einstellungen eine, gilt nur die.
struct Policy;
kind!(Policy, [POLICY], 4, [requested]);
#[bridge::callback]
unsafe extern "system" fn requested(_: This<Policy>, _flags: u32, path: *const u16, stream: u64, version: *mut u16, room: *mut u32,
    image: *mut u16, image_room: *mut u32, settings: *mut u32, interface: *const Guid, result: *mut *mut ()) -> u32 {
    let mut wanted = if version.is_null() { String::new() } else { text(version) };
    if !path.is_null() {
        let own = match mono::wanted(&text(path)) {
            Ok(own) => own,
            Err(error) => return error,
        };
        if !image_room.is_null() {
            let answer = give(&own, image, image_room.read(), image_room);
            if !image.is_null() && answer != OK {
                return answer;
            }
        }
        if wanted.is_empty() {
            wanted = own;
        }
    }
    let choice = if stream == 0 { None } else { settings::choice(&settings::from_stream(stream)) };
    let Some(found) = choice.unwrap_or_else(|| find(&wanted)) else { return NO_RUNTIME };
    if !room.is_null() {
        let answer = give(found, version, room.read(), room);
        if !version.is_null() && answer != OK {
            return answer;
        }
    }
    if !settings.is_null() {
        settings.write(0);
    }
    if result.is_null() { OK } else { info(found).query(interface, result) }
}

/// Eine Laufzeit
pub struct Info {
    version: &'static str,
    /// Merkmale für den Start und die Datei mit Einstellungen
    start: Mutex<(u32, Vec<u16>)>,
}
kind!(Info, [RUNTIME_INFO], 15, [version_string, directory, is_loaded, com::refuse::<5>, load_library, procedure, get_interface, is_loadable,
    set_start, get_start, bind_old, is_started]);
#[bridge::callback]
unsafe extern "system" fn version_string(this: This<Info>, buffer: *mut u16, room: *mut u32) -> u32 {
    if room.is_null() { NULL_POINTER } else { give((*this).inner.version, buffer, room.read(), room) }
}
#[bridge::callback]
unsafe extern "system" fn directory(this: This<Info>, buffer: *mut u16, room: *mut u32) -> u32 {
    if room.is_null() { NULL_POINTER } else { give(&format!(r"{}{}\", folder(), (*this).inner.version), buffer, room.read(), room) }
}
#[bridge::callback]
unsafe extern "system" fn is_loaded(_: This<Info>, _process: u64, answer: *mut i32) -> u32 {
    put(mono::running().is_some().into(), answer)
}
#[bridge::callback]
unsafe extern "system" fn load_library(this: This<Info>, name: *const u16, module: *mut u64) -> u32 {
    if name.is_null() || module.is_null() {
        return NULL_POINTER;
    }
    load((*this).inner.version, &text(name), module)
}
/// Eine Bibliothek aus dem Ordner der Laufzeit, sonst aus dem System
pub unsafe fn load(version: &str, name: &str, module: *mut u64) -> u32 {
    let near = crate::wide(&format!(r"{}{version}\{name}", folder()));
    let place = if GetFileAttributesW(near.as_ptr()) != u32::MAX { near } else { crate::wide(name) };
    match LoadLibraryW(place.as_ptr()) {
        0 => 0x8007_0000 | client::last_error() & 0xffff,
        found => put(found, module),
    }
}
#[bridge::callback]
unsafe extern "system" fn procedure(_: This<Info>, name: *const u8, address: *mut u64) -> u32 {
    old::find(name, address)
}
#[bridge::callback]
unsafe extern "system" fn get_interface(_: This<Info>, class: *const Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    if class.is_null() || interface.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    host::create(&*class, interface, result)
}
#[bridge::callback]
unsafe extern "system" fn is_loadable(_: This<Info>, answer: *mut i32) -> u32 {
    put(1, answer)
}
#[bridge::callback]
unsafe extern "system" fn set_start(this: This<Info>, flags: u32, settings: *const u16) -> u32 {
    if !settings.is_null() {
        let path = text(settings);
        if GetFileAttributesW(settings) == u32::MAX {
            return 0x8007_0002;
        }
        // Danach liest sie niemand mehr.
        if mono::running().is_none() {
            *mono::SETTINGS.lock() = Some(path);
        }
    }
    *(*this).inner.start.lock() = (flags, if settings.is_null() { Vec::new() } else { base::text::slice(settings).to_vec() });
    OK
}
#[bridge::callback]
unsafe extern "system" fn get_start(this: This<Info>, flags: *mut u32, settings: *mut u16, room: *mut u32) -> u32 {
    let start = (*this).inner.start.lock();
    if !flags.is_null() {
        flags.write(start.0);
    }
    if room.is_null() { OK } else { give(&String::from_utf16_lossy(&start.1), settings, room.read(), room) }
}
#[bridge::callback]
unsafe extern "system" fn bind_old(_: This<Info>) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn is_started(this: This<Info>, answer: *mut i32, flags: *mut u32) -> u32 {
    let is_running = mono::running().is_some();
    if !flags.is_null() {
        flags.write(if is_running { (*this).inner.start.lock().0 } else { 0 });
    }
    put(is_running.into(), answer)
}
