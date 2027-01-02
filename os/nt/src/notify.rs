// SPDX-License-Identifier: GPL-2.0-or-later
//! Mitteilungen von Programmen für `NyuNotify`. Wie das Programm heißt und welches Symbol daneben steht, bestimmt der Kernel.

/// Mitteilung im Namen eines eigenen Fensters. `value` ist die Nachricht, die es bei einem Klick bekommt, `id` steht mit darin.
/// Sie kommt über die Warteschlange des Threads, Bits 32 bis 63 von `message` sind das Handle des Fensters.
pub const NOTIFY_SHOW: u32 = 1;
/// Nimmt sie zurück, `window` und `id` wie beim Zeigen.
pub const NOTIFY_HIDE: u32 = 2;
/// Stellt das Programm mit dem Pfad in `title` für `value` Minuten stumm, 0 = nicht mehr, `u32::MAX` = für immer. Das darf nur das Programm vorn.
pub const NOTIFY_MUTE: u32 = 3;
/// „Nicht stören“ bis zum nächsten Morgen, wenn `value` 1 ist, sonst aus. Auch das darf nur das Programm vorn.
pub const NOTIFY_QUIET: u32 = 4;
/// Zusatz zu `NOTIFY_SHOW`: Die Nachricht ist aufgebaut wie ab `NOTIFYICON_VERSION_4`.
pub const NOTIFY_MODERN: u32 = 0x100;
/// Ebenso: Kann sie nicht sofort erscheinen, soll es sie gar nicht geben.
pub const NOTIFY_NOW: u32 = 0x200;
/// Ebenso: ohne Klang
pub const NOTIFY_SILENT: u32 = 0x800;
/// Zusatz zu `NOTIFY_HIDE`: Auch in der Liste steht sie nicht mehr.
pub const NOTIFY_FORGET: u32 = 0x400;

/// Symbole im Infobereich für `NyuTray`, jedes gehört zu einem eigenen Fenster und hat darin die Nummer `id`. Anlegen und ändern ist dasselbe.
/// `flags` sagt, was davon neu ist. Das Bild hat `TRAY_SIDE` mal `TRAY_SIDE` Punkte mit der Durchsichtigkeit oben, ohne eines gilt das des Programms.
pub const TRAY_SET: u32 = 1;
pub const TRAY_DROP: u32 = 2;
/// Die Tasten sollen zurück in den Infobereich, siehe `NIM_SETFOCUS`.
pub const TRAY_FOCUS: u32 = 3;
/// Schreibt nach `place`, wo es liegt: links, oben, rechts, unten in Punkten. Ist die Übersicht zu, gilt der Pfeil.
pub const TRAY_PLACE: u32 = 4;
/// The same call for the taskbar. Is the calling program pinned (`place[0]`), and may it ask for that (`place[1]`)?
pub const TRAY_PINNED: u32 = 5;
/// It wants to be pinned. Waits for the answer of the user, `place[0]` is 1 if it is pinned afterwards.
pub const TRAY_PIN: u32 = 6;
/// `tip` is the AppUserModelID it gave itself.
pub const TRAY_NAME: u32 = 7;
pub const TRAY_SIDE: u32 = 48;
/// Zusätze zu `TRAY_SET`
pub const TRAY_MESSAGE: u32 = 1;
pub const TRAY_ICON: u32 = 2;
pub const TRAY_TIP: u32 = 4;
/// Es ist verborgen.
pub const TRAY_HIDDEN: u32 = 8;
/// Fassung aus `NIM_SETVERSION`, 0, 3 oder 4
pub const TRAY_VERSION: u32 = 16;
pub const TRAY_KNOWN: u32 = 0x1f | 7 << TRAY_VERSION;
