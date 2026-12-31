// SPDX-License-Identifier: GPL-2.0-or-later
//! Text zu Änderungen, so wie `regedit` ihn liest
use crate::{split, Change, Sheet, What, EXPAND, LIST, NUMBER, ROOTS, TEXT};
use alloc::{format, string::String, vec::Vec};

/// Windows-1252 für 0x80 bis 0x9f, darüber ist es Latin-1.
const HIGH: [char; 32] = ['€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž', '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}', 'ž', 'Ÿ'];

fn old(bytes: &[u8]) -> String {
    bytes.iter().map(|&byte| if (0x80..0xa0).contains(&byte) { HIGH[usize::from(byte - 0x80)] } else { char::from(byte) }).collect()
}
/// Datei zu Text: UTF-16 oder UTF-8, sonst die alte Schreibweise von Windows
pub fn decode(bytes: &[u8]) -> String {
    let wide = |unit: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes[2..].chunks_exact(2).map(|pair| unit([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&units)
    };
    match bytes {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        [0xef, 0xbb, 0xbf, rest @ ..] => String::from_utf8_lossy(rest).into_owned(),
        _ => core::str::from_utf8(bytes).map_or_else(|_| old(bytes), String::from),
    }
}
/// Text in Anführungszeichen und alles dahinter. `None`: Er hört in dieser Zeile nicht auf.
fn quoted(text: &str) -> Option<(String, &str)> {
    let mut signs = text.strip_prefix('"')?.char_indices();
    let mut done = String::new();
    while let Some((at, c)) = signs.next() {
        match c {
            '"' => return Some((done, &text[at + 2..])),
            // Andere Zeichen hinter `\` nimmt auch Windows, wie sie sind.
            '\\' => match signs.next() {
                Some((_, 'n')) => done.push('\n'),
                Some((_, 'r')) => done.push('\r'),
                Some((_, c)) => done.push(c),
                None => return None,
            },
            c => done.push(c),
        }
    }
    None
}
fn units(text: &str) -> Vec<u8> {
    text.encode_utf16().chain([0]).flat_map(u16::to_le_bytes).collect()
}
/// `01,ab,ff` zu Bytes
fn bytes(text: &str) -> Option<Vec<u8>> {
    let text = text.trim().trim_end_matches(',');
    if text.trim().is_empty() {
        return Some(Vec::new());
    }
    text.split(',').map(|part| {
        let part = part.trim();
        (part.len() <= 2 && !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| u8::from_str_radix(part, 16).ok()).flatten()
    }).collect()
}
/// Was hinter dem `=` steht, ohne Text. `early`: Datei von Windows 95, dort sind auch Texte in Bytes je ein Zeichen.
fn value(text: &str, early: bool) -> Option<(u32, Vec<u8>)> {
    let (kind, rest) = text.split_once(':')?;
    let kind = kind.trim().to_ascii_lowercase();
    if kind == "dword" {
        let rest = rest.trim();
        let good = (1..=8).contains(&rest.len()) && rest.bytes().all(|byte| byte.is_ascii_hexdigit());
        return good.then(|| u32::from_str_radix(rest, 16).ok()).flatten().map(|number| (NUMBER, number.to_le_bytes().into()));
    }
    let number = match kind.strip_prefix("hex")? {
        "" => 3,
        inner => u32::from_str_radix(inner.strip_prefix('(')?.strip_suffix(')')?, 16).ok()?,
    };
    let mut data = bytes(rest)?;
    if early && matches!(number, TEXT | EXPAND | LIST) {
        data = old(&data).encode_utf16().flat_map(u16::to_le_bytes).collect();
    }
    Some((number, data))
}
/// Ein Kommentar hinter einem Wert. In Anführungszeichen steckt hier keiner mehr.
fn bare(text: &str) -> &str {
    text.split(';').next().unwrap_or("").trim()
}

/// Liest die Datei. `None`: Das ist keine `.reg`, denn der Kopf fehlt.
pub fn read(data: &[u8]) -> Option<Sheet> {
    let text = decode(data);
    let mut sheet = Sheet { lines: text.split('\n').map(|line| line.strip_suffix('\r').unwrap_or(line).into()).collect(), ..Sheet::default() };
    if sheet.lines.last().is_some_and(String::is_empty) {
        sheet.lines.pop();
    }
    let lines = &sheet.lines;
    let head = lines.iter().position(|line| !line.trim().is_empty())?;
    let early = match lines[head].trim() {
        "Windows Registry Editor Version 5.00" => false,
        "REGEDIT4" => true,
        _ => return None,
    };
    let (mut key, mut at) = (None::<String>, head + 1);
    while at < lines.len() {
        let (start, line) = (at, lines[at].trim());
        at += 1;
        if line.is_empty() || line.starts_with(';') {
            continue;
        }
        if let Some(inner) = line.strip_prefix('[') {
            key = None;
            let Some(end) = inner.rfind(']') else {
                sheet.troubles.push((start, "Hier fehlt eine Klammer am Ende."));
                continue;
            };
            let (drop, name) = inner[..end].strip_prefix('-').map_or((false, &inner[..end]), |name| (true, name));
            let name = name.trim_end_matches('\\');
            let Some((root, rest)) = split(name).filter(|(_, rest)| !rest.split('\\').any(|part| part.is_empty()) || rest.is_empty()) else {
                sheet.troubles.push((start, "Diesen Teil der Registry gibt es nicht."));
                continue;
            };
            let root = ROOTS.iter().find(|one| one.2 == root).map_or("", |one| one.0);
            let full = if rest.is_empty() { String::from(root) } else { format!("{root}\\{rest}") };
            if rest.is_empty() && drop {
                sheet.troubles.push((start, "Ein ganzer Hauptbereich lässt sich nicht löschen."));
                continue;
            }
            sheet.changes.push(Change { key: full.clone(), what: if drop { What::DropKey } else { What::Key }, lines: start..at });
            // Unter einem gelöschten Schlüssel gilt nichts mehr.
            key = (!drop).then_some(full);
            continue;
        }
        let (name, rest) = if let Some(rest) = line.strip_prefix('@') {
            (Some(String::new()), rest)
        } else if let Some((name, rest)) = quoted(line) {
            (Some(name), rest)
        } else {
            (None, "")
        };
        let given = name.zip(rest.trim_start().strip_prefix('=')).map(|(name, rest)| (name, String::from(rest.trim_start())));
        let Some((name, mut given)) = given else {
            sheet.troubles.push((start, "Diese Zeile sagt nichts, was die Registry kennt."));
            continue;
        };
        let what = if given.starts_with('"') {
            // Ein Text darf über mehrere Zeilen gehen.
            let mut found = quoted(&given).map(|(text, rest)| (text, bare(rest).is_empty()));
            let mut more = at;
            while found.is_none() && more < lines.len() && more - start < 4096 {
                given.push_str("\r\n");
                given.push_str(&lines[more]);
                more += 1;
                found = quoted(&given).map(|(text, rest)| (text, bare(rest).is_empty()));
            }
            match found {
                Some((text, true)) => {
                    at = more;
                    Some(What::Value { name, kind: TEXT, data: units(&text) })
                }
                _ => None,
            }
        } else {
            // `\` am Ende: Es geht in der nächsten Zeile weiter.
            let mut all = String::from(bare(&given));
            while all.ends_with('\\') && at < lines.len() {
                all.pop();
                all.push_str(bare(&lines[at]));
                at += 1;
            }
            if all == "-" { Some(What::DropValue { name }) } else { value(&all, early).map(|(kind, data)| What::Value { name, kind, data }) }
        };
        match (what, &key) {
            (None, _) => sheet.troubles.push((start, "Der Wert ist nicht richtig geschrieben.")),
            (_, None) => sheet.troubles.push((start, "Zu dieser Zeile fehlt der Schlüssel darüber.")),
            (Some(what), Some(key)) => sheet.changes.push(Change { key: key.clone(), what, lines: start..at }),
        }
    }
    Some(sheet)
}
