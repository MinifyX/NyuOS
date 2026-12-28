// SPDX-License-Identifier: GPL-2.0-or-later
//! Verlangt in seinem Manifest Administratorrechte, siehe `build.rs`. Mehr tut es nicht.
#![no_std]
#![no_main]
use client as _; // Speicher und Panik

#[bridge::export]
extern "system" fn start(_peb: u64) -> u32 {
    48
}
