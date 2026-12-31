// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Ansicht des Editors: Zustand, Bedienung und Zeichnen, ohne Fenster und ohne Dateien. So läuft sie auch in Tests und unter Windows.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod card;
pub mod field;
pub mod page;
pub mod rows;
pub mod search;
pub mod sheet;
pub mod state;
#[cfg(test)]
mod test;
pub mod view;

/// So groß geht das Fenster auf.
pub const WIDTH: i32 = 1000;
pub const HEIGHT: i32 = 690;
