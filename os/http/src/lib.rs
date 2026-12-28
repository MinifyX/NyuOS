// SPDX-License-Identifier: GPL-2.0-or-later
//! HTTP/1.1 ohne Netz: Adressen, Kopfzeilen, Rümpfe, Kekse, Entpacken (RFC 9110, 9112, 6265, 1951). Benutzt wird es von der `winhttp`.
#![cfg_attr(not(test), no_std)]
extern crate alloc;
pub mod body;
pub mod cookies;
pub mod date;
pub mod head;
#[cfg(test)]
mod tests;
pub mod unpack;
pub mod shell;
pub mod uri;
pub mod url;

/// Die Antwort ist keine, die HTTP kennt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Broken;
