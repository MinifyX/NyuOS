// SPDX-License-Identifier: GPL-2.0-or-later
//! Netzwerk ohne Hardware: Pakete lesen und bauen, Firewall, TCP, UDP, DHCP, Namen und Uhrzeit.
//!
//! Kennt weder Kernel noch Uhr noch Zufall, das alles kommt von außen. So laufen die Tests auf jedem Rechner. Jedes Paket
//! gilt als feindlich: Gelesen wird nur über geprüfte Grenzen, und alles, was wächst, hat eine Obergrenze.
//!
//! IPv4 und IPv6 laufen durch denselben Stapel und dieselbe Firewall. Zerteilte Pakete werden verworfen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod agent;
pub mod computer;
mod dhcp;
pub mod dns;
pub mod filter;
pub mod firewall;
pub mod history;
pub mod identity;
pub mod manual;
pub mod meter;
mod ndp;
pub mod ntp;
pub mod outside;
pub mod sha256;
mod stack;
mod tcp;
#[cfg(test)]
mod tests;
pub mod watch;
pub mod wire;

pub use ndp::Config6;
pub use tcp::Alive;
pub use stack::{Config, Family, Id, Kind, Listed, Stack, CONNECTED, DATA, FAILED, FINISHED, INCOMING, MOST_SOCKETS, READABLE, TRIAL, UNOPENED, WRITABLE};
pub use wire::{as_v4, v4, Address, V4};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// Gerade geht es nicht, später schon.
    WouldBlock,
    /// Die Firewall wartet auf die Antwort des Benutzers.
    Asking,
    /// Der Benutzer erlaubt es nicht.
    Denied,
    Refused,
    Reset,
    TimedOut,
    /// Kein Netz oder kein Weg dorthin
    Unreachable,
    InUse,
    Invalid,
    NotConnected,
    Connected,
    TooLong,
    /// Zu viele Verbindungen oder zu wenig Speicher
    Full,
    /// Diese Richtung ist geschlossen.
    Shut,
}
