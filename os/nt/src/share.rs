// SPDX-License-Identifier: GPL-2.0-or-later
//! Freigaben auf anderen Rechnern, für `NyuChangeShare` und `NyuQueryShares`.
//!
//! Jeder Benutzer hat seine eigenen Verbindungen. Auf `\\server\freigabe` kommt nur, wer sich dort vorher ausdrücklich angemeldet hat. Von
//! selbst meldet der Kernel niemanden irgendwo an.

/// Meldet an und verbindet. Der Text besteht aus Server, Freigabe, Benutzername, Domäne und Kennwort, getrennt durch Nullen. Ohne Freigabe
/// geht es nur um die Anmeldung, ohne Benutzernamen gilt die, die es schon gibt.
pub const SHARE_CONNECT: u32 = 1;
/// Dasselbe, aber verbunden wird erst beim ersten Zugriff. Dahinter steht noch, in welchem Netz das gilt, so wie `NyuQueryShares` es nennt.
pub const SHARE_REMEMBER: u32 = 2;
/// Trennt das Laufwerk mit diesem Buchstaben, sonst die Freigabe im Text (Server, Freigabe). Ohne Freigabe alles bei diesem Server.
pub const SHARE_LEAVE: u32 = 3;
/// Auch wenn dort noch Dateien offen sind
pub const SHARE_FORCE: u32 = 0x100;

/// Zustand einer Verbindung
pub const SHARE_WAITS: u32 = 0;
pub const SHARE_READY: u32 = 1;
pub const SHARE_LOST: u32 = 2;
