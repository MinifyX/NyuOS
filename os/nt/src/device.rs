// SPDX-License-Identifier: GPL-2.0-or-later
//! Geräte für den Geräte-Manager: `SYSTEM_GEAR` und `NyuChangeDevice`

/// Ein Gerät. `key` bleibt gleich, solange es an derselben Stelle steckt. `id` hat unten den Hersteller, `class` ist die Art wie bei PCI
/// oder USB, `link` wie bei `CardRow`. `place` ist bei PCI Bus (ab Bit 8), Gerät (ab Bit 3) und Funktion, bei USB der Anschluss.
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct GearRow {
    pub key: [u32; 2],
    pub id: u32,
    pub class: u32,
    pub link: u32,
    pub place: u32,
    pub bus: u32,
    pub state: u32,
    pub flags: u32,
}
pub const GEAR_PCI: u32 = 0;
pub const GEAR_USB: u32 = 1;
pub const GEAR_PS2: u32 = 2;

/// Kein Treiber
pub const GEAR_UNKNOWN: u32 = 0;
pub const GEAR_WORKS: u32 = 1;
pub const GEAR_OFF: u32 = 2;
/// Ein Baustein, der keinen Treiber braucht
pub const GEAR_PART: u32 = 3;
/// Zeigt das Bild, das die Firmware eingerichtet hat
pub const GEAR_FIRMWARE: u32 = 4;
/// Steckt, antwortet aber nicht
pub const GEAR_SILENT: u32 = 5;
/// NyuOS kennt es, benutzt aber schon ein anderes
pub const GEAR_SPARE: u32 = 6;

/// Lässt sich ein- und ausschalten
pub const GEAR_SWITCH: u32 = 1;
pub const GEAR_KEYBOARD: u32 = 2;
pub const GEAR_MOUSE: u32 = 4;

/// Für `NyuChangeDevice`. Gesucht wird ohne `key`.
pub const GEAR_TURN_OFF: u32 = 0;
pub const GEAR_TURN_ON: u32 = 1;
pub const GEAR_SEARCH: u32 = 2;
