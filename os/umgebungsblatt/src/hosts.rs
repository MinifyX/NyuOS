// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest und schreibt die Hosts-Datei. Geändert wird immer nur die eine Zeile, alles andere bleibt Zeichen für Zeichen, wie es war.
use crate::state::Row;
use alloc::{format, string::String, vec::Vec};
use core::net::IpAddr;

/// Ein Name, nach dem ein Programm fragen kann. Umlaute stehen dort in ihrer Schreibweise mit `xn--`.
pub fn is_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    name.len() <= 253 && name.split('.').all(|part| !part.is_empty() && part.len() <= 63 && !part.starts_with('-') && !part.ends_with('-') && part.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-' || c == b'_'))
        && name.parse::<IpAddr>().is_err()
}
/// Adresse, Namen und Notiz einer Zeile. Mit `#` davor ist sie aus. `None` bei einem Kommentar oder einer leeren Zeile
fn read(line: &str) -> Option<Row> {
    let line = line.trim_start_matches('\u{feff}').trim();
    let (on, rest) = match line.strip_prefix('#') {
        Some(rest) => (false, rest.trim_start()),
        None => (true, line),
    };
    let (entry, note) = rest.split_once('#').unwrap_or((rest, ""));
    let mut words = entry.split_ascii_whitespace();
    let address = words.next().filter(|word| word.parse::<IpAddr>().is_ok())?;
    let names: Vec<&str> = words.collect();
    if names.is_empty() || !names.iter().all(|name| is_name(name)) {
        return None;
    }
    Some(Row { id: 0, on, name: names.join(" "), value: address.into(), note: note.trim().into() })
}
fn write(row: &Row) -> String {
    let note = if row.note.is_empty() { String::new() } else { format!(" # {}", row.note) };
    format!("{}{}\t{}{note}", if row.on { "" } else { "# " }, row.value, row.name)
}
/// Alle Einträge, ihre Kennzahl ist die Zeile von 1 an.
pub fn rows(text: &str) -> Vec<Row> {
    text.split('\n').enumerate().filter_map(|(at, line)| Some(Row { id: at as u32 + 1, ..read(line)? })).collect()
}
/// Die Datei mit diesem Eintrag statt der Zeile `id`. Mit 0 kommt er ans Ende, ohne Eintrag fällt die Zeile weg.
pub fn with(text: &str, id: u32, row: Option<&Row>) -> String {
    let end = if text.contains("\r\n") || !text.contains('\n') { "\r\n" } else { "\n" };
    if id == 0 {
        let Some(row) = row else { return text.into() };
        let gap = if text.is_empty() || text.ends_with('\n') { "" } else { end };
        return format!("{text}{gap}{}{end}", write(row));
    }
    let mut all = String::new();
    for (at, line) in text.split_inclusive('\n').enumerate() {
        if at as u32 + 1 != id {
            all += line;
        } else if let Some(row) = row {
            all += &write(row);
            all += &line[line.trim_end_matches(['\r', '\n']).len()..];
        }
    }
    all
}
