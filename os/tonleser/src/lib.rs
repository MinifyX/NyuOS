// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest Musik Stück für Stück: WAV, FLAC, MP3, Ogg Vorbis und Opus, dazu Titel, Interpret, Album und Bild.
//!
//! Läuft im Programm, nicht im Kernel, deshalb darf hier mit Kommazahlen gerechnet werden. Eine Datei kann von irgendwem kommen: Jede Länge
//! darin wird geprüft, und bei Unsinn ist Schluss oder Stille.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod flac;
pub mod math;
mod mp3;
mod ogg;
mod opus;
mod tables;
mod tags;
#[cfg(test)]
mod tests;
mod turn;
mod vorbis;
mod wave;

use alloc::{boxed::Box, vec::Vec};
pub use tags::Tags;

/// Links und rechts, laut ist 1
pub type Pair = [f32; 2];

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Reading {
    /// Paare je Sekunde
    pub rate: u32,
    pub channels: usize,
    /// In Paaren
    pub length: u64,
}
pub trait Source {
    fn about(&self) -> Reading;
    /// Hängt das nächste Stück an, höchstens ein paar tausend Paare. `false`: Es ist zu Ende.
    fn more(&mut self, out: &mut Vec<Pair>) -> bool;
    /// Weiter ab diesem Paar
    fn seek(&mut self, to: u64);
}
/// `None`: keine Musik, die NyuOS lesen kann
pub fn open(data: &[u8]) -> Option<Box<dyn Source + '_>> {
    let rest = &data[tags::front(data).min(data.len())..];
    Some(match rest.get(..4)? {
        b"fLaC" => Box::new(flac::Flac::open(rest)?),
        b"RIFF" | b"RF64" => Box::new(wave::Wave::open(rest)?),
        b"OggS" => ogg::open(rest)?,
        _ => Box::new(mp3::Mp3::open(data)?),
    })
}
pub fn tags(data: &[u8]) -> Tags {
    tags::read(data)
}
/// Titel und Länge, ohne die ganze Datei zu lesen: `front` ist ihr Anfang, `back` ihr Ende und `size` ihre Größe. Die Länge in Sekunden ist
/// bei MP3 mit wechselnder Bitrate nur ungefähr. `None`: keine Musik
pub fn glance(front: &[u8], back: &[u8], size: u64) -> Option<(Tags, f64)> {
    let whole = [front, back].concat();
    let start = tags::ahead(front);
    let paged = front.get(start..start + 4).is_some_and(|name| name == b"OggS");
    // Vom Bild am Anfang kann ein Stück fehlen, dahinter fängt die Musik dann erst an.
    let about = if start >= front.len() { open(back)? } else if paged { open(&whole)? } else { open(front)? }.about();
    let (part, music) = if start >= front.len() { (back.len() as f64, size.saturating_sub(start as u64)) } else { ((front.len() - start) as f64, size.saturating_sub(start as u64)) };
    let seconds = about.length as f64 / f64::from(about.rate.max(1));
    let exact = paged || front.get(start..start + 4).is_some_and(|name| name == b"fLaC") || size <= front.len() as u64;
    Some((tags::read(&whole), if exact { seconds } else { seconds * music as f64 / part.max(1.0) }))
}
/// Mehr als zwei Kanäle werden zwei: Mitte und hinten kommen leiser auf beide Seiten, der tiefe Bass bleibt weg. Reihenfolge wie bei WAV
/// und FLAC: links, rechts, Mitte, Bass, dann hinten und an den Seiten.
pub(crate) fn mixed(all: &[f32]) -> Pair {
    const LESS: f32 = core::f32::consts::FRAC_1_SQRT_2;
    match *all {
        [] => [0.0; 2],
        [one] => [one; 2],
        [left, right] => [left, right],
        [left, right, middle] => [(left + middle * LESS) / 1.7, (right + middle * LESS) / 1.7],
        [left, right, a, b] => [(left + a * LESS) / 1.7, (right + b * LESS) / 1.7],
        [left, right, middle, a, b] => [(left + (middle + a) * LESS) / 2.4, (right + (middle + b) * LESS) / 2.4],
        [left, right, middle, _, ref rest @ ..] => {
            let side = |from: usize| rest.iter().skip(from).step_by(2).sum::<f32>();
            let all = 1.7 + LESS * rest.len().div_ceil(2) as f32;
            [(left + (middle + side(0)) * LESS) / all, (right + (middle + side(1)) * LESS) / all]
        }
    }
}
