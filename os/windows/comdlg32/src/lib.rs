// SPDX-License-Identifier: GPL-2.0-or-later
//! Fertige Dialoge: Datei öffnen und speichern, Farbe, Schrift
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

#[path = "../../dateien/src/art.rs"]
#[allow(dead_code, unused_imports)] // Der Dialog braucht nur ein paar der Zeichen.
mod art;
mod chars;
mod color;
#[path = "../../dateien/src/fetch.rs"]
mod fetch;
mod file;
mod font;
mod object;
#[path = "../../einstellungen/src/store.rs"]
#[allow(dead_code)]
mod store;
mod thumbs;
mod view;

use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Warum der letzte Dialog nicht ging. 0: Er wurde abgebrochen.
static ERROR: AtomicU32 = AtomicU32::new(0);
fn finish(error: u32) -> i32 {
    ERROR.store(error, Relaxed);
    0
}
#[bridge::export]
pub extern "system" fn CommDlgExtendedError() -> u32 {
    ERROR.load(Relaxed)
}

/// Stelle für eigene Werte im Dialog (DWLP_USER)
const DATA: i32 = 2 * size_of::<usize>() as i32;
/// Merkt sich beim ersten Aufruf, was der Dialog bearbeitet, und liefert es danach.
///
/// # Safety
/// `parameter` von `Template::show` muss auf ein `T` zeigen, das den Dialog überlebt. Während die
/// Rückgabe benutzt wird, darf keine Nachricht an den Dialog gehen.
unsafe fn data<T>(dialog: u64, message: u32, second: i64) -> Option<*mut T> {
    if message == INIT {
        gui::SetWindowLongPtrW(dialog, DATA, second);
    }
    let pointer = gui::GetWindowLongPtrW(dialog, DATA) as *mut T;
    (!pointer.is_null()).then_some(pointer)
}
const INIT: u32 = 0x110;
const COMMAND: u32 = 0x111;
/// Einen Drucker gibt es noch nicht.
#[bridge::export]
pub extern "system" fn PrintDlgExW(_request: u64) -> u32 {
    ERROR.store(0x1008, Relaxed);
    0x8000_4005
}
#[bridge::export]
pub extern "system" fn PrintDlgW(_request: u64) -> i32 {
    ERROR.store(0x1008, Relaxed); // PDERR_NODEFAULTPRN
    0
}
