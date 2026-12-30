// SPDX-License-Identifier: GPL-2.0-or-later
//! „Klang bearbeiten“: macht aus irgendeiner Aufnahme einen Klang fürs System. Geöffnet wird es aus den Einstellungen, dahinter steht der
//! Anlass. Eintragen lässt es den Klang von „Einstellungen“, denn dort liegen die Schemas.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod system;

mod window;

const CLASS: &str = "NyuKlang";
const NAME: &str = "Klang bearbeiten";
const CARE: bool = false;
const SOUND: bool = true;
