// SPDX-License-Identifier: GPL-2.0-or-later
//! Ordner und Ströme im Speicher
use crate::{Fault, Result};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use core::cmp::Ordering;

/// Tiefer liegen Ordner nicht ineinander, sonst reicht der Stapel eines Programms nicht.
pub const DEEPEST: usize = 256;

/// Großschreibung wie in Verbunddateien unter Windows. Dort gilt eine ältere Tabelle als sonst, neuere Buchstaben kennt sie nicht. Es muss genau
/// stimmen, denn Windows sucht einen Namen nur an seinem Platz in der Reihenfolge.
fn upper(unit: u16) -> u16 {
    match unit {
        0x3c2 => 0x3a3,
        0x19b | 0x23f | 0x240 | 0x250..=0x252 | 0x25c | 0x261 | 0x264..=0x266 | 0x26a | 0x26c | 0x271 | 0x277 | 0x27c | 0x282 | 0x287 | 0x29d | 0x29e | 0x371 | 0x373
        | 0x377 | 0x3d7 | 0x3f3 | 0x514..=0x52f | 0x13f8..=0x13fd | 0x1c8a | 0x1d79 | 0x1d8e | 0x1efa..=0x1eff | 0x2c5f | 0x2c73 | 0x2ceb..=0x2cf3 | 0x2d27 | 0x2d2d
        | 0xa640..=0xabff => unit,
        _ => nt::upper(unit),
    }
}

/// Name eines Eintrags. Verglichen wird erst die Länge, dann in Großschreibung.
#[derive(Clone, Debug)]
pub struct Name(Arc<[u16]>);
impl Name {
    pub const LONGEST: usize = 31;
    /// Leer darf er sein.
    pub fn new(text: &[u16]) -> Result<Name> {
        let bad = |unit: &u16| [b'/', b'\\', b':', b'!'].map(u16::from).contains(unit);
        if text.len() > Self::LONGEST || text.iter().any(bad) { Err(Fault::NAME) } else { Ok(Name(text.into())) }
    }
    /// Aus einer Datei: Dort kann auch stehen, was hier niemand anlegen darf.
    pub fn found(text: &[u16]) -> Name {
        Name(text[..text.len().min(Self::LONGEST)].into())
    }
    pub fn text(&self) -> &[u16] {
        &self.0
    }
}
impl Ord for Name {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.len().cmp(&other.0.len()).then_with(|| self.0.iter().map(|&unit| upper(unit)).cmp(other.0.iter().map(|&unit| upper(unit))))
    }
}
impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}
impl Eq for Name {}

/// Ein Stück Inhalt, so groß wie ein Sektor
#[derive(Clone, Debug)]
pub enum Page {
    /// Noch nie beschrieben, liest sich als Nullen
    Zero,
    /// Steht unverändert in der Datei
    Base(u32),
    /// Nur im Speicher. Kann kürzer sein als ein Sektor, der Rest ist null.
    Own(Arc<[u8]>),
}
#[derive(Clone, Default, Debug)]
pub struct Stream {
    pub size: u64,
    /// Fehlen hinten welche, sind sie leer.
    pub pages: Vec<Page>,
    /// Die Datei behauptet mehr, als sie hat. So viele Bytes gibt es wirklich.
    pub broken: Option<u64>,
    /// Seine Sektoren stehen mehrfach in der Datei, bei ihm selbst oder bei anderen. Beim nächsten „Fertig“ bekommt er eigene.
    pub tangled: bool,
}
#[derive(Clone, Default, Debug)]
pub struct Folder {
    pub class: [u8; 16],
    pub bits: u32,
    pub created: u64,
    pub changed: u64,
    pub all: BTreeMap<Name, Item>,
}
#[derive(Clone, Debug)]
pub enum Item {
    Folder(Arc<Folder>),
    Stream(Arc<Stream>),
    /// Steht so in einer beschädigten Datei, und niemand weiß, was es ist.
    Unknown,
}

/// Was `Base` meint
pub trait Pages {
    fn shift(&self) -> u32;
    /// Liest zusammenhängende Sektoren ab dem Byte `skip` des ersten.
    fn read(&self, sector: u32, skip: usize, target: &mut [u8]) -> Result<()>;
}

