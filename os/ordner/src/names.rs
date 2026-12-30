// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen, Pfade, Reihenfolge und Größen
use crate::Path;
use alloc::{format, string::String, vec::Vec};
use core::cmp::Ordering;

const SLASH: u16 = b'\\' as u16;
const DOT: u16 = b'.' as u16;

pub fn units(text: &str) -> Path {
    text.encode_utf16().collect()
}
pub fn text(path: &[u16]) -> String {
    char::decode_utf16(path.iter().copied()).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect()
}
pub fn join(folder: &[u16], name: &[u16]) -> Path {
    let slash = if folder.last() == Some(&SLASH) { None } else { Some(SLASH) };
    folder.iter().copied().chain(slash).chain(name.iter().copied()).collect()
}
/// Letzter Teil, bei einem Laufwerk der ganze Pfad
pub fn name(path: &[u16]) -> &[u16] {
    let end = path.len() - usize::from(path.last() == Some(&SLASH));
    let start = path[..end].iter().rposition(|&unit| unit == SLASH).map_or(0, |at| at + 1);
    if end <= 2 { path } else { &path[start..end] }
}
/// Ordner darüber, über einem Laufwerk ist nichts.
pub fn parent(path: &[u16]) -> Option<Path> {
    let end = path.len() - usize::from(path.last() == Some(&SLASH));
    // Über einem Rechner im Netz (`\\nas`) ist auch nichts.
    let at = path[..end].iter().rposition(|&unit| unit == SLASH).filter(|&at| at > 1)?;
    Some(path[..if at == 2 { 3 } else { at }].to_vec())
}
/// Klein geschrieben, zum Vergleichen
pub fn folded(text: &[u16]) -> Vec<char> {
    char::decode_utf16(text.iter().copied()).flat_map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER).to_lowercase()).collect()
}
pub fn same(a: &[u16], b: &[u16]) -> bool {
    folded(a) == folded(b)
}
/// Liegt `path` in `folder` oder ist es selbst?
pub fn inside(folder: &[u16], path: &[u16]) -> bool {
    let folder = folded(folder.strip_suffix(&[SLASH]).unwrap_or(folder));
    folded(path).strip_prefix(folder.as_slice()).is_some_and(|rest| matches!(rest, [] | ['\\', ..]))
}
/// Wo `path` liegt, wenn `from` jetzt `to` heißt
pub fn relocated(path: &[u16], from: &[u16], to: &[u16]) -> Path {
    if inside(from, path) { [to, path.get(from.len()..).unwrap_or(&[])].concat() } else { path.to_vec() }
}
/// `Dokumente › Rechnungen`, vom nächsten bekannten Ordner aus. `homes` sind Pfade mit ihrem Namen.
pub fn origin(folder: &[u16], homes: &[(Path, String)]) -> String {
    let Some((home, title)) = homes.iter().filter(|home| inside(&home.0, folder)).max_by_key(|home| home.0.len()) else { return text(folder) };
    let rest = folder.get(home.len()..).unwrap_or(&[]);
    rest.split(|&unit| unit == SLASH).filter(|part| !part.is_empty()).fold(title.clone(), |all, part| format!("{all} › {}", text(part)))
}
/// Wo die Endung samt Punkt anfängt. Ein Ordner hat keine, und `.name` ist ein Name.
pub fn ending(name: &[u16], folder: bool) -> usize {
    name.iter().rposition(|&unit| unit == DOT).filter(|&at| at > 0 && !folder).unwrap_or(name.len())
}
/// Der erste freie Name nach dem Muster `Name (2).txt`, für eine Kopie im selben Ordner `Name - Kopie.txt`
pub fn free(name: &[u16], folder: bool, copy: bool, mut taken: impl FnMut(&[u16]) -> bool) -> Option<Path> {
    let (stem, end) = name.split_at(ending(name, folder));
    (1..10_000).map(|number| {
        let mark = match (copy, number) {
            (true, 1) => " - Kopie".into(),
            (true, _) => format!(" - Kopie ({number})"),
            _ => format!(" ({})", number + 1),
        };
        // Zu lange Namen verlieren vorn Platz, die Endung bleibt.
        let room = 255usize.saturating_sub(mark.len() + end.len());
        [&stem[..stem.len().min(room)], &units(&mark), end].concat()
    }).find(|name| !taken(name))
}
/// Darf eine Datei so heißen? Sonst der Grund.
pub fn check(name: &str) -> Result<(), &'static str> {
    let base = name.split('.').next().unwrap_or("").trim_end().to_uppercase();
    let device = matches!(base.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || base.strip_prefix("COM").or(base.strip_prefix("LPT")).is_some_and(|rest| matches!(rest.chars().next(), Some('1'..='9' | '¹' | '²' | '³')) && rest.chars().count() == 1);
    if name.is_empty() || name.chars().all(|c| c == '.' || c == ' ') {
        Err("Ein Name fehlt.")
    } else if name.chars().any(|c| c < ' ' || "\\/:*?\"<>|".contains(c)) {
        Err("Diese Zeichen gehen in einem Namen nicht:  \\ / : * ? \" < > |")
    } else if name.ends_with(['.', ' ']) {
        Err("Am Ende darf kein Punkt und kein Leerzeichen stehen.")
    } else if device {
        Err("Dieser Name gehört dem System.")
    } else if name.encode_utf16().count() > 255 {
        Err("Der Name ist zu lang.")
    } else {
        Ok(())
    }
}

