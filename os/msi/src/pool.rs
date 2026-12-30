// SPDX-License-Identifier: GPL-2.0-or-later
//! Alle Texte einer Datenbank stehen nur einmal in der Datei, Tabellen nennen ihre Nummer. `_StringPool` enthält Länge und Zahl der
//! Verweise, `_StringData` die Zeichen hintereinander.
use crate::pages;
use alloc::{collections::BTreeMap, rc::Rc, vec, vec::Vec};

/// Mit so vielen Texten braucht jeder Verweis drei Bytes.
const LARGE: usize = 0xffff;
const LONG_REFERENCES: u32 = 1 << 31;

#[derive(Clone, Default)]
pub struct Pool {
    pub page: u32,
    /// Die Nummer eines Textes ist seine Stelle. Vorn steht nichts, 0 heißt „leer“.
    all: Vec<Option<Rc<str>>>,
    numbers: BTreeMap<Rc<str>, u32>,
    /// Brauchten Verweise beim Lesen drei Bytes?
    pub is_wide: bool,
}
impl Pool {
    pub fn new(page: u32) -> Pool {
        Pool { page, all: vec![None], ..Pool::default() }
    }
    pub fn read(pool: &[u8], data: &[u8]) -> Pool {
        let mut words = pool.chunks_exact(4).map(|part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
        let head = words.next().unwrap_or(0);
        let mut new = Pool { is_wide: head & LONG_REFERENCES != 0, ..Pool::new(head & !LONG_REFERENCES) };
        let mut at = 0;
        while let Some(word) = words.next() {
            let (mut length, uses) = (word as usize & 0xffff, word >> 16);
            if length == 0 && uses != 0 {
                // Zu lang für 16 Bit: Die ganze Länge steht im nächsten Eintrag.
                let Some(long) = words.next() else { break };
                length = long as usize;
            }
            // Fehlt am Ende etwas, bleibt der Rest leer.
            let bytes = data.get(at..).unwrap_or_default();
            let text = pages::read(new.page, &bytes[..length.min(bytes.len())]);
            at = at.saturating_add(length);
            let number = new.all.len() as u32;
            let text: Option<Rc<str>> = (uses != 0 && !text.is_empty()).then(|| text.into());
            if let Some(text) = &text {
                new.numbers.entry(text.clone()).or_insert(number);
            }
            new.all.push(text);
        }
        new
    }
    pub fn text(&self, number: u32) -> Option<&Rc<str>> {
        self.all.get(number as usize)?.as_ref()
    }
    pub fn find(&self, text: &str) -> Option<u32> {
        self.numbers.get(text).copied()
    }
    /// Nummer eines Textes. Ein leerer hat keine.
    pub fn add(&mut self, text: &str) -> u32 {
        if text.is_empty() {
            return 0;
        }
        if let Some(number) = self.find(text) {
            return number;
        }
        let (number, text): (_, Rc<str>) = (self.all.len() as u32, text.into());
        self.all.push(Some(text.clone()));
        self.numbers.insert(text, number);
        number
    }
    pub fn needs_wide(&self) -> bool {
        self.all.len() > LARGE
    }
    /// Beide Ströme. `uses` zählt die Verweise, was niemand mehr braucht, fehlt danach.
    /// Mit `keep` bleibt es im Speicher, weil etwas darauf zeigt, das nicht in die Datei kommt.
    pub fn write(&mut self, uses: &BTreeMap<u32, u32>, keep: bool) -> (Vec<u8>, Vec<u8>) {
        while !keep && self.all.len() > 1 && !uses.contains_key(&(self.all.len() as u32 - 1)) {
            if let Some(text) = self.all.pop().flatten() {
                self.numbers.remove(&text);
            }
        }
        self.is_wide = self.needs_wide();
        let head = self.page | if self.is_wide { LONG_REFERENCES } else { 0 };
        let (mut pool, mut data) = (Vec::from(head.to_le_bytes()), Vec::new());
        for (number, text) in self.all.iter_mut().enumerate().skip(1) {
            let count = uses.get(&(number as u32)).copied().unwrap_or(0).min(0xffff);
            if count == 0 {
                if let Some(text) = text.take_if(|_| !keep) {
                    self.numbers.remove(&text);
                }
                pool.extend([0; 4]);
                continue;
            }
            let bytes = text.as_ref().map(|text| pages::write(self.page, text)).unwrap_or_default();
            if bytes.len() > 0xffff {
                pool.extend((count << 16).to_le_bytes());
                pool.extend((bytes.len() as u32).to_le_bytes());
            } else {
                pool.extend((count << 16 | bytes.len() as u32).to_le_bytes());
            }
            data.extend(bytes);
        }
        (pool, data)
    }
}
