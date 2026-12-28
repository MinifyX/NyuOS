// SPDX-License-Identifier: GPL-2.0-or-later
//! Lange und kurze Dateinamen in Verzeichnissen.
use super::{u16_at, DELETED, ENTRY, LABEL, LONG_NAME, MAX_NAME};
use alloc::vec::Vec;

pub fn valid_name(name: &[u16]) -> bool {
    !name.is_empty() && name.len() <= MAX_NAME && name != [b'.' as u16]
        && name != [b'.' as u16; 2]
        // " * / : < > ? \ |
        && name.iter().all(|&c| !matches!(c, 0..0x20 | 0x7f..0xa0 | 0x22 | 0x2a | 0x2f | 0x3a | 0x3c | 0x3e | 0x3f | 0x5c | 0x7c))
}

pub use nt::upper;

/// Sammelt die Teile eines langen Namens. Sie stehen rückwärts vor dem eigentlichen
/// Eintrag.
pub struct Name {
    long: [u16; 20 * 13],
    long_length: usize,
    /// Nummer des Teils, der zuletzt kam. 1 = vollständig, 0 = keiner.
    part: u8,
    checksum: u8,
    /// Einträge, aus denen der lange Name besteht
    parts: u8,
    short: [u16; 12],
    short_length: usize,
}
impl Name {
    pub fn new() -> Self {
        Name { long: [0; 260], long_length: 0, part: 0, checksum: 0, parts: 0, short: [0; 12],
            short_length: 0 }
    }

    /// `true`, wenn der Eintrag eine Datei oder ein Verzeichnis ist.
    pub fn add(&mut self, raw: &[u8]) -> bool {
        let attributes = raw[11];
        if raw[0] == DELETED {
            self.part = 0;
            return false;
        }
        if attributes & 0x3f == LONG_NAME {
            self.add_part(raw);
            return false;
        }
        let sum = checksum(raw);
        let complete = core::mem::take(&mut self.part) == 1 && sum == self.checksum;
        if !complete || !valid_name(&self.long[..self.long_length]) {
            self.long_length = 0;
            self.parts = 0;
        }
        self.set_short(raw);
        attributes & LABEL == 0 && raw[0] != b'.' && !self.text().is_empty()
    }

    fn add_part(&mut self, raw: &[u8]) {
        let (part, first) = (raw[0] & 0x3f, raw[0] & 0x40 != 0);
        let follows = !first && self.part == part + 1 && self.checksum == raw[13];
        if !(1..=20).contains(&part) || !(first || follows) {
            self.part = 0;
            return;
        }
        (self.part, self.checksum) = (part, raw[13]);
        let start = (usize::from(part) - 1) * 13;
        if first {
            self.parts = part;
            self.long_length = start + 13;
        }
        let places = (1..11).step_by(2).chain((14..26).step_by(2)).chain([28, 30]);
        for (i, at) in places.enumerate() {
            let c = u16_at(raw, at);
            if c == 0 {
                self.long_length = self.long_length.min(start + i);
                break;
            }
            self.long[start + i] = c;
        }
    }

    /// Der alte Name im Format 8.3. Zeichen außerhalb von ASCII hängen von der Sprache
    /// des Schreibers ab und werden zu `?`, darüber ist die Datei nicht zu öffnen.
    fn set_short(&mut self, raw: &[u8]) {
        self.short_length = 0;
        for (part, small) in [(&raw[..8], 0x08), (&raw[8..11], 0x10)] {
            let length = part.iter().rposition(|&b| b != b' ').map_or(0, |i| i + 1);
            if small == 0x10 && length > 0 {
                self.short[self.short_length] = b'.'.into();
                self.short_length += 1;
            }
            for &b in &part[..length] {
                let c = match b {
                    0x21..0x7f if raw[12] & small != 0 => b.to_ascii_lowercase(),
                    0x21..0x7f => b,
                    _ => b'?',
                };
                self.short[self.short_length] = c.into();
                self.short_length += 1;
            }
        }
    }

