// SPDX-License-Identifier: GPL-2.0-or-later
//! Transformationen: was an einer Datenbank anders sein soll, als eigene kleine Datei. Sie hat eigene Texte, und je Tabelle einen Strom.
//! Vor jeder Zeile steht eine Maske: 0 löscht, Bit 0 fügt eine ganze Zeile ein, sonst nennt jedes Bit eine geänderte Spalte.
//! Tabellen mit mehr als 16 Spalten beginnen mit einer 7 und haben Masken mit vier Bytes.
use crate::{base::{self, Cell, Row, BOTH}, code, names, pool::Pool, summary::{self, Property, Summary}, view::View, Column, Database, Fault, Field, Result};
use alloc::{collections::BTreeMap, format, rc::Rc, string::{String, ToString}, sync::Arc, vec::Vec};
use verbund::{Document, Kind, Setup, Size, Source, ROOT};

/// Fehler, die ein Aufrufer übergehen kann
pub const ADD_ROW: u32 = 1;
pub const DELETE_ROW: u32 = 2;
pub const ADD_TABLE: u32 = 4;
pub const DELETE_TABLE: u32 = 8;
pub const UPDATE_ROW: u32 = 16;
pub const PAGE: u32 = 32;
const WIDE_ROWS: u16 = 7;
const NARROW: usize = 16;

fn failure(database: &Database, number: u16, table: &str) -> Fault {
    Fault::new(code::INSTALL_TRANSFORM_FAILURE, number, &[&database.name, "", table])
}
/// Liest die Werte einer Zeile hintereinander.
struct Reader<'a> {
    data: &'a [u8],
    transform: &'a Database,
}
impl Reader<'_> {
    fn number(&mut self, size: usize) -> Option<u32> {
        let (part, rest) = (self.data.get(..size)?, &self.data[size..]);
        self.data = rest;
        Some(part.iter().rev().fold(0, |all, &byte| all << 8 | u32::from(byte)))
    }
    fn mask(&mut self, wide: bool) -> Option<u32> {
        self.number(if wide { 4 } else { 2 })
    }
    /// Bei Strömen steht nur da, ob es einen gibt.
    fn field(&mut self, column: &Column) -> Option<(Field, bool)> {
        let value = self.number(column.width(self.transform.is_wide()))?;
        Some(if column.is_data() {
            (Field::Null, value != 0)
        } else if value == 0 {
            (Field::Null, false)
        } else if column.is_text() {
            (Field::text(self.transform.text(value)), false)
        } else if column.is_long() {
            (Field::Int((value ^ 1 << 31) as i32), false)
        } else {
            (Field::Int(value as i32 - 0x8000), false)
        })
    }
}
type Layout = BTreeMap<String, BTreeMap<i32, Column>>;

