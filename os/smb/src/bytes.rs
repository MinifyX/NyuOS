// SPDX-License-Identifier: GPL-2.0-or-later
//! Lesen, ohne je über das Ende hinaus zu greifen, und Schreiben an feste Stellen
use crate::Error;
use alloc::vec::Vec;

/// Was der Server schickt. Alle Stellen und Längen darin sind erst einmal nur Behauptungen.
#[derive(Clone, Copy)]
pub struct View<'a>(pub &'a [u8]);
impl<'a> View<'a> {
    pub fn part(self, at: usize, length: usize) -> Result<&'a [u8], Error> {
        at.checked_add(length).and_then(|end| self.0.get(at..end)).ok_or(Error::Protocol)
    }
    fn array<const N: usize>(self, at: usize) -> Result<[u8; N], Error> {
        self.part(at, N)?.try_into().map_err(|_| Error::Protocol)
    }
    pub fn u8(self, at: usize) -> Result<u8, Error> {
        self.array(at).map(|[byte]| byte)
    }
    pub fn u16(self, at: usize) -> Result<u16, Error> {
        self.array(at).map(u16::from_le_bytes)
    }
    pub fn u32(self, at: usize) -> Result<u32, Error> {
        self.array(at).map(u32::from_le_bytes)
    }
    pub fn u64(self, at: usize) -> Result<u64, Error> {
        self.array(at).map(u64::from_le_bytes)
    }
    pub fn id(self, at: usize) -> Result<[u8; 16], Error> {
        self.array(at)
    }
    pub fn text(self, at: usize, length: usize) -> Result<Vec<u16>, Error> {
        Ok(self.part(at, length)?.chunks_exact(2).map(|two| u16::from_le_bytes([two[0], two[1]])).collect())
    }
}
/// Die Stelle gibt es, darauf achtet, wer schreibt.
pub fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
    bytes[at..at + value.len()].copy_from_slice(value);
}
pub fn utf16(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
pub fn units(text: &[u16]) -> Vec<u8> {
    text.iter().flat_map(|unit| unit.to_le_bytes()).collect()
}
