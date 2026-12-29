// SPDX-License-Identifier: GPL-2.0-or-later
//! Verbunddateien nach MS-CFB: ein kleines Dateisystem in einer Datei, wie es alte Office-Dateien, MSI-Pakete und Outlook-Nachrichten sind.
//!
//! - `tree`: Ordner und Ströme im Speicher. Kopien teilen sich alles, was gleich ist, deshalb kostet eine Transaktion fast nichts.
//! - `disk`: das Format auf dem Datenträger, lesen und schreiben.
//! - `document`: offene Ordner und Ströme mit ihren Transaktionen, also das Verhalten von `IStorage`.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod disk;
mod document;
#[cfg(test)]
mod test;
mod tree;

pub use disk::{is_one, Size, Source, HEAD};
pub use document::{Access, Document, Handle, Kind, Setup, State, ROOT};
pub use tree::Name;

/// Ein Fehler, wie Windows ihn nennt (`STG_E_…`)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Fault(pub u32);
impl Fault {
    pub const FUNCTION: Fault = Fault(0x8003_0001);
    pub const MISSING: Fault = Fault(0x8003_0002);
    pub const DENIED: Fault = Fault(0x8003_0005);
    pub const NO_MEMORY: Fault = Fault(0x8003_0008);
    pub const READ: Fault = Fault(0x8003_001e);
    /// Gibt es schon. Unter Windows heißt so auch eine Datei, die gar keine Verbunddatei ist.
    pub const EXISTS: Fault = Fault(0x8003_0050);
    pub const FULL: Fault = Fault(0x8003_0070);
    pub const NAME: Fault = Fault(0x8003_00fc);
    pub const FLAG: Fault = Fault(0x8003_00ff);
    pub const NOT_CURRENT: Fault = Fault(0x8003_0101);
    /// Gelöscht, zurückgenommen, oder der Ordner darüber ist zu
    pub const GONE: Fault = Fault(0x8003_0102);
    pub const OLD_FORMAT: Fault = Fault(0x8003_0104);
    pub const NEW_FORMAT: Fault = Fault(0x8003_0105);
    pub const CORRUPT: Fault = Fault(0x8003_0109);
    pub const TOO_LARGE: Fault = Fault(0x8003_0111);
}
pub type Result<T> = core::result::Result<T, Fault>;
