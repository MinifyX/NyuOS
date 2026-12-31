// SPDX-License-Identifier: GPL-2.0-or-later
//! „Malen“: Ebenen, Pinsel, Filter und das Fenster dazu. Alles hier kennt weder Fenster noch System, so läuft es auch in Tests und unter Windows.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod brush;
pub mod change;
pub mod file;
pub mod hue;
pub mod paint;
pub mod panel;
pub mod pixel;
pub mod signs;
pub mod state;
pub mod view;
#[cfg(test)]
mod test;

/// Das Rosa von „Malen“: gefüllte Knöpfe und das Zeichen
pub const COLOR: grafik::Color = 0xc23f6d;
pub const ICON: grafik::Color = 0xe8628f;
