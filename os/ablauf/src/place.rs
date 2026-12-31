// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen und Pfade von Dateien, und welche Werte eine Datei mitbringt
use crate::{kind::sort_of, Bag};
use alloc::{format, string::String};
use aufgaben::time::{date, DAY};

/// Ordner und Name. Bei `C:\a` bleibt der Strich am Laufwerk.
pub fn split(path: &str) -> (&str, &str) {
    match path.trim_end_matches('\\').rfind('\\') {
        Some(at) if path[..at].ends_with(':') => (&path[..=at], &path[at + 1..]),
        Some(at) => (&path[..at], &path[at + 1..]),
        None => ("", path),
    }
}
pub fn join(folder: &str, name: &str) -> String {
    let folder = folder.trim_end_matches('\\');
    if name.is_empty() && !folder.ends_with(':') { folder.into() } else { format!("{folder}\\{name}") }
}
/// Endung ohne Punkt. `.git` ist keine.
pub fn ending(name: &str) -> &str {
    name.rsplit_once('.').filter(|parts| !parts.0.is_empty()).map_or("", |parts| parts.1)
}
pub fn is_same(one: &str, other: &str) -> bool {
    one.trim_end_matches('\\').to_lowercase() == other.trim_end_matches('\\').to_lowercase()
}
/// `written` und `now` gelten an der Wand, in Sekunden seit 1970.
pub fn describe(path: &str, size: u64, written: i64, now: i64) -> Bag {
    let (folder, name) = split(path);
    Bag::default().with("Datei", path).with("Name", name).with("Endung", ending(name)).with("Ordner", folder).with("Größe", size).with("Alter", ((now - written) / DAY).max(0)).with("Art", sort_of(ending(name)))
}
/// Diese Werte gibt es immer.
pub fn moment(now: i64) -> Bag {
    let (year, month, day) = date(now.div_euclid(DAY));
    let time = now.rem_euclid(DAY);
    Bag::default().with("Tag", format!("{year:04}-{month:02}-{day:02}")).with("Zeit", format!("{:02}:{:02}", time / 3600, time / 60 % 60))
}
pub fn month(time: i64) -> String {
    let (year, month, _) = date(time.div_euclid(DAY));
    format!("{year:04}-{month:02}")
}
/// Ein Name, den jedes Dateisystem nimmt
pub fn clean(name: &str) -> String {
    let clean: String = name.chars().map(|c| if c < ' ' || "\\/:*?\"<>|".contains(c) { '_' } else { c }).take(200).collect();
    let clean = clean.trim_start().trim_end_matches(['.', ' ']);
    let stem = clean.split('.').next().unwrap_or("").trim_end().to_ascii_lowercase();
    // Diese Namen gehören unter Windows Geräten.
    let device = ["con", "prn", "aux", "nul"].contains(&&stem[..]) || stem.len() == 4 && ["com", "lpt"].iter().any(|one| stem.starts_with(one)) && stem.ends_with(|c: char| c.is_ascii_digit());
    if clean.is_empty() || device { format!("_{clean}") } else { clean.into() }
}
/// `foto.jpg` wird zu `foto (2).jpg`.
pub fn numbered(name: &str, count: u32) -> String {
    let ending = ending(name);
    let stem = if ending.is_empty() { name } else { &name[..name.len() - ending.len() - 1] };
    format!("{stem} ({count}){}{ending}", if ending.is_empty() { "" } else { "." })
}
/// Der neue Name behält die Endung, sonst ginge die Datei danach nicht mehr auf.
pub fn renamed(wanted: &str, old: &str) -> String {
    let (name, ending) = (clean(wanted), ending(old));
    if ending.is_empty() || name.to_lowercase().ends_with(&format!(".{}", ending.to_lowercase())) { name } else { format!("{name}.{ending}") }
}
/// Wo ein Ordner unter einem anderen liegt, `None`: woanders
pub fn below<'a>(root: &str, folder: &'a str) -> Option<&'a str> {
    let root = root.trim_end_matches('\\');
    let rest = folder.get(root.len()..).filter(|_| folder[..root.len()].to_lowercase() == root.to_lowercase())?;
    (rest.is_empty() || rest.starts_with('\\')).then(|| rest.trim_matches('\\'))
}
