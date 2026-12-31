// SPDX-License-Identifier: GPL-2.0-or-later
//! Woraus die Fenster der eigenen Programme bestehen: Rahmen, Knöpfe, Menüs und Felder. Alles hier kennt weder Fenster noch System,
//! so läuft es auch in Tests und unter Windows.
#![no_std]
extern crate alloc;
pub mod base;
pub mod entry;
pub mod menu;
pub mod parts;
pub mod sight;
pub mod trace;
pub mod ui;

pub use base::{Acts, Base};
pub use entry::Entry;
pub use menu::{Item, Menu};
pub use sight::Sight;
pub use ui::Ui;
