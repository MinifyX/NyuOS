// SPDX-License-Identifier: GPL-2.0-or-later
//! `.reg`-Dateien lesen und schreiben. Was sich nicht verstehen lässt, wird gemeldet und nie geraten: Einträge in der Registry ändern das ganze System.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod read;
mod risk;
mod store;
#[cfg(test)]
mod test;
mod write;

pub use read::{decode, read};
pub use risk::{risk, Risk};
pub use store::{bound, dump, undo, Before, Data, Store, LARGE};
pub use write::{kind_name, line, shown, write};

use alloc::{string::String, vec::Vec};
use core::ops::Range;

pub const TEXT: u32 = 1;
pub const EXPAND: u32 = 2;
pub const BINARY: u32 = 3;
pub const NUMBER: u32 = 4;
pub const LIST: u32 = 7;
pub const LONG: u32 = 11;

#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// Legt den Schlüssel an, wenn es ihn nicht gibt.
    Key,
    /// Löscht ihn mit allem darin.
    DropKey,
    /// Ein leerer Name ist der Standardwert.
    Value { name: String, kind: u32, data: Vec<u8> },
    DropValue { name: String },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Change {
    /// Voller Name, zum Beispiel `HKEY_CURRENT_USER\Software\X`
    pub key: String,
    pub what: What,
    /// Zeilen in der Datei, ab 0
    pub lines: Range<usize>,
}
impl Change {
    /// Der Name des Werts, wenn es um einen geht
    pub fn name(&self) -> Option<&str> {
        match &self.what {
            What::Value { name, .. } | What::DropValue { name } => Some(name),
            _ => None,
        }
    }
    /// Gilt das für den ganzen PC? Das darf nur ein Administrator ändern.
    pub fn is_shared(&self) -> bool {
        split(&self.key).is_none_or(|(root, _)| root != 1)
    }
    pub fn deletes(&self) -> bool {
        matches!(self.what, What::DropKey | What::DropValue { .. })
    }
}
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sheet {
    pub lines: Vec<String>,
    pub changes: Vec<Change>,
    /// Zeile und was damit nicht stimmt. Sie zählt nicht.
    pub troubles: Vec<(usize, &'static str)>,
}
/// Die Wurzeln, wie sie in einer `.reg` stehen, und ihre Kurznamen
pub const ROOTS: [(&str, &str, u32); 5] = [("HKEY_CLASSES_ROOT", "HKCR", 0), ("HKEY_CURRENT_USER", "HKCU", 1), ("HKEY_LOCAL_MACHINE", "HKLM", 2), ("HKEY_USERS", "HKU", 3), ("HKEY_CURRENT_CONFIG", "HKCC", 5)];

/// Nummer der Wurzel und der Rest des Pfads
pub fn split(key: &str) -> Option<(u32, &str)> {
    let (root, rest) = key.split_once('\\').unwrap_or((key, ""));
    ROOTS.iter().find(|one| one.0.eq_ignore_ascii_case(root)).map(|one| (one.2, rest))
}
