// SPDX-License-Identifier: GPL-2.0-or-later
//! Textfelder mit Schriftarten, Farben und Absätzen (RichEdit). `riched32.dll` und `msftedit.dll` führen auch hierher.
//!
//! Ein Feld kann auch ohne Fenster in einem Programm stecken (`ITextServices`), siehe `services`.
//! Eingebettete Objekte kommen über `IRichEditOle` in den Text. Aus RTF entstehen keine, dafür fehlen angemeldete Klassen
//! und Speicher (`IStorage`).
#![no_std]
#![allow(non_snake_case, non_upper_case_globals, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod clipboard;
mod control;
mod drag;
mod format;
mod host;
mod layout;
mod link;
mod metafile;
mod ole;
mod picture;
mod print;
mod rtf;
mod services;
mod shape;
mod text;
mod tom;
mod units;
mod words;

/// Von einer Tabelle eines Objekts zur nächsten
const STEP: u64 = size_of::<nt::Word>() as u64;

use gui::{wide, Class, LoadCursorW, RegisterClassExW};

#[bridge::export]
unsafe extern "system" fn library_entry(module: u64, reason: u32, _reserved: u64) -> i32 {
    if reason == 1 {
        for name in ["RichEdit20W", "RichEdit20A", "RICHEDIT50W", "RICHEDIT"] {
            let name = wide(name);
            RegisterClassExW(&Class { size: 80, style: 0x4008, proc: control::proc, class_extra: 0, window_extra: 0, instance: module as nt::Word,
                icon: 0, cursor: LoadCursorW(0, 32513 as *const u16) as nt::Word, background: 0, menu: core::ptr::null(), name: name.as_ptr(), small_icon: 0 });
        }
    }
    1
}
/// Manche Programme melden damit eine eigene Klasse an.
#[bridge::export]
pub unsafe extern "system" fn RichEditANSIWndProc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    i64::from(control::proc(handle as nt::Word, message, first as nt::Word, second as nt::SignedWord))
}
