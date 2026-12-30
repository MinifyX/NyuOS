// SPDX-License-Identifier: GPL-2.0-or-later
//! `msiexec`: installiert, repariert und entfernt Pakete. Die Arbeit steckt in `msi.dll`, siehe dort `runner.rs`.
#![no_std]
#![no_main]
extern crate client;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn ExitProcess(code: u32) -> !;
}
#[bridge::import]
#[link(name = "msi", kind = "raw-dylib")]
extern "system" {
    fn NyuInstaller(line: *const u16) -> u32;
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = base::text::slice(GetCommandLineW());
    // Der Name des Programms steht vorn, vielleicht in Anführungszeichen.
    let mut inside = false;
    let end = line.iter().position(|&unit| {
        inside ^= unit == u16::from(b'"');
        !inside && matches!(unit, 9 | 32)
    }).unwrap_or(line.len());
    // Dahinter folgt immer noch die Null.
    ExitProcess(NyuInstaller(line.as_ptr().add(end)))
}