/// Wendet `transform` an. `ignore` sagt, welche Fehler nicht zählen.
pub fn apply(database: &mut Database, transform: &Database, ignore: u32) -> Result<()> {
    if transform.page() != database.page() && transform.page() != 0 {
        if database.page() != 0 && ignore & PAGE == 0 {
            return Err(failure(database, 2256, ""));
        }
        database.set_page(transform.page());
    }
    let text = |size: u16| Column { name: "".into(), kind: Column::TEXT | Column::SHORT | size, temporary: false };
    let number = Column { name: "".into(), kind: Column::SHORT | 2, temporary: false };
    // Erst die Tabellen selbst
    let (mut dropped, mut added) = (Vec::new(), Vec::new());
    let data = transform.raw_table("_Tables");
    let mut reader = Reader { data: &data, transform };
    while let Some(mask) = reader.mask(false) {
        let Some((name, _)) = reader.field(&text(64)) else { break };
        let name = name.to_text().unwrap_or_default();
        let exists = database.prepare(&name);
        if mask & 1 == 0 {
            if !exists && ignore & DELETE_TABLE == 0 {
                return Err(failure(database, 2253, &name));
            }
            dropped.push(name);
        } else {
            if exists && ignore & ADD_TABLE == 0 {
                return Err(failure(database, 2252, &name));
            }
            if !exists {
                added.push(name);
            }
        }
    }
    dropped.iter().for_each(|name| database.drop_table(name));
    // Dann ihre Spalten
    let mut layout: Layout = added.iter().map(|name| (name.clone(), BTreeMap::new())).collect();
    let data = transform.raw_table("_Columns");
    let mut reader = Reader { data: &data, transform };
    while let Some(mask) = reader.mask(false) {
        let (Some((table, _)), Some((at, _))) = (reader.field(&text(64)), reader.field(&number)) else { break };
        let (table, at) = (table.to_text().unwrap_or_default(), at.to_int().unwrap_or(0));
        let (mut name, mut kind) = (None, None);
        if mask & 1 != 0 || mask & 4 != 0 {
            name = reader.field(&text(64)).and_then(|(name, _)| name.to_text());
        }
        if mask & 1 != 0 || mask & 8 != 0 {
            kind = reader.field(&number).and_then(|(kind, _)| kind.to_int());
        }
        if let (Some(name), Some(kind), true) = (name, kind, mask & 1 != 0) {
            let columns = layout.entry(table).or_default();
            // Bei einer neuen Tabelle fehlt die Nummer, dort zählt die Reihenfolge.
            let at = if at > 0 { at } else { columns.last_key_value().map_or(1, |last| last.0 + 1) };
            columns.insert(at, Column { name: name.as_str().into(), kind: kind as u16, temporary: false });
        }
    }
    for (name, columns) in layout {
        if added.contains(&name) {
            let columns: Vec<Column> = columns.into_values().collect();
            if columns.first().is_none_or(|column| !column.is_key()) {
                return Err(failure(database, 2219, &name));
            }
            database.create_table(&name, columns, false)?;
        } else if database.prepare(&name) {
            for column in columns.into_values() {
                let known = database.table(&name).is_some_and(|table| table.column(&column.name).is_some());
                if !known {
                    database.add_column(&name, column);
                }
            }
        }
    }
    for name in transform.raw_names() {
        if !name.starts_with("_String") && name != "_Tables" && name != "_Columns" && database.prepare(&name) {
            rows(database, transform, &name, ignore)?;
        }
    }
    // Ströme ohne Zeile, etwa ein Kabinett im Paket
    for name in transform.stream_names() {
        if !name.starts_with('\u{5}') {
            let is_cell = name.split_once('.').is_some_and(|(table, _)| database.prepare(table));
            if !is_cell {
                database.set_stream(name, transform.stream(name))?;
            }
        }
    }
    Ok(())
}
fn rows(database: &mut Database, transform: &Database, name: &str, ignore: u32) -> Result<()> {
    let Some(table) = database.table(name) else { return Ok(()) };
    let (keys, columns) = (table.keys(), table.columns.iter().filter(|column| !column.temporary).cloned().collect::<Vec<_>>());
    let data = transform.raw_table(name);
    let mut reader = Reader { data: &data, transform };
    let wide = columns.len() > NARROW;
    if wide && reader.number(2) != Some(WIDE_ROWS.into()) {
        return Err(failure(database, 2219, name));
    }
    while let Some(mask) = reader.mask(wide) {
        let new = mask & 1 != 0;
        let count = if new { ((mask >> 8) as usize).min(columns.len()) } else { columns.len() };
        let mut fields: Vec<(usize, Field, bool)> = Vec::new();
        for (at, column) in columns.iter().enumerate().take(count) {
            if new || at < keys || mask & 1 << at != 0 {
                let Some((field, is_data)) = reader.field(column) else { return Err(failure(database, 2219, name)) };
                fields.push((at, field, is_data));
            }
        }
        let mut key = Vec::new();
        for (column, (_, field, _)) in columns.iter().zip(&fields).take(keys) {
            key.push(database.cell(column, field).unwrap_or(Cell::Null));
        }
        // Ein Strom heißt nach Tabelle und Schlüssel.
        for (_, field, is_data) in &mut fields {
            if *is_data {
                *field = transform.stream(&database.stream_name(name, &key)).map_or(Field::Null, Field::Data);
            }
        }
        let old = database.table(name).and_then(|table| table.find(&key));
        let changes: Vec<(usize, Field)> = fields.iter().filter(|field| field.0 >= keys).map(|(at, field, _)| (*at, field.clone())).collect();
        match (mask, old) {
            (0, Some(number)) => database.delete(name, number)?,
            (0, None) if ignore & DELETE_ROW == 0 => return Err(failure(database, 2251, name)),
            (0, None) => {}
            (_, Some(_)) if new && ignore & ADD_ROW == 0 => return Err(failure(database, 2250, name)),
            (_, Some(number)) => database.update(name, number, &changes)?,
            (_, None) if new => {
                let fields: Vec<Field> = fields.into_iter().map(|field| field.1).collect();
                database.insert(name, &fields, false).map_err(|_| failure(database, 2250, name))?;
            }
            (_, None) if ignore & UPDATE_ROW == 0 => return Err(failure(database, 2254, name)),
            _ => {}
        }
    }
    Ok(())
}

