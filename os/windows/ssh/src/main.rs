// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Befehle `ssh` und `scp`, bedient wie OpenSSH unter Windows. Es ist ein einziges Programm: Unter welchem Namen es
//! läuft, sagt ihm, was es tun soll. Das Protokoll steht in der Bibliothek `ssh`, hier sind Netz, Konsole und Dateien.
#![no_std]
#![no_main]
extern crate alloc;
use client as _; // Speicher und Panik

mod ask;
mod console;
mod login;
mod net;
mod options;
mod scp;
mod shell;
#[allow(dead_code)]
#[path = "../../cmd/src/sys.rs"]
mod sys;
mod words;

use alloc::{format, string::String};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn SystemFunction036(buffer: *mut u8, length: u32) -> u8;
}
/// Eigene Fehler. Alle anderen Zahlen kommen vom Programm auf dem Server.
pub const FAILED: i32 = 255;

/// Sichere Zufallszahlen vom System. Ohne die geht nichts.
pub fn random(out: &mut [u8]) {
    if unsafe { SystemFunction036(out.as_mut_ptr(), out.len() as u32) } == 0 {
        complain("Das System liefert keine Zufallszahlen.");
        unsafe { ExitProcess(FAILED as u32) }
    }
}
/// Ein Satz auf die Fehlerausgabe
pub fn complain(text: &str) {
    sys::write(2, &format!("{text}\r\n"), false);
}
/// Etwas ging schief, mit einem ganzen Satz dazu. Leer: Es steht schon da.
#[derive(Debug)]
pub struct Fail(pub String);
impl From<ssh::Error> for Fail {
    fn from(error: ssh::Error) -> Self {
        Fail(format!("{error}"))
    }
}
pub fn fail<T>(text: impl Into<String>) -> Result<T, Fail> {
    Err(Fail(text.into()))
}

#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let words = words::words(&sys::command_line());
    let name = sys::own_path().rsplit('\\').next().unwrap_or_default().to_lowercase();
    let result = if name.starts_with("scp") { scp::main(&words) } else { shell::main(&words) };
    let code = result.unwrap_or_else(|Fail(text)| {
        if !text.is_empty() {
            complain(&text);
        }
        FAILED
    });
    console::restore();
    ExitProcess(code as u32)
}
