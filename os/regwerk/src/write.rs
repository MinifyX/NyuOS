// SPDX-License-Identifier: GPL-2.0-or-later
//! Änderungen zu Text: für Sicherungen und zum Ansehen
use crate::{Change, What, BINARY, EXPAND, LIST, LONG, NUMBER, TEXT};
use alloc::{format, string::{String, ToString}, vec::Vec};

/// Der Text darin, ohne die Null am Ende. `None`: Es ist keiner.
fn text(data: &[u8]) -> Option<String> {
    if data.len() % 2 != 0 {
        return None;
    }
    let units: Vec<u16> = data.chunks_exact(2).map(|pair| u16::from_le_bytes([pair[0], pair[1]])).collect();
    String::from_utf16(units.strip_suffix(&[0]).unwrap_or(&units)).ok()
}
fn hex(kind: u32, data: &[u8], from: usize) -> String {
    let mut out = if kind == BINARY { String::from("hex:") } else { format!("hex({kind:x}):") };
    let mut wide = from + out.len();
    for (at, byte) in data.iter().enumerate() {
        let last = at + 1 == data.len();
        out += &format!("{byte:02x}{}", if last { "" } else { "," });
        wide += 3;
        // Wie Windows bricht die Zeile bei etwa achtzig Zeichen um.
        if wide > 76 && !last {
            out += "\\\r\n  ";
            wide = 2;
        }
    }
    out
}
/// Eine Zeile wie in der Datei
pub fn line(what: &What) -> String {
    let named = |name: &str| if name.is_empty() { String::from("@") } else { format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")) };
    match what {
        What::Key | What::DropKey => String::new(),
        What::DropValue { name } => format!("{}=-", named(name)),
        What::Value { name, kind, data } => {
            let name = named(name);
            // Nur was beim Lesen genau so wieder herauskommt, steht als Text da.
            let plain = text(data).filter(|text| *kind == TEXT && data.ends_with(&[0, 0]) && !text.contains(|c: char| c.is_control()));
            match (plain, *kind, data.len()) {
                (Some(text), ..) => format!("{name}=\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\"")),
                (_, NUMBER, 4) => format!("{name}=dword:{:08x}", u32::from_le_bytes([data[0], data[1], data[2], data[3]])),
                _ => format!("{name}={}", hex(*kind, data, name.chars().count() + 1)),
            }
        }
    }
}
/// Eine ganze Datei. Gespeichert gehört sie als UTF-16 mit Kennzeichen davor.
pub fn write<'a>(changes: impl Iterator<Item = &'a Change>) -> String {
    let (mut out, mut here) = (String::from("Windows Registry Editor Version 5.00\r\n"), None::<&str>);
    for change in changes {
        let drop = change.what == What::DropKey;
        if drop || change.what == What::Key || here != Some(&change.key) {
            out += &format!("\r\n[{}{}]\r\n", if drop { "-" } else { "" }, change.key);
            here = (!drop).then_some(&change.key);
        }
        if !matches!(change.what, What::Key | What::DropKey) {
            out += &line(&change.what);
            out += "\r\n";
        }
    }
    out + "\r\n"
}
/// So heißt die Art eines Werts.
pub fn kind_name(kind: u32) -> &'static str {
    match kind {
        TEXT => "Text",
        EXPAND => "Text mit Variablen",
        BINARY => "Bytes",
        NUMBER => "Zahl",
        LIST => "Liste",
        LONG => "Große Zahl",
        _ => "Andere Art",
    }
}
/// Ein Wert, wie man ihn liest
pub fn shown(kind: u32, data: &[u8]) -> String {
    let number = |data: &[u8]| data.iter().rev().fold(0u64, |all, &byte| all << 8 | u64::from(byte));
    match (kind, data.len()) {
        (TEXT | EXPAND, 0) => "leerer Text".into(),
        (TEXT | EXPAND, _) => match text(data) {
            Some(text) if text.is_empty() => "leerer Text".into(),
            Some(text) => text.replace(['\r', '\n', '\0'], " "),
            None => hex_words(data),
        },
        (LIST, _) => text(data).map_or_else(|| hex_words(data), |text| text.split('\0').filter(|part| !part.is_empty()).collect::<Vec<_>>().join(", ")),
        (NUMBER, 4) | (LONG, 8) => {
            let number = number(data);
            if number < 10 { number.to_string() } else { format!("{number} (0x{number:x})") }
        }
        (_, 0) => "leer".into(),
        _ => hex_words(data),
    }
}
fn hex_words(data: &[u8]) -> String {
    let all: Vec<String> = data.iter().take(24).map(|byte| format!("{byte:02x}")).collect();
    let more = if data.len() > 24 { format!(" … {} Bytes", data.len()) } else { String::new() };
    all.join(" ") + &more
}
