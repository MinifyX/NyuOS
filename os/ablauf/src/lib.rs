// SPDX-License-Identifier: GPL-2.0-or-later
//! Automationen ohne Fenster und System: welche Bausteine es gibt, wie sie verbunden sind, wie sie in einer Datei stehen und wie ein Lauf
//! durch sie hindurchgeht. Was ein Schritt wirklich tut, macht ein `World`.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod bag;
pub mod flow;
pub mod kind;
pub mod place;
pub mod plan;
pub mod run;
pub mod samples;
pub mod watch;
#[cfg(test)]
mod test;

pub use bag::Bag;
pub use flow::{Flow, Link, Node};
pub use kind::Kind;
