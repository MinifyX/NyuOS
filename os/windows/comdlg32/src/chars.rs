// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte in beiden Zeichenarten
use alloc::vec::Vec;
use base::text::{from_utf16, from_utf8, slice, utf16, utf8};

pub trait Char: Copy + Default + PartialEq {
    /// Bis zur 0, ohne sie. Leer bei einem Nullzeiger.
    unsafe fn read(text: *const Self) -> Vec<u16>;
    fn make(text: &[u16]) -> Vec<Self>;
}
impl Char for u16 {
    unsafe fn read(text: *const Self) -> Vec<u16> {
        if text.is_null() { Vec::new() } else { slice(text).to_vec() }
    }
    fn make(text: &[u16]) -> Vec<Self> {
        text.to_vec()
    }
}
impl Char for u8 {
    unsafe fn read(text: *const Self) -> Vec<u16> {
        if text.is_null() { Vec::new() } else { utf16(from_utf8(slice(text))).collect() }
    }
    fn make(text: &[u16]) -> Vec<Self> {
        utf8(from_utf16(text)).collect()
    }
}
/// Mehrere Texte hintereinander, am Ende ein leerer
pub unsafe fn read_list<T: Char>(mut text: *const T) -> Vec<Vec<u16>> {
    let mut all = Vec::new();
    while !text.is_null() && text.read() != T::default() {
        all.push(T::read(text));
        text = text.add(slice(text).len() + 1);
    }
    all
}
/// Schreibt mit einer 0 am Ende, wenn alles passt.
pub unsafe fn write<T: Char>(text: &[u16], target: *mut T, size: usize) -> Result<(), usize> {
    let mut text = T::make(text);
    text.push(T::default());
    if target.is_null() || text.len() > size {
        return Err(text.len());
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
    Ok(())
}
