// SPDX-License-Identifier: GPL-2.0-or-later
//! `Windows.Data.Json`: Texte lesen und schreiben, dazwischen Objekte, Listen und Werte. Ein Wert ändert sich nie, Objekte und Listen
//! schon. Wer sie gerade durchzählt oder eine Ansicht davon hat, merkt dann, dass sie nicht mehr stimmt.
//!
//! Beim Durchzählen kommt bei NyuOS alles so, wie es dazukam. Windows ordnet es dort nach einer eigenen Rechnung.
use crate::{object::{inspectable, keep, owner, Class, Face, Head, SOURCE_TABLE, WEAK_SOURCE}, runtime::{build, text, Header}, *};
use alloc::{boxed::Box, collections::BTreeMap, format, string::String, vec::Vec};
use client::Mutex;
use com::{address, hold, release, Table, NOT_IMPLEMENTED, NULL_POINTER, OK};
use core::{mem::{forget, take}, sync::atomic::{AtomicU32, Ordering::SeqCst}};
use nt::Word;

mod faces;
mod read;
mod write;

const BAD_CALL: u32 = 0x8000_000e; // E_ILLEGAL_METHOD_CALL
const BOUNDS: u32 = 0x8000_000b; // E_BOUNDS
const CHANGED: u32 = 0x8000_000c; // E_CHANGED_STATE
const BAD_TEXT: u32 = 0x8375_0007; // WEB_E_INVALID_JSON_STRING
const BAD_NUMBER: u32 = 0x8375_0008; // WEB_E_INVALID_JSON_NUMBER
const NOT_FOUND: u32 = 0x8375_0009; // WEB_E_JSON_VALUE_NOT_FOUND
const TOO_DEEP: u32 = 0x8007_050c;

type Result<T> = core::result::Result<T, u32>;

/// Eine Bindung an ein Objekt. Sie endet von selbst.
struct Held(u64);
impl Held {
    unsafe fn new(face: u64) -> Self {
        hold(face);
        Held(face)
    }
    /// Gibt die Bindung weiter an den, der `place` liest.
    unsafe fn give(self, place: *mut Word) -> u32 {
        place.write(self.0 as Word);
        forget(self);
        OK
    }
}
impl Clone for Held {
    fn clone(&self) -> Self {
        unsafe { Held::new(self.0) }
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        unsafe { release(self.0) };
    }
}

/// Was in einem Wert steht. Objekte und Listen sind eigene Objekte, der Wert zeigt nur darauf.
enum Content {
    Null,
    Truth(u8),
    Number(f64),
    Text(Vec<u16>),
    Array(Held),
    Object(Held),
}
#[repr(C)]
struct Value {
    head: Head,
    content: Content,
}
/// Damit beginnen Objekte und Listen.
#[repr(C)]
struct Store {
    head: Head,
    /// Zählt mit jeder Änderung weiter.
    version: AtomicU32,
}
#[derive(Default)]
struct Map {
    /// Zu jedem Namen seine Nummer, und zu jeder Nummer, was dort steht. Ersetztes behält seinen Platz.
    names: BTreeMap<Vec<u16>, u64>,
    order: BTreeMap<u64, (Vec<u16>, Held)>,
    next: u64,
}
#[repr(C)]
struct Object {
    store: Store,
    map: Mutex<Map>,
}
#[repr(C)]
struct Array {
    store: Store,
    list: Mutex<Vec<Held>>,
}
impl Store {
    fn new(head: Head) -> Self {
        Store { head, version: AtomicU32::new(0) }
    }
    fn change(&self) {
        self.version.fetch_add(1, SeqCst);
    }
}
impl Object {
    fn get(&self, name: &[u16]) -> Option<Held> {
        let map = self.map.lock();
        map.names.get(name).and_then(|number| map.order.get(number)).map(|entry| entry.1.clone())
    }
    /// Liefert, was vorher dort stand. Freigeben darf man es erst ohne die Sperre.
    fn set(&self, name: &[u16], value: Held) -> Option<Held> {
        let mut map = self.map.lock();
        self.store.change();
        if let Some(number) = map.names.get(name).copied() {
            return map.order.insert(number, (name.into(), value)).map(|old| old.1);
        }
        let number = map.next;
        map.next += 1;
        map.names.insert(name.into(), number);
        map.order.insert(number, (name.into(), value));
        None
    }
    fn remove(&self, name: &[u16]) -> Option<Held> {
        let mut map = self.map.lock();
        let number = map.names.remove(name)?;
        self.store.change();
        map.order.remove(&number).map(|old| old.1)
    }
    fn clear(&self) {
        let old = {
            self.store.change();
            take(&mut *self.map.lock())
        };
        drop(old);
    }
    fn all(&self) -> Vec<(Vec<u16>, Held)> {
        self.map.lock().order.values().cloned().collect()
    }
}
impl Array {
    fn get(&self, at: u32) -> Option<Held> {
        self.list.lock().get(at as usize).cloned()
    }
    fn all(&self) -> Vec<Held> {
        self.list.lock().clone()
    }
}

