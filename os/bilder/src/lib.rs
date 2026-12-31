// SPDX-License-Identifier: GPL-2.0-or-later
//! Bildformate, die nur Programme brauchen: WebP, TIFF, GIF und BMP, dazu das Schreiben von PNG. PNG und JPEG liegen in `grafik`, die liest auch der Kernel.
//! Die Dateien können von überall her kommen: Keine Länge und keine Stelle darin gilt ungeprüft, und was nicht passt, ergibt kein Bild.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod bmp;
pub mod gif;
mod lossless;
mod tafeln;
#[cfg(test)]
mod test;
pub mod tiff;
mod vp8;
pub mod write;
pub mod webp;

/// Lauter gleiche Werte, oder nichts, wenn der Speicher nicht reicht
fn filled<T: Clone>(count: usize, value: T) -> Option<alloc::vec::Vec<T>> {
    let mut all = alloc::vec::Vec::new();
    all.try_reserve_exact(count).ok()?;
    all.resize(count, value);
    Some(all)
}

/// Punkte je Zoll, wenn eine Datei im Format PNG, BMP oder JPEG sie nennt und sie stimmen können
pub fn density(file: &[u8]) -> Option<[f64; 2]> {
    let metric = |value: u32| f64::from(value) * 0.0254;
    let both = if grafik::png::is_png(file) {
        let long = |at: usize| Some(u32::from_be_bytes(*file.get(at..)?.first_chunk()?));
        let mut at = 8;
        while file.get(at + 4..at + 8)? != b"pHYs" {
            at = at.checked_add(long(at)? as usize)?.checked_add(12)?;
        }
        (*file.get(at + 16)? == 1).then_some([metric(long(at + 8)?), metric(long(at + 12)?)])?
    } else if file.starts_with(b"BM") {
        let long = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
        [metric(long(38)?), metric(long(42)?)]
    } else if grafik::jpeg::is_jpeg(file) && file.get(6..11)? == b"JFIF\0" {
        let short = |at: usize| Some(f64::from(u16::from_be_bytes(*file.get(at..)?.first_chunk()?)));
        let per = match file.get(13)? { 1 => 1.0, 2 => 2.54, _ => return None };
        [short(14)? * per, short(16)? * per]
    } else {
        return None;
    };
    both.iter().all(|value| (1.0..=10000.0).contains(value)).then_some(both)
}
