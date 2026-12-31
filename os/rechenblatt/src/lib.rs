// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Ansicht des Rechners: Zustand, Bedienung und Zeichnen, ohne Fenster und ohne Internet. Gerechnet wird in `rechenwerk`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod graph;
pub mod pages;
pub mod signs;
pub mod state;
#[cfg(test)]
mod test;
pub mod view;
