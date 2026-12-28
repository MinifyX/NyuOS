// SPDX-License-Identifier: GPL-2.0-or-later
//! Typbibliotheken (`.tlb`, auch als Teil einer `.dll` oder `.exe`) lesen. Darin steht, welche Methoden eine COM-Schnittstelle hat und welche
//! Werte sie nimmt. Nur daran erkennt ein Stellvertreter, was er in ein anderes Programm tragen muss.
//!
//! Der Aufbau ist nicht amtlich beschrieben, er steht in den Quellen von Wine (`typelib.h`). Eine Bibliothek kann aus einer fremden Datei
//! kommen, deshalb wird jede Stelle vor dem Lesen geprüft, und kein Fehler darin hält das Programm an.
#![no_std]
extern crate alloc;

#[cfg(test)]
mod test;

use alloc::{string::String, vec::Vec};

/// Kennung, so wie sie im Speicher liegt
pub type Guid = [u8; 16];
pub const UNKNOWN: Guid = [0, 0, 0, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];
pub const DISPATCH: Guid = [0, 4, 2, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46];

/// Arten von Typen (TYPEKIND)
pub const ENUM: u32 = 0;
pub const RECORD: u32 = 1;
pub const INTERFACE: u32 = 3;
pub const DISPINTERFACE: u32 = 4;
pub const ALIAS: u32 = 6;

/// Arten von Werten (VARENUM), soweit sie hier eine Rolle spielen
pub const VT_DISPATCH: u16 = 9;
pub const VT_UNKNOWN: u16 = 13;
pub const VT_PTR: u16 = 26;
pub const VT_SAFEARRAY: u16 = 27;
pub const VT_CARRAY: u16 = 28;
pub const VT_USERDEFINED: u16 = 29;

pub const IN: u16 = 1;
pub const OUT: u16 = 2;
pub const RETVAL: u16 = 8;

/// So tief darf ein Typ geschachtelt sein und so lang eine Reihe von Schnittstellen.
const DEEPEST: usize = 16;

/// Art eines Werts
#[derive(Clone, Debug, PartialEq)]
pub enum Type {
    /// VARENUM, etwa 3 für eine Ganzzahl und 8 für einen Text
    Plain(u16),
    Pointer(Box),
    Array(Box),
    /// Feste Anzahl von Werten hintereinander
    Fixed(Box, u32),
    /// Zeiger darauf stehen als `Pointer` davor.
    Interface(Guid),
    Enum,
    /// Zusammengesetztes, das hier niemand weiterreichen kann
    Record,
}
type Box = alloc::boxed::Box<Type>;

#[derive(Clone, Debug, PartialEq)]
pub struct Value {
    pub kind: Type,
    /// `IN`, `OUT`, `RETVAL`, und was sonst in PARAMFLAG steht
    pub flags: u16,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Method {
    pub name: String,
    /// Platz in der Tabelle der Schnittstelle, ab 0
    pub place: usize,
    /// Nummer für `IDispatch`
    pub number: i32,
    /// 1 Aufruf, 2 lesen, 4 setzen, 8 als Verweis setzen
    pub how: u8,
    pub result: Type,
    pub values: Vec<Value>,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Interface {
    /// Von welcher sie erbt. `None` bei `IUnknown` selbst.
    pub base: Option<Guid>,
    pub methods: Vec<Method>,
}

#[derive(Clone, Copy)]
struct Part {
    at: usize,
    length: usize,
}
pub struct Library<'a> {
    data: &'a [u8],
    types: Vec<usize>,
    parts: [Part; 15],
    /// Für 64 Bit gemacht
    wide: bool,
}
const TYPES: usize = 0;
const IMPORTS: usize = 1;
const GUIDS: usize = 5;
const NAMES: usize = 7;
const DESCRIPTIONS: usize = 9;
const ARRAYS: usize = 10;
/// Länge eines Eintrags in der Liste der Typen
const TYPE: usize = 0x64;

impl<'a> Library<'a> {
    pub fn read(data: &'a [u8]) -> Option<Self> {
        let mut library = Library { data, types: Vec::new(), parts: [Part { at: 0, length: 0 }; 15], wide: false };
        if data.get(..4)? != b"MSFT" {
            return None;
        }
        let flags = library.number(0x14)?;
        library.wide = flags & 15 == 3;
        let count = library.number(0x20)? as usize;
        // Mit eigener Datei für Hilfetexte ist der Kopf eine Zahl länger.
        let list = 0x54 + if flags & 0x100 != 0 { 4 } else { 0 };
        let parts = list + count.checked_mul(4)?;
        for i in 0..library.parts.len() {
            let at = parts + 16 * i;
            let part = Part { at: library.number(at)? as i32 as isize as usize, length: library.number(at + 4)? as usize };
            // Ein Teil, den es nicht gibt, hat die Stelle -1.
            let good = part.at.checked_add(part.length).is_some_and(|end| end <= data.len());
            library.parts[i] = if good { part } else { Part { at: 0, length: 0 } };
        }
        if count > library.parts[TYPES].length / TYPE {
            return None;
        }
        library.types = (0..count).map(|i| library.parts[TYPES].at + i * TYPE).collect();
        Some(library)
    }
    fn number(&self, at: usize) -> Option<u32> {
        Some(u32::from_le_bytes(*self.data.get(at..)?.first_chunk()?))
    }
    fn short(&self, at: usize) -> Option<u16> {
        Some(u16::from_le_bytes(*self.data.get(at..)?.first_chunk()?))
    }
    /// Stelle in einem der Teile, wenn dort noch `length` Bytes sind
    fn inside(&self, part: usize, offset: usize, length: usize) -> Option<usize> {
        let part = self.parts[part];
        (offset.checked_add(length)? <= part.length).then_some(part.at + offset)
    }
    fn guid(&self, offset: u32) -> Option<Guid> {
        self.data[self.inside(GUIDS, offset as usize, 16)?..].first_chunk().copied()
    }
    fn name(&self, offset: u32) -> Option<String> {
        let at = self.inside(NAMES, offset as usize, 12)?;
        let length = self.short(at + 8)? as usize & 0xff;
        let at = self.inside(NAMES, offset as usize + 12, length)?;
        Some(self.data[at..at + length].iter().map(|&c| char::from(c)).collect())
    }

