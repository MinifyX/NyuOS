// SPDX-License-Identifier: GPL-2.0-or-later
//! The page "Klang vom Mikrofon": presets, the curve, the sliders and the sample to listen to. What is heard is worked out in `klang::mic`, what is
//! measured and proposed in `klangwerk::voice`. Windows, streams and files belong to the program.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod state;
#[cfg(test)]
mod test;
mod view;

pub use state::{Act, Field, Job, Own, Recording, State};
pub const COLOR: u32 = 0xc2417c;
