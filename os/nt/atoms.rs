// SPDX-License-Identifier: GPL-2.0-or-later
//! Atome: kurze Texte, für die es eine Nummer gibt. Gleicher Text, gleiche Nummer, groß und klein zählt nicht.
//! Der Kernel führt damit die gemeinsamen, die `kernel32` die eigenen jedes Programms. An echtem Windows gemessen.
use alloc::vec::Vec;
use nt::Status;

/// Ab hier haben die Texte ihre Nummern. Darunter steht jede Zahl für sich selbst.
const FIRST: u16 = 0xc000;
/// Zeichen je Text
pub const LONGEST: usize = 255;

struct Entry {
    name: Vec<u16>,
    uses: u16,
}
pub struct Table {
    entries: Vec<Option<Entry>>,
    limit: usize,
    upper: fn(u16) -> u16,
}
/// `#12` ist die Zahl 12. Was danach nicht nur aus Ziffern besteht, ist gewöhnlicher Text.
fn number(name: &[u16]) -> Option<Result<u16, Status>> {
    let digits = name.strip_prefix(&[b'#'.into()])?;
    if digits.is_empty() {
        return None;
    }
    let mut value = 0u32;
    for &digit in digits {
        value = value.saturating_mul(10).saturating_add(char::from_u32(digit.into())?.to_digit(10)?);
    }
    Some(if value == 0 || value >= FIRST.into() { Err(Status::INVALID_PARAMETER) } else { Ok(value as u16) })
}
impl Table {
    pub const fn new(limit: usize, upper: fn(u16) -> u16) -> Self {
        Table { entries: Vec::new(), limit, upper }
    }
    #[allow(dead_code)] // nur der Kernel räumt leere weg
    pub fn is_empty(&self) -> bool {
        self.entries.iter().all(Option::is_none)
    }
    fn place(&self, name: &[u16]) -> Option<usize> {
        let same = |entry: &Entry| entry.name.len() == name.len() && entry.name.iter().zip(name).all(|(&a, &b)| (self.upper)(a) == (self.upper)(b));
        self.entries.iter().position(|entry| entry.as_ref().is_some_and(same))
    }
    fn check(name: &[u16]) -> Result<Option<u16>, Status> {
        if name.is_empty() {
            return Err(Status::OBJECT_NAME_INVALID);
        }
        if name.len() > LONGEST {
            return Err(Status::INVALID_PARAMETER);
        }
        number(name).transpose()
    }
    pub fn add(&mut self, name: &[u16]) -> Result<u16, Status> {
        if let Some(number) = Self::check(name)? {
            return Ok(number);
        }
        if let Some(at) = self.place(name) {
            if let Some(entry) = &mut self.entries[at] {
                // Einmal ganz oben, bleibt es wie bei Windows für immer.
                entry.uses = entry.uses.saturating_add(1);
            }
            return Ok(FIRST + at as u16);
        }
        let mut own = Vec::new();
        own.try_reserve_exact(name.len()).map_err(|_| Status::NO_MEMORY)?;
        own.extend_from_slice(name);
        let entry = Some(Entry { name: own, uses: 1 });
        if let Some(at) = self.entries.iter().position(Option::is_none) {
            self.entries[at] = entry;
            return Ok(FIRST + at as u16);
        }
        if self.entries.len() >= self.limit.min(0x3fff) {
            return Err(Status::NO_MEMORY);
        }
        self.entries.try_reserve(1).map_err(|_| Status::NO_MEMORY)?;
        self.entries.push(entry);
        Ok(FIRST + self.entries.len() as u16 - 1)
    }
    pub fn find(&self, name: &[u16]) -> Result<u16, Status> {
        if let Some(number) = Self::check(name)? {
            return Ok(number);
        }
        self.place(name).map(|at| FIRST + at as u16).ok_or(Status::OBJECT_NAME_NOT_FOUND)
    }
    pub fn remove(&mut self, atom: u16) -> Result<(), Status> {
        if atom < FIRST {
            return Ok(());
        }
        let place = self.entries.get_mut(usize::from(atom - FIRST)).ok_or(Status::INVALID_HANDLE)?;
        let entry = place.as_mut().ok_or(Status::INVALID_HANDLE)?;
        if entry.uses < u16::MAX {
            entry.uses -= 1;
        }
        if entry.uses == 0 {
            *place = None;
        }
        Ok(())
    }
    /// Wie oft, ob es bleibt, und der Text
    pub fn get(&self, atom: u16) -> Result<(u16, bool, Vec<u16>), Status> {
        if atom == 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        if atom < FIRST {
            let (mut digits, mut rest) = (Vec::new(), atom);
            while rest > 0 {
                digits.push(b'0' as u16 + rest % 10);
                rest /= 10;
            }
            digits.push(b'#'.into());
            digits.reverse();
            return Ok((1, true, digits));
        }
        let entry = self.entries.get(usize::from(atom - FIRST)).and_then(Option::as_ref).ok_or(Status::INVALID_HANDLE)?;
        Ok((entry.uses, entry.uses == u16::MAX, entry.name.clone()))
    }
}
