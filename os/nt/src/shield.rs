// SPDX-License-Identifier: GPL-2.0-or-later
//! Virenschutz: `NyuShieldWork` für den Dienst, `NyuQueryShield` und `NyuChangeShield` für die Einstellungen

/// Für `NyuShieldWork`. Der Dienst hat seine Signaturen gelesen: `number` verstanden, `offset` übersprungen, `length` Bytes im Speicher
pub const SHIELD_READY: u32 = 0;
/// Wartet auf eine Datei. `number` 1: nur auf eine, auf die gerade ein Start wartet. `result` bekommt zwei Werte, Nummer und Größe.
pub const SHIELD_WAIT: u32 = 1;
/// Liest aus der Datei `number` ab `offset` höchstens `SHIELD_PIECE` Bytes. `result` bekommt, wie viele es waren.
pub const SHIELD_READ: u32 = 2;
/// Das Ergebnis zur Datei `number`: `offset` ist eines von `SHIELD_CLEAN` bis `SHIELD_UNKNOWN`, der Text der Name des Funds.
pub const SHIELD_ANSWER: u32 = 3;
pub const SHIELD_CLEAN: u64 = 0;
pub const SHIELD_INFECTED: u64 = 1;
/// Ließ sich nicht prüfen
pub const SHIELD_UNKNOWN: u64 = 2;
pub const SHIELD_PIECE: usize = 1 << 16;

/// Für `NyuChangeShield`. `value` 1 = an, 0 = aus
pub const SHIELD_ON: u32 = 0;
/// Prüft jetzt: `value` ist eines von `SCAN_…`, bei `SCAN_FOLDER` nennt der Text den Ordner.
pub const SHIELD_SCAN: u32 = 1;
pub const SHIELD_STOP: u32 = 2;
/// Datei oder Ordner, in dem nichts geprüft wird. `value` 1 = dazu, 0 = weg
pub const SHIELD_EXCEPT: u32 = 3;
/// Holt die Datei `value` aus der Quarantäne zurück. Derselbe Inhalt gilt danach als erlaubt. Mit irgendeinem Text wird an ihrem Ort auch
/// sonst nichts mehr geprüft.
pub const SHIELD_RESTORE: u32 = 4;
/// Löscht sie endgültig.
pub const SHIELD_DELETE: u32 = 5;
/// Ordner schützen: `value` 1 = an, 0 = aus
pub const SHIELD_GUARD: u32 = 6;
/// Geschützter Ordner und Programm, das darin schreiben darf. `value` 1 = dazu, 0 = weg
pub const SHIELD_FOLDER: u32 = 7;
pub const SHIELD_PROGRAM: u32 = 8;

pub const SCAN_QUICK: u64 = 0;
pub const SCAN_ALL: u64 = 1;
pub const SCAN_FOLDER: u64 = 2;

/// Was der Text von `NyuQueryShield` nennt: je Zeile ein Wort und seine Angaben, dazwischen Tabulatoren.
///
/// - `Stand`: 0 aus, 1 an, aber der Dienst läuft nicht, 2 läuft. Dann Zahl der Signaturen, der übersprungenen und Bytes im Speicher
/// - `Prüfung`: 1, solange eine läuft, geprüfte Dateien, Funde, und wann die letzte fertig war (0: noch keine)
/// - `Ordnerschutz`: 0 oder 1. `Ordner`, `Programm`, `Ausnahme`: je ein Pfad
/// - `Haft`: Nummer, Zeit, Größe, Signatur, Pfad
/// - `Fund`: Zeit, wobei (`FOUND_…`), was geschah (`DONE_…`), Signatur, Pfad
///
/// Alles nach `Prüfung` sehen nur die Einstellungen und Administratoren.
pub const FOUND_START: u32 = 0;
pub const FOUND_LOAD: u32 = 1;
pub const FOUND_WRITTEN: u32 = 2;
pub const FOUND_SCAN: u32 = 3;
/// Am Verhalten erkannt: viele Dateien unlesbar gemacht, lange hohe Last ohne Fenster, sehr viele Geräte oder Ports angesprochen
pub const FOUND_CRYPT: u32 = 4;
pub const FOUND_BUSY: u32 = 5;
pub const FOUND_SPREAD: u32 = 6;

pub const DONE_KEPT: u32 = 0;
/// Ließ sich nicht wegschließen, startet aber nicht.
pub const DONE_BLOCKED: u32 = 1;
/// Gehört zu NyuOS und wurde nur gemeldet.
pub const DONE_TOLD: u32 = 2;
pub const DONE_RESTORED: u32 = 3;
pub const DONE_DELETED: u32 = 4;
/// Angehalten, und der Benutzer hat es beendet oder weiterlaufen lassen.
pub const DONE_ENDED: u32 = 5;
pub const DONE_LET: u32 = 6;
