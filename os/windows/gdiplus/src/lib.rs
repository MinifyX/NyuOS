// SPDX-License-Identifier: GPL-2.0-or-later
//! GDI+: Formen mit weichen Kanten, Verläufe und Bilder mit Durchsicht. Gebaut ist, was Installationsprogramme davon nutzen.
//! Farbprofile, Metadateien und Speichern von Bildern gibt es noch nicht, die Funktionen dafür fehlen ganz.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod brush;
mod draw;
mod image;
mod letter;
mod path;

use alloc::boxed::Box;
use client::ntdll::*;
use core::sync::atomic::{AtomicUsize, Ordering::SeqCst};

pub type Status = i32;
pub const OK: Status = 0;
pub const INVALID: Status = 2;
pub const NO_MEMORY: Status = 3;
/// Allgemeiner Fehler, so antwortet Windows beim Malen auf ein gesperrtes Bild.
pub const BUSY: Status = 1;
pub const NOT_IMPLEMENTED: Status = 6;
pub const WIN32_ERROR: Status = 7;
pub const WRONG_STATE: Status = 8;
pub const UNKNOWN_FORMAT: Status = 13;
pub const UNKNOWN_VERSION: Status = 17;
pub const NOT_STARTED: Status = 18;

static STARTED: AtomicUsize = AtomicUsize::new(0);
pub fn ready() -> bool {
    STARTED.load(SeqCst) > 0
}

/// Reicht ein neues Objekt an das Programm.
pub unsafe fn give<T>(place: *mut u64, new: T) -> Status {
    if place.is_null() {
        return INVALID;
    }
    place.write(Box::into_raw(Box::new(new)) as u64);
    OK
}
/// Das Objekt hinter einem Zeiger, den wir einmal ausgegeben haben
pub unsafe fn take<'a, T>(object: u64) -> Option<&'a mut T> {
    (object as *mut T).as_mut()
}
pub unsafe fn drop_of<T>(object: u64) -> Status {
    if object == 0 {
        return INVALID;
    }
    drop(Box::from_raw(object as *mut T));
    OK
}

/// Der Eingang beginnt mit der Fassung, verlangt wird meist 1.
#[bridge::export]
pub unsafe extern "system" fn GdiplusStartup(token: *mut u64, input: *const u32, _output: *mut u8) -> Status {
    if token.is_null() || input.is_null() {
        return INVALID;
    }
    if !(1..=3).contains(&input.read()) {
        return UNKNOWN_VERSION;
    }
    token.write(STARTED.fetch_add(1, SeqCst) as u64 + 1);
    OK
}
#[bridge::export]
pub extern "system" fn GdiplusShutdown(token: u64) {
    if token != 0 {
        let _ = STARTED.try_update(SeqCst, SeqCst, |count| count.checked_sub(1));
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipAlloc(size: usize) -> *mut u8 {
    RtlAllocateHeap(client::heap(), 8, size)
}
#[bridge::export]
pub unsafe extern "system" fn GdipFree(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