impl Stream {
    pub fn read(&self, base: &dyn Pages, at: u64, target: &mut [u8]) -> Result<usize> {
        let size = 1usize << base.shift();
        let length = self.size.saturating_sub(at).min(target.len() as u64) as usize;
        if self.broken.is_some_and(|real| length > 0 && at + length as u64 > real) {
            return Err(Fault::CORRUPT);
        }
        let target = &mut target[..length];
        let mut done = 0;
        while done < length {
            let place = at + done as u64;
            let (number, skip) = (usize::try_from(place >> base.shift()).unwrap_or(usize::MAX), place as usize & (size - 1));
            let mut part = (size - skip).min(length - done);
            match self.pages.get(number) {
                None | Some(Page::Zero) => target[done..done + part].fill(0),
                Some(Page::Own(data)) => {
                    let data = data.get(skip..).unwrap_or(&[]);
                    let count = data.len().min(part);
                    target[done..done + count].copy_from_slice(&data[..count]);
                    target[done + count..done + part].fill(0);
                }
                Some(&Page::Base(sector)) => {
                    // Was hintereinander steht, kommt in einem Zug.
                    let mut next = 1;
                    while part < length - done && matches!(self.pages.get(number + next), Some(&Page::Base(other)) if u64::from(other) == u64::from(sector) + next as u64) {
                        part = (part + size).min(length - done);
                        next += 1;
                    }
                    base.read(sector, skip, &mut target[done..done + part])?;
                }
            }
            done += part;
        }
        Ok(length)
    }
    /// Schreibt alles oder nichts.
    pub fn write(&mut self, base: &dyn Pages, at: u64, data: &[u8]) -> Result<()> {
        if data.is_empty() {
            return Ok(());
        }
        if self.broken.is_some() {
            return Err(Fault::CORRUPT);
        }
        let size = 1usize << base.shift();
        let end = at.checked_add(data.len() as u64).ok_or(Fault::FULL)?;
        self.room(base, end)?;
        // Nur vorn und hinten muss gelesen werden, was schon da ist. Erst danach wird etwas geändert.
        let (first, last) = ((at >> base.shift()) as usize, ((end - 1) >> base.shift()) as usize);
        let old = |stream: &Stream, number: usize| -> Result<Vec<u8>> {
            let mut page = alloc::vec![0; size];
            match stream.pages.get(number) {
                Some(&Page::Base(sector)) => base.read(sector, 0, &mut page)?,
                Some(Page::Own(data)) => page[..data.len()].copy_from_slice(data),
                _ => {}
            }
            Ok(page)
        };
        let whole = |number: usize| at <= (number as u64) << base.shift() && (number as u64 + 1) << base.shift() <= end;
        let own = |stream: &Stream, number: usize| matches!(&stream.pages[number], Page::Own(data) if data.len() == size);
        for number in [first, last] {
            if !whole(number) && !own(self, number) {
                self.pages[number] = Page::Own(old(self, number)?.into());
            }
        }
        for number in first..=last {
            let start = (number as u64) << base.shift();
            let (from, to) = (at.max(start), end.min(start + size as u64));
            let part = &data[(from - at) as usize..(to - at) as usize];
            if whole(number) {
                self.pages[number] = Page::Own(part.into());
            } else if let Page::Own(page) = &mut self.pages[number] {
                Arc::make_mut(page)[(from - start) as usize..(to - start) as usize].copy_from_slice(part);
            }
        }
        self.size = self.size.max(end);
        Ok(())
    }
    /// Platz in der Liste für so viele Bytes
    fn room(&mut self, base: &dyn Pages, size: u64) -> Result<()> {
        let count = usize::try_from(size.div_ceil(1 << base.shift())).map_err(|_| Fault::FULL)?;
        if count > self.pages.len() {
            self.pages.try_reserve(count - self.pages.len()).map_err(|_| Fault::FULL)?;
            self.pages.resize(count, Page::Zero);
        }
        Ok(())
    }
    pub fn resize(&mut self, base: &dyn Pages, size: u64) -> Result<()> {
        if self.broken.is_some_and(|real| size > real) {
            return Err(Fault::CORRUPT);
        }
        if size < self.size {
            // Was hinter dem neuen Ende steht, darf beim Verlängern nicht wieder auftauchen.
            let count = size.div_ceil(1 << base.shift()) as usize;
            let rest = size as usize & ((1 << base.shift()) - 1);
            if rest != 0 && count <= self.pages.len() {
                let mut page = alloc::vec![0; rest];
                self.read(base, size - rest as u64, &mut page)?;
                self.pages[count - 1] = Page::Own(page.into());
            }
            self.pages.truncate(count);
        }
        self.size = size;
        self.broken = None;
        Ok(())
    }
}
