// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteFontSet`: alle Schnitte ohne Familien, durchsucht nach Namen und Eigenschaften. Chrome findet so Schriften, die eine Webseite mit
//! `local()` verlangt. Tabellen und Verhalten nach der `dwrite_3.h` und am echten Windows gemessen.
use crate::{face::Face, factory::Factory, file::File, fonts::{others, same, Choice, Collection, Strings}};
use com::{kind, object::{Ref, This}};
use alloc::{format, vec::Vec};
use base::text::slice;
use client::Mutex;
use com::{guid, Guid, INVALID, OK};
use core::ptr::null_mut;

const REFERENCE: Guid = guid(0x5e7f_a7ca, 0xdde3, 0x424c, [0x89, 0xf0, 0x9f, 0xcd, 0x6f, 0xed, 0x58, 0xcd]);
const SET: Guid = guid(0x5358_5141, 0xd9f8, 0x4095, [0x83, 0x21, 0xd7, 0x3c, 0xf6, 0xbd, 0x11, 0x6b]);
const BUILDER: Guid = guid(0x2f64_2afe, 0x9c68, 0x4f40, [0xb8, 0xbe, 0x45, 0x74, 0x01, 0xaf, 0xcb, 0x3d]);
const QUEUE: Guid = guid(0xb71e_6052, 0x5aea, 0x4fa3, [0x83, 0x2e, 0xf6, 0x0d, 0x43, 0x1f, 0x7e, 0x91]);
/// DWRITE_LOCALITY_LOCAL: Alles liegt schon auf diesem PC.
pub const HERE: u32 = 2;

/// Eine Schrift, die noch niemand geöffnet hat
pub struct Reference {
    file: Ref<File>,
    index: u32,
    simulations: u32,
}
kind!(Reference, [REFERENCE], 17, [reference_open, reference_open_with, reference_equals, reference_index, reference_simulations, reference_file, reference_size,
    reference_size, reference_time, reference_locality, reference_load, reference_load_text, reference_load_text, reference_load_part]);
impl Reference {
    pub fn new(file: Ref<File>, index: u32, simulations: u32) -> Ref<Reference> {
        Ref::new(Reference { file, index, simulations })
    }
    pub fn of(face: &Face) -> Ref<Reference> {
        Reference::new(face.file.clone(), face.index, face.simulations)
    }
    fn is(&self, other: &Reference) -> bool {
        self.file.key == other.file.key && self.file.loader.raw() == other.file.loader.raw() && (self.index, self.simulations) == (other.index, other.simulations)
    }
}
unsafe fn open(reference: &Reference, simulations: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() || simulations > 3 {
        return INVALID;
    }
    result.write(null_mut());
    match Face::open(reference.file.clone(), reference.index, simulations) {
        Ok(face) => face.give(result),
        Err(status) => status,
    }
}
unsafe extern "system" fn reference_open(this: This<Reference>, result: *mut *mut ()) -> u32 {
    open(&(*this).inner, (*this).inner.simulations, result)
}
unsafe extern "system" fn reference_open_with(this: This<Reference>, simulations: u32, result: *mut *mut ()) -> u32 {
    open(&(*this).inner, simulations, result)
}
unsafe extern "system" fn reference_equals(this: This<Reference>, other: *mut ()) -> i32 {
    Ref::<Reference>::known(other).is_some_and(|other| (*this).inner.is(&other)).into()
}
unsafe extern "system" fn reference_index(this: This<Reference>) -> u32 {
    (*this).inner.index
}
unsafe extern "system" fn reference_simulations(this: This<Reference>) -> u32 {
    (*this).inner.simulations
}
unsafe extern "system" fn reference_file(this: This<Reference>, result: *mut *mut ()) -> u32 {
    (*this).inner.file.clone().give(result)
}
unsafe extern "system" fn reference_size(this: This<Reference>) -> u64 {
    (*this).inner.file.data().map_or(0, |data| data.len() as u64)
}
unsafe extern "system" fn reference_time(this: This<Reference>, time: *mut [u32; 2]) -> u32 {
    let written = (*this).inner.file.written();
    time.write([written as u32, (written >> 32) as u32]);
    OK
}
unsafe extern "system" fn reference_locality(_this: This<Reference>) -> u32 {
    HERE
}
unsafe extern "system" fn reference_load(_this: This<Reference>) -> u32 {
    OK
}
unsafe extern "system" fn reference_load_text(_this: This<Reference>, _text: *const u16, _count: u32) -> u32 {
    OK
}
unsafe extern "system" fn reference_load_part(_this: This<Reference>, _from: u64, _size: u64) -> u32 {
    OK
}

