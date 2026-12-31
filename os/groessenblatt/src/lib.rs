// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Oberfläche von „Bildgröße“: links das Bild, rechts die neue Größe. Gerechnet wird in `groesse`, Dateien und Fenster hat das Programm.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod paint;
pub mod state;
#[cfg(test)]
mod test;
mod view;

pub use paint::Shot;
pub use state::{Act, Field, Item, Job, State};
/// Farben des Programms, für Symbol und Knöpfe
pub const COLOR: u32 = 0x2f8f7f;
pub const GROUND: [u32; 2] = [0x4cbfa6, 0x1f7f78];
/// Eine Ecke, die nach außen wächst
pub const SIGN: &[grafik::sign::Stroke] = {
    use grafik::sign::Stroke::Line;
    &[Line(&[(48, 104), (48, 152), (96, 152), (96, 104), (48, 104)]), Line(&[(48, 76), (48, 48), (76, 48)]), Line(&[(124, 152), (152, 152), (152, 124)]), Line(&[(112, 88), (152, 48)]), Line(&[(118, 48), (152, 48), (152, 82)])]
};
