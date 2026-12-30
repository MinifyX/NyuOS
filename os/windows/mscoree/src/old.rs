// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Funktionen aus der Zeit vor .NET 4. Seither sind sie veraltet, ältere Programme und Installationsprogramme rufen sie noch auf.
use crate::{give, host, image, meta, mono, put, settings, text, NO_RUNTIME};
use alloc::string::String;
use client::{kernel32::*, Mutex};
use crate::HeapCreate;
use com::{Guid, NULL_POINTER, OK};

/// Welche Laufzeit ohne weitere Angabe gilt: die, für die das Programm gebaut ist, sonst die neueste
unsafe fn usual() -> Option<&'static str> {
    let own = image::version_of(&mono::program()).ok();
    own.and_then(|version| meta::find_newer(&version)).or_else(|| meta::find(mono::VERSION))
}
unsafe fn choose(version: *const u16) -> Option<&'static str> {
    if version.is_null() { usual() } else { meta::find_newer(&text(version)) }
}
pub unsafe fn find(name: *const u8, address: *mut u64) -> u32 {
    if name.is_null() || address.is_null() {
        return NULL_POINTER;
    }
    match GetProcAddress(GetModuleHandleW(crate::wide("mscoree.dll").as_ptr()), name) {
        0 => 0x8007_007f, // ERROR_PROC_NOT_FOUND
        found => put(found, address),
    }
}

#[bridge::export]
pub unsafe extern "system" fn CorBindToRuntimeEx(version: *const u16, _flavor: *const u16, _flags: u32, class: *const Guid, interface: *const Guid,
    result: *mut *mut ()) -> u32 {
    if class.is_null() || interface.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    if choose(version).is_none() { NO_RUNTIME } else { host::create(&*class, interface, result) }
}
#[bridge::export]
pub unsafe extern "system" fn CorBindToRuntime(version: *const u16, flavor: *const u16, class: *const Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    CorBindToRuntimeEx(version, flavor, 0, class, interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn CorBindToRuntimeHost(version: *const u16, flavor: *const u16, settings: *const u16, _reserved: u64, flags: u32, class: *const Guid,
    interface: *const Guid, result: *mut *mut ()) -> u32 {
    if settings::from_file(settings).is_some_and(|choice| choice.is_none()) {
        return NO_RUNTIME;
    }
    CorBindToRuntimeEx(version, flavor, flags, class, interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn CorBindToCurrentRuntime(settings: *const u16, class: *const Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    CorBindToRuntimeHost(core::ptr::null(), core::ptr::null(), settings, 0, 0, class, interface, result)
}
#[bridge::export]
pub unsafe extern "system" fn GetCORVersion(buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    usual().map_or(NO_RUNTIME, |version| give(version, buffer, room, needed))
}
#[bridge::export]
pub unsafe extern "system" fn GetCORRequiredVersion(buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    GetCORVersion(buffer, room, needed)
}
#[bridge::export]
pub unsafe extern "system" fn GetCORSystemDirectory(buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    usual().map_or(NO_RUNTIME, |version| give(&(meta::folder() + version + "\\"), buffer, room, needed))
}
/// Anders als die übrigen ohne die Breite des Programms und ohne Schrägstrich am Ende
#[bridge::export]
pub unsafe extern "system" fn GetCORRootDirectory(buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    give(&(mono::windows() + r"\Microsoft.NET"), buffer, room, needed)
}
#[bridge::export]
pub unsafe extern "system" fn GetFileVersion(path: *const u16, buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    if path.is_null() || needed.is_null() {
        return NULL_POINTER;
    }
    match mono::wanted(&text(path)) {
        Ok(version) => give(&version, buffer, room, needed),
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetRequestedRuntimeInfo(path: *const u16, version: *const u16, settings: *const u16, _start: u32, flags: u32, folder: *mut u16,
    folder_room: u32, folder_needed: *mut u32, buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    /// RUNTIME_INFO_UPGRADE_VERSION
    const NEWER: u32 = 1;
    const NO_FOLDER: u32 = 0x10;
    const NO_VERSION: u32 = 0x20;
    for count in [folder_needed, needed] {
        if !count.is_null() {
            count.write(0);
        }
    }
    let own = if path.is_null() { None } else { mono::wanted(&text(path)).ok() };
    let wanted = if version.is_null() { own } else { Some(text(version)) };
    let find = if flags & NEWER != 0 { meta::find_newer } else { meta::find };
    let Some(found) = settings::from_file(settings).unwrap_or_else(|| wanted.and_then(|version| find(&version))) else { return NO_RUNTIME };
    let mut answer = OK;
    for (text, place, room, needed, skip) in [(meta::folder(), folder, folder_room, folder_needed, NO_FOLDER), (String::from(found), buffer, room, needed, NO_VERSION)] {
        // Wie viel Platz es wäre, steht auch dann da, wenn das Programm es gar nicht haben will.
        if give(&text, if flags & skip == 0 { place } else { core::ptr::null_mut() }, room, needed) != OK && flags & skip == 0 {
            answer = crate::TOO_SMALL;
        }
    }
    answer
}
#[bridge::export]
pub unsafe extern "system" fn GetRequestedRuntimeVersion(path: *const u16, buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    match mono::wanted(&text(path)).map(|version| meta::find_newer(&version)) {
        Ok(Some(version)) => give(version, buffer, room, needed),
        Ok(None) => NO_RUNTIME,
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn LoadLibraryShim(name: *const u16, version: *const u16, _reserved: u64, module: *mut u64) -> u32 {
    if name.is_null() || module.is_null() {
        return NULL_POINTER;
    }
    choose(version).map_or(NO_RUNTIME, |version| meta::load(version, &text(name), module))
}
#[bridge::export]
pub unsafe extern "system" fn GetRealProcAddress(name: *const u8, address: *mut u64) -> u32 {
    find(name, address)
}
#[bridge::export]
pub unsafe extern "system" fn GetProcessExecutableHeap() -> u64 {
    const EXECUTABLE: u32 = 0x4_0000;
    static HEAP: Mutex<u64> = Mutex::new(0);
    let mut heap = HEAP.lock();
    if *heap == 0 {
        *heap = HeapCreate(EXECUTABLE, 0, 0);
    }
    *heap
}