/// Eine Transformation, die gerade entsteht
struct Writer {
    pool: Pool,
    uses: BTreeMap<u32, u32>,
    /// Werte ohne feste Breite, denn die steht erst fest, wenn alle Texte da sind
    tables: Vec<(String, Vec<(Part, u32)>)>,
    streams: Vec<(String, Rc<Vec<u8>>)>,
}
#[derive(Clone, Copy)]
enum Part {
    Two,
    Four,
    Text,
}
impl Writer {
    fn text(&mut self, text: &str) -> (Part, u32) {
        let number = self.pool.add(text);
        if number != 0 {
            *self.uses.entry(number).or_default() += 1;
        }
        (Part::Text, number)
    }
    fn field(&mut self, column: &Column, field: &Field) -> (Part, u32) {
        match field {
            Field::Data(_) => (Part::Two, 1),
            field if column.is_text() => self.text(&field.to_text().unwrap_or_default()),
            field => match (field.to_int(), column.is_long()) {
                (Some(value), true) => (Part::Four, value as u32 ^ 1 << 31),
                (Some(value), false) => (Part::Two, (value + 0x8000) as u32),
                (None, long) => (if long { Part::Four } else { Part::Two }, 0),
            },
        }
    }
}
fn fields(database: &Database, name: &str, row: &Row, count: usize) -> Vec<Field> {
    (0..count).map(|at| database.field(name, row, at)).collect()
}
/// Alle Zeilen mit ihrem Schlüssel als Text, denn die Nummern der Texte sind in jeder Datenbank andere.
fn keyed(database: &Database, name: &str) -> BTreeMap<Vec<String>, Row> {
    let Some(table) = database.table(name) else { return BTreeMap::new() };
    let key = |row: &Row| (0..table.keys()).map(|at| database.field(name, row, at).to_text().unwrap_or_default()).collect();
    table.rows.values().filter(|row| !row.temporary).map(|row| (key(row), row.clone())).collect()
}
fn layout(database: &mut Database, name: &str) -> Vec<Column> {
    database.prepare(name);
    database.table(name).map_or_else(Vec::new, |table| table.columns.iter().filter(|column| !column.temporary).cloned().collect())
}
fn names_of(database: &Database) -> Vec<String> {
    database.table_names().filter(|name| database.table(name).is_some_and(|table| !table.temporary)).map(String::from).collect()
}
/// Schreibt, was aus `old` `new` macht. Ohne Ziel kommt nur die Antwort, ob es einen Unterschied gibt.
pub fn generate(new: &mut Database, old: &mut Database, target: Option<Arc<dyn Source>>) -> Result<bool> {
    let page = if new.page() == old.page() { 0 } else { new.page() };
    let mut out = Writer { pool: Pool::new(page), uses: BTreeMap::new(), tables: Vec::new(), streams: Vec::new() };
    let (new_names, old_names) = (names_of(new), names_of(old));
    let (mut tables, mut columns) = (Vec::new(), Vec::new());
    for name in new_names.iter().filter(|name| !old_names.contains(name)) {
        tables.push((Part::Two, 0x101));
        tables.push(out.text(name));
    }
    for name in old_names.iter().filter(|name| !new_names.contains(name)) {
        tables.push((Part::Two, 0));
        tables.push(out.text(name));
    }
    for name in &new_names {
        let (now, before) = (layout(new, name), layout(old, name));
        // Eine Tabelle, deren alte Spalten anders sind, lässt sich nicht umbauen.
        if now.len() < before.len() || now.iter().zip(&before).any(|(now, before)| now.name != before.name || now.kind != before.kind) {
            return Err(Fault::new(code::INSTALL_TRANSFORM_FAILURE, 2255, &[&new.name, "", name]));
        }
        for (at, column) in now.iter().enumerate().skip(before.len()) {
            columns.push((Part::Two, 0x401));
            columns.push(out.text(name));
            // Wie bei Windows fehlt die Nummer, wenn die ganze Tabelle neu ist.
            columns.push((Part::Two, if before.is_empty() { 0 } else { at as u32 + 0x8001 }));
            columns.push(out.text(&column.name));
            columns.push((Part::Two, u32::from(column.kind ^ 0x8000)));
        }
        let (mut left, mut data) = (keyed(old, name), Vec::new());
        let wide = now.len() > NARROW;
        let mask = |mask: u32| (if wide { Part::Four } else { Part::Two }, mask);
        let keys = now.iter().take_while(|column| column.is_key()).count();
        for (key, row) in keyed(new, name) {
            let values = fields(new, name, &row, now.len());
            let mut stream = None;
            match left.remove(&key) {
                None => {
                    data.push(mask((now.len() as u32) << 8 | 1));
                    for (column, field) in now.iter().zip(&values) {
                        data.push(out.field(column, field));
                        if let Field::Data(data) = field {
                            stream = Some(data.clone());
                        }
                    }
                }
                Some(row) => {
                    let mut before = fields(old, name, &row, before.len());
                    before.resize(now.len(), Field::Null);
                    let other: Vec<usize> = (keys..now.len()).filter(|&at| values[at] != before[at]).collect();
                    if other.is_empty() {
                        continue;
                    }
                    data.push(mask(other.iter().fold(0, |all, at| all | 1 << at)));
                    for at in (0..keys).chain(other) {
                        data.push(out.field(&now[at], &values[at]));
                        if let Field::Data(data) = &values[at] {
                            stream = Some(data.clone());
                        }
                    }
                }
            }
            if let Some(stream) = stream {
                out.streams.push((new.stream_name(name, &row.cells), stream));
            }
        }
        for row in left.into_values() {
            data.push(mask(0));
            for (at, column) in now.iter().enumerate().take(keys) {
                let field = old.field(name, &row, at);
                data.push(out.field(column, &field));
            }
        }
        if !data.is_empty() {
            if wide {
                data.insert(0, (Part::Two, WIDE_ROWS.into()));
            }
            out.tables.push((name.clone(), data));
        }
    }
    for (name, data) in [("_Tables", tables), ("_Columns", columns)] {
        if !data.is_empty() {
            out.tables.push((name.into(), data));
        }
    }
    // Ein Kabinett im Paket gehört zu keiner Zeile.
    let loose: Vec<String> = new.stream_names().filter(|name| !name.starts_with('\u{5}') && !name.split_once('.').is_some_and(|(table, _)| new_names.iter().any(|name| name == table))).map(String::from).collect();
    for name in loose {
        let stream = new.stream(&name);
        if stream != old.stream(&name) {
            out.streams.extend(stream.map(|stream| (name, stream)));
        }
    }
    let differs = !out.tables.is_empty() || !out.streams.is_empty() || page != 0;
    if let Some(target) = target {
        write(out, target)?;
    }
    Ok(differs)
}
fn write(mut out: Writer, target: Arc<dyn Source>) -> Result<()> {
    let mut document = Document::create(target, Size::Large, Setup { access: BOTH, transacted: true, now: || 0 });
    let (pool, data) = out.pool.write(&out.uses, false);
    let text = if out.pool.is_wide { 3 } else { 2 };
    let mut put = |name: &str, is_table: bool, data: &[u8]| -> Result<()> {
        let name = names::packed(name, is_table).ok_or(Fault::plain(code::FUNCTION_FAILED))?;
        let stream = document.create_child(ROOT, name, Kind::Stream, BOTH, false)?;
        document.write(stream, 0, data)?;
        document.close(stream);
        Ok(())
    };
    put("_StringPool", true, &pool)?;
    put("_StringData", true, &data)?;
    for (name, parts) in &out.tables {
        let bytes: Vec<u8> = parts.iter().flat_map(|(part, value)| value.to_le_bytes().into_iter().take(match part { Part::Two => 2, Part::Four => 4, Part::Text => text })).collect();
        put(name, true, &bytes)?;
    }
    for (name, data) in &out.streams {
        put(name, false, data)?;
    }
    document.set_class(ROOT, base::TRANSFORM)?;
    Ok(document.commit(ROOT, false)?)
}

