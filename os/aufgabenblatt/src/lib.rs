// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seite „Aufgabenplaner“ im Admin Center: was von selbst läuft, wann, und wie es ausging. Sie kennt weder Fenster noch System, was zu tun ist,
//! steht in `State::jobs`. Gerechnet und gestartet wird in der Dienstverwaltung.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod state;
#[cfg(test)]
mod test;
mod view;

/// Das Orange am Symbol neben dem Titel
pub const COLOR: grafik::Color = 0xe5722b;

pub use state::{Act, Job, Order, State, Told};