    /// Kennungen aller Typen, die eine haben, mit ihrer Art
    pub fn all(&self) -> impl Iterator<Item = (Guid, u32)> + '_ {
        self.types.iter().filter_map(|&at| Some((self.guid(self.number(at + 0x2c)?)?, self.number(at)? & 15)))
    }
    fn find(&self, wanted: &Guid) -> Option<usize> {
        self.types.iter().copied().find(|&at| self.number(at + 0x2c).and_then(|offset| self.guid(offset)).is_some_and(|guid| guid == *wanted)
            && self.number(at).is_some_and(|kind| matches!(kind & 15, INTERFACE | DISPINTERFACE)))
    }

    /// Typ hinter einem Verweis: Kennung und Art. In einer anderen Bibliothek ist mehr nicht zu erfahren.
    fn reference(&self, href: u32) -> Option<(Guid, u32, Option<usize>)> {
        if href & 3 == 0 {
            let at = *self.types.get(href as usize / TYPE).filter(|_| href as usize % TYPE == 0)?;
            let guid = self.number(at + 0x2c).and_then(|offset| self.guid(offset)).unwrap_or_default();
            return Some((guid, self.number(at)? & 15, Some(at)));
        }
        let at = self.inside(IMPORTS, href as usize & !3, 12)?;
        let flags = self.number(at)?;
        // Ohne Kennung steht da nur eine Nummer in der anderen Bibliothek.
        let guid = if flags & 0x1_0000 != 0 { self.guid(self.number(at + 8)?)? } else { Guid::default() };
        Some((guid, flags >> 24 & 15, None))
    }
    /// Ein Typ steht direkt da (oberstes Bit gesetzt) oder in der Liste der Beschreibungen.
    fn kind(&self, value: u32, depth: usize) -> Option<Type> {
        if depth > DEEPEST {
            return None;
        }
        if value >> 31 == 1 {
            return Some(Type::Plain(value as u16 & 0xfff));
        }
        let at = self.inside(DESCRIPTIONS, value as usize, 8)?;
        let next = self.number(at + 4)?;
        let inner = |next| self.kind(next, depth + 1).map(Box::new);
        Some(match self.short(at)? & 0xfff {
            VT_PTR => Type::Pointer(inner(next)?),
            VT_SAFEARRAY => Type::Array(inner(next)?),
            VT_CARRAY => {
                let at = self.inside(ARRAYS, next as usize, 8)?;
                let dimensions = self.short(at + 4)? as usize;
                let first = self.inside(ARRAYS, next as usize + 8, dimensions * 8)?;
                let count = (0..dimensions).try_fold(1u32, |all, i| all.checked_mul(self.number(first + 8 * i)?))?;
                Type::Fixed(inner(self.number(at)?)?, count)
            }
            VT_USERDEFINED => match self.reference(next)? {
                (guid, INTERFACE | DISPINTERFACE, _) => Type::Interface(guid),
                (_, ENUM, _) => Type::Enum,
                (_, ALIAS, Some(at)) => self.kind(self.number(at + 0x54)?, depth + 1)?,
                _ => Type::Record,
            },
            plain => Type::Plain(plain),
        })
    }

