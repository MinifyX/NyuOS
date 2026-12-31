// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seite „Automationen“ im Admin Center: alle auf diesem PC, von allen Konten, mit letztem Lauf, Fehlern und Rechten. Ein- und ausschalten geht
//! hier, gebaut wird im Programm „Automationen“. Die Seite kennt weder Fenster noch System, was zu tun ist, steht in `State::jobs`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod state;
#[cfg(test)]
mod test;
mod view;

pub use ablaufblatt::COLOR;
pub use state::{Act, Job, Order, State, Told};
