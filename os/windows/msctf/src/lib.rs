// SPDX-License-Identifier: GPL-2.0-or-later
//! `msctf`: Textdienste (Text Services Framework), die Seite des Programms.
//!
//! Ein Browser legt je Art von Eingabefeld ein Dokument mit einem Text an und sagt, welches gerade den Fokus hat. Eingabehilfen, etwa für
//! Japanisch, lesen und ändern dann über diesen Text. Solche Hilfen gibt es in NyuOS noch nicht. Die Dienste verhalten sich deshalb wie bei
//! Windows, wenn nur eine gewöhnliche Tastatur eingestellt ist: Tasten nimmt niemand an, sie gehen den üblichen Weg an das Fenster.
//! Was erst mit einer Hilfe Sinn hat (Bereiche, Eigenschaften, Zusammensetzen), meldet ehrlich, dass es fehlt.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod compartment;
mod context;
mod faces;
mod language;
mod list;
mod manager;

use client::Mutex;
use com::{guid, Guid};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

const TAIL: [u8; 8] = [0x93, 0xe0, 0, 0x60, 0xb0, 0x67, 0xb8, 0x6e];
/// Die alten Schnittstellen unterscheiden sich nur vorn.
pub const fn old(first: u32) -> Guid {
    guid(first, 0x2021, 0x11d2, TAIL)
}
pub const SOURCE: Guid = guid(0x4ea4_8a35, 0x60ae, 0x446f, [0x8f, 0xd6, 0xe6, 0xa8, 0xd8, 0x24, 0x59, 0xf7]);
/// CONNECT_E_NOCONNECTION, CONNECT_E_CANNOTCONNECT
const NO_CONNECTION: u32 = 0x8004_0200;
const CANNOT_CONNECT: u32 = 0x8004_0202;

/// Nummern für Teilnehmer, Zuhörer und Sitzungen. Sie gelten im ganzen Programm.
pub fn number() -> u32 {
    static NEXT: AtomicU32 = AtomicU32::new(1);
    NEXT.fetch_add(1, SeqCst)
}
/// Wer zuhört (`ITfSource`)
pub struct Sinks(Mutex<alloc::vec::Vec<(u32, Guid, com::object::Held)>>);
impl Sinks {
    pub const fn new() -> Self {
        Sinks(Mutex::new(alloc::vec::Vec::new()))
    }
    /// `kinds`: was hier zu hören ist
    pub unsafe fn add(&self, kinds: &[Guid], kind: *const Guid, sink: *mut (), result: *mut u32) -> u32 {
        if kind.is_null() || sink.is_null() || result.is_null() {
            return com::INVALID;
        }
        result.write(u32::MAX);
        let mut found = 0;
        if !kinds.contains(&*kind) || com::query(sink as u64, kind, &mut found) != com::OK {
            return CANNOT_CONNECT;
        }
        let place = number();
        self.0.lock().push((place, *kind, com::object::Held::taken(found as *mut ())));
        result.write(place);
        com::OK
    }
    pub fn remove(&self, place: u32) -> u32 {
        let mut sinks = self.0.lock();
        let Some(at) = sinks.iter().position(|sink| sink.0 == place) else { return NO_CONNECTION };
        let gone = sinks.remove(at);
        // Beim Freigeben läuft fremder Code, die Sperre muss vorher weg sein.
        drop(sinks);
        drop(gone);
        com::OK
    }
    /// Alle einer Art, als eigene Bindungen: Während sie gerufen werden, darf sich die Liste ändern.
    pub fn of(&self, kind: &Guid) -> alloc::vec::Vec<com::object::Held> {
        self.0.lock().iter().filter(|sink| sink.1 == *kind).map(|sink| sink.2.clone()).collect()
    }
    pub fn is_empty(&self, kind: &Guid) -> bool {
        !self.0.lock().iter().any(|sink| sink.1 == *kind)
    }
}

const THREADS: Guid = guid(0x529a_9e6b, 0x6587, 0x4f23, [0xab, 0x9e, 0x9c, 0x7d, 0x68, 0x3e, 0x3c, 0x50]);
const PROFILES: Guid = guid(0x33c5_3a50, 0xf456, 0x4884, [0xb0, 0x49, 0x85, 0xfd, 0x64, 0x3e, 0xcf, 0xed]);
const CATEGORIES: Guid = guid(0xa4b5_44a1, 0x438d, 0x4b41, [0x93, 0x25, 0x86, 0x95, 0x23, 0xe2, 0xd6, 0xc7]);
const LOOKS: Guid = guid(0x3ce7_4de4, 0x53d3, 0x4d74, [0x8b, 0x83, 0x43, 0x1b, 0x38, 0x28, 0xba, 0x53]);
/// Für `CoCreateInstance` in `ole32`
#[bridge::export]
pub unsafe extern "system" fn NyuTextServices(class: *const Guid, kind: *const Guid, result: *mut *mut ()) -> u32 {
    match *class {
        THREADS => manager::of_thread().query(kind, result),
        PROFILES => faces::Own::new(language::Profiles::new()).query(kind, result),
        CATEGORIES => com::object::Ref::new(language::Categories).query(kind, result),
        LOOKS => com::object::Ref::new(language::Looks).query(kind, result),
        _ => 0x8004_0111, // CLASS_E_CLASSNOTAVAILABLE
    }
}
#[bridge::export]
pub unsafe extern "system" fn TF_CreateThreadMgr(result: *mut *mut ()) -> u32 {
    if result.is_null() { com::INVALID } else { manager::of_thread().give(result) }
}
#[bridge::export]
pub unsafe extern "system" fn TF_CreateInputProcessorProfiles(result: *mut *mut ()) -> u32 {
    if result.is_null() { com::INVALID } else { faces::Own::new(language::Profiles::new()).give(result) }
}
#[bridge::export]
pub unsafe extern "system" fn TF_CreateCategoryMgr(result: *mut *mut ()) -> u32 {
    if result.is_null() { com::INVALID } else { com::object::Ref::new(language::Categories).give(result) }
}
#[bridge::export]
pub unsafe extern "system" fn TF_CreateDisplayAttributeMgr(result: *mut *mut ()) -> u32 {
    if result.is_null() { com::INVALID } else { com::object::Ref::new(language::Looks).give(result) }
}
