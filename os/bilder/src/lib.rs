// SPDX-License-Identifier: GPL-2.0-or-later
//! Bildformate, die nur Programme brauchen: WebP, TIFF und GIF, dazu das Schreiben von PNG. PNG und JPEG liegen in `grafik`, die liest auch der Kernel.
//! Die Dateien können von überall her kommen: Keine Länge und keine Stelle darin gilt ungeprüft, und was nicht passt, ergibt kein Bild.
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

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