/// DWRITE_FONT_PROPERTY. Die Sprache schränkt nichts ein, ein Name zählt in jeder.
#[repr(C)]
pub struct Property {
    id: u32,
    value: *const u16,
    language: *const u16,
}
const FULL_NAME: u32 = 4;
/// Alle Werte einer Eigenschaft. `None`: gibt es bei dieser Schrift nicht
fn values(face: &Face, id: u32) -> Option<Strings> {
    let (weight, stretch, italic) = face.font.style();
    let number = |value: u16| Some(Strings::plain(&format!("{value}")));
    let numbers: &[u16] = match id {
        1 => &[21, 16, 1],
        2 => &[16, 1],
        3 => &[22, 17, 2],
        FULL_NAME => &[4],
        5 => &[1],
        6 => &[6],
        10 => return number(weight),
        11 => return number(stretch),
        12 => return number(if italic { 2 } else { 0 }),
        13 => &[17, 2],
        _ => return None,
    };
    Some(Strings::numbered(face, numbers)).filter(|names| !names.is_empty())
}
fn matches(face: &Face, id: u32, wanted: &[u16]) -> bool {
    let (weight, _, italic) = face.font.style();
    // Unsere Schriften vertreten andere. Wer die beim vollen Namen nennt, meint damit den gewöhnlichen Schnitt.
    let stands_in = matches!(id, 1 | 2 | 5) || id == FULL_NAME && weight == 400 && !italic;
    values(face, id).is_some_and(|names| names.has(wanted)) || stands_in && others(face).any(|name| same(&name, wanted))
}
unsafe fn fits(face: &Face, property: &Property) -> bool {
    !property.value.is_null() && matches(face, property.id, slice(property.value))
}

