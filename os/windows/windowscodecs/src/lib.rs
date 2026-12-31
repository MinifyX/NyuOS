// SPDX-License-Identifier: GPL-2.0-or-later
//! `windowscodecs`: Bilder lesen, umrechnen und schreiben über COM (WIC). Darauf baut vor allem WPF auf, und die ruft fast alles über
//! einfache Funktionen auf statt über die Objekte. Die Werte der Fehler und der Farben sind an echtem Windows gemessen.
//!
//! Was es noch nicht gibt, sagt das: Farbprofile, Angaben in PNG und JPEG, Schreiben in andere Formate als PNG und BMP.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod color;
mod decode;
mod encode;
mod factory;
mod flat;
mod format;
mod info;
mod palette;
mod query;
mod source;
mod stream;

pub(crate) use alloc::{format, string::String, vec, vec::Vec};
pub(crate) use client::{kernel32::*, Mutex};
pub(crate) use com::{guid, kind, object::{Held, Kind, Ref, This}, Guid, INVALID, NO_MEMORY, OK};

pub const WRONG_STATE: u32 = 0x8898_2f04;
pub const UNKNOWN_FORMAT: u32 = 0x8898_2f07;
pub const NOT_READY: u32 = 0x8898_2f0c;
pub const LOCKED: u32 = 0x8898_2f0d;
pub const NO_PALETTE: u32 = 0x8898_2f45;
pub const NO_COMPONENT: u32 = 0x8898_2f50;
pub const NOT_WRITTEN: u32 = 0x8898_2f71;
pub const BAD_FORMAT: u32 = 0x8898_2f80;
pub const UNSUPPORTED: u32 = 0x8898_2f81;
pub const BUFFER: u32 = 0x8898_2f8c;
pub const TOO_SMALL: u32 = 0x8007_007a;

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    pub fn pow(x: f64, y: f64) -> f64;
}
#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    pub fn CoTaskMemAlloc(size: nt::Word) -> u64;
}

/// Kennungen von WIC, die sich nur in der ersten Zahl unterscheiden
pub const fn wic(number: u32) -> Guid {
    guid(number, 0xa8f2, 0x4877, [0xba, 0x0a, 0xfd, 0x2b, 0x66, 0x45, 0xfb, 0x94])
}
pub fn check(status: u32) -> Result<(), u32> {
    if status as i32 >= 0 { Ok(()) } else { Err(status) }
}
pub fn answer(result: Result<(), u32>) -> u32 {
    result.err().unwrap_or(OK)
}
pub unsafe fn put<T>(place: *mut T, value: T) -> u32 {
    if place.is_null() {
        return INVALID;
    }
    place.write(value);
    OK
}
pub unsafe fn text(from: *const u16) -> String {
    base::text::from_utf16(base::text::slice(from)).collect()
}
/// Schreibt einen Text samt Ende und sagt, wie lang er ist. Ohne Puffer fragt das Programm nur danach.
pub unsafe fn text_out(text: &str, room: u32, buffer: *mut u16, done: *mut u32, short: u32) -> u32 {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    if buffer.is_null() && done.is_null() {
        return INVALID;
    }
    if !done.is_null() {
        done.write(text.len() as u32);
    }
    if !buffer.is_null() {
        if (room as usize) < text.len() {
            return short;
        }
        core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, text.len());
    }
    OK
}
