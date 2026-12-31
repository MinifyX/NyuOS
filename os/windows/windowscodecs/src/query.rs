// SPDX-License-Identifier: GPL-2.0-or-later
//! Angaben neben dem Bild (`IWICMetadataQueryReader`): ein Baum aus Namen, gefragt wird mit Wegen wie `/grctlext/Delay`.
use crate::*;
use alloc::sync::Arc;

const READER: Guid = guid(0x3098_9668, 0xe1c9, 0x4597, [0xb3, 0x95, 0x45, 0x8e, 0xed, 0xb8, 0x08, 0xdf]);
const ENUM_STRING: Guid = guid(0x101, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const NOT_FOUND: u32 = 0x8898_2f40;
const BAD_QUERY: u32 = 0x8898_2f90;
const BAD_LETTER: u32 = 0x8898_2f41;

#[derive(Clone)]
pub enum Value {
    Short(u16),
    Byte(u8),
    Bool(bool),
    Text(Vec<u8>),
    Bytes(Vec<u8>),
    /// Ein Ast mit der Kennung seines Formats
    Branch(Guid, Arc<Branch>),
}
pub type Branch = Vec<(&'static str, Value)>;

/// PROPVARIANT. Der Wert liegt hinter acht Bytes, bei Feldern steht dort erst die Anzahl und dann die Adresse.
#[repr(C)]
pub struct Variant {
    kind: u16,
    spare: [u16; 3],
    value: [nt::Word; 2],
}
unsafe fn copied(bytes: &[u8], end: usize) -> Result<nt::Word, u32> {
    let place = CoTaskMemAlloc((bytes.len() + end) as nt::Word);
    if place == 0 {
        return Err(NO_MEMORY);
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), place as *mut u8, bytes.len());
    core::ptr::write_bytes((place as *mut u8).add(bytes.len()), 0, end);
    Ok(place as nt::Word)
}

pub struct Query {
    /// Format der Datei oder dieses Asts
    format: Guid,
    /// Leer für die Wurzel
    place: String,
    items: Arc<Branch>,
}
kind!(Query, [READER], 7, [container, location, by_name, names]);
pub fn new(format: Guid, items: Arc<Branch>) -> Ref<Query> {
    Ref::new(Query { format, place: String::new(), items })
}
unsafe extern "system" fn container(this: This<Query>, result: *mut Guid) -> u32 {
    put(result, (*this).inner.format)
}
unsafe extern "system" fn location(this: This<Query>, room: u32, buffer: *mut u16, done: *mut u32) -> u32 {
    let place = &(*this).inner.place;
    text_out(if place.is_empty() { "/" } else { place }, room, buffer, done, TOO_SMALL)
}
impl Query {
    /// Der Wert an einem Weg. Vor einem Namen darf in Klammern stehen, der wievielte gemeint ist.
    fn find(&self, path: &str) -> Result<Value, u32> {
        let mut found = None::<Value>;
        for name in path.strip_prefix('/').filter(|rest| !rest.is_empty()).ok_or(BAD_LETTER)?.split('/') {
            let (number, name) = match name.strip_prefix('[') {
                Some(rest) => rest.split_once(']').and_then(|(number, name)| Some((number.parse().ok()?, name))).ok_or(BAD_QUERY)?,
                None => (0usize, name),
            };
            let items = match &found {
                None => &self.items,
                Some(Value::Branch(_, items)) => items,
                Some(_) => return Err(NOT_FOUND),
            };
            let next = items.iter().filter(|(known, _)| known.eq_ignore_ascii_case(name)).nth(number).ok_or_else(|| {
                // Ein Ast, den es geben könnte, fehlt nur. Alles andere ist falsch gefragt.
                let is_known = decode::PARTS.iter().any(|(known, _)| known.eq_ignore_ascii_case(name));
                match (&found, is_known) { (Some(_), _) => INVALID, (None, true) => NOT_FOUND, _ => BAD_QUERY }
            })?.1.clone();
            found = Some(next);
        }
        found.ok_or(BAD_QUERY)
    }
}
unsafe extern "system" fn by_name(this: This<Query>, name: *const u16, result: *mut Variant) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    let own = &(*this).inner;
    let path = text(name);
    answer(own.find(&path).and_then(|value| {
        // Ohne Platz fragt das Programm nur, ob es das gibt.
        if result.is_null() {
            return Ok(());
        }
        let (kind, value) = match value {
            Value::Byte(value) => (17, [value.into(), 0]),
            Value::Short(value) => (18, [value.into(), 0]),
            // Wahr ist hier eins und nicht -1 wie sonst.
            Value::Bool(value) => (11, [value.into(), 0]),
            Value::Text(text) => (30, [copied(&text, 1)?, 0]),
            Value::Bytes(bytes) => (0x1011, [bytes.len() as nt::Word, copied(&bytes, 0)?]),
            Value::Branch(format, items) => {
                let mut branch = core::ptr::null_mut();
                Ref::new(Query { format, place: format!("{}{path}", own.place), items }).give(&mut branch);
                (13, [branch as nt::Word, 0])
            }
        };
        result.write(Variant { kind, spare: [0; 3], value });
        Ok(())
    }))
}
unsafe extern "system" fn names(this: This<Query>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let items = &(*this).inner.items;
    let names = items.iter().enumerate().map(|(at, (name, _))| match items[..at].iter().filter(|(before, _)| before == name).count() {
        0 => format!("/{name}"),
        number => format!("/[{number}]{name}"),
    });
    Ref::new(Names { all: names.collect(), at: Mutex::new(0) }).give(result)
}

struct Names {
    all: Vec<String>,
    at: Mutex<usize>,
}
kind!(Names, [ENUM_STRING], 7, [next, skip, reset, copy]);
unsafe extern "system" fn next(this: This<Names>, count: u32, result: *mut *mut u16, done: *mut u32) -> u32 {
    if result.is_null() || done.is_null() && count != 1 {
        return INVALID;
    }
    let mut at = (*this).inner.at.lock();
    let mut given = 0;
    for name in (*this).inner.all.iter().skip(*at).take(count as usize) {
        let name: Vec<u16> = name.encode_utf16().collect();
        if com::give(&name, result.add(given)) != OK {
            return NO_MEMORY;
        }
        given += 1;
    }
    *at += given;
    if !done.is_null() {
        done.write(given as u32);
    }
    if given == count as usize { OK } else { com::NO }
}
unsafe extern "system" fn skip(this: This<Names>, count: u32) -> u32 {
    let mut at = (*this).inner.at.lock();
    let end = *at + count as usize;
    *at = end.min((*this).inner.all.len());
    if *at == end { OK } else { com::NO }
}
unsafe extern "system" fn reset(this: This<Names>) -> u32 {
    *(*this).inner.at.lock() = 0;
    OK
}
unsafe extern "system" fn copy(this: This<Names>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let at = *(*this).inner.at.lock();
    Ref::new(Names { all: (*this).inner.all.clone(), at: Mutex::new(at) }).give(result)
}
