// SPDX-License-Identifier: GPL-2.0-or-later
//! Großschreibung, wie Windows sie für Namen und Vergleiche benutzt: immer ein Zeichen für ein Zeichen.

/// Groß wird nur, was klein geschrieben wieder dasselbe ergibt. So bleiben µ, ı, ſ und ς stehen, und zwei verschiedene Namen
/// gelten nie als derselbe. Georgisch kennt Windows nur in einer Form. Verglichen mit echtem Windows, dort fehlen nur noch
/// seltene neuere Schriften.
pub fn upper(unit: u16) -> u16 {
    if unit < 0x80 {
        return if unit.wrapping_sub(0x61) < 26 { unit - 0x20 } else { unit };
    }
    let Some(old) = char::from_u32(unit.into()).filter(|_| !(0x10d0..0x1100).contains(&unit)) else { return unit };
    let mut all = old.to_uppercase();
    match (all.next(), all.next()) {
        (Some(new), None) if new.to_lowercase().eq([old]) => u16::try_from(u32::from(new)).unwrap_or(unit),
        _ => unit,
    }
}
