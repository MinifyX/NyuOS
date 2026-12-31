// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder bemalen: die Zeichenfläche mit Pfeil, Rahmen, Stift und allem, was etwas verdeckt, dazu die Fenster von „Bildschirmfoto“.
//! Alles hier kennt weder Fenster noch System, so läuft es auch in Tests und unter Windows.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod card;
pub mod color;
pub mod cover;
pub mod pick;
pub mod png;
pub mod sheet;
pub mod signs;
pub mod state;
pub mod view;
#[cfg(test)]
mod test;

/// Das Grün von „Bildschirmfoto“: gefüllte Knöpfe und das Zeichen
pub const COLOR: grafik::Color = 0x17805f;
pub const ICON: grafik::Color = 0x1f9d76;
/// Schnell los, sanft ans Ziel: `time` von `whole` als 0 bis 1024
pub fn ease(time: u64, whole: u64) -> i64 {
    let left = 1024 - (time.min(whole) * 1024 / whole.max(1)) as i64;
    1024 - ((left * left >> 10) * (left * left >> 10) >> 10)
}
