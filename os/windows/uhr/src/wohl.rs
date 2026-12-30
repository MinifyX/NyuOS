// SPDX-License-Identifier: GPL-2.0-or-later
//! „Wohlbefinden“: wie viel Zeit am Bildschirm vergeht, was beim Scrollen hilft, Fokuszeiten und Pausen. Hingesehen und gefragt wird im
//! Kernel, siehe `care`. Unter Windows zählt noch niemand mit.
#![no_std]
#![no_main]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

mod system;

mod window;

const CLASS: &str = "NyuWohl";
const NAME: &str = "Wohlbefinden";
const CARE: bool = true;
/// Ist das hier „Klang bearbeiten“?
const SOUND: bool = false;