/// Eine Eigenschaft aus der Tabelle `Property`
pub fn property(database: &mut Database, name: &str) -> Option<String> {
    let all = View::all(database, "SELECT `Value` FROM `Property` WHERE `Property`=?", &[Field::text(name)]).ok()?;
    all.first().map(|record| record.text(1))
}
/// Schreibt in die Transformation, wozu sie passt.
pub fn describe(new: &mut Database, old: &mut Database, transform: &mut Database, errors: u32, checks: u32) -> Result<()> {
    let wrong = || Fault::plain(code::INSTALL_PACKAGE_INVALID);
    let mut all = Vec::new();
    for database in [&mut *old, &mut *new] {
        for name in ["ProductCode", "ProductVersion"] {
            all.push(property(database, name).or((checks == 0).then(String::new)).ok_or_else(wrong)?);
        }
    }
    let upgrade = property(new, "UpgradeCode").unwrap_or_default();
    if upgrade.is_empty() && checks & CHECK_UPGRADE != 0 {
        return Err(wrong());
    }
    let (now, before) = (Summary::of(new), Summary::of(old));
    let mut out = Summary::default();
    out.set(summary::PAGE, now.get(summary::PAGE).map(|_| Property::Int(now.int(summary::PAGE))))?;
    for id in summary::TITLE..=6 {
        out.set(id, now.get(id).cloned())?;
    }
    out.set(18, now.get(18).cloned())?;
    out.set(summary::TEMPLATE, Some(Property::Text(before.text(summary::TEMPLATE).into())))?;
    out.set(8, Some(Property::Text(now.text(summary::TEMPLATE).into())))?;
    out.set(summary::PACKAGE_CODE, Some(Property::Text(format!("{}{};{}{};{upgrade}", all[0], all[1], all[2], all[3]))))?;
    out.set(summary::PAGE_COUNT, Some(Property::Int(now.int(summary::PAGE_COUNT).max(before.int(summary::PAGE_COUNT)))))?;
    out.set(16, Some(Property::Int((checks << 16 | errors & 0xffff) as i32)))?;
    transform.set_stream(summary::STREAM, Some(Rc::new(out.write())))
}
pub const CHECK_LANGUAGE: u32 = 1;
pub const CHECK_PRODUCT: u32 = 2;
pub const CHECK_UPGRADE: u32 = 0x800;

