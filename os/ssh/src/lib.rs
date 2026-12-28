// SPDX-License-Identifier: GPL-2.0-or-later
//! SSH-Client (RFC 4250 bis 4254) und SFTP Version 3, ohne Netz, Uhr und Zufall: Das alles kommt von außen, so laufen die Tests
//! auf jedem Rechner.
//!
//! Was vom Server kommt, gilt als feindlich, auch nach dem Anmelden: Jede Länge wird geprüft, und alles, was wächst, hat eine Obergrenze.
#![cfg_attr(not(any(test, feature = "server")), no_std)]
extern crate alloc;

pub mod client;
pub mod keys;
pub mod known;
#[cfg(any(test, feature = "server"))]
pub mod server;
pub mod sftp;
#[cfg(test)]
mod tests;
mod transport;
pub mod wire;

pub use client::{Client, Event};
pub use wire::Error;
/// Füllt mit sicherem Zufall. Darf nicht scheitern, dann lieber das Programm beenden.
pub type Random = fn(&mut [u8]);