    /// So viele Einträge direkt vor dem eigentlichen gehören dazu.
    pub fn parts(&self) -> u32 {
        self.parts.into()
    }

    /// Der lange Name, falls vorhanden.
    pub fn text(&self) -> &[u16] {
        match self.long_length {
            0 => &self.short[..self.short_length],
            length => &self.long[..length],
        }
    }

    pub fn matches(&self, wanted: &[u16]) -> bool {
        [self.text(), &self.short[..self.short_length]].iter().any(|name| {
            name.len() == wanted.len()
                && name.iter().zip(wanted).all(|(&a, &b)| a == b || upper(a) == upper(b))
        })
    }
}


fn checksum(short: &[u8]) -> u8 {
    short[..11].iter().fold(0u8, |sum, &b| sum.rotate_right(1).wrapping_add(b))
}

/// Mögliche alte Namen im Format 8.3 für einen neuen Eintrag, etwa `LANGER~1.TXT`. Reichen die
/// ersten neun nicht, kommt eine Prüfzahl des ganzen Namens dazu.
pub fn short_names(name: &[u16], round: u32) -> [[u8; 11]; 32] {
    let clean = |part: &[u16], limit: usize| -> Vec<u8> {
        part.iter().filter(|&&c| c != u16::from(b'.') && c != u16::from(b' ')).take(limit).map(|&c| {
            match u8::try_from(c) {
                Ok(b) if b.is_ascii_alphanumeric() => b.to_ascii_uppercase(),
                _ => b'_',
            }
        }).collect()
    };
    let dot = name.iter().rposition(|&c| c == u16::from(b'.')).filter(|&at| at > 0);
    let stem = clean(&name[..dot.unwrap_or(name.len())], 6);
    let extension = dot.map_or(Vec::new(), |at| clean(&name[at + 1..], 3));
    let hash = name.iter().fold(0x811c_9dc5u32, |hash, &c| (hash ^ u32::from(c)).wrapping_mul(0x0100_0193));
    core::array::from_fn(|i| {
        let mut short = [b' '; 11];
        let mut put = |from: usize, bytes: &[u8]| short[from..from + bytes.len()].copy_from_slice(bytes);
        put(8, &extension);
        if i < 9 && round == 0 {
            put(0, &stem);
            put(stem.len(), &[b'~', b'1' + i as u8]);
        } else {
            let number = hash.wrapping_add((32 * round + i as u32).wrapping_mul(0x9e37_79b1));
            let digits: [u8; 5] = core::array::from_fn(|d| b"0123456789ABCDEF"[(number >> (4 * d) & 15) as usize]);
            put(0, &[*stem.first().unwrap_or(&b'_')]);
            put(1, &digits);
            put(6, b"~1");
        }
        short
    })
}

/// Einträge für einen Namen: erst die Teile des langen Namens, zuletzt der eigentliche.
pub fn entries(name: &[u16], short: &[u8; 11], rest: &[u8; ENTRY]) -> Vec<[u8; ENTRY]> {
    let count = name.len().div_ceil(13);
    let sum = checksum(short);
    let mut result = Vec::with_capacity(count + 1);
    for part in (1..=count).rev() {
        let mut raw = [0u8; ENTRY];
        raw[0] = part as u8 | if part == count { 0x40 } else { 0 };
        (raw[11], raw[13]) = (LONG_NAME, sum);
        let places = (1..11).step_by(2).chain((14..26).step_by(2)).chain([28, 30]);
        for (i, at) in places.enumerate() {
            let index = 13 * (part - 1) + i;
            let c = match name.get(index) {
                Some(&c) => c,
                None if index == name.len() => 0,
                None => 0xffff,
            };
            raw[at..at + 2].copy_from_slice(&c.to_le_bytes());
        }
        result.push(raw);
    }
    let mut own = *rest;
    own[..11].copy_from_slice(short);
    own[12] = 0; // Groß- und Kleinschreibung des alten Namens
    result.push(own);
    result
}
