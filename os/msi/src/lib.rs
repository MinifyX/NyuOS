// SPDX-License-Identifier: GPL-2.0-or-later
//! Pakete des Windows Installers (MSI): eine Datenbank in einer Verbunddatei, und was darin steht.
//!
//! - `names`, `pages`, `pool`: Namen der Ströme, Zeichensätze und der gemeinsame Speicher aller Texte
//! - `base`: Tabellen und Ströme lesen, ändern und schreiben
//! - `calls`: Aufrufe von Programmen, auch aus einem anderen Prozess
//! - `sql`, `view`: das kleine SQL des Installers
//! - `record`: Datensätze, wie Programme sie bekommen
//! - `summary`: Titel, Paketnummer, Plattform
//! - `transform`: Unterschiede zwischen zwei Paketen (`.mst`)
//! - `exchange`: Tabellen als Text
//! - `install`: Pakete installieren und entfernen
//! - `condition`, `format`: Bedingungen und Texte mit `[Eigenschaft]`
//!
//! Pakete gelten als bösartig: Jede Angabe wird geprüft, und nichts darf abstürzen oder endlos laufen.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod base;
pub mod calls;
pub mod condition;
pub mod exchange;
pub mod format;
pub mod install;
pub mod names;
mod pages;
mod pool;
pub mod record;
pub mod sql;
pub mod summary;
#[cfg(test)]
mod test;
pub mod transform;
pub mod view;

use alloc::{string::String, vec::Vec};
pub use base::{Column, Database, Mode};
pub use record::{Field, Record};
pub use view::View;

/// Ein Fehler: was die Funktion meldet, und die Nummer mit den Angaben, die `MsiGetLastErrorRecord` liefert
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Fault {
    pub code: u32,
    pub number: u16,
    pub parts: Vec<String>,
}
impl Fault {
    pub const fn plain(code: u32) -> Fault {
        Fault { code, number: 0, parts: Vec::new() }
    }
    pub fn new(code: u32, number: u16, parts: &[&str]) -> Fault {
        Fault { code, number, parts: parts.iter().map(|&part| part.into()).collect() }
    }
}
impl From<verbund::Fault> for Fault {
    fn from(fault: verbund::Fault) -> Fault {
        Fault::plain(match fault {
            verbund::Fault::DENIED => code::ACCESS_DENIED,
            verbund::Fault::NO_MEMORY => code::OUTOFMEMORY,
            verbund::Fault::FULL => code::DISK_FULL,
            verbund::Fault::MISSING => code::NO_DATA,
            verbund::Fault::CORRUPT | verbund::Fault::READ => code::BAD_DATABASE,
            _ => code::FUNCTION_FAILED,
        })
    }
}
pub type Result<T> = core::result::Result<T, Fault>;

/// Zahlen, die Windows meldet
pub mod code {
    pub const SUCCESS: u32 = 0;
    pub const FILE_NOT_FOUND: u32 = 2;
    pub const ACCESS_DENIED: u32 = 5;
    pub const INVALID_HANDLE: u32 = 6;
    pub const INVALID_DATA: u32 = 13;
    pub const OUTOFMEMORY: u32 = 14;
    pub const INVALID_PARAMETER: u32 = 87;
    pub const OPEN_FAILED: u32 = 110;
    pub const DISK_FULL: u32 = 112;
    pub const CALL_NOT_IMPLEMENTED: u32 = 120;
    pub const MORE_DATA: u32 = 234;
    pub const NO_DATA: u32 = 232;
    pub const NO_MORE_ITEMS: u32 = 259;
    pub const INSTALL_SERVICE_FAILURE: u32 = 1601;
    pub const USER_EXIT: u32 = 1602;
    pub const INSTALL_FAILURE: u32 = 1603;
    pub const INSTALL_SUSPEND: u32 = 1604;
    pub const UNKNOWN_PRODUCT: u32 = 1605;
    pub const UNKNOWN_FEATURE: u32 = 1606;
    pub const UNKNOWN_COMPONENT: u32 = 1607;
    pub const UNKNOWN_PROPERTY: u32 = 1608;
    pub const INVALID_HANDLE_STATE: u32 = 1609;
    pub const BAD_CONFIGURATION: u32 = 1610;
    pub const INDEX_ABSENT: u32 = 1611;
    pub const INSTALL_SOURCE_ABSENT: u32 = 1612;
    pub const PRODUCT_UNINSTALLED: u32 = 1614;
    pub const BAD_PATHNAME: u32 = 161;
    pub const INVALID_DATA_TYPE: u32 = 1804;
    pub const BAD_QUERY_SYNTAX: u32 = 1615;
    pub const INVALID_FIELD: u32 = 1616;
    pub const INSTALL_ALREADY_RUNNING: u32 = 1618;
    pub const INSTALL_PACKAGE_OPEN_FAILED: u32 = 1619;
    pub const INSTALL_PACKAGE_INVALID: u32 = 1620;
    pub const INSTALL_TRANSFORM_FAILURE: u32 = 1624;
    pub const FUNCTION_NOT_CALLED: u32 = 1626;
    pub const FUNCTION_FAILED: u32 = 1627;
    pub const INVALID_TABLE: u32 = 1628;
    pub const DATATYPE_MISMATCH: u32 = 1629;
    pub const CREATE_FAILED: u32 = 1631;
    pub const INSTALL_PLATFORM_UNSUPPORTED: u32 = 1633;
    pub const INSTALL_NOTUSED: u32 = 1634;
    pub const PATCH_PACKAGE_UNSUPPORTED: u32 = 1637;
    pub const PRODUCT_VERSION: u32 = 1638;
    pub const INVALID_COMMAND_LINE: u32 = 1639;
    pub const SUCCESS_REBOOT_INITIATED: u32 = 1641;
    pub const SUCCESS_REBOOT_REQUIRED: u32 = 3010;
    pub const BAD_DATABASE: u32 = 1620;
}
