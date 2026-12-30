// SPDX-License-Identifier: GPL-2.0-or-later
//! Regeln für Absätze: in welche Richtung etwas geschrieben wird, wo eine Zeile enden darf und zu welcher Schriftart ein Zeichen gehört. Nach den
//! Anhängen 9, 14 und 24 von Unicode. Zeichen kommen als Nummern, nicht als Bytes.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

pub mod bidi;
pub mod lines;
mod tables;

/// Der Wert, der für `c` gilt
fn look(table: &[u32], c: u32) -> u8 {
    let at = table.partition_point(|entry| entry >> 8 <= c);
    (table[at.max(1) - 1] & 0xff) as u8
}
/// Gehört zu keiner Schriftart allein, etwa Ziffern und Satzzeichen
pub const COMMON: u8 = 0;
/// Übernimmt die Schriftart des Zeichens davor.
pub const INHERITED: u8 = 1;
pub fn script(c: u32) -> u8 {
    look(&tables::SCRIPTS, c)
}
/// Name der Schriftart in OpenType
pub fn tag(script: u8) -> &'static [u8; 4] {
    tables::TAGS.get(usize::from(script)).copied().unwrap_or(b"DFLT")
}
/// Buchstabe und Akzent als ein Zeichen, wenn es das gibt
pub fn composed(letter: u32, accent: u32) -> Option<u32> {
    tables::COMPOSED.binary_search_by_key(&(letter, accent), |one| (one.0, one.1)).ok().map(|at| tables::COMPOSED[at].2)
}
/// Wie sich ein arabischer Buchstabe mit seinen Nachbarn verbindet
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Joining {
    None,
    Before,
    Both,
    Stretch,
}
pub fn joining(c: u32) -> Joining {
    [Joining::None, Joining::Before, Joining::Both, Joining::Stretch][usize::from(look(&tables::JOINING, c)).min(3)]
}
