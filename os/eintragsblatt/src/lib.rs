// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seite „Registrierung“ im Admin Center: zeigt eine `.reg`-Datei, bevor sie etwas ändert. Links steht ihr Text, rechts jede Änderung mit dem
//! alten und dem neuen Wert. Die Seite kennt weder Fenster noch System, was zu tun ist, steht in `State::jobs`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod state;
#[cfg(test)]
mod test;
mod view;

pub use state::{Act, Answer, Job, Order, State};
pub use view::plain_name;
pub const COLOR: grafik::Color = 0x3f8f9f;
