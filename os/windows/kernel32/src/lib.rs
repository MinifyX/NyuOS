// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Win32-Funktionen für Dateien, Speicher, Threads, Texte und Konsole. Dünne Schicht
//! über der `ntdll`, Verhalten nach der öffentlichen Doku von Microsoft.
//!
//! Funktionen auf "A" nehmen Text in unserer Zeichentabelle UTF-8, die auf "W" UTF-16.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod alert;
mod atom;
#[path = "../../../nt/atoms.rs"]
mod atoms;
mod background;
mod barrier;
mod change;
mod comm;
mod update;
mod volume;
mod console;
mod container;
mod context;
mod crew;
mod details;
mod fiber;
mod file;
mod inspect;
mod job;
mod joins;
mod lands;
mod language;
mod launch;
mod locale;
mod mapping;
mod memory;
mod messages;
mod missing;
mod module;
mod nickname;
mod pipe;
mod private;
mod older;
mod oldpool;
mod order;
mod package;
mod path;
mod pool;
mod process;
mod profile;
mod rarer;
mod resource;
mod sync;
mod system;
mod time;
mod tone;
mod utf7;
mod watch;
mod wide;

use alloc::vec::Vec;
use base::text;
use client::{ntdll::*, set_last_error};
use nt::{Status, Word};

const INVALID_HANDLE: u64 = u64::MAX;
const ERROR_NOT_SUPPORTED: u32 = 50;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

/// BOOL: 1 bei Erfolg, sonst 0 mit gesetztem `GetLastError`.
fn done(status: Status) -> i32 {
    if status.0 < 0x8000_0000 {
        return 1;
    }
    fail(unsafe { RtlNtStatusToDosError(status) })
}
fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}
fn failed(status: Status) -> bool {
    done(status) == 0
}

/// Text aus einer Funktion auf "A".
unsafe fn wide(text: *const u8) -> Vec<u16> {
    text::utf16(text::from_utf8(text::slice(text))).collect()
}
fn narrow(text: &[u16]) -> Vec<u8> {
    text::utf8(text::from_utf16(text)).collect()
}
/// Die übliche Antwort: passt es, die Länge ohne die 0 am Ende, sonst der nötige Platz.
/// Der Ordner, der auf diesem Laufwerk zuletzt galt. Wie bei Windows steht er in einer Variable wie `=D:`.
pub fn drive_folder(drive: u16) -> Option<Vec<u16>> {
    process::variable(&[61, drive, 58])
}
/// Ein Bit je Laufwerk
pub fn drives() -> u32 {
    device_map()[0]
}
/// Art eines Laufwerks wie bei `GetDriveTypeW`, 4 liegt im Netz.
pub fn drive_kind(letter: u8) -> u32 {
    let at = letter.to_ascii_uppercase().wrapping_sub(b'A');
    if at > 25 { 1 } else { u32::from(device_map()[1 + usize::from(at) / 4].to_le_bytes()[usize::from(at) % 4]).max(1) }
}
fn device_map() -> [u32; 9] {
    let mut data = [0u32; 9];
    let status = unsafe { NtQueryInformationProcess(nt::CURRENT_PROCESS, nt::system::PROCESS_DEVICE_MAP, data.as_mut_ptr().cast(), 36, core::ptr::null_mut()) };
    if status == Status::SUCCESS {
        return data;
    }
    data[..2].copy_from_slice(&[1 << 2, 3 << 16]); // nur C
    data
}
/// Buchstabe am Anfang eines Pfads, wenn es das Laufwerk gibt. Ohne Angabe ist das aktuelle gemeint.
pub unsafe fn drive_of(root: *const u16) -> Option<u16> {
    let letter = if root.is_null() { path::current_directory()[0] } else { *text::slice(root).first()? };
    let letter = u8::try_from(letter).ok().filter(u8::is_ascii_alphabetic)?.to_ascii_uppercase();
    (drives() >> (letter - b'A') & 1 != 0).then_some(letter.into())
}
unsafe fn give<T: Copy + Default>(text: &[T], buffer: *mut T, size: u32) -> u32 {
    let length = text.len() as u32;
    if size <= length || buffer.is_null() {
        return length + 1;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    buffer.add(text.len()).write(T::default());
    length
}

#[bridge::export]
pub extern "system" fn GetLastError() -> u32 {
    client::last_error()
}
#[bridge::export]
pub extern "system" fn SetLastError(error: u32) {
    set_last_error(error);
}
