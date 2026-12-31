// SPDX-License-Identifier: GPL-2.0-or-later
//! Fenster, Nachrichten, Eingaben und Steuerelemente für Windows-Programme. Verhalten nach
//! der öffentlichen Doku von Microsoft.
//!
//! Der Kernel kennt nur die äußeren Fenster. Kindfenster, Klassen und das Neuzeichnen gibt
//! es nur hier im Programm. Alle Daten liegen hinter einer Sperre, die nie gehalten wird,
//! während eine Funktion des Programms läuft.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

mod button;
mod bygone;
mod chars;
mod class;
mod combo;
mod dialog;
mod extract;
mod about;
mod draw;
mod edit;
mod embedded;
mod end;
mod clipboard;
mod extra;
mod files;
mod frame;
mod hook;
mod gdi;
mod image;
mod input;
mod keys;
mod layered;
mod list;
mod marks;
mod menu;
mod message;
mod paint;
mod picture;
mod position;
mod modes;
mod rare;
mod resource;
mod station;
mod system;
mod window;

use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use base::text::{from_utf16, from_ansi, slice, utf16, utf8};
use class::Class;
use client::{ntdll::*, set_last_error, Guard, Mutex};
use grafik::{Point, Rect};
use message::Queue;
use nt::Status;
use window::Window;

/// WNDPROC
type Proc = unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord) -> nt::SignedWord;

struct State {
    windows: BTreeMap<u64, Window>,
    classes: Vec<Arc<Class>>,
    threads: BTreeMap<u32, Queue>,
    next_child: u32,
    capture: u64,
    /// Offene DCs von Fenstern
    contexts: Vec<paint::Context>,
    /// Bilder für Fenster anderer Prozesse, in die dieser zeichnet: Fenster, Größe, Bild
    lent: Vec<(u64, (i32, i32, i32), u64)>,
    /// Fenster anderer Prozesse, die in eigenen eingehängt sind
    guests: Vec<embedded::Guest>,
    clipboard: Vec<u16>,
    menus: BTreeMap<u64, menu::Menu>,
    next_menu: u64,
    /// Offene Menüs
    track: Option<menu::Track>,
}
static STATE: Mutex<State> = Mutex::new(State { windows: BTreeMap::new(), classes: Vec::new(),
    threads: BTreeMap::new(), next_child: 0, capture: 0, contexts: Vec::new(), lent: Vec::new(), guests: Vec::new(), clipboard: Vec::new(),
    menus: BTreeMap::new(), next_menu: 0, track: None });

fn state() -> Guard<'static, State> {
    let mut state = STATE.lock();
    if state.classes.is_empty() {
        state.classes = class::builtin();
    }
    state
}
impl State {
    fn queue(&mut self) -> &mut Queue {
        self.threads.entry(thread()).or_default()
    }
}
fn thread() -> u32 {
    base::thread_block(nt::offset::TEB_THREAD_ID) as u32
}
/// Millisekunden seit dem Start, dieselbe Uhr wie in den Nachrichten
fn now() -> u64 {
    let mut counter = 0;
    unsafe { NtQueryPerformanceCounter(&mut counter, core::ptr::null_mut()) };
    counter / 10_000
}

const ERROR_ACCESS_DENIED: u32 = 5;
const ERROR_INVALID_PARAMETER: u32 = 87;
const ERROR_INVALID_WINDOW: u32 = 1400;
const ERROR_NO_PARENT: u32 = 1406;
const ERROR_NO_CLASS: u32 = 1407;
const ERROR_CLASS_EXISTS: u32 = 1410;
const ERROR_CLASS_MISSING: u32 = 1411;
const ERROR_CLASS_IN_USE: u32 = 1412;

fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}
fn done(status: Status) -> i32 {
    if status.0 < 0x8000_0000 {
        return 1;
    }
    fail(unsafe { RtlNtStatusToDosError(status) })
}
fn encode(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}
/// Mit 0 am Ende
fn zero(mut text: Vec<u16>) -> Vec<u16> {
    text.push(0);
    text
}
/// Text aus einer Funktion auf "A"
unsafe fn wide(text: *const u8) -> Vec<u16> {
    utf16(from_ansi(slice(text))).collect()
}
fn narrow(text: &[u16]) -> Vec<u8> {
    utf8(from_utf16(text)).collect()
}
/// Kopiert höchstens `size - 1` Einheiten und eine 0. Liefert die Anzahl ohne sie.
unsafe fn give<T: Copy + Default>(text: &[T], buffer: *mut T, size: usize) -> usize {
    if size == 0 || buffer.is_null() {
        return 0;
    }
    let count = text.len().min(size - 1);
    core::ptr::copy_nonoverlapping(text.as_ptr(), buffer, count);
    buffer.add(count).write(T::default());
    count
}
/// Zwei 16-Bit-Zahlen in einem Parameter
fn pack(low: i32, high: i32) -> i64 {
    (low as u16 as u32 | (high as u16 as u32) << 16) as i64
}
fn unpack(value: i64) -> (i32, i32) {
    (value as i16 as i32, (value >> 16) as i16 as i32)
}

#[bridge::export]
unsafe extern "system" fn library_entry(module: u64, reason: u32, _reserved: u64) -> i32 {
    if reason == 1 {
        // Hat sich ein Programm alles mit Fenstern verboten, lädt diese Bibliothek wie unter Windows nicht. Browser brauchen
        // sie in so einem Hilfsprozess trotzdem und lenken dafür genau diese Funktion um.
        if gdi::GdiDllInitialize(module, reason) == 0 {
            return 0;
        }
        // Gibt es den Desktop nicht, auf dem es laufen soll, startet hier kein Programm mit Fenstern.
        let status = unsafe { NyuQueryPlace(core::ptr::null_mut(), 0) };
        return matches!(status, Status::SUCCESS | Status::INVALID_SYSTEM_SERVICE).into();
    }
    if reason == 3 {
        // Der Kernel räumt nur seine Fenster auf.
        let mut state = state();
        let thread = thread();
        state.windows.retain(|_, window| window.thread != thread);
        state.threads.remove(&thread);
    }
    1
}

#[cfg(target_arch = "x86")]
mod print {
    #[link(name = "msvcrt", kind = "raw-dylib", import_name_type = "undecorated")]
    extern "C" {
        fn vsprintf(buffer: *mut u8, format: *const u8, values: *const u32) -> i32;
        fn vswprintf(buffer: *mut u16, format: *const u16, values: *const u32) -> i32;
    }
    #[no_mangle]
    unsafe extern "system" fn wvsprintfA(buffer: *mut u8, format: *const u8, values: *const u32) -> i32 {
        vsprintf(buffer, format, values)
    }
    #[no_mangle]
    unsafe extern "system" fn wvsprintfW(buffer: *mut u16, format: *const u16, values: *const u32) -> i32 {
        vswprintf(buffer, format, values)
    }
}