/// Reihenfolge wie im Explorer: Groß und klein zählt nicht, `Bild 2` kommt vor `Bild 10`, `ä` steht bei `a`.
pub fn order(a: &[u16], b: &[u16]) -> Ordering {
    let (x, y) = (keys(a), keys(b));
    let (mut left, mut right) = (x.as_slice(), y.as_slice());
    loop {
        let (Some(&one), Some(&other)) = (left.first(), right.first()) else {
            return left.len().cmp(&right.len()).then_with(|| a.cmp(b));
        };
        if one.is_ascii_digit() && other.is_ascii_digit() {
            let number = |all: &[char]| {
                let count = all.iter().take_while(|c| c.is_ascii_digit()).count();
                let zeros = all[..count].iter().take_while(|&&c| c == '0').count().min(count - 1);
                (zeros, count)
            };
            let ((zero_a, end_a), (zero_b, end_b)) = (number(left), number(right));
            let (digits_a, digits_b) = (&left[zero_a..end_a], &right[zero_b..end_b]);
            let order = digits_a.len().cmp(&digits_b.len()).then_with(|| digits_a.cmp(digits_b));
            if order != Ordering::Equal {
                return order;
            }
            (left, right) = (&left[end_a..], &right[end_b..]);
        } else if one == other {
            (left, right) = (&left[1..], &right[1..]);
        } else {
            // Satzzeichen vor Ziffern vor Buchstaben
            let class = |c: char| if c.is_alphabetic() { 2 } else { u8::from(c.is_ascii_digit()) };
            return class(one).cmp(&class(other)).then(one.cmp(&other));
        }
    }
}
/// Klein und ohne die Punkte und Striche, die beim Sortieren nicht zählen
fn keys(name: &[u16]) -> Vec<char> {
    let mut all = Vec::with_capacity(name.len());
    for c in folded(name) {
        match c {
            'ä' | 'à' | 'á' | 'â' | 'ã' | 'å' => all.push('a'),
            'ö' | 'ò' | 'ó' | 'ô' | 'õ' => all.push('o'),
            'ü' | 'ù' | 'ú' | 'û' => all.push('u'),
            'è' | 'é' | 'ê' | 'ë' => all.push('e'),
            'ì' | 'í' | 'î' | 'ï' => all.push('i'),
            'ç' => all.push('c'),
            'ñ' => all.push('n'),
            'ß' => all.extend(['s', 's']),
            c => all.push(c),
        }
    }
    all
}

/// `1,2 MB`, höchstens drei Ziffern. Gerechnet wird wie bei Windows mit 1024.
pub fn size(bytes: u64) -> String {
    const UNITS: [&str; 7] = ["Bytes", "KB", "MB", "GB", "TB", "PB", "EB"];
    if bytes == 1 {
        return "1 Byte".into();
    }
    let (mut unit, mut scale) = (0, 1u64);
    while bytes / scale >= 1000 && unit + 1 < UNITS.len() {
        (unit, scale) = (unit + 1, scale * 1024);
    }
    let hundredths = (u128::from(bytes) * 100 / u128::from(scale)) as u64;
    let (whole, part) = (hundredths / 100, hundredths % 100);
    match (unit, whole) {
        (0, _) | (_, 100..) => format!("{whole} {}", UNITS[unit]),
        (_, 10..) => format!("{whole},{} {}", part / 10, UNITS[unit]),
        _ => format!("{whole},{part:02} {}", UNITS[unit]),
    }
}
/// Ganze Zahl mit Punkten: `12.345`
pub fn number(value: u64) -> String {
    let digits = format!("{value}");
    let mut all = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            all.push('.');
        }
        all.push(c);
    }
    all
}
pub fn tenths(value: u64) -> String {
    if value % 10 == 0 { format!("{}", value / 10) } else { format!("{},{}", value / 10, value % 10) }
}
/// Größe, wie sie auf der Packung steht: Arbeitsspeicher zählt in 1024er-Schritten, Datenträger in 1000ern.
pub fn rounded(bytes: u64, step: u64) -> String {
    let (mut unit, mut name) = (1, "Bytes");
    for next in ["KB", "MB", "GB", "TB"] {
        if bytes / unit < step {
            break;
        }
        (unit, name) = (unit * step, next);
    }
    let value = (u128::from(bytes) * 10 + u128::from(unit / 2)) / u128::from(unit);
    format!("{} {name}", if value >= 1000 { format!("{}", value / 10) } else { tenths(value as u64) })
}
