// SPDX-License-Identifier: GPL-2.0-or-later
//! Tastaturen und ihre Layouts: `SYSTEM_LAYOUTS` und `NyuChangeLayout`

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct LayoutRow {
    /// `LAYOUT_BOARD`: eine angeschlossene Tastatur, `LAYOUT_MORE`: ein weiteres Layout zum Wechseln
    pub kind: u32,
    /// Unten der Hersteller, oben das Modell. 0 am alten Anschluss
    pub board: u32,
    /// `GEAR_USB` oder `GEAR_PS2`
    pub bus: u32,
    pub layout: u32,
    /// `LAYOUT_KNOWN`, `LAYOUT_LAST` und `LAYOUT_SAID`
    pub known: u32,
}
/// Dafür hat schon jemand ein Layout gewählt.
pub const LAYOUT_KNOWN: u32 = 1;
/// Auf dieser wurde zuletzt getippt.
pub const LAYOUT_LAST: u32 = 2;
/// Die Tastatur hat ihr Layout selbst gemeldet, gewählt hat noch niemand.
pub const LAYOUT_SAID: u32 = 4;
pub const LAYOUT_BOARD: u32 = 0;
pub const LAYOUT_MORE: u32 = 1;

/// Diese Tastatur benutzt ab jetzt dieses Layout.
pub const LAYOUT_SET: u32 = 0;
pub const LAYOUT_ADD: u32 = 1;
pub const LAYOUT_REMOVE: u32 = 2;
/// Nur auf Probe, gemerkt wird es nicht. `LAYOUT_BACK` nimmt es zurück.
pub const LAYOUT_TRY: u32 = 3;
pub const LAYOUT_BACK: u32 = 4;
