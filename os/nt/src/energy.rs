// SPDX-License-Identifier: GPL-2.0-or-later
//! Was ein Thread mit `NtSetThreadExecutionState` wach halten kann, und die Werte für `OPTION_ENERGY` und `OPTION_BUTTON`

pub const ES_SYSTEM_REQUIRED: u32 = 1;
pub const ES_DISPLAY_REQUIRED: u32 = 2;
pub const ES_AWAYMODE_REQUIRED: u32 = 0x40;
/// Gilt, bis der Thread es ändert oder endet. Sonst fängt nur die Zeit ohne Eingabe neu an.
pub const ES_CONTINUOUS: u32 = 0x8000_0000;

/// Minuten ohne Eingabe, bis der Bildschirm ausgeht und bis gesperrt wird, 0 = nie
pub const ENERGY_DARK: u32 = 0x3ff;
pub const ENERGY_LOCK: u32 = 0xf_fc00;
pub const ENERGY_LOCK_ONE: u32 = 0x400;
/// Beides wartet, solange ein Programm mit `ES_DISPLAY_REQUIRED` etwas zeigt.
pub const ENERGY_VIDEOS: u32 = 0x10_0000;
pub const ENERGY_ALL: u32 = 0x1f_ffff;
pub const ENERGY_FIRST: u32 = 10 | 15 * ENERGY_LOCK_ONE | ENERGY_VIDEOS;

/// Was die Ein/Aus-Taste am Gehäuse tut
pub const BUTTON_ASK: u32 = 0;
pub const BUTTON_OFF: u32 = 1;
pub const BUTTON_DARK: u32 = 2;
pub const BUTTON_LOCK: u32 = 3;
pub const BUTTON_NOTHING: u32 = 4;
