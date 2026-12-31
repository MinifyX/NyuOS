// SPDX-License-Identifier: GPL-2.0-or-later
//! „Automationen“: was zu sehen ist und was ein Klick bewirkt. Was nur das System kann, steht in `State::jobs`, und was eine Automation ist, in
//! `ablauf`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod side;
pub mod signs;
pub mod state;
mod surface;
#[cfg(test)]
mod test;
pub mod view;

/// Koralle, die Farbe des Programms
pub const COLOR: grafik::Color = 0xe0604a;

pub use state::{Act, Auto, Job, State};
