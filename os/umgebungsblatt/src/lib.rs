// SPDX-License-Identifier: GPL-2.0-or-later
//! Zwei Seiten im Admin Center mit demselben Aufbau: Umgebungsvariablen und die Hosts-Datei. Links steht die Liste, rechts das Gewählte zum
//! Ändern. Die Seite kennt weder Fenster noch System, was zu tun ist, steht in `State::jobs`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod hosts;
pub mod state;
#[cfg(test)]
mod test;
mod view;

pub use state::{Act, Job, Kind, Loaded, Order, State};
pub const VARS: grafik::Color = 0x5aa86a;
pub const HOSTS: grafik::Color = 0x8a5ce6;
