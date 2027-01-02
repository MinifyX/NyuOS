// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Kern des Dateimanagers ohne Fenster und ohne Windows: Kopieren, Verschieben, Löschen und Rückgängig (`work`),
//! dazu Namen, Reihenfolge und Größen (`names`) und was wie viel belegt (`usage`, `tiles`). Der Datenträger ist austauschbar, deshalb lassen sich hier Abbruch,
//! voller Datenträger und Fehler an jeder einzelnen Stelle durchspielen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod archive;
pub mod cabinet;
pub mod clean;
pub mod deflate;
pub mod exif;
pub mod group;
pub mod link;
pub mod lzx;
pub mod names;
pub mod relocate;
pub mod spots;
pub mod stream;
pub mod tags;
pub mod templates;
pub mod tiles;
pub mod usage;
#[cfg(test)]
mod test;
pub mod work;
pub mod zip;

pub type Path = alloc::vec::Vec<u16>;