    pub fn interface(&self, wanted: &Guid) -> Option<Interface> {
        let at = self.find(wanted)?;
        let kind = self.number(at)? & 15;
        let base = match self.number(at + 0x54)? {
            // Eine doppelte Schnittstelle nennt nur etwas anderes als `IDispatch`. Ohne Angabe bleibt sonst nur `IUnknown` selbst.
            u32::MAX => (kind == DISPINTERFACE).then_some(DISPATCH),
            href => Some(self.reference(href)?.0),
        };
        let count = self.number(at + 0x18)? & 0xffff;
        let mut methods = Vec::new();
        if count > 0 {
            let list = self.number(at + 4)? as usize;
            let records = self.number(list)? as usize;
            let variables = self.number(at + 0x18)? >> 16;
            // Hinter den Methoden und Feldern stehen erst ihre Nummern, dann ihre Namen.
            let numbers = list.checked_add(4)?.checked_add(records)?;
            let names = numbers + 4 * (count + variables) as usize;
            let mut record = list + 4;
            for i in 0..count as usize {
                let length = self.short(record)? as usize;
                let method = self.method(record, length, self.number(numbers + 4 * i)?, self.number(names + 4 * i)?)?;
                methods.push(method);
                record += length;
            }
        }
        Some(Interface { base, methods })
    }
    fn method(&self, at: usize, length: usize, number: u32, name: u32) -> Option<Method> {
        let values = self.short(at + 20)? as usize;
        let list = (at + length).checked_sub(12 * values).filter(|&list| list >= at + 24)?;
        let place = self.short(at + 12)? as usize & !1;
        let read = |i: usize| {
            let at = list + 12 * i;
            Some(Value { kind: self.kind(self.number(at)?, 0)?, flags: self.number(at + 8)? as u16 })
        };

        let name = if name == u32::MAX { String::new() } else { self.name(name)? };
        Some(Method { name, place: place / if self.wide { 8 } else { 4 }, number: number as i32, how: (self.number(at + 16)? >> 3 & 15) as u8,
            result: self.kind(self.number(at + 4)?, 0)?, values: (0..values).map(read).collect::<Option<_>>()? })
    }
}

/// Sucht eine Typbibliothek in einem Programm oder einer Bibliothek (Ressource `TYPELIB`). In der Registry steht dann ihre Nummer hinter dem Pfad.
pub fn in_program(data: &[u8], wanted: u32) -> Option<&[u8]> {
    const RESOURCES: usize = 2;
    let short = |at: usize| Some(usize::from(u16::from_le_bytes(*data.get(at..)?.first_chunk()?)));
    let long = |at: usize| Some(u32::from_le_bytes(*data.get(at..)?.first_chunk()?) as usize);
    let head = long(0x3c)?;
    if data.get(..2)? != b"MZ" || data.get(head..head.checked_add(4)?)? != b"PE\0\0" {
        return None;
    }
    let (sections, optional) = (short(head + 6)?, short(head + 20)?);
    let directories = head + 24 + if short(head + 24)? == 0x20b { 112 } else { 96 };
    // Aus einer Adresse im Speicher wird eine Stelle in der Datei.
    let place = |address: usize| (0..sections).find_map(|i| {
        let at = head + 24 + optional + 40 * i;
        let (start, length, from) = (long(at + 12)?, long(at + 16)?, long(at + 20)?);
        let inside = address.checked_sub(start).filter(|&inside| inside < length)?;
        Some(from + inside)
    });
    let base = place(long(directories + 8 * RESOURCES)?)?;
    let entries = |table: usize| {
        let count = short(base + table + 12)? + short(base + table + 14)?;
        Some((0..count).map(move |i| base + table + 16 + 8 * i))
    };
    const BELOW: usize = 1 << 31;
    let is_typelib = |name: usize| name & BELOW != 0 && {
        let at = base + (name & !BELOW);
        short(at) == Some(7) && b"TYPELIB".iter().enumerate().all(|(i, &c)| short(at + 2 + 2 * i) == Some(c.into()))
    };
    let kind = entries(0)?.find(|&at| long(at).is_some_and(is_typelib))?;
    let one = entries(long(kind + 4)? & !BELOW)?.find(|&at| long(at) == Some(wanted as usize))?;
    let language = entries(long(one + 4)? & !BELOW)?.next()?;
    let entry = base + long(language + 4)?;
    let from = place(long(entry)?)?;
    data.get(from..from.checked_add(long(entry + 4)?)?)
}
