// SPDX-License-Identifier: GPL-2.0-or-later
//! Tabellen als Textdatei (IDT): Spaltennamen, Arten, Tabelle mit Schlüssel, danach je Zeile ein Eintrag, alles mit Tabulatoren getrennt.
//! Zeichen, die dabei stören, stehen als andere Steuerzeichen da.
use crate::{code, pages, Column, Database, Fault, Field, Result};
use alloc::{format, rc::Rc, string::{String, ToString}, vec::Vec};

/// Tabulator, Zeilenende und Null, und was dafür in der Datei steht
const HIDDEN: [(char, char); 4] = [('\t', '\u{10}'), ('\r', '\u{11}'), ('\n', '\u{19}'), ('\0', '\u{15}')];
fn turned(text: &str, back: bool) -> String {
    text.chars().map(|c| HIDDEN.iter().find(|pair| if back { pair.1 == c } else { pair.0 == c }).map_or(c, |pair| if back { pair.0 } else { pair.1 })).collect()
}
fn bad(number: u16, what: &str) -> Fault {
    Fault::new(code::FUNCTION_FAILED, number, &["", what])
}
/// Inhalt der Datei und die Ströme, die in einen Ordner daneben gehören
pub fn export(database: &mut Database, name: &str) -> Result<(Vec<u8>, Vec<(String, Rc<Vec<u8>>)>)> {
    let page = database.page();
    if name == "_ForceCodepage" {
        return Ok((format!("\r\n\r\n{page}\t_ForceCodepage\r\n").into_bytes(), Vec::new()));
    }
    if !database.prepare(name) {
        return Err(bad(2228, name));
    }
    let (mut out, mut files) = (String::new(), Vec::new());
    let table = database.table(name).ok_or(Fault::plain(code::INVALID_TABLE))?;
    let line = |out: &mut String, cells: &[String]| {
        out.push_str(&cells.join("\t"));
        out.push_str("\r\n");
    };
    let columns: Vec<&Column> = table.columns.iter().filter(|column| !column.temporary).collect();
    line(&mut out, &columns.iter().map(|column| column.name.to_string()).collect::<Vec<_>>());
    line(&mut out, &columns.iter().map(|column| column.about()).collect::<Vec<_>>());
    let about = out.len();
    line(&mut out, &(page != 0).then(|| page.to_string()).into_iter().chain([name.to_string()]).chain(columns.iter().filter(|column| column.is_key()).map(|column| column.name.to_string())).collect::<Vec<_>>());
    for row in table.rows.values().filter(|row| !row.temporary) {
        let mut cells = Vec::new();
        let mut key = String::new();
        for (at, column) in table.columns.iter().enumerate().filter(|(_, column)| !column.temporary) {
            cells.push(match database.field(name, row, at) {
                Field::Data(data) => {
                    let file = format!("{key}.ibd");
                    files.push((file.clone(), data));
                    file
                }
                field => {
                    let text = field.to_text().unwrap_or_default();
                    if column.is_key() {
                        key = if key.is_empty() { text.clone() } else { format!("{key}.{text}") };
                    }
                    turned(&text, false)
                }
            });
        }
        line(&mut out, &cells);
    }
    // Ohne eigenen Zeichensatz nennt Windows seinen, sobald einer nötig ist.
    let page = if page == 0 && !out.is_ascii() {
        out.insert_str(about, "1252\t");
        1252
    } else {
        page
    };
    Ok((pages::write(page, &out), files))
}
/// `file` liest einen Strom aus dem Ordner daneben. Eine Tabelle, die es schon gibt, wird ersetzt. Der Fehler ist die Zeile, die nicht stimmt.
pub fn import(database: &mut Database, data: &[u8], file: &mut dyn FnMut(&str) -> Option<Vec<u8>>) -> core::result::Result<(), usize> {
    // Die ersten drei Zeilen sagen, in welchem Zeichensatz der Rest steht.
    let head = data.split(|&byte| byte == b'\n').nth(2).unwrap_or_default();
    let first = head.split(|&byte| byte == b'\t' || byte == b'\r').next().unwrap_or_default();
    let page = core::str::from_utf8(first).ok().and_then(|text| text.parse::<u32>().ok());
    let text = pages::read(page.unwrap_or(database.page()), data);
    let mut lines = text.split('\n').map(|line| line.trim_end_matches('\r'));
    let (names, kinds, about) = (lines.next().ok_or(1usize)?, lines.next().ok_or(2usize)?, lines.next().ok_or(3usize)?);
    let mut about = about.split('\t').skip(usize::from(page.is_some()));
    let name = about.next().filter(|name| !name.is_empty()).ok_or(3usize)?;
    if name == "_ForceCodepage" {
        database.set_page(page.unwrap_or(0));
        return Ok(());
    }
    if let (Some(page), 0) = (page, database.page()) {
        database.set_page(page);
    }
    // Die Zusammenfassung steht als Tabelle mit zwei Spalten da.
    if name == "_SummaryInformation" {
        return summary(database, lines).map_err(|_| 4);
    }
    let keys: Vec<&str> = about.collect();
    let mut columns = Vec::new();
    for (column, kind) in names.split('\t').zip(kinds.split('\t')) {
        let size: u16 = kind.get(1..).and_then(|size| size.parse().ok()).filter(|&size| size < 256).ok_or(2usize)?;
        let letter = kind.chars().next().unwrap_or(' ');
        let bits = match letter.to_ascii_lowercase() {
            's' | 'g' => Column::TEXT | Column::SHORT,
            'l' => Column::TEXT | Column::SHORT | Column::LOCAL,
            'i' | 'j' if size == 4 => 0,
            'i' | 'j' => Column::SHORT,
            'v' | 'o' => Column::TEXT,
            _ => return Err(2),
        };
        let nullable = if letter.is_ascii_uppercase() { Column::NULLABLE } else { 0 };
        let key = if keys.contains(&column) { Column::KEY } else { 0 };
        columns.push(Column { name: column.into(), kind: Column::VALID | bits | nullable | key | size, temporary: false });
    }
    // In der Datei stehen Schlüssel immer vorn.
    let count = columns.iter().take_while(|column| column.is_key()).count();
    if count == 0 || columns.iter().filter(|column| column.is_key()).count() != count {
        return Err(3);
    }
    database.drop_table(name);
    database.create_table(name, columns.clone(), false).map_err(|_| 3usize)?;
    for (number, line) in lines.enumerate().filter(|(_, line)| !line.is_empty()) {
        let wrong = number + 4;
        let mut fields = Vec::with_capacity(columns.len());
        for (text, column) in line.split('\t').zip(&columns) {
            let text = turned(text, true);
            fields.push(if column.is_data() && !text.is_empty() { Field::Data(Rc::new(file(&text).ok_or(wrong)?)) } else { Field::text(&text) });
        }
        database.insert(name, &fields, false).map_err(|_| wrong)?;
    }
    Ok(())
}
fn summary<'a>(database: &mut Database, lines: impl Iterator<Item = &'a str>) -> Result<()> {
    use crate::summary::{kind, Property, Summary};
    let mut summary = Summary::of(database);
    for line in lines {
        let Some((id, text)) = line.split_once('\t') else { continue };
        let Ok(id) = id.parse::<u32>() else { continue };
        let property = match kind(id) {
            Some(2 | 3) => text.parse().ok().map(Property::Int),
            Some(30) => Some(Property::Text(turned(text, true))),
            Some(64) => time(text).map(Property::Time),
            _ => None,
        };
        summary.set(id, property)?;
    }
    summary.save(database)
}
/// `2026/12/30 12:00:00` als FILETIME
fn time(text: &str) -> Option<u64> {
    let mut parts = text.split(['/', ' ', ':']).map(|part| part.parse::<i64>().ok());
    let mut next = || parts.next().flatten().filter(|&part| part < 10_000);
    let (year, month, day, hour, minute, second) = (next()?, next()?, next()?, next()?, next()?, next()?);
    if year < 1601 || !(1..=12).contains(&month) {
        return None;
    }
    // Tage seit 1601, das Jahr beginnt dafür im März.
    let (year, month) = if month > 2 { (year, month - 3) } else { (year - 1, month + 9) };
    let days = year * 365 + year / 4 - year / 100 + year / 400 + (month * 153 + 2) / 5 + day - 1 - 584_694;
    u64::try_from(((days * 24 + hour) * 60 + minute) * 60 + second).ok().map(|seconds| seconds * 10_000_000)
}
