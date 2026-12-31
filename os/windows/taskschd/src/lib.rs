// SPDX-License-Identifier: GPL-2.0-or-later
//! `taskschd.dll`: geplante Aufgaben über COM (`ITaskService` und alles darunter). Eine Beschreibung ist hier ein XML-Baum, jedes Objekt darin
//! zeigt auf seine Stelle. Angelegt, geprüft und gestartet wird in der Dienstverwaltung.
//!
//! Über Namen (`IDispatch::Invoke`) geht noch nichts, nur über die Tabellen.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
use client as _;

#[path = "../../dienste/src/wire.rs"]
#[allow(dead_code)] // Von den Diensten braucht hier niemand etwas.
mod wire;
#[path = "../../dienste/src/plan.rs"]
#[allow(dead_code)] // Den Verlauf zeigt nur das Admin Center.
mod plan;
mod parts;
mod service;

use alloc::{boxed::Box, string::String, sync::Arc, vec::Vec};
use client::Mutex;
use com::{drop_count, guid, Guid, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
use xml::{Id, Tree};

pub const INVALID: u32 = 0x8007_0057;
pub const NOT_SUPPORTED: u32 = 0x8007_0032;
const DISPATCH: Guid = guid(0x2_0400, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);

#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn SysAllocStringLen(text: *const u16, length: u32) -> *mut u16;
    fn SysStringLen(text: *const u16) -> u32;
}

/// Eine Beschreibung, an der mehrere Objekte zugleich arbeiten
pub type Sheet = Arc<Mutex<Tree>>;
/// Was ein Objekt darstellt
pub enum Thing {
    Service(core::sync::atomic::AtomicBool),
    Folder(String),
    /// Pfade der Ordner oder Aufgaben darin
    Folders(Vec<String>),
    Tasks(Vec<String>),
    Runs(Vec<String>),
    Task(String),
    Run(String),
    /// Stelle in einer Beschreibung: ein Element und der Weg von dort. Was es noch nicht gibt, entsteht erst beim Setzen.
    Part(Sheet, Id, &'static [&'static str]),
}
#[repr(C)]
pub struct Object {
    table: *const (),
    count: AtomicU32,
    /// Kennungen der Schnittstellen mit dieser Tabelle
    kinds: &'static [Guid],
    pub thing: Thing,
}
pub unsafe fn hand_out(table: *const (), kinds: &'static [Guid], thing: Thing, result: *mut usize) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(Box::into_raw(Box::new(Object { table, count: AtomicU32::new(1), kinds, thing })) as usize);
    OK
}
pub unsafe extern "system" fn find(this: *mut Object, kind: *const Guid, result: *mut usize) -> u32 {
    if kind.is_null() || result.is_null() {
        return NULL_POINTER;
    }
    let known = *kind == UNKNOWN || *kind == DISPATCH || (*this).kinds.contains(&*kind);
    result.write(if known { this as usize } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
pub unsafe extern "system" fn hold(this: *mut Object) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
pub unsafe extern "system" fn release(this: *mut Object) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}

pub unsafe fn text(text: *const u16) -> String {
    if text.is_null() {
        return String::new();
    }
    String::from_utf16_lossy(core::slice::from_raw_parts(text, SysStringLen(text) as usize))
}
pub unsafe fn give(text: Option<&str>, result: *mut *mut u16) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(core::ptr::null_mut());
    if let Some(text) = text {
        let units: Vec<u16> = text.encode_utf16().collect();
        let copy = SysAllocStringLen(units.as_ptr(), units.len() as u32);
        if copy.is_null() {
            return com::NO_MEMORY;
        }
        result.write(copy);
    }
    OK
}
pub unsafe fn tell<T>(value: T, result: *mut T) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(value);
    OK
}
/// VARIANT
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    pub kind: u16,
    gap: [u16; 3],
    pub value: [usize; 2],
}
impl Variant {
    /// `None`: weder leer noch ein Text
    pub unsafe fn text(&self) -> Option<String> {
        match self.kind {
            // Leer, Null, oder weggelassen (VT_ERROR)
            0 | 1 | 10 => Some(String::new()),
            8 => Some(text(self.value[0] as *const u16)),
            _ => None,
        }
    }
    pub fn number(&self) -> Option<i32> {
        match self.kind {
            2 => Some((self.value[0] as i16).into()),
            3 | 19 | 22 | 23 => Some(self.value[0] as i32),
            _ => None,
        }
    }
}

/// `ole32` legt darüber die Klasse `TaskScheduler` an.
#[bridge::export]
pub unsafe extern "system" fn NyuTaskService(kind: *const Guid, result: *mut u64) -> u32 {
    service::object(kind, result)
}
