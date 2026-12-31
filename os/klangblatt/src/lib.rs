// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles am Player, was weder Fenster noch System kennt: Mediathek, Warteschlange, Oberfläche, die Bilder zur Musik und was mit dem Ton
//! geschieht. So läuft es auch in Tests und unter Windows.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod art;
pub mod ear;
mod shelf;
pub mod sight;
pub mod signs;
pub mod state;
pub mod tune;
pub mod view;
#[cfg(test)]
mod test;

/// Das Lila des Players
pub const COLOR: grafik::Color = 0x7a4bdc;
pub const ICON: grafik::Color = 0x8a5ce6;