pub struct Set {
    faces: Vec<Ref<Face>>,
    /// Darin sucht `GetMatchingFonts` nach Familien.
    from: Option<Ref<Collection>>,
}
kind!(Set, [SET], 13, [set_count, set_reference, set_find_reference, set_find, set_list, set_list_in, set_values, set_occurrences, set_family, set_matching]);
impl Set {
    pub fn of(collection: &Ref<Collection>) -> Ref<Set> {
        Ref::new(Set { faces: collection.faces().cloned().collect(), from: Some(collection.clone()) })
    }
}
unsafe extern "system" fn set_count(this: This<Set>) -> u32 {
    (*this).inner.faces.len() as u32
}
unsafe extern "system" fn set_reference(this: This<Set>, at: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    (&(*this).inner.faces).get(at as usize).map_or(INVALID, |face| Reference::of(face).give(result))
}
unsafe fn place(set: &Set, wanted: Option<Ref<Reference>>, at: *mut u32, exists: *mut i32) -> u32 {
    let found = wanted.and_then(|wanted| set.faces.iter().position(|face| Reference::of(face).is(&wanted)));
    at.write(found.map_or(u32::MAX, |at| at as u32));
    exists.write(found.is_some().into());
    OK
}
unsafe extern "system" fn set_find_reference(this: This<Set>, wanted: *mut (), at: *mut u32, exists: *mut i32) -> u32 {
    place(&(*this).inner, Ref::known(wanted), at, exists)
}
unsafe extern "system" fn set_find(this: This<Set>, face: *mut (), at: *mut u32, exists: *mut i32) -> u32 {
    place(&(*this).inner, Ref::<Face>::known(face).map(|face| Reference::of(&face)), at, exists)
}
/// Listen aller Werte über alle Schriften gibt es noch nicht.
unsafe extern "system" fn set_list(_this: This<Set>, _id: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn set_list_in(_this: This<Set>, _id: u32, _languages: *const u16, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    com::NOT_IMPLEMENTED
}
unsafe extern "system" fn set_values(this: This<Set>, at: u32, id: u32, exists: *mut i32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    exists.write(0);
    let Some(face) = (&(*this).inner.faces).get(at as usize) else { return INVALID };
    let Some(found) = values(face, id) else { return OK };
    exists.write(1);
    Ref::new(found).give(result)
}
unsafe extern "system" fn set_occurrences(this: This<Set>, property: *const Property, count: *mut u32) -> u32 {
    if property.is_null() || count.is_null() {
        return INVALID;
    }
    count.write((&(*this).inner.faces).iter().filter(|face| fits(face, &*property)).count() as u32);
    OK
}
/// Alle Schnitte einer Familie, die passendsten zuerst
unsafe extern "system" fn set_family(this: This<Set>, name: *const u16, weight: u32, stretch: u32, style: u32, result: *mut *mut ()) -> u32 {
    if name.is_null() || result.is_null() {
        return INVALID;
    }
    let set = &(*this).inner;
    let faces = set.from.as_ref().map_or_else(Vec::new, |from| from.sorted(slice(name), (weight, stretch, style)));
    Ref::new(Set { faces, from: set.from.clone() }).give(result)
}
/// Was zu allen Eigenschaften passt
unsafe extern "system" fn set_matching(this: This<Set>, properties: *const Property, count: u32, result: *mut *mut ()) -> u32 {
    if properties.is_null() && count > 0 || result.is_null() {
        return INVALID;
    }
    let wanted = if count == 0 { &[] } else { core::slice::from_raw_parts(properties, count as usize) };
    let set = &(*this).inner;
    let faces = set.faces.iter().filter(|face| wanted.iter().all(|one| fits(face, one))).cloned().collect();
    Ref::new(Set { faces, from: set.from.clone() }).give(result)
}

/// Stellt einen eigenen Satz zusammen.
pub struct Builder(Mutex<Vec<Ref<Face>>>);
kind!(Builder, [BUILDER], 7, [builder_add_with, builder_add, builder_add_set, builder_finish]);
/// Eigene Eigenschaften gingen verloren, dann lieber gar nicht.
unsafe extern "system" fn builder_add_with(this: This<Builder>, reference: *mut (), _properties: *const Property, count: u32) -> u32 {
    if count > 0 { com::NOT_IMPLEMENTED } else { builder_add(this, reference) }
}
unsafe extern "system" fn builder_add(this: This<Builder>, reference: *mut ()) -> u32 {
    let Some(one) = Ref::<Reference>::known(reference) else { return INVALID };
    match Face::open(one.file.clone(), one.index, one.simulations) {
        Ok(face) => {
            (*this).inner.0.lock().push(face);
            OK
        }
        Err(status) => status,
    }
}
unsafe extern "system" fn builder_add_set(this: This<Builder>, set: *mut ()) -> u32 {
    let Some(set) = Ref::<Set>::known(set) else { return INVALID };
    (*this).inner.0.lock().extend(set.faces.iter().cloned());
    OK
}
unsafe extern "system" fn builder_finish(this: This<Builder>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let faces: Vec<_> = (*this).inner.0.lock().clone();
    let from = Collection::with(faces.iter().cloned());
    Ref::new(Set { faces, from: Some(from) }).give(result)
}

/// Zum Nachladen aus dem Internet. Da steht nie etwas an.
struct Queue;
kind!(Queue, [QUEUE], 9, [queue_add, queue_remove, queue_empty, queue_begin, queue_cancel, queue_count]);
unsafe extern "system" fn queue_add(_this: This<Queue>, _listener: *mut (), token: *mut u32) -> u32 {
    token.write(1);
    OK
}
unsafe extern "system" fn queue_remove(_this: This<Queue>, _token: u32) -> u32 {
    OK
}
unsafe extern "system" fn queue_empty(_this: This<Queue>) -> i32 {
    1
}
unsafe extern "system" fn queue_begin(_this: This<Queue>, _context: *mut ()) -> u32 {
    OK
}
unsafe extern "system" fn queue_cancel(_this: This<Queue>) -> u32 {
    OK
}
unsafe extern "system" fn queue_count(_this: This<Queue>) -> u64 {
    0
}

// Die Methoden von `IDWriteFactory3`
unsafe fn refer(file: Ref<File>, index: u32, simulations: u32, result: *mut *mut ()) -> u32 {
    if simulations > 3 {
        return INVALID;
    }
    Reference::new(file, index, simulations).give(result)
}
pub unsafe extern "system" fn reference_to_file(_this: This<Factory>, file: *mut (), index: u32, simulations: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    Ref::known(file).map_or(INVALID, |file| refer(file, index, simulations, result))
}
pub unsafe extern "system" fn reference_to_path(_this: This<Factory>, path: *const u16, time: *const [u32; 2], index: u32, simulations: u32, result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    if path.is_null() {
        return INVALID;
    }
    let time = time.as_ref().map(|&[low, high]| u64::from(high) << 32 | u64::from(low));
    refer(File::at(path, time), index, simulations, result)
}
pub unsafe extern "system" fn system_set(this: This<Factory>, result: *mut *mut ()) -> u32 {
    Set::of(&(*this).inner.fonts(false)).give(result)
}
pub unsafe extern "system" fn builder(_this: This<Factory>, result: *mut *mut ()) -> u32 {
    Ref::new(Builder(Mutex::new(Vec::new()))).give(result)
}
pub unsafe extern "system" fn collection_of_set(_this: This<Factory>, set: *mut (), result: *mut *mut ()) -> u32 {
    result.write(null_mut());
    Ref::<Set>::known(set).map_or(INVALID, |set| Collection::with(set.faces.iter().cloned()).give(result))
}
pub unsafe extern "system" fn system_collection_3(this: This<Factory>, _more: i32, result: *mut *mut (), renew: i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    (*this).inner.fonts(renew != 0).give(result)
}
pub unsafe extern "system" fn queue(_this: This<Factory>, result: *mut *mut ()) -> u32 {
    Ref::new(Queue).give(result)
}
