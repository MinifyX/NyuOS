// SPDX-License-Identifier: GPL-2.0-or-later
//! Text von und für Programme, in beiden Fassungen
use alloc::{string::String, vec::Vec};
use base::text::{from_ansi, from_utf16, slice};

/// Jede Funktion gibt es zweimal, für Text auf „A“ und auf „W“.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Letters {
    A,
    W,
}
use Letters::*;
impl Letters {
    pub fn size(self) -> usize {
        if self == A { 1 } else { 2 }
    }
    /// `None` bei einem Zeiger auf nichts. `length` gilt nur, wenn es eine gibt, und eine Null davor beendet den Text.
    pub unsafe fn read(self, text: *const u8, length: Option<u32>) -> Option<String> {
        if text.is_null() {
            return None;
        }
        Some(match (self, length) {
            (A, None) => from_ansi(slice(text)).collect(),
            (W, None) => from_utf16(slice(text.cast::<u16>())).collect(),
            (A, Some(length)) => from_ansi(until_null(core::slice::from_raw_parts(text, length as usize))).collect(),
            (W, Some(length)) => from_utf16(until_null(core::slice::from_raw_parts(text.cast::<u16>(), length as usize))).collect(),
        })
    }
    /// Mit Null am Ende
    pub fn bytes(self, text: &str) -> Vec<u8> {
        match self {
            A => text.bytes().chain([0]).collect(),
            W => text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect(),
        }
    }
    /// Schreibt Text mit Null, wenn er in `room` Bytes passt. Liefert die Bytes samt Null und ob es ging.
    pub unsafe fn write(self, text: &str, buffer: *mut u8, room: usize) -> (u32, bool) {
        let bytes = self.bytes(text);
        let fits = !buffer.is_null() && bytes.len() <= room;
        if fits {
            core::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, bytes.len());
        }
        (bytes.len() as u32, fits)
    }
}
fn until_null<T: Copy + Default + PartialEq>(units: &[T]) -> &[T] {
    &units[..units.iter().position(|&unit| unit == T::default()).unwrap_or(units.len())]
}
