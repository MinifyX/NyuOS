// SPDX-License-Identifier: GPL-2.0-or-later
//! Rechnet mit genauen Brüchen: 0,1 + 0,2 ist 0,3. Wurzel, Winkel und Logarithmen stimmen auf über vierzig Stellen. Gleitkommazahlen kommen nicht
//! vor, so geht es auch im Kernel.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod big;
pub mod days;
pub mod ratio;
pub mod roots;
pub mod show;
pub mod sums;
pub mod rates;
pub mod units;
pub mod wage;
#[cfg(test)]
mod test;

pub use ratio::Ratio;
pub use sums::{solve, Trouble, World};
