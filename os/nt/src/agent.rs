// SPDX-License-Identifier: GPL-2.0-or-later
//! KI-Agenten: `action` für `NyuChangeAgent`. Den Text dazu liest und schreibt `netz::agent::Rules`.

/// Legt einen an und startet ihn. Dafür fragt der Kernel den Benutzer.
pub const AGENT_ADD: u32 = 0;
/// Neue Angaben für `number`. Gefragt wird nur, wenn er damit mehr darf.
pub const AGENT_SET: u32 = 1;
/// Beendet und vergisst ihn. Sein eigener Ordner bleibt.
pub const AGENT_REMOVE: u32 = 2;
/// Beendet alles, was in seinem Raum läuft.
pub const AGENT_STOP: u32 = 3;
pub const AGENT_STOP_ALL: u32 = 4;
/// Startet ihn in einem neuen Tab der Konsole.
pub const AGENT_START: u32 = 5;
/// Größter Text für `NyuChangeAgent` in Bytes
pub const AGENT_TEXT: usize = 1 << 16;
