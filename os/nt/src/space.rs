// SPDX-License-Identifier: GPL-2.0-or-later
//! Ab wann auf einem Laufwerk der Platz knapp wird. Mitteilung, „Dateien“, Einstellungen, „Speicherplatz“ und Admin Center halten sich alle daran.

/// Hier steht je Benutzer, was der Kernel gemeldet hat und was er nicht mehr melden soll.
pub const KEY: &str = r"Software\NyuOS\Speicher";
/// Mehrere Texte: Buchstaben der stummen Laufwerke, oder `ALL`
pub const MUTED: &str = "Nicht melden";
pub const ALL: &str = "*";
/// Was beim letzten Aufräumen von selbst verschwand, je Zeile Bytes und Dateien: Temporäres, Papierkorb, Browser. Der Kernel meldet es und löscht es.
pub const CLEANED: &str = "Aufgeräumt";

#[derive(Clone, Copy, PartialEq, PartialOrd, Debug)]
pub enum Room {
    Enough,
    /// Wird knapp
    Tight,
    /// Fast voll
    Full,
}
const GIGABYTE: u64 = 1 << 30;
/// Es zählt der Anteil, auf großen Laufwerken aber höchstens 50 und 10 GB. Sonst würde dort viel zu früh gewarnt.
pub fn room(free: u64, all: u64) -> Room {
    match () {
        _ if free < (all / 50).min(10 * GIGABYTE) => Room::Full,
        _ if free < (all / 10).min(50 * GIGABYTE) => Room::Tight,
        _ => Room::Enough,
    }
}
/// `told` ist die höchste schon gemeldete Stufe. Liefert die neue, und ob sie jetzt zu melden ist.
/// Vergessen wird sie erst, wenn wieder deutlich mehr frei ist. Sonst käme an der Grenze alle paar Minuten dasselbe.
pub fn step(told: Room, free: u64, all: u64) -> (Room, bool) {
    let now = room(free, all);
    match () {
        _ if now > told => (now, true),
        _ if room(free - free / 6, all) == Room::Enough => (Room::Enough, false),
        _ => (told, false),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rooms() {
        let big = 640 * GIGABYTE;
        for (free, all, expected) in [(412, 640, Room::Enough), (50, 640, Room::Enough), (49, 640, Room::Tight), (10, 640, Room::Tight), (9, 640, Room::Full), (11, 100, Room::Enough), (9, 100, Room::Tight),
            (1, 100, Room::Full), (0, 0, Room::Enough), (60, 16_000, Room::Enough)] {
            assert_eq!(room(free * GIGABYTE, all * GIGABYTE), expected, "{free} von {all}");
        }
        // Jede Stufe meldet sich einmal, auch wenn es an der Grenze hin und her geht.
        let mut told = Room::Enough;
        let mut count = |free: u64| { let (new, tell) = step(told, free * GIGABYTE, big); told = new; tell };
        assert_eq!([100, 49, 51, 49, 9, 11, 9, 59, 49, 61, 49, 5].map(&mut count), [false, true, false, false, true, false, false, false, false, false, true, true]);
    }
}
