// SPDX-License-Identifier: GPL-2.0-or-later
//! Konten ansehen und ändern: `NyuQueryAccounts` und `NyuChangeAccount`, ihre Bilder: `NyuQueryFace` und `NyuSetFace`
//!
//! Die Liste ist UTF-8, je Konto eine Zeile: Nummer, Administrator, mit Kennwort, gerade angemeldet (je 0 oder 1),
//! `Name/Ordner`. Ob es ein Kennwort gibt, erfahren nur die Einstellungen, für andere steht dort immer 1.
//! Sie bekommen auch die Zeilen „Kennwort“ mit Nummer und Tag der letzten Änderung, je Konto, bei dem der feststeht, dazu
//! „Anmeldebild“, „Eintippen“ und „Bestätigen“ mit den Werten von `ACCOUNT_VIEW`, `ACCOUNT_TYPING` und `ACCOUNT_PROVING`. Hat das
//! angemeldete Konto eine PIN, folgt „PIN“ mit Nummer, Länge, ob es nur Ziffern sind und ob danach noch die Eingabetaste kommt.
//!
//! Was nur ein Administrator darf, bestätigt vorher jemand auf einer Karte des Kernels. So lange wartet der Aufruf. Bei einem Nein
//! kommt `CANCELLED`.

/// Text: Name, `\0`, Kennwort. Ein leeres Kennwort heißt überall: ohne.
pub const ACCOUNT_ADD: u32 = 0;
pub const ACCOUNT_ADD_ADMIN: u32 = 1;
/// Text: der neue Name
pub const ACCOUNT_RENAME: u32 = 2;
pub const ACCOUNT_SET_ADMIN: u32 = 3;
pub const ACCOUNT_SET_USER: u32 = 4;
/// Text: altes Kennwort, `\0`, neues. Das alte zählt nur beim eigenen Konto.
pub const ACCOUNT_PASSWORD: u32 = 5;
/// Der Ordner bleibt liegen.
pub const ACCOUNT_REMOVE: u32 = 6;
/// Statt der Nummer: 0 alle Benutzer beim Anmelden zeigen, 1 nur den letzten, 2 keinen
pub const ACCOUNT_VIEW: u32 = 7;
/// Statt der Nummer: Muss „Ja“ eintippen (1), wer einem Programm ohne bekannten Hersteller Administratorrechte gibt? Einschalten geht ohne Karte.
pub const ACCOUNT_TYPING: u32 = 8;
/// Fragt den Besitzer auf Karten des Kernels nach dem Kennwort oder der alten PIN und dann nach einer neuen. Nur fürs eigene Konto,
/// und nur neben einem Kennwort (`PASSWORD_RESTRICTION`). Kein Programm sieht, was dort getippt wird.
pub const ACCOUNT_PIN: u32 = 9;
pub const ACCOUNT_PIN_REMOVE: u32 = 10;
/// Statt der Nummer: Bestätigt ein Administrator mit PIN oder Kennwort (1) oder nur mit einem Klick (0)?
pub const ACCOUNT_PROVING: u32 = 11;
/// Nur fürs eigene Konto, mit dem Text „1“ oder „0“: Kommt nach der PIN noch die Eingabetaste?
pub const ACCOUNT_ENTER: u32 = 12;
/// Seite des Bilds eines Kontos in Punkten, siehe `NyuSetFace`. Es ist quadratisch, gezeigt wird der Kreis darin.
pub const FACE_SIDE: usize = 160;
pub const FACE_PIXELS: usize = FACE_SIDE * FACE_SIDE;
/// So lang darf der Text höchstens sein.
pub const ACCOUNT_TEXT: usize = 1200;

/// Welcher Schlüssel es bei `NyuQueryGuard` sein soll. Für Daten, die bleiben: der des Kontos und der des Rechners
pub const GUARD_USER: u32 = 0;
pub const GUARD_MACHINE: u32 = 1;
/// Für den Arbeitsspeicher, nur bis zum Neustart: für dieses Programm allein, für alle, für dieses Konto
pub const GUARD_PROCESS: u32 = 2;
pub const GUARD_EVERYONE: u32 = 3;
pub const GUARD_LOGON: u32 = 4;
