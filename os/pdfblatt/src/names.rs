// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen von Zeichen: Die Datei nennt sie „adieresis“ oder „Euro“ und meint damit ä und €.
static LETTERS: &str = include_str!("../daten/zeichen.txt");
static ENCODINGS: &str = include_str!("../daten/kodierungen.txt");
static CFF: &str = include_str!("../daten/cff.txt");
static WIDTHS: &str = include_str!("../daten/breiten.txt");
static SYMBOL: &str = include_str!("../daten/symbol.txt");
static ZAPF: &str = include_str!("../daten/zapf.txt");

pub const STANDARD: usize = 0;
pub const WINDOWS: usize = 1;
pub const MAC: usize = 2;
/// So viele Namen kennt jede Schrift im CFF-Format von selbst.
pub const CFF_COUNT: usize = 391;

/// 256 Namen, ein Punkt steht für keinen.
pub fn encoding(which: usize) -> impl Iterator<Item = &'static str> {
    ENCODINGS.lines().nth(which).unwrap_or("").split(' ')
}
pub fn cff(number: u16) -> &'static str {
    CFF.trim_end().split(' ').nth(number.into()).unwrap_or("")
}
/// Sucht in einer nach Namen sortierten Liste.
fn line(list: &'static str, name: &str) -> Option<&'static str> {
    let (mut low, mut high) = (0, list.len());
    while low < high {
        let middle = (low + high) / 2;
        let start = list[..middle].rfind('\n').map_or(0, |at| at + 1);
        let end = list[start..].find('\n').map_or(list.len(), |at| start + at);
        let (own, rest) = list[start..end].split_once(' ')?;
        match own.cmp(name) {
            core::cmp::Ordering::Equal => return Some(rest),
            core::cmp::Ordering::Less => low = end + 1,
            core::cmp::Ordering::Greater => high = start,
        }
    }
    None
}
pub fn letter(name: &str) -> Option<char> {
    // „a.sc“ sieht anders aus, ist aber ein a.
    let name = name.split('.').next().filter(|name| !name.is_empty())?;
    if let Some(found) = line(LETTERS, name) {
        return char::from_u32(u32::from_str_radix(found, 16).ok()?);
    }
    let digits = name.strip_prefix("uni").and_then(|rest| rest.get(..4)).or_else(|| name.strip_prefix('u').filter(|rest| rest.len() >= 4))?;
    char::from_u32(u32::from_str_radix(digits, 16).ok()?)
}
/// Breite in Tausendsteln für die Schriften, die nie beiliegen. `font`: 0 Helvetica, 2 Times, +1 fett, bei Times +2 kursiv
pub fn width(font: usize, name: &str) -> Option<f32> {
    line(WIDTHS, name)?.split(' ').nth(font)?.parse().ok()
}
/// Name, Breite und Zeichen in den beiden Symbolschriften
pub fn special(zapf: bool, code: u8) -> Option<(&'static str, f32, Option<char>)> {
    (if zapf { ZAPF } else { SYMBOL }).lines().find_map(|line| {
        let mut all = line.split(' ');
        if all.next()?.parse::<u8>().ok()? != code {
            return None;
        }
        let (name, width) = (all.next()?, all.next()?.parse().ok()?);
        Some((name, width, if zapf { char::from_u32(u32::from_str_radix(all.next()?, 16).ok()?) } else { letter(name) }))
    })
}
