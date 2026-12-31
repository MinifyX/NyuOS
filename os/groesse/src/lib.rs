// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder kleiner und größer rechnen: Welche Größe herauskommt (`plan`), die Rechnung selbst (`scale`) und das Lesen und Schreiben samt Farbprofil
//! und Aufnahmedaten (`file`). Die Dateien können von überall her kommen, keine Angabe darin gilt ungeprüft.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod file;
pub mod job;
pub mod plan;
pub mod scale;
#[cfg(test)]
mod test;

pub use file::{Format, Source};
pub use job::{Fault, Made, Settings};
pub use plan::{Fit, Plan, Side, Unit, Wish};
pub use scale::{Method, Work};
/// Breiter oder höher wird kein Bild, und mehr Punkte hat keines.
pub const LARGEST: i32 = 16384;
pub const MOST: i64 = 200_000_000;
