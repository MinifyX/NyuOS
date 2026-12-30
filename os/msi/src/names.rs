// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Verbunddatei erlaubt nur 31 Zeichen je Name. Der Installer packt deshalb zwei gewöhnliche Zeichen in eines aus einem Bereich,
//! den sonst niemand benutzt, und stellt Tabellen ein eigenes Zeichen voran.
use alloc::{string::String, vec::Vec};

const PAIR: u32 = 0x3800;
const SINGLE: u32 = 0x4800;
const TABLE: u32 = 0x4840;
const LETTERS: &[u8; 64] = b"0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz._";

fn number(unit: u16) -> Option<u32> {
    LETTERS.iter().position(|&letter| u16::from(letter) == unit).map(|at| at as u32)
}
/// Ein Ordner heißt so, wie er heißt.
pub fn folder(name: &str) -> Option<verbund::Name> {
    let units: Vec<u16> = name.encode_utf16().collect();
    if units.is_empty() { None } else { verbund::Name::new(&units).ok() }
}
/// So heißt ein Strom in der Datei. `None`, wenn der Name nicht hineinpasst.
pub fn packed(name: &str, is_table: bool) -> Option<verbund::Name> {
    // Bekannte Ströme aller Verbunddateien, etwa die Zusammenfassung
    if name.starts_with('\u{5}') && !is_table {
        return folder(name);
    }
    let units: Vec<u16> = name.encode_utf16().collect();
    let mut out: Vec<u16> = if is_table { [TABLE as u16].into() } else { Vec::new() };
    let mut at = 0;
    while let Some(&unit) = units.get(at) {
        at += 1;
        out.push(match (number(unit), units.get(at).and_then(|&next| number(next))) {
            (Some(first), Some(second)) => {
                at += 1;
                (PAIR + first + (second << 6)) as u16
            }
            (Some(first), None) => (SINGLE + first) as u16,
            _ => unit,
        });
    }
    if out.is_empty() { None } else { verbund::Name::new(&out).ok() }
}
/// Der gewöhnliche Name, und ob es eine Tabelle ist
pub fn plain(name: &[u16]) -> (String, bool) {
    let (is_table, rest) = match name.split_first() {
        Some((&first, rest)) if u32::from(first) == TABLE => (true, rest),
        _ => (false, name),
    };
    let letter = |value: u32| u16::from(LETTERS[value as usize & 63]);
    let mut out = Vec::with_capacity(2 * rest.len());
    for &unit in rest {
        match u32::from(unit) {
            wide @ PAIR..SINGLE => out.extend([letter(wide - PAIR), letter((wide - PAIR) >> 6)]),
            wide @ SINGLE..TABLE => out.push(letter(wide - SINGLE)),
            _ => out.push(unit),
        }
    }
    (String::from_utf16_lossy(&out), is_table)
}
