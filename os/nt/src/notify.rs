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
