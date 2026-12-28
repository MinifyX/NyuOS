// SPDX-License-Identifier: GPL-2.0-or-later
//! In welche Gruppe etwas gehört: nach Alter, Größe oder Anfangsbuchstabe. Die Gruppen stehen in der Reihenfolge ihrer Nummern.
use crate::names::folded;

pub const AGES: [&str; 6] = ["Heute", "Diese Woche", "Dieser Monat", "Dieses Jahr", "Älter", "Ohne Datum"];
pub const SIZES: [&str; 7] = ["Leer", "Bis 16 KB", "Bis 1 MB", "Bis 128 MB", "Bis 1 GB", "Bis 4 GB", "Über 4 GB"];
pub const LETTERS: [&str; 5] = ["0 – 9", "A – H", "I – P", "Q – Z", "Andere"];

/// Tag seit dem 1.1.1601, einem Montag, dazu Jahr und Monat, beides nach Ortszeit
pub type Day = (u64, u16, u16);
/// Was aus der Zukunft kommt, zählt wie heute.
pub fn age(day: Option<Day>, now: Day) -> usize {
    match day {
        None => 5,
        Some(day) if day.0 >= now.0 => 0,
        Some(day) if day.0 >= now.0 - now.0 % 7 => 1,
        Some(day) if (day.1, day.2) == (now.1, now.2) => 2,
        Some(day) if day.1 == now.1 => 3,
        _ => 4,
    }
}
pub fn size(bytes: u64) -> usize {
    [0, 16 << 10, 1 << 20, 128 << 20, 1 << 30, 4 << 30].iter().position(|&most| bytes <= most).unwrap_or(6)
}
pub fn letter(name: &[u16]) -> usize {
    // Umlaute stehen bei ihrem Buchstaben, wie beim Sortieren.
    match folded(name).first().map_or(' ', |&c| match c { 'ä' => 'a', 'ö' => 'o', 'ü' => 'u', c => c }) {
        '0'..='9' => 0,
        'a'..='h' => 1,
        'i'..='p' => 2,
        'q'..='z' => 3,
        _ => 4,
    }
}
