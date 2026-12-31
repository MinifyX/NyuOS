// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles an der Ideenfläche, was weder Fenster noch System kennt: Flächen mit Zetteln, Aufgaben, Bildern und Zeichnungen, „Heute“, der Eingang,
//! das Glücksrad und das Feld zum schnellen Festhalten. So läuft es auch in Tests und unter Windows.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod board;
pub mod capture;
pub mod date;
mod item;
pub mod picture;
pub mod signs;
pub mod state;
mod surface;
pub mod text;
pub mod view;
pub mod wheel;
#[cfg(test)]
mod test;

/// Das Petrol der Ideenfläche, für Knöpfe und für das Symbol
pub const COLOR: grafik::Color = 0x1b7f91;
pub const ICON: grafik::Color = 0x2a9db0;
/// Farben für Zettel, Bereiche und Zeichnungen
pub const PAINTS: [grafik::Color; 6] = [0xf2c53d, 0x5aa9f0, 0xf08a8f, 0x6fcf97, 0xa98bf0, 0xf5a55a];
