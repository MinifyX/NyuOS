// SPDX-License-Identifier: GPL-2.0-or-later
//! `cmd.exe`: führt Befehle und Skripte (`.bat`, `.cmd`) aus. Vieles von Windows ruft sie auf, auch Installer und `system`.
#![no_std]
#![no_main]
extern crate alloc;
use client as _; // Speicher und Panik

mod builtin;
mod files;
mod guess;
mod math;
mod nyu;
mod parse;
mod repeat;
mod shell;
mod sys;
mod text;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    ExitProcess(shell::main() as u32)
}
