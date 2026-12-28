// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Ereignisprotokoll: `NyuWriteEvent`, `NyuQueryEvents` und `NyuClearEvents`
//!
//! Lesen liefert UTF-8, je Eintrag eine Zeile, siehe die Kiste `ereignisse`. Welches Programm für wen schreibt, trägt der Kernel ein.

#[repr(C)]
#[derive(Clone, Copy, Debug, Default)]
pub struct EventHead {
    /// 2 für jedes Programm. In die Protokolle des Systems schreibt außer dem Kernel nur die Dienstverwaltung.
    pub channel: u32,
    /// Wie bei `ReportEvent`: 1 Fehler, 2 Warnung, 4 Hinweis, 8 und 16 Überwachung
    pub level: u32,
    pub id: u32,
    pub category: u32,
    /// 1, wenn der Eintrag den Benutzer nennen soll, für den das Programm gerade handelt
    pub named: u32,
    /// So viele Bytes haben die Texte: Quelle und dann jeder Text, UTF-8, jeder mit `\0` am Ende.
    pub text: u32,
    pub data: u32,
}