/// Drei Zahlen einer Fassung, wie `1.2.3`. Mehr zählt der Installer nicht.
pub fn version(text: &str) -> [u32; 3] {
    let mut parts = text.split('.').map(|part| part.trim().parse().unwrap_or(0));
    [(); 3].map(|()| parts.next().unwrap_or(0))
}
/// Passt die Transformation zu diesem Paket? Liefert dazu, welche Fehler sie übergehen will.
pub fn fits(database: &mut Database, transform: &Database) -> Option<u32> {
    let about = Summary::of(transform);
    let flags = about.int(16) as u32;
    let checks = flags >> 16;
    let mut parts = about.text(summary::PACKAGE_CODE).split(';').map(|part| part.split_at_checked(38).unwrap_or((part, "")));
    let (base, _, upgrade) = (parts.next().unwrap_or(("", "")), parts.next(), parts.next().unwrap_or(("", "")).0);
    let mut own = |name: &str| property(database, name).unwrap_or_default();
    if checks & CHECK_PRODUCT != 0 && !own("ProductCode").eq_ignore_ascii_case(base.0) || checks & CHECK_UPGRADE != 0 && !own("UpgradeCode").eq_ignore_ascii_case(upgrade) {
        return None;
    }
    let language = |text: &str| text.split_once(';').map(|part| part.1.split(',').next().unwrap_or_default().trim().to_string());
    if checks & CHECK_LANGUAGE != 0 && language(about.text(summary::TEMPLATE)).is_some_and(|base| base != own("ProductLanguage")) {
        return None;
    }
    let count = [(0x20, 3), (0x10, 2), (8, 1)].into_iter().find(|(bit, _)| checks & bit != 0).map_or(0, |(_, count)| count);
    let (installed, base) = (version(&own("ProductVersion")), version(base.1));
    let order = installed[..count].cmp(&base[..count]);
    let good = [(0x40, order.is_lt()), (0x80, order.is_le()), (0x100, order.is_eq()), (0x200, order.is_ge()), (0x400, order.is_gt())];
    if count > 0 && good.iter().any(|&(bit, good)| checks & bit != 0 && !good) { None } else { Some(flags & 0xffff) }
}

