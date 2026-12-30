// SPDX-License-Identifier: GPL-2.0-or-later
//! „Uhr“: Timer, Wecker, Stoppuhr, Weltzeit, Fokus und Zeiten.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod system;

mod window;

const CLASS: &str = "NyuUhr";
const NAME: &str = "Uhr";
/// Ist das hier „Wohlbefinden“?
const CARE: bool = false;
/// Ist das hier „Klang bearbeiten“?
const SOUND: bool = false;
