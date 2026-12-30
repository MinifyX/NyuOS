// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Programm „Uhr“ ohne sein Fenster: was zu sehen ist und was ein Klick bewirkt. Rechnen tut `uhrwerk`, das Fenster steht in `windows/uhr`.
//! So lässt sich jede Ansicht auf jedem Rechner prüfen, und unter Windows sieht es genauso aus wie unter NyuOS.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod book;
pub mod care;
mod land;
mod paint;
mod sky;
pub mod sound;
pub mod state;
#[cfg(test)]
mod tests;
pub mod view;
mod world;

/// Gezeichnet wird in den Maßen des Entwurfs, und das Fenster vergrößert es.
pub const WIDTH: i32 = 1240;
pub const HEIGHT: i32 = 860;