static VALUE_CLASS: Class = Class { name: "Windows.Data.Json.JsonValue", kinds: &[(faces::VALUE, 0), (WEAK_SOURCE, 1), (faces::STRINGABLE, 2)], modern: true, free: free::<Value> };
static OBJECT_CLASS: Class = Class {
    name: "Windows.Data.Json.JsonObject",
    kinds: &[(faces::OBJECT, 0), (WEAK_SOURCE, 1), (faces::DEFAULTS, 2), (faces::MAP, 3), (faces::PAIRS, 4), (faces::VALUE, 5), (faces::STRINGABLE, 6)],
    modern: true,
    free: free::<Object>,
};
static ARRAY_CLASS: Class = Class {
    name: "Windows.Data.Json.JsonArray",
    kinds: &[(faces::ARRAY, 0), (WEAK_SOURCE, 1), (faces::LIST, 2), (faces::ITEMS, 3), (faces::VALUE, 4), (faces::STRINGABLE, 5)],
    modern: true,
    free: free::<Array>,
};
unsafe fn free<T>(head: *mut Head) {
    drop(Box::from_raw(head.cast::<T>()));
}
const fn table<const N: usize>(table: &'static Table<N>) -> *const () {
    (table as *const Table<N>).cast()
}
fn value(content: Content) -> Held {
    let head = Head::new(&VALUE_CLASS, [table(&faces::VALUE_TABLE), table(&SOURCE_TABLE), table(&faces::TEXT_TABLE)]);
    Held(Box::leak(Box::new(Value { head, content })).head.face(0))
}
/// Zeigt wie bei allen Objekten auf die erste Schnittstelle.
fn object() -> Held {
    use faces::*;
    let head = Head::new(&OBJECT_CLASS, [table(&OBJECT_TABLE), table(&SOURCE_TABLE), table(&DEFAULTS_TABLE), table(&MAP_TABLE), table(&PAIRS_TABLE), table(&VALUE_TABLE), table(&TEXT_TABLE)]);
    Held(Box::leak(Box::new(Object { store: Store::new(head), map: Mutex::new(Map::default()) })).store.head.face(0))
}
fn array(list: Vec<Held>) -> Held {
    use faces::*;
    let head = Head::new(&ARRAY_CLASS, [table(&ARRAY_TABLE), table(&SOURCE_TABLE), table(&LIST_TABLE), table(&ITEMS_TABLE), table(&VALUE_TABLE), table(&TEXT_TABLE)]);
    Held(Box::leak(Box::new(Array { store: Store::new(head), list: Mutex::new(list) })).store.head.face(0))
}

/// Was hinter einer Schnittstelle dieser drei Klassen steckt
enum Seen<'a> {
    Null,
    Truth(u8),
    Number(f64),
    Text(&'a [u16]),
    Array(&'a Array),
    Object(&'a Object),
}
unsafe fn seen<'a>(this: *const Face) -> Seen<'a> {
    let head: &Head = &*owner(this);
    if head.is(&OBJECT_CLASS) {
        return Seen::Object(&*owner(this));
    }
    if head.is(&ARRAY_CLASS) {
        return Seen::Array(&*owner(this));
    }
    match &(*owner::<Value>(this)).content {
        Content::Null => Seen::Null,
        Content::Truth(truth) => Seen::Truth(*truth),
        Content::Number(number) => Seen::Number(*number),
        Content::Text(text) => Seen::Text(text),
        Content::Array(array) => Seen::Array(&*owner(array.0 as *const Face)),
        Content::Object(object) => Seen::Object(&*owner(object.0 as *const Face)),
    }
}

/// Fabriken der vier Klassen
pub fn factory(name: &str) -> Option<u64> {
    Some(match name {
        "JsonObject" => faces::OBJECTS.lend(),
        "JsonArray" => faces::ARRAYS.lend(),
        "JsonValue" => faces::VALUES.lend(),
        "JsonError" => faces::ERRORS.lend(),
        _ => return None,
    })
}
