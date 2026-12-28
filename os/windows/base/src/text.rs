// SPDX-License-Identifier: GPL-2.0-or-later
//! Texte: Umwandlung zwischen UTF-8 und UTF-16. Unsere "ANSI"-Zeichentabelle ist UTF-8,
//! wie man es auch unter Windows einstellen kann.

/// Länge eines mit 0 beendeten Textes.
///
/// # Safety
/// `text` muss gültig und beendet sein.
pub unsafe fn length<T: Copy + Default + PartialEq>(text: *const T) -> usize {
    let mut length = 0;
    while text.add(length).read_volatile() != T::default() {
        length += 1;
    }
    length
}

/// # Safety
/// Wie bei `length`. Leer bei einem Nullzeiger.
pub unsafe fn slice<'a, T: Copy + Default + PartialEq>(text: *const T) -> &'a [T] {
    if text.is_null() {
        return &[];
    }
    core::slice::from_raw_parts(text, length(text))
}

/// Zeichen aus UTF-8. Ungültiges wird zum Ersatzzeichen.
pub fn from_utf8(bytes: &[u8]) -> impl Iterator<Item = char> + '_ {
    bytes.utf8_chunks().flat_map(|part| {
        let bad = (!part.invalid().is_empty()).then_some('\u{fffd}');
        part.valid().chars().chain(bad)
    })
}
/// Text, den ein Programm einer Funktion auf "A" gibt. Ältere Programme meinen damit die westeuropäische Tabelle 1252,
/// ihr © ist ein einzelnes Byte. Was als UTF-8 nicht gültig ist, lesen wir deshalb so.
pub fn from_ansi(bytes: &[u8]) -> impl Iterator<Item = char> + '_ {
    bytes.utf8_chunks().flat_map(|part| part.valid().chars().chain(part.invalid().iter().map(|&byte| from_1252(byte))))
}
/// Zeichen 0x80 bis 0x9f in Tabelle 1252, 0 = nicht belegt
pub const SPECIAL: [u16; 32] = [0x20ac, 0, 0x201a, 0x192, 0x201e, 0x2026, 0x2020, 0x2021, 0x2c6, 0x2030, 0x160,
    0x2039, 0x152, 0, 0x17d, 0, 0, 0x2018, 0x2019, 0x201c, 0x201d, 0x2022, 0x2013, 0x2014, 0x2dc, 0x2122,
    0x161, 0x203a, 0x153, 0, 0x17e, 0x178];
pub fn from_1252(byte: u8) -> char {
    match byte {
        0x80..0xa0 if SPECIAL[usize::from(byte - 0x80)] != 0 => char::from_u32(SPECIAL[usize::from(byte - 0x80)].into()).unwrap_or('?'),
        _ => byte.into(),
    }
}
pub fn from_utf16(units: &[u16]) -> impl Iterator<Item = char> + '_ {
    char::decode_utf16(units.iter().copied()).map(|c| c.unwrap_or('\u{fffd}'))
}

/// Schreibt Einheiten nach `target` und liefert, wie viele es sind. `target` darf leer
/// sein, dann wird nur gezählt. `None`, wenn der Platz nicht reicht.
pub fn put<T: Copy>(units: impl Iterator<Item = T>, target: &mut [T]) -> Option<usize> {
    let mut count = 0;
    for unit in units {
        if !target.is_empty() {
            *target.get_mut(count)? = unit;
        }
        count += 1;
    }
    Some(count)
}
pub fn utf16(chars: impl Iterator<Item = char>) -> impl Iterator<Item = u16> {
    chars.flat_map(|c| {
        let mut buffer = [0; 2];
        let length = c.encode_utf16(&mut buffer).len();
        buffer.into_iter().take(length)
    })
}
pub fn utf8(chars: impl Iterator<Item = char>) -> impl Iterator<Item = u8> {
    chars.flat_map(|c| {
        let mut buffer = [0; 4];
        let length = c.encode_utf8(&mut buffer).len();
        buffer.into_iter().take(length)
    })
}
