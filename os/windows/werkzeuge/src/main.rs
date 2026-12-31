// SPDX-License-Identifier: GPL-2.0-or-later
//! Die kleinen Programme, die Skripte und Installer aufrufen. Es ist ein einziges Programm, das unter vielen Namen auf dem
//! Datenträger liegt: Unter welchem es läuft, sagt ihm, was es tun soll.
#![no_std]
#![no_main]
extern crate alloc;
use client as _; // Speicher und Panik

#[path = "../../ssh/src/ask.rs"]
mod ask;
mod files;
mod hive;
mod lines;
#[allow(dead_code)]
#[path = "../../dienste/src/plan.rs"]
mod plan;
mod registry;
mod services;
mod shares;
#[allow(dead_code)]
#[path = "../../cmd/src/sys.rs"]
mod sys;
mod system;
mod tasks;
mod tool;
#[allow(dead_code)]
#[path = "../../dienste/src/wire.rs"]
mod wire;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    ExitProcess(tool::main() as u32)
}
