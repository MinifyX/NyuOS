// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seite „Firewall“ im Admin Center: eigene Regeln, was gerade blockiert wurde und was mit einer Anfrage geschähe. Sie kennt weder Fenster noch
//! System, was zu tun ist, steht in `State::jobs`. Entschieden und durchgesetzt wird im Kernel.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod state;
#[cfg(test)]
mod test;
mod view;

/// Das Grün am Symbol neben dem Titel
pub const COLOR: grafik::Color = 0x1f9d76;

pub use state::{Act, Job, Sent, State};
