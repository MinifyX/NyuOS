// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeigt fremde Dokumente zum Ansehen: Word, Excel, PowerPoint, die Formate von LibreOffice, Markdown und Text. Gelesen wird in einem
//! eigenen Prozess ohne Rechte. Er schickt ein [`doc::Doc`], das nur noch aus Text, Flächen und Bildern besteht, und das Fenster zeichnet es.
//! Makros, Formeln und Verknüpfungen führt hier nichts aus.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;
#[cfg(test)]
extern crate std;

pub mod doc;
mod excel;
mod format;
mod open;
mod pack;
mod page;
mod slides;
mod store;
pub mod view;
mod word;
#[cfg(test)]
mod test;

pub use pack::{pack, unpack};
use alloc::vec::Vec;
use doc::Doc;

/// Liest ein Dokument. `None`: Es ist keins davon oder kaputt.
pub fn read(data: &[u8]) -> Option<Doc> {
    let mut store = store::Store::new(data)?;
    if store.has("xl/workbook.xml") {
        return excel::read(&mut store);
    }
    if store.has("ppt/presentation.xml") {
        return slides::read(&mut store);
    }
    if store.has("content.xml") {
        return open::read(&mut store);
    }
    word::read(&mut store)
}
/// Eine Tabelle aus einer Textdatei. Was die Spalten trennt, sagt die erste Zeile.
pub fn table(text: &str) -> Doc {
    let first = text.lines().next().unwrap_or("");
    let mark = [';', '\t', ','].into_iter().max_by_key(|&mark| (first.matches(mark).count(), mark == ';')).unwrap_or(';');
    let (mut rows, mut row, mut cell, mut quoted) = (Vec::new(), Vec::new(), alloc::string::String::new(), false);
    let mut letters = text.chars().peekable();
    let close = |cell: &mut alloc::string::String, row: &mut Vec<doc::Cell>| {
        if !cell.is_empty() {
            let right = cell.starts_with(|c: char| c.is_ascii_digit() || c == '-') && cell.chars().all(|c| c.is_ascii_digit() || matches!(c, '.' | ',' | '-' | '%' | ' ' | '€'));
            row.push(doc::Cell { column: row.len() as u32, text: cell.trim().chars().take(400).collect(), align: if right { doc::Align::Right } else { doc::Align::Left }, ..doc::Cell::default() });
        } else {
            row.push(doc::Cell { column: row.len() as u32, ..doc::Cell::default() });
        }
        cell.clear();
    };
    while let Some(c) = letters.next() {
        match c {
            '"' if quoted && letters.peek() == Some(&'"') => cell.extend(letters.next()),
            '"' if quoted || cell.is_empty() => quoted = !quoted,
            '\n' if !quoted => {
                close(&mut cell, &mut row);
                rows.push(doc::Row { number: rows.len() as u32, cells: core::mem::take(&mut row) });
            }
            '\r' if !quoted => {}
            _ if c == mark && !quoted => close(&mut cell, &mut row),
            _ => cell.push(c),
        }
    }
    if !cell.is_empty() || !row.is_empty() {
        close(&mut cell, &mut row);
        rows.push(doc::Row { number: rows.len() as u32, cells: row });
    }
    Doc::Sheets(alloc::vec![doc::Sheet { rows, ..doc::Sheet::default() }])
}
