// SPDX-License-Identifier: GPL-2.0-or-later
//! Fächer (`ITfCompartment`): benannte Werte an einem Thread oder Text. Damit sagt ein Programm zum Beispiel, dass in einem Kennwortfeld keine
//! Eingabehilfe laufen soll.
use crate::{faces::{inner, Many, Own, This, FACES}, manager, table, Sinks, SOURCE};
use alloc::vec::Vec;
use client::Mutex;
use com::{guid, Guid, INVALID, NO, OK, UNEXPECTED};
use core::{ptr::null, sync::atomic::{AtomicBool, Ordering::SeqCst}};
use nt::Word;

pub const COMPARTMENTS: Guid = guid(0x7dcf_57ac, 0x18ad, 0x438b, [0x82, 0x4d, 0x97, 0x9b, 0xff, 0xb7, 0x4b, 0x7c]);
const COMPARTMENT: Guid = guid(0xbb08_f7a9, 0x607a, 0x4384, [0x86, 0x23, 5, 0x68, 0x92, 0xb6, 0x43, 0x71]);
const CHANGE_SINK: Guid = guid(0x743a_bd5f, 0xf26d, 0x48df, [0x8c, 0xc5, 0x23, 0x84, 0x92, 0x41, 0x9b, 0x64]);
/// `GUID_COMPARTMENT_EMPTYCONTEXT`. Dieses Fach darf jeder setzen, auch wer nicht angemeldet ist.
pub const EMPTY: Guid = guid(0xd748_7dbf, 0x804e, 0x41c5, [0x89, 0x4d, 0xad, 0x96, 0xfd, 0x4e, 0xea, 0x13]);

/// VARIANT: Art und Wert
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Variant {
    kind: u16,
    rest: [u16; 3],
    value: [Word; 2],
}
const NUMBER: u16 = 3;
const TEXT: u16 = 8;
const OBJECT: u16 = 13;
#[bridge::import]
#[link(name = "oleaut32", kind = "raw-dylib")]
extern "system" {
    fn VariantCopy(target: *mut Variant, source: *const Variant) -> u32;
    fn VariantClear(variant: *mut Variant) -> u32;
}
const NOTHING: Variant = Variant { kind: 0, rest: [0; 3], value: [0; 2] };
/// Ein Wert, der uns gehört
struct Value(Variant);
impl Value {
    unsafe fn copy(source: *const Variant) -> Result<Value, u32> {
        let mut value = Value(NOTHING);
        match VariantCopy(&mut value.0, source) {
            OK => Ok(value),
            error => Err(error),
        }
    }
}
impl Drop for Value {
    fn drop(&mut self) {
        unsafe { VariantClear(&mut self.0) };
    }
}

pub struct Compartment {
    kind: Guid,
    value: Mutex<Value>,
    sinks: Sinks,
    /// Geleert. Wer es noch hat, bekommt keinen Wert mehr.
    gone: AtomicBool,
}
impl Many for Compartment {
    const KINDS: &'static [(Guid, usize)] = &[(COMPARTMENT, 0), (SOURCE, 1)];
    fn tables() -> [*const *const (); FACES] {
        let mut tables = [null(); FACES];
        tables[0] = table!(Compartment, 5, [set, get]);
        tables[1] = table!(Compartment, 5, [advise, unadvise]);
        tables
    }
}
unsafe extern "system" fn set(this: This<Compartment>, client: u32, value: *const Variant) -> u32 {
    let this = Own::of(this);
    if value.is_null() || !matches!((*value).kind, NUMBER | TEXT | OBJECT) {
        return INVALID;
    }
    if this.gone.load(SeqCst) || (this.kind != EMPTY && !manager::is_client(client)) {
        return UNEXPECTED;
    }
    let value = match Value::copy(value) {
        Ok(value) => value,
        Err(error) => return error,
    };
    // Der alte Wert kann ein fremdes Objekt sein und geht deshalb erst ohne Sperre.
    let before = core::mem::replace(&mut *this.value.lock(), value);
    drop(before);
    for sink in this.sinks.of(&CHANGE_SINK) {
        sink.method::<unsafe extern "system" fn(*mut (), *const Guid) -> u32>(3)(sink.raw(), &this.kind);
    }
    OK
}
unsafe extern "system" fn get(this: This<Compartment>, result: *mut Variant) -> u32 {
    let this = inner(this);
    if result.is_null() {
        return INVALID;
    }
    if this.gone.load(SeqCst) {
        return UNEXPECTED;
    }
    let value = this.value.lock();
    result.write(NOTHING);
    match value.0.kind {
        0 => NO,
        _ => VariantCopy(result, &value.0),
    }
}
unsafe extern "system" fn advise(this: This<Compartment>, kind: *const Guid, sink: *mut (), result: *mut u32) -> u32 {
    inner(this).sinks.add(&[CHANGE_SINK], kind, sink, result)
}
unsafe extern "system" fn unadvise(this: This<Compartment>, place: u32) -> u32 {
    inner(this).sinks.remove(place)
}

/// Alle Fächer an einem Ort (`ITfCompartmentMgr`)
pub struct Shelf(Mutex<Vec<Own<Compartment>>>);
impl Shelf {
    pub const fn new() -> Self {
        Shelf(Mutex::new(Vec::new()))
    }
    pub fn find(&self, kind: &Guid) -> Own<Compartment> {
        let mut list = self.0.lock();
        if let Some(known) = list.iter().find(|known| known.kind == *kind) {
            return known.clone();
        }
        let new = Own::new(Compartment { kind: *kind, value: Mutex::new(Value(NOTHING)), sinks: Sinks::new(), gone: AtomicBool::new(false) });
        list.push(new.clone());
        new
    }
    /// Setzt eine Zahl für uns selbst.
    pub fn put(&self, kind: &Guid, number: u32) {
        self.find(kind).value.lock().0 = Variant { kind: NUMBER, rest: [0; 3], value: [number as Word, 0] };
    }
    fn clear(&self, client: u32, kind: &Guid) -> u32 {
        if *kind != EMPTY && !manager::is_client(client) {
            return UNEXPECTED;
        }
        let mut list = self.0.lock();
        let Some(at) = list.iter().position(|known| known.kind == *kind) else { return NO };
        let gone = list.remove(at);
        drop(list);
        gone.gone.store(true, SeqCst);
        OK
    }
}
/// Wer Fächer hat, bekommt damit die Schnittstelle dazu.
pub trait Shelved: Many {
    fn shelf(&self) -> &Shelf;
}
pub unsafe extern "system" fn find<T: Shelved>(this: This<T>, kind: *const Guid, result: *mut *mut ()) -> u32 {
    if kind.is_null() || result.is_null() {
        return INVALID;
    }
    inner(this).shelf().find(&*kind).give(result)
}
pub unsafe extern "system" fn clear<T: Shelved>(this: This<T>, client: u32, kind: *const Guid) -> u32 {
    if kind.is_null() { INVALID } else { inner(this).shelf().clear(client, &*kind) }
}
const _: () = assert!(size_of::<Variant>() == 8 + 2 * size_of::<Word>());
