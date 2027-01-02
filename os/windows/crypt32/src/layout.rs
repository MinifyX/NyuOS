// SPDX-License-Identifier: GPL-2.0-or-later
//! Antworten, die aus einem Kopf mit Zeigern und den Daten dahinter bestehen, alles in einem Stück Speicher
use crate::{fail, INVALID, MORE_DATA};
use alloc::{string::String, vec::Vec};
use nt::Word;

/// So breit ist ein Zeiger. Die Köpfe hier bestehen aus lauter Feldern dieser Breite, auch eine Zahl davor belegt ein ganzes.
pub const W: usize = size_of::<Word>();

/// Sammelt die Bytes. Alle Zeiger darin gelten für den Ort `base`.
pub struct Out {
    base: u64,
    bytes: Vec<u8>,
}
impl Out {
    /// Platz für `count` Bytes, auf Vielfachen von acht. Liefert die Stelle.
    pub fn space(&mut self, count: usize) -> usize {
        let at = self.bytes.len().next_multiple_of(8);
        self.bytes.resize(at + count, 0);
        at
    }
    pub fn raw(&mut self, bytes: &[u8]) -> u64 {
        let at = self.space(bytes.len());
        self.bytes[at..].copy_from_slice(bytes);
        self.base + at as u64
    }
    pub fn place(&self, at: usize) -> u64 {
        self.base + at as u64
    }
    pub fn number(&mut self, at: usize, value: u32) {
        self.bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
    }
    pub fn pointer(&mut self, at: usize, value: u64) {
        self.bytes[at..at + W].copy_from_slice(&(value as Word).to_le_bytes());
    }
    pub fn time(&mut self, at: usize, seconds: u64) {
        self.bytes[at..at + 8].copy_from_slice(&crate::sys::file_time(seconds).to_le_bytes());
    }
    /// Länge und Zeiger, etwa CRYPT_DATA_BLOB
    pub fn blob(&mut self, at: usize, bytes: &[u8]) {
        self.number(at, bytes.len() as u32);
        if !bytes.is_empty() {
            let place = self.raw(bytes);
            self.pointer(at + W, place);
        }
    }
    /// Eine Kennung als Text
    pub fn oid(&mut self, at: usize, oid: &[u8]) {
        let place = self.raw(&[oid_text(oid).as_bytes(), &[0]].concat());
        self.pointer(at, place);
    }
}
/// Baut eine Antwort für den Ort `target`, falls sie dorthin passt.
pub unsafe fn give(target: *mut u8, size: *mut u32, build: impl FnOnce(&mut Out)) -> i32 {
    if size.is_null() {
        return fail(INVALID);
    }
    let mut out = Out { base: target as u64, bytes: Vec::new() };
    build(&mut out);
    let room = core::mem::replace(&mut *size, out.bytes.len() as u32);
    if target.is_null() {
        return 1;
    }
    if (room as usize) < out.bytes.len() {
        return fail(MORE_DATA);
    }
    core::ptr::copy_nonoverlapping(out.bytes.as_ptr(), target, out.bytes.len());
    1
}
/// Dasselbe in eigenem Speicher
pub fn own(mut build: impl FnMut(&mut Out)) -> Vec<u64> {
    let mut first = Out { base: 0, bytes: Vec::new() };
    build(&mut first);
    let mut memory = alloc::vec![0u64; first.bytes.len().div_ceil(8)];
    let mut out = Out { base: memory.as_ptr() as u64, bytes: Vec::with_capacity(first.bytes.len()) };
    build(&mut out);
    unsafe { core::ptr::copy_nonoverlapping(out.bytes.as_ptr(), memory.as_mut_ptr().cast(), out.bytes.len()) };
    memory
}

/// The other way round. Nothing if it is not such a number.
pub fn oid_bytes(text: &[u8]) -> Option<Vec<u8>> {
    let parts: Vec<u64> = core::str::from_utf8(text).ok()?.split('.').map(|part| part.parse().ok()).collect::<Option<_>>()?;
    let [first, second, rest @ ..] = &parts[..] else { return None };
    if *first > 2 || *first < 2 && *second >= 40 {
        return None;
    }
    let mut all = Vec::new();
    for value in core::iter::once(first * 40 + second).chain(rest.iter().copied()) {
        let groups = (64 - value.leading_zeros()).div_ceil(7).max(1);
        all.extend((0..groups).rev().map(|i| (value >> (7 * i)) as u8 & 127 | if i > 0 { 128 } else { 0 }));
    }
    Some(all)
}
/// A DER value of several parts: kind, length, content
pub fn wrapped(kind: u8, parts: &[&[u8]]) -> Vec<u8> {
    let length: usize = parts.iter().map(|part| part.len()).sum();
    let mut all = alloc::vec![kind];
    if length < 128 {
        all.push(length as u8);
    } else {
        let bytes = length.to_be_bytes();
        let bytes = &bytes[bytes.iter().take_while(|&&byte| byte == 0).count()..];
        all.push(128 | bytes.len() as u8);
        all.extend(bytes);
    }
    parts.iter().for_each(|part| all.extend(*part));
    all
}
/// `1.2.840.113549`
pub fn oid_text(oid: &[u8]) -> String {
    use core::fmt::Write;
    let (mut text, mut value) = (String::new(), 0u64);
    for &byte in oid {
        value = value << 7 | u64::from(byte & 127);
        if byte < 128 {
            let _ = if text.is_empty() {
                let first = (value / 40).min(2);
                write!(text, "{first}.{}", value - 40 * first)
            } else {
                write!(text, ".{value}")
            };
            value = 0;
        }
    }
    text
}
