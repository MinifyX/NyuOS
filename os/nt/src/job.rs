// SPDX-License-Identifier: GPL-2.0-or-later
//! Jobs: Abfragen, Merkmale und Meldungen
pub const BASIC_ACCOUNTING: u32 = 1;
pub const BASIC_LIMITS: u32 = 2;
pub const PROCESS_LIST: u32 = 3;
pub const SURFACE: u32 = 4;
pub const PORT: u32 = 7;
pub const ACCOUNTING_AND_IO: u32 = 8;
pub const EXTENDED_LIMITS: u32 = 9;

pub const ACTIVE_PROCESS: u32 = 0x8;
pub const PRIORITY_CLASS: u32 = 0x20;
pub const PROCESS_MEMORY: u32 = 0x100;
pub const JOB_MEMORY: u32 = 0x200;
pub const DIE_ON_EXCEPTION: u32 = 0x400;
pub const BREAKAWAY_OK: u32 = 0x800;
pub const SILENT_BREAKAWAY: u32 = 0x1000;
pub const KILL_ON_CLOSE: u32 = 0x2000;

pub const ACTIVE_PROCESS_LIMIT: u32 = 3;
pub const ACTIVE_PROCESS_ZERO: u32 = 4;
pub const NEW_PROCESS: u32 = 6;
pub const EXIT_PROCESS: u32 = 7;
pub const ABNORMAL_EXIT: u32 = 8;
pub const PROCESS_MEMORY_LIMIT: u32 = 9;
pub const JOB_MEMORY_LIMIT: u32 = 10;

/// Verbote an der Oberfläche: Fenster fremder Programme, Zwischenablage lesen und schreiben, Einstellungen,
/// Auflösung, Desktops, Abmelden
pub const NO_HANDLES: u32 = 0x1;
pub const NO_READ_CLIPBOARD: u32 = 0x2;
pub const NO_WRITE_CLIPBOARD: u32 = 0x4;
pub const NO_PARAMETERS: u32 = 0x8;
pub const NO_DISPLAY: u32 = 0x10;
pub const NO_DESKTOPS: u32 = 0x40;
pub const NO_EXIT: u32 = 0x80;

pub const JOB_ASSIGN: u32 = 0x1;
pub const JOB_SET: u32 = 0x2;
pub const JOB_QUERY: u32 = 0x4;
pub const JOB_TERMINATE: u32 = 0x8;
pub const JOB_ALL: u32 = 0x1f_003f;

/// Der Teil von JOBOBJECT_BASIC_LIMIT_INFORMATION, den es hier gibt
#[derive(Clone, Copy, Default)]
pub struct Limits {
    pub flags: u32,
    pub active: u32,
    pub class: u32,
    pub scheduling: u32,
}
