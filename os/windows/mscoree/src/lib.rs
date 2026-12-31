// SPDX-License-Identifier: GPL-2.0-or-later
//! `mscoree`: startet Programme für das .NET Framework. Die Laufzeit selbst ist Mono in der Fassung von Wine und wird getrennt installiert,
//! hier steht nur, was Windows zwischen Programm und Laufzeit legt. Die Rückgabewerte sind an echtem Windows gemessen.
//!
//! Reiner Zwischencode fängt immer bei `_CorExeMain` an, das trägt der Lader in der `ntdll` ein.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod host;
mod image;
mod meta;
mod mono;
mod old;
mod settings;

use alloc::{string::String, vec::Vec};
use base::text::{from_utf16, slice};
use client::kernel32::*;
use com::{Guid, NULL_POINTER, OK};
use nt::Status;

/// CLR_E_SHIM_RUNTIMELOAD: Diese Laufzeit gibt es hier nicht.
pub const NO_RUNTIME: u32 = 0x8013_1700;
pub const TOO_SMALL: u32 = 0x8007_007a;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn ExitProcess(code: u32) -> !;
    pub fn GetCommandLineW() -> *const u16;
    pub fn HeapCreate(flags: u32, start: usize, limit: usize) -> u64;
    pub fn GetProcessId(process: u64) -> u32;
    pub fn GetWindowsDirectoryW(buffer: *mut u16, size: u32) -> u32;
    fn GetStdHandle(number: u32) -> u64;
}

pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub unsafe fn text(from: *const u16) -> String {
    from_utf16(slice(from)).collect()
}
pub unsafe fn put<T>(value: T, place: *mut T) -> u32 {
    if place.is_null() {
        return NULL_POINTER;
    }
    place.write(value);
    OK
}
/// Legt einen Text samt der Null am Ende ab. In `needed` steht danach immer, wie viel Platz er braucht.
pub unsafe fn give(text: &str, buffer: *mut u16, room: u32, needed: *mut u32) -> u32 {
    let units = wide(text);
    if !needed.is_null() {
        needed.write(units.len() as u32);
    }
    if buffer.is_null() || (room as usize) < units.len() {
        return TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(units.as_ptr(), buffer, units.len());
    OK
}

/// Sagt dem Benutzer, warum es nicht weitergeht: in der Eingabezeile, wenn das Programm dorthin gehört, sonst in einem Fenster.
pub unsafe fn say(message: &str) {
    const STDERR: u32 = -12i32 as u32;
    if image::is_console() {
        let line = alloc::format!("{message}\r\n");
        let mut count = 0;
        if WriteFile(GetStdHandle(STDERR), line.as_ptr(), line.len() as u32, &mut count, 0) != 0 {
            return;
        }
    }
    let show = GetProcAddress(LoadLibraryW(wide("user32.dll").as_ptr()), c"MessageBoxW".as_ptr().cast());
    if show != 0 {
        let program = mono::program();
        let (message, title) = (wide(message), wide(program.rsplit('\\').next().unwrap_or(".NET")));
        bridge::call!(show; unsafe extern "system" fn(u64, *const u16, *const u16, u32) -> i32; 0, message.as_ptr(), title.as_ptr(), 0x10);
    }
}

/// Hier fängt jedes Programm für .NET an.
#[bridge::export]
pub unsafe extern "system" fn _CorExeMain() -> i32 {
    ExitProcess(match mono::run() {
        Ok(code) => code,
        Err(message) => {
            say(&message);
            NO_RUNTIME
        }
    })
}
#[bridge::export]
pub unsafe extern "system" fn _CorExeMain2(_image: u64, _size: u32, _file: *const u16, _loader: *const u16, _command: *const u16) -> i32 {
    _CorExeMain()
}
/// Einstieg gemischter Bibliotheken (C++/CLI). Mono kann sie nicht ausführen, deshalb lassen sie sich nicht laden. Reiner Zwischencode kommt
/// hier nicht an, den liest die Laufzeit selbst.
#[bridge::export]
pub unsafe extern "system" fn _CorDllMain(_module: u64, reason: u32, _reserved: u64) -> i32 {
    const ATTACH: u32 = 1;
    (reason != ATTACH).into()
}
/// Bei Windows macht das den Kopf im Speicher passend. In NyuOS hat das der Kernel schon beim Laden getan.
#[bridge::export]
pub unsafe extern "system" fn _CorValidateImage(base: *mut u64, _file: *const u16) -> Status {
    if base.is_null() || !image::is_dot_net(base.read()) { Status::INVALID_IMAGE_FORMAT } else { Status::SUCCESS }
}
#[bridge::export]
pub unsafe extern "system" fn _CorImageUnloading(_base: u64) {}
#[bridge::export]
pub unsafe extern "system" fn CorExitProcess(code: i32) {
    mono::quit(code as u32)
}

#[bridge::export]
pub unsafe extern "system" fn CLRCreateInstance(class: *const Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    if class.is_null() || interface.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    meta::create(&*class, interface, result)
}
/// Für Klassen, die in .NET geschrieben sind und die ein Programm über COM anlegt. Das geht noch nicht.
#[bridge::export]
pub unsafe extern "system" fn DllGetClassObject(_class: *const Guid, _interface: *const Guid, result: *mut *mut ()) -> u32 {
    const NOT_AVAILABLE: u32 = 0x8004_0111;
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    NOT_AVAILABLE
}
#[bridge::export]
pub unsafe extern "system" fn DllCanUnloadNow() -> u32 {
    com::NO
}