/// Holt alles aus `other` dazu. Liefert je Tabelle, wie viele Zeilen es anders schon gab.
pub fn merge(database: &mut Database, other: &mut Database) -> Result<BTreeMap<String, u32>> {
    let mut conflicts = BTreeMap::new();
    let names = names_of(other);
    for name in &names {
        let (own, new) = (layout(database, name), layout(other, name));
        let same = own.len() == new.len() && own.iter().zip(&new).all(|(own, new)| own.name == new.name && own.is_text() == new.is_text() && own.is_data() == new.is_data() && own.is_key() == new.is_key());
        if !own.is_empty() && !same {
            return Err(Fault::new(code::DATATYPE_MISMATCH, 2268, &[&database.name, "", name]));
        }
    }
    for name in &names {
        let columns = layout(other, name);
        if !database.prepare(name) {
            database.create_table(name, columns.clone(), false)?;
        }
        let known = keyed(database, name);
        for (key, row) in keyed(other, name) {
            let values = fields(other, name, &row, columns.len());
            match known.get(&key) {
                Some(row) if fields(database, name, row, columns.len()) == values => {}
                Some(_) => *conflicts.entry(name.clone()).or_default() += 1,
                None => drop(database.insert(name, &values, false)?),
            }
        }
    }
    Ok(conflicts)
}
/// Wird von Tests gebraucht: der Inhalt als Liste, unabhängig von den Nummern
pub fn dump(database: &mut Database) -> Vec<String> {
    let mut all = Vec::new();
    for name in names_of(database) {
        let columns = layout(database, &name);
        all.extend(columns.iter().map(|column| format!("{name}: {} {}", column.name, column.kind)));
        all.extend(keyed(database, &name).values().map(|row| format!("{name}| {:?}", fields(database, &name, row, columns.len()))));
    }
    all
}
