// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Datenbank: Tabellen, dazu Ströme wie Kabinette und Symbole. In der Datei steht jede Tabelle Spalte für Spalte.
//!
//! Tabellen liegen erst im Speicher, wenn sie jemand braucht, große Ströme gar nicht. Änderungen kommen mit `commit` in die Datei.
use crate::{code, names, pages, pool::Pool, record::Field, Fault, Result};
use alloc::{collections::{BTreeMap, BTreeSet}, format, rc::Rc, string::{String, ToString}, sync::Arc, vec, vec::Vec};
use core::cell::RefCell;
use verbund::{Access, Document, Handle, Kind, Setup, Size, Source, ROOT};

/// Mehr Spalten erlaubt Windows in keiner Tabelle.
const MOST_COLUMNS: usize = 31;
/// So viel wird auf einmal gelesen.
const PIECE: usize = 1 << 16;
/// Tief geschachtelte Pakete sind Unsinn.
const DEEPEST: usize = 8;
/// Daran erkennt man in der Verbunddatei ein Paket, eine Transformation und einen Patch.
pub const PACKAGE: [u8; 16] = class(0x84);
pub const TRANSFORM: [u8; 16] = class(0x82);
pub const PATCH: [u8; 16] = class(0x86);
const fn class(last: u8) -> [u8; 16] {
    [last, 0x10, 0x0c, 0, 0, 0, 0, 0, 0xc0, 0, 0, 0, 0, 0, 0, 0x46]
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    /// Ändern geht, aber nur im Speicher
    Read,
    /// Ändern gilt erst mit `commit`.
    Transact,
    /// Auch beim Schließen
    Direct,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Column {
    pub name: Rc<str>,
    pub kind: u16,
    pub temporary: bool,
}
impl Column {
    pub const LOCAL: u16 = 0x200;
    /// Bei Texten und kurzen Zahlen, Ströme und lange Zahlen haben es nicht.
    pub const SHORT: u16 = 0x400;
    pub const TEXT: u16 = 0x800;
    pub const NULLABLE: u16 = 0x1000;
    pub const KEY: u16 = 0x2000;
    pub const VALID: u16 = 0x100;
    fn is(&self, bit: u16) -> bool {
        self.kind & bit != 0
    }
    pub fn is_key(&self) -> bool {
        self.is(Self::KEY)
    }
    pub fn is_nullable(&self) -> bool {
        self.is(Self::NULLABLE)
    }
    pub fn is_data(&self) -> bool {
        self.is(Self::TEXT) && !self.is(Self::SHORT)
    }
    pub fn is_text(&self) -> bool {
        self.is(Self::TEXT) && self.is(Self::SHORT)
    }
    pub fn is_long(&self) -> bool {
        !self.is(Self::TEXT) && self.kind & 0xff == 4
    }
    pub(crate) fn width(&self, wide: bool) -> usize {
        if self.is_text() { if wide { 3 } else { 2 } } else if self.is_long() { 4 } else { 2 }
    }
    /// So nennt es `MsiViewGetColumnInfo`, etwa `s72` oder `I2`.
    pub fn about(&self) -> String {
        let letter = if self.is_data() { 'v' } else if self.is_text() { if self.is(Self::LOCAL) { 'l' } else { 's' } } else { 'i' };
        let letter = if self.temporary { if self.is_text() || self.is_data() { 'g' } else { 'j' } } else { letter };
        let size = self.kind & 0xff;
        format!("{}{size}", if self.is_nullable() { letter.to_ascii_uppercase() } else { letter })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Cell {
    Null,
    Int(i32),
    /// Nummer im Speicher der Texte
    Text(u32),
    /// Der Inhalt steht in einem eigenen Strom, dessen Name aus Tabelle und Schlüssel besteht.
    Data,
}
#[derive(Clone, Debug)]
pub struct Row {
    pub cells: Vec<Cell>,
    pub temporary: bool,
}
#[derive(Clone, Default, Debug)]
pub struct Table {
    pub columns: Vec<Column>,
    /// Unter einer Nummer, die gleich bleibt
    pub rows: BTreeMap<u32, Row>,
    index: BTreeMap<Vec<Cell>, u32>,
    last: u32,
    pub temporary: bool,
    /// `HOLD` zählt hoch, `FREE` herunter.
    holds: u32,
    loaded: bool,
    changed: bool,
}
impl Table {
    pub fn new(columns: Vec<Column>, temporary: bool) -> Table {
        Table { columns, temporary, loaded: true, changed: true, ..Table::default() }
    }
    /// Der Schlüssel steht immer vorn.
    pub fn keys(&self) -> usize {
        self.columns.iter().take_while(|column| column.is_key()).count()
    }
    pub fn column(&self, name: &str) -> Option<usize> {
        self.columns.iter().position(|column| *column.name == *name)
    }
    pub fn find(&self, key: &[Cell]) -> Option<u32> {
        self.index.get(key).copied()
    }
    /// So reihen sich die Zeilen in jeder Abfrage: nach dem Schlüssel, Texte nach ihrer Nummer.
    pub fn sorted(&self) -> impl Iterator<Item = (u32, &Row)> {
        self.index.values().filter_map(|&number| self.rows.get(&number).map(|row| (number, row)))
    }
    fn push(&mut self, row: Row) -> bool {
        let key = row.cells[..self.keys()].to_vec();
        if self.index.contains_key(&key) {
            return false;
        }
        self.last += 1;
        self.index.insert(key, self.last);
        self.rows.insert(self.last, row);
        true
    }
    fn take(&mut self, number: u32) -> Option<Row> {
        let row = self.rows.remove(&number)?;
        self.index.remove(&row.cells[..self.keys()]);
        Some(row)
    }
}

/// Inhalt eines Stroms
#[derive(Clone)]
pub enum Blob {
    /// Steht noch so in der Datei.
    Stored,
    New(Rc<Vec<u8>>),
}
#[derive(Clone)]
struct Place {
    document: Rc<RefCell<Document>>,
    folder: Handle,
}
impl Place {
    fn peek(&self, name: &verbund::Name, at: u64, target: &mut [u8]) -> Result<usize> {
        Ok(self.document.borrow().peek(self.folder, name, at, target)?)
    }
    fn all(&self, name: &verbund::Name) -> Result<Vec<u8>> {
        let mut all = Vec::new();
        loop {
            let start = all.len();
            all.resize(start + PIECE, 0);
            let count = self.peek(name, start as u64, &mut all[start..])?;
            all.truncate(start + count);
            if count == 0 {
                return Ok(all);
            }
        }
    }
}
pub struct Database {
    /// Pfad, für Meldungen
    pub name: String,
    pub mode: Mode,
    pub class: [u8; 16],
    place: Option<Place>,
    pool: Pool,
    tables: BTreeMap<String, Table>,
    /// Was es nur zum Ansehen gibt, jedes Mal neu
    seen: BTreeMap<&'static str, Table>,
    streams: BTreeMap<String, Blob>,
    storages: BTreeMap<String, Blob>,
    /// Diese Ströme und Ordner sind anders als in der Datei.
    touched: BTreeSet<(bool, String)>,
    changed: bool,
}
const SEEN: [&str; 4] = ["_Tables", "_Columns", "_Streams", "_Storages"];

fn setup(write: bool) -> Setup {
    Setup { access: Access { read: true, write }, transacted: true, now: || 0 }
}
fn short(data: &[u8], at: usize) -> u32 {
    data.get(at..at + 2).map_or(0, |part| u16::from_le_bytes([part[0], part[1]]).into())
}

impl Database {
    /// Ganz neu, ohne Datei. Die kommt mit `save_as`.
    pub fn new(name: &str, mode: Mode) -> Database {
        Database { name: name.into(), mode, class: PACKAGE, place: None, pool: Pool::new(pages::NEUTRAL), tables: BTreeMap::new(), seen: BTreeMap::new(), streams: BTreeMap::new(),
            storages: BTreeMap::new(), touched: BTreeSet::new(), changed: true }
    }
    pub fn open(source: Arc<dyn Source>, name: &str, mode: Mode) -> Result<Database> {
        let document = Document::open(source, setup(mode != Mode::Read))?;
        Database::inside(Place { document: Rc::new(RefCell::new(document)), folder: ROOT }, name, mode)
    }
    fn inside(place: Place, name: &str, mode: Mode) -> Result<Database> {
        let mut new = Database { class: place.document.borrow().state(place.folder)?.class, changed: false, ..Database::new(name, mode) };
        let mut last = None;
        loop {
            let Some((name, state)) = place.document.borrow().next(place.folder, last.as_ref())? else { break };
            let (plain, is_table) = names::plain(name.text());
            match state.kind {
                Kind::Stream if !is_table => drop(new.streams.insert(plain, Blob::Stored)),
                Kind::Folder => drop(new.storages.insert(String::from_utf16_lossy(name.text()), Blob::Stored)),
                Kind::Stream => {}
            }
            last = Some(name);
        }
        new.place = Some(place);
        let pool = new.stored_table("_StringPool");
        // Transformationen und Patches haben oft keine Tabellen, der Speicher der Texte gehört aber zu jeder Datenbank.
        if pool.is_empty() && new.class == PACKAGE {
            return Err(Fault::plain(code::BAD_DATABASE));
        }
        new.pool = Pool::read(&pool, &new.stored_table("_StringData"));
        new.read_layout();
        Ok(new)
    }
    /// Eine Datenbank, die in dieser hier steckt, etwa eine Transformation
    pub fn open_storage(&self, name: &str) -> Result<Database> {
        match (self.storages.get(name), &self.place) {
            (Some(Blob::New(data)), _) => Database::open(Arc::new(Memory(data.to_vec())), name, Mode::Read),
            (Some(Blob::Stored), Some(place)) => {
                let packed = names::folder(name).ok_or(Fault::plain(code::NO_DATA))?;
                let folder = place.document.borrow_mut().look(place.folder, &packed)?;
                Database::inside(Place { document: place.document.clone(), folder }, name, Mode::Read)
            }
            _ => Err(Fault::plain(code::NO_DATA)),
        }
    }
    fn stored_table(&self, name: &str) -> Vec<u8> {
        let Some(place) = &self.place else { return Vec::new() };
        names::packed(name, true).and_then(|name| place.all(&name).ok()).unwrap_or_default()
    }
    /// Roh, wie ihn eine Transformation braucht
    pub(crate) fn raw_table(&self, name: &str) -> Vec<u8> {
        self.stored_table(name)
    }
    /// Alle Namen von Tabellen in der Datei, auch ohne dass `_Tables` sie nennt
    pub(crate) fn raw_names(&self) -> Vec<String> {
        let (mut all, mut last) = (Vec::new(), None);
        let Some(place) = &self.place else { return all };
        while let Ok(Some((name, _))) = place.document.borrow().next(place.folder, last.as_ref()) {
            let (plain, is_table) = names::plain(name.text());
            if is_table {
                all.push(plain);
            }
            last = Some(name);
        }
        all
    }
    fn read_layout(&mut self) {
        let wide = self.pool.is_wide;
        let reference = |data: &[u8], at: usize| short(data, at) | if wide { u32::from(data.get(at + 2).copied().unwrap_or(0)) << 16 } else { 0 };
        let size = if wide { 3 } else { 2 };
        let (tables, columns) = (self.stored_table("_Tables"), self.stored_table("_Columns"));
        for at in 0..tables.len() / size {
            if let Some(name) = self.pool.text(reference(&tables, at * size)) {
                self.tables.insert(name.to_string(), Table::default());
            }
        }
        let count = columns.len() / (2 * size + 4);
        let mut all: BTreeMap<(u32, u32), Column> = BTreeMap::new();
        for at in 0..count {
            let table = reference(&columns, at * size);
            let number = short(&columns, count * size + at * 2) ^ 0x8000;
            let name = reference(&columns, count * (size + 2) + at * size);
            let kind = (short(&columns, count * (2 * size + 2) + at * 2) ^ 0x8000) as u16;
            if let Some(name) = self.pool.text(name).filter(|_| (1..=MOST_COLUMNS as u32).contains(&number)) {
                all.insert((table, number), Column { name: name.clone(), kind, temporary: false });
            }
        }
        for ((table, _), column) in all {
            let table = self.pool.text(table).and_then(|name| self.tables.get_mut(&**name));
            table.into_iter().for_each(|table| table.columns.push(column.clone()));
        }
        // Ohne Schlüssel gäbe es keine Tabelle, und hinter dem Schlüssel steht keiner mehr.
        self.tables.retain(|_, table| table.keys() > 0);
        for table in self.tables.values_mut() {
            let keys = table.keys();
            table.columns.iter_mut().skip(keys).for_each(|column| column.kind &= !Column::KEY);
        }
    }
    fn load(&mut self, name: &str) {
        let Some(table) = self.tables.get(name).filter(|table| !table.loaded) else { return };
        let data = self.stored_table(name);
        let wide = self.pool.is_wide;
        let widths: Vec<usize> = table.columns.iter().map(|column| column.width(wide)).collect();
        let count = data.len() / widths.iter().sum::<usize>().max(1);
        let mut rows: Vec<Vec<Cell>> = vec![Vec::with_capacity(widths.len()); count];
        let mut start = 0;
        for (column, width) in table.columns.iter().zip(&widths) {
            for (row, part) in rows.iter_mut().zip(data[start..].chunks_exact(*width)) {
                let value = part.iter().rev().fold(0u32, |all, &byte| all << 8 | u32::from(byte));
                row.push(if value == 0 {
                    Cell::Null
                } else if column.is_data() {
                    Cell::Data
                } else if column.is_text() {
                    // Steht ein Text zweimal im Speicher, zählt überall dieselbe Nummer.
                    self.pool.text(value).and_then(|text| self.pool.find(text)).map_or(Cell::Null, Cell::Text)
                } else if column.is_long() {
                    Cell::Int((value ^ 1 << 31) as i32)
                } else {
                    Cell::Int(value as i32 - 0x8000)
                });
            }
            start += count * width;
        }
        if let Some(table) = self.tables.get_mut(name) {
            table.loaded = true;
            // Zweimal derselbe Schlüssel kommt nur in kaputten Paketen vor, dort zählt der erste.
            for cells in rows {
                table.push(Row { cells, temporary: false });
            }
        }
    }

    /// Macht eine Tabelle bereit und sagt, ob es sie gibt. Danach liefert `table` sie.
    pub fn prepare(&mut self, name: &str) -> bool {
        if let Some(name) = SEEN.into_iter().find(|&seen| seen == name) {
            let table = self.build(name);
            self.seen.insert(name, table);
            return true;
        }
        self.load(name);
        self.tables.contains_key(name)
    }
    pub fn table(&self, name: &str) -> Option<&Table> {
        self.seen.get(name).or_else(|| self.tables.get(name))
    }
    fn build(&mut self, name: &str) -> Table {
        let text = |name: &str, size: u16, key: u16| Column { name: name.into(), kind: Column::VALID | Column::SHORT | Column::TEXT | key | size, temporary: false };
        let number = |name: &str, key: u16| Column { name: name.into(), kind: Column::VALID | Column::SHORT | key | 2, temporary: false };
        let mut rows: Vec<Vec<Cell>> = Vec::new();
        let columns = match name {
            "_Tables" => {
                let names: Vec<String> = self.tables.keys().cloned().collect();
                rows.extend(names.iter().map(|name| vec![Cell::Text(self.pool.add(name))]));
                // Nach der Nummer, so stehen sie auch in der Datei.
                rows.sort();
                vec![text("Name", 64, Column::KEY)]
            }
            "_Columns" => {
                for (name, table) in &self.tables {
                    let name = Cell::Text(self.pool.add(name));
                    for (at, column) in table.columns.iter().filter(|column| !column.temporary).enumerate() {
                        rows.push(vec![name, Cell::Int(at as i32 + 1), Cell::Text(self.pool.add(&column.name)), Cell::Int((column.kind as i16).into())]);
                    }
                }
                rows.sort();
                vec![text("Table", 64, Column::KEY), number("Number", Column::KEY), text("Name", 64, Column::NULLABLE), number("Type", 0)]
            }
            _ => {
                let all = if name == "_Streams" { &self.streams } else { &self.storages };
                rows.extend(all.keys().map(|name| vec![Cell::Text(self.pool.add(name)), Cell::Data]));
                vec![text("Name", 62, Column::KEY), Column { name: "Data".into(), kind: Column::VALID | Column::TEXT | Column::NULLABLE, temporary: false }]
            }
        };
        let mut table = Table::new(columns, true);
        for cells in rows {
            table.push(Row { cells, temporary: true });
        }
        table
    }
    /// `_Tables` und die anderen, die es nur zum Ansehen gibt, zählen nicht.
    pub fn has_table(&self, name: &str) -> bool {
        self.tables.contains_key(name)
    }
    pub fn table_names(&self) -> impl Iterator<Item = &str> {
        self.tables.keys().map(String::as_str)
    }
    pub fn text(&self, number: u32) -> &str {
        self.pool.text(number).map_or("", |text| text)
    }
    pub fn text_number(&self, text: &str) -> Option<u32> {
        self.pool.find(text)
    }
    pub fn page(&self) -> u32 {
        self.pool.page
    }
    pub fn set_page(&mut self, page: u32) {
        (self.pool.page, self.changed) = (page, true);
        // Der Inhalt aller Tabellen bleibt, nur die Schreibweise in der Datei ändert sich.
        self.load_all();
    }
    /// Hat ein Verweis auf einen Text in der Datei drei Bytes?
    pub(crate) fn is_wide(&self) -> bool {
        self.pool.is_wide
    }

    /// Was in einer Zelle steht. Ein Strom kommt ganz in den Speicher.
    pub fn field(&self, table: &str, row: &Row, at: usize) -> Field {
        match row.cells.get(at) {
            Some(Cell::Int(value)) => Field::Int(*value),
            Some(Cell::Text(number)) => Field::text(self.text(*number)),
            Some(Cell::Data) => {
                let data = match table {
                    "_Storages" => None,
                    _ => self.stream(&self.stream_name(table, &row.cells)),
                };
                data.map_or(Field::Null, Field::Data)
            }
            _ => Field::Null,
        }
    }
    pub(crate) fn stream_name(&self, table: &str, cells: &[Cell]) -> String {
        let keys = self.table(table).map_or(1, Table::keys);
        let mut name = if table.starts_with('_') && SEEN.contains(&table) { String::new() } else { table.into() };
        for cell in &cells[..keys.min(cells.len())] {
            if !name.is_empty() {
                name.push('.');
            }
            match cell {
                Cell::Text(number) => name.push_str(self.text(*number)),
                Cell::Int(value) => name.push_str(&value.to_string()),
                _ => {}
            }
        }
        name
    }
    pub fn stream(&self, name: &str) -> Option<Rc<Vec<u8>>> {
        match self.streams.get(name)? {
            Blob::New(data) => Some(data.clone()),
            Blob::Stored => self.place.as_ref()?.all(&names::packed(name, false)?).ok().map(Rc::new),
        }
    }
    pub fn stream_size(&self, name: &str) -> Option<u64> {
        match self.streams.get(name)? {
            Blob::New(data) => Some(data.len() as u64),
            Blob::Stored => {
                let (place, name) = (self.place.as_ref()?, names::packed(name, false)?);
                let mut low = 0u64;
                // Die Größe steht nur im Eintrag, deshalb einmal durch die Liste.
                let mut last = None;
                while let Ok(Some((found, state))) = place.document.borrow().next(place.folder, last.as_ref()) {
                    if found == name {
                        low = state.size;
                        break;
                    }
                    last = Some(found);
                }
                Some(low)
            }
        }
    }
    /// Ein Stück eines Stroms, ohne ihn ganz zu laden. Am Ende kommen weniger Bytes.
    pub fn read_stream(&self, name: &str, at: u64, target: &mut [u8]) -> Result<usize> {
        match (self.streams.get(name), &self.place) {
            (Some(Blob::New(data)), _) => {
                let from = data.len().min(usize::try_from(at).unwrap_or(usize::MAX));
                let count = target.len().min(data.len() - from);
                target[..count].copy_from_slice(&data[from..from + count]);
                Ok(count)
            }
            (Some(Blob::Stored), Some(place)) => place.peek(&names::packed(name, false).ok_or(Fault::plain(code::NO_DATA))?, at, target),
            _ => Err(Fault::plain(code::NO_DATA)),
        }
    }
    pub fn has_stream(&self, name: &str) -> bool {
        self.streams.contains_key(name)
    }
    pub fn stream_names(&self) -> impl Iterator<Item = &str> {
        self.streams.keys().map(String::as_str)
    }
    pub fn set_stream(&mut self, name: &str, data: Option<Rc<Vec<u8>>>) -> Result<()> {
        if names::packed(name, false).is_none() {
            return Err(Fault::plain(code::FUNCTION_FAILED));
        }
        self.touched.insert((false, name.into()));
        self.changed = true;
        match data {
            Some(data) => drop(self.streams.insert(name.into(), Blob::New(data))),
            None => drop(self.streams.remove(name)),
        }
        Ok(())
    }
    fn set_storage(&mut self, name: &str, data: Option<Rc<Vec<u8>>>) -> Result<()> {
        if names::folder(name).is_none() {
            return Err(Fault::plain(code::FUNCTION_FAILED));
        }
        self.touched.insert((true, name.into()));
        self.changed = true;
        match data {
            Some(data) => drop(self.storages.insert(name.into(), Blob::New(data))),
            None => drop(self.storages.remove(name)),
        }
        Ok(())
    }

    /// Wandelt einen Wert so um, wie die Spalte ihn haben will. `None`, wenn er nicht passt. Ströme legt `insert` selbst ab.
    pub fn cell(&mut self, column: &Column, field: &Field) -> Option<Cell> {
        let cell = match field {
            Field::Null => Cell::Null,
            Field::Data(_) if column.is_data() => Cell::Data,
            _ if column.is_data() => return None,
            Field::Data(_) => return None,
            field if column.is_text() => match self.pool.add(&field.to_text()?) {
                0 => Cell::Null,
                number => Cell::Text(number),
            },
            field => match field.to_int() {
                Some(value) if column.is_long() || i16::try_from(value).is_ok() => Cell::Int(value),
                // Ein leerer Text ist auch hier nichts.
                None if field.to_text()?.is_empty() => Cell::Null,
                // Diese Zahl steht für „leer“.
                None if matches!(field, Field::Int(i32::MIN)) => Cell::Null,
                _ => return None,
            },
        };
        if cell == Cell::Null && !column.is_nullable() { None } else { Some(cell) }
    }
    /// Fügt eine Zeile an. `fields` hat für jede Spalte einen Wert.
    pub fn insert(&mut self, name: &str, fields: &[Field], temporary: bool) -> Result<u32> {
        let wrong = || Fault::new(code::FUNCTION_FAILED, 2259, &["", ""]);
        if !self.prepare(name) {
            return Err(Fault::plain(code::INVALID_TABLE));
        }
        if name == "_Streams" || name == "_Storages" {
            let (Some(Field::Text(key)), Some(Field::Data(data))) = (fields.first(), fields.get(1)) else { return Err(wrong()) };
            let (key, data) = (key.clone(), Some(data.clone()));
            return if name == "_Streams" { self.set_stream(&key, data) } else { self.set_storage(&key, data) }.map(|()| 0);
        }
        if SEEN.contains(&name) {
            return Err(wrong());
        }
        let columns = self.tables[name].columns.clone();
        let mut cells = Vec::with_capacity(columns.len());
        for (at, column) in columns.iter().enumerate() {
            cells.push(self.cell(column, fields.get(at).unwrap_or(&Field::Null)).ok_or_else(wrong)?);
        }
        let stream = self.stream_name(name, &cells);
        let data = fields.iter().find_map(|field| if let Field::Data(data) = field { Some(data.clone()) } else { None });
        if data.is_some() && names::packed(&stream, false).is_none() {
            return Err(wrong());
        }
        let table = self.tables.get_mut(name).ok_or_else(wrong)?;
        if !table.push(Row { cells, temporary }) {
            return Err(wrong());
        }
        let number = table.last;
        if !(temporary || table.temporary) {
            (table.changed, self.changed) = (true, true);
        }
        if let Some(data) = data {
            self.set_stream(&stream, Some(data))?;
        }
        Ok(number)
    }
    /// Ändert Zellen einer Zeile. Der Schlüssel bleibt, wie er ist.
    pub fn update(&mut self, name: &str, number: u32, new: &[(usize, Field)]) -> Result<()> {
        let wrong = || Fault::new(code::FUNCTION_FAILED, 2259, &["", ""]);
        if SEEN.contains(&name) {
            // Nur der Inhalt lässt sich tauschen.
            let key = self.seen.get(name).and_then(|table| table.rows.get(&number)).and_then(|row| if let Cell::Text(key) = row.cells[0] { Some(String::from(self.text(key))) } else { None });
            return match (name, key, new) {
                ("_Streams", Some(key), [(1, Field::Data(data))]) => self.set_stream(&key, Some(data.clone())),
                ("_Storages", Some(key), [(1, Field::Data(data))]) => self.set_storage(&key, Some(data.clone())),
                _ => Err(wrong()),
            };
        }
        let Some(row) = self.tables.get(name).and_then(|table| table.rows.get(&number)) else { return Err(wrong()) };
        let (mut cells, keys, columns) = (row.cells.clone(), self.tables[name].keys(), self.tables[name].columns.clone());
        let stream = self.stream_name(name, &cells);
        let mut data = None;
        for (order, (at, field)) in new.iter().enumerate() {
            let column = columns.get(*at).ok_or_else(wrong)?;
            let cell = self.cell(column, field).ok_or_else(|| Fault::new(code::FUNCTION_FAILED, 2210, &[&order.to_string()]))?;
            if *at < keys && cell != cells[*at] {
                return Err(wrong());
            }
            if column.is_data() {
                data = Some(if let Field::Data(data) = field { Some(data.clone()) } else { None });
            }
            cells[*at] = cell;
        }
        if let Some(data) = data {
            self.set_stream(&stream, data)?;
        }
        let table = self.tables.get_mut(name).ok_or_else(wrong)?;
        let persistent = !table.temporary;
        if let Some(row) = table.rows.get_mut(&number) {
            row.cells = cells;
            if persistent && !row.temporary {
                (table.changed, self.changed) = (true, true);
            }
        }
        Ok(())
    }
    pub fn delete(&mut self, name: &str, number: u32) -> Result<()> {
        if SEEN.contains(&name) {
            let key = self.seen.get(name).and_then(|table| table.rows.get(&number)).and_then(|row| if let Cell::Text(key) = row.cells[0] { Some(String::from(self.text(key))) } else { None });
            return match (name, key) {
                ("_Streams", Some(key)) => self.set_stream(&key, None),
                ("_Storages", Some(key)) => self.set_storage(&key, None),
                _ => Err(Fault::plain(code::FUNCTION_FAILED)),
            };
        }
        let Some(row) = self.tables.get_mut(name).and_then(|table| table.take(number)) else { return Ok(()) };
        if row.cells.contains(&Cell::Data) {
            let stream = self.stream_name(name, &row.cells);
            self.set_stream(&stream, None)?;
        }
        if let Some(table) = self.tables.get_mut(name).filter(|table| !table.temporary && !row.temporary) {
            (table.changed, self.changed) = (true, true);
        }
        Ok(())
    }
    /// `None`, wenn es sie nicht gibt. Sonst, ob sie in die Datei kommt.
    pub fn is_persistent(&self, name: &str) -> Option<bool> {
        if SEEN.contains(&name) { Some(false) } else { self.tables.get(name).map(|table| !table.temporary) }
    }
    pub fn create_table(&mut self, name: &str, columns: Vec<Column>, hold: bool) -> Result<()> {
        if let Some(column) = columns.get(MOST_COLUMNS) {
            return Err(Fault::new(code::FUNCTION_FAILED, 2280, &[&column.name, name]));
        }
        if names::packed(name, true).is_none() && columns.iter().any(|column| !column.temporary) {
            return Err(Fault::plain(code::FUNCTION_FAILED));
        }
        // Sind alle Spalten nur für jetzt, ist es auch die Tabelle.
        let temporary = columns.iter().all(|column| column.temporary);
        if temporary && !hold {
            return Ok(());
        }
        // Nach diesen Nummern reiht sich `_Tables`.
        self.pool.add(name);
        for column in &columns {
            self.pool.add(&column.name);
        }
        self.tables.insert(name.into(), Table { holds: hold.into(), ..Table::new(columns, temporary) });
        self.changed |= !temporary;
        Ok(())
    }
    pub fn drop_table(&mut self, name: &str) {
        self.load(name);
        let streams: Vec<String> = self.tables.get(name).map_or_else(Vec::new, |table| {
            table.rows.values().filter(|row| row.cells.contains(&Cell::Data)).map(|row| self.stream_name(name, &row.cells)).collect()
        });
        for stream in streams {
            let _ = self.set_stream(&stream, None);
        }
        self.changed |= self.tables.remove(name).is_some_and(|table| !table.temporary);
    }
    pub fn add_column(&mut self, name: &str, column: Column) {
        self.load(name);
        if let Some(table) = self.tables.get_mut(name) {
            if !column.temporary {
                (table.changed, self.changed) = (true, true);
            }
            table.columns.push(column);
            table.rows.values_mut().for_each(|row| row.cells.push(Cell::Null));
        }
    }
    pub fn hold(&mut self, name: &str, on: bool) {
        let Some(table) = self.tables.get_mut(name) else { return };
        table.holds = if on { table.holds + 1 } else { table.holds.saturating_sub(1) };
        if table.holds == 0 && table.temporary {
            self.tables.remove(name);
        }
    }

    fn load_all(&mut self) {
        let names: Vec<String> = self.tables.keys().cloned().collect();
        names.iter().for_each(|name| self.load(name));
        self.tables.values_mut().for_each(|table| table.changed = true);
    }
    pub fn is_changed(&self) -> bool {
        self.changed
    }
    /// Alle Ströme mit Tabellen, frisch zusammengesetzt
    fn tables_out(&mut self) -> Vec<(String, Vec<u8>)> {
        self.load_all();
        let mut uses: BTreeMap<u32, u32> = BTreeMap::new();
        // `_Tables` und `_Columns` bestehen selbst aus Verweisen.
        let kept: Vec<String> = self.tables.iter().filter(|(_, table)| !table.temporary).map(|(name, _)| name.clone()).collect();
        let (mut tables, mut columns): (Vec<Vec<Cell>>, Vec<Vec<Cell>>) = (Vec::new(), Vec::new());
        for name in &kept {
            let key = Cell::Text(self.pool.add(name));
            tables.push(vec![key]);
            for (at, column) in self.tables[name].columns.iter().filter(|column| !column.temporary).enumerate() {
                columns.push(vec![key, Cell::Int(at as i32 + 1), Cell::Text(self.pool.add(&column.name)), Cell::Int((column.kind as i16).into())]);
            }
        }
        let text = Column { name: "".into(), kind: Column::TEXT | Column::SHORT, temporary: false };
        let number = Column { name: "".into(), kind: 2, temporary: false };
        let mut all = vec![(String::from("_Tables"), vec![text.clone()], tables), ("_Columns".into(), vec![text.clone(), number.clone(), text, number], columns)];
        for name in kept {
            let table = &self.tables[&name];
            let stays: Vec<bool> = table.columns.iter().map(|column| !column.temporary).collect();
            let rows = table.rows.values().filter(|row| !row.temporary);
            let rows = rows.map(|row| row.cells.iter().zip(&stays).filter(|(_, &stays)| stays).map(|(cell, _)| *cell).collect()).collect();
            all.push((name, table.columns.iter().filter(|column| !column.temporary).cloned().collect(), rows));
        }
        for cell in all.iter().flat_map(|table| &table.2).flatten() {
            if let Cell::Text(number) = cell {
                *uses.entry(*number).or_default() += 1;
            }
        }
        let (pool, data) = self.pool.write(&uses, self.tables.values().any(|table| table.temporary || table.columns.iter().any(|column| column.temporary)));
        let wide = self.pool.is_wide;
        let mut out = vec![(String::from("_StringPool"), pool), ("_StringData".into(), data)];
        for (name, columns, mut rows) in all {
            // In der Datei steht alles nach dem Schlüssel sortiert.
            rows.sort();
            let mut data = Vec::new();
            for (at, column) in columns.iter().enumerate() {
                for row in &rows {
                    let value = match row[at] {
                        Cell::Null => 0,
                        Cell::Data => 1,
                        Cell::Text(number) => number,
                        Cell::Int(value) if column.is_long() => value as u32 ^ 1 << 31,
                        Cell::Int(value) => (value + 0x8000) as u32,
                    };
                    data.extend(&value.to_le_bytes()[..column.width(wide)]);
                }
            }
            // Eine leere Tabelle hat keinen Strom.
            if !data.is_empty() || name.starts_with('_') {
                out.push((name, data));
            }
        }
        out
    }
    pub fn commit(&mut self) -> Result<()> {
        if self.mode == Mode::Read || !self.changed {
            return Ok(());
        }
        let Some(place) = self.place.clone().filter(|place| place.folder == ROOT) else { return Err(Fault::plain(code::FUNCTION_FAILED)) };
        // Bei Transformationen und Patches bedeuten die Ströme der Tabellen etwas anderes und bleiben, wie sie sind.
        let (tables, old) = if self.class == PACKAGE { (self.tables_out(), self.raw_names()) } else { Default::default() };
        let mut document = place.document.borrow_mut();
        for name in old.iter().filter(|name| !tables.iter().any(|table| table.0 == **name)) {
            let Some(name) = names::packed(name, true) else { continue };
            document.destroy(ROOT, &name)?;
        }
        for (name, data) in &tables {
            put(&mut document, ROOT, &packed(name, true)?, data)?;
        }
        for (is_storage, name) in core::mem::take(&mut self.touched) {
            let packed = if is_storage { folder(&name)? } else { packed(&name, false)? };
            match if is_storage { self.storages.get(&name) } else { self.streams.get(&name) } {
                Some(Blob::New(data)) if is_storage => put_storage(&mut document, ROOT, &packed, data)?,
                Some(Blob::New(data)) => put(&mut document, ROOT, &packed, data)?,
                Some(Blob::Stored) => {}
                None => if document.kind(ROOT, &packed)?.is_some() { document.destroy(ROOT, &packed)? },
            }
        }
        document.set_class(ROOT, self.class)?;
        document.commit(ROOT, false)?;
        drop(document);
        self.stored();
        Ok(())
    }
    fn stored(&mut self) {
        self.touched.clear();
        self.streams.values_mut().chain(self.storages.values_mut()).for_each(|blob| *blob = Blob::Stored);
        for table in self.tables.values_mut() {
            table.changed = false;
            // Zeilen nur für jetzt überleben das Speichern nicht.
            if !table.temporary {
                let gone: Vec<u32> = table.rows.iter().filter(|(_, row)| row.temporary).map(|(&number, _)| number).collect();
                gone.into_iter().for_each(|number| drop(table.take(number)));
            }
        }
        self.changed = false;
    }
    /// Schreibt alles in eine neue Datei. Danach gehört die Datenbank zu dieser.
    pub fn save_as(&mut self, target: Arc<dyn Source>, size: Size) -> Result<()> {
        let mut document = Document::create(target, size, setup(true));
        let tables = if self.class == PACKAGE { self.tables_out() } else { self.raw_names().into_iter().map(|name| (name.clone(), self.stored_table(&name))).collect() };
        for (name, data) in tables {
            put(&mut document, ROOT, &packed(&name, true)?, &data)?;
        }
        for (name, blob) in &self.streams {
            let packed = packed(name, false)?;
            match (blob, &self.place) {
                (Blob::New(data), _) => put(&mut document, ROOT, &packed, data)?,
                (Blob::Stored, Some(place)) => copy(&place.document.borrow(), place.folder, &mut document, ROOT, &packed)?,
                _ => {}
            }
        }
        for (name, blob) in &self.storages {
            let packed = folder(name)?;
            match (blob, &self.place) {
                (Blob::New(data), _) => put_storage(&mut document, ROOT, &packed, data)?,
                (Blob::Stored, Some(place)) => copy_folder(&mut place.document.borrow_mut(), place.folder, &mut document, ROOT, &packed, 0)?,
                _ => {}
            }
        }
        document.set_class(ROOT, self.class)?;
        document.commit(ROOT, false)?;
        self.place = Some(Place { document: Rc::new(RefCell::new(document)), folder: ROOT });
        self.stored();
        Ok(())
    }
}
fn packed(name: &str, is_table: bool) -> Result<verbund::Name> {
    names::packed(name, is_table).ok_or(Fault::plain(code::FUNCTION_FAILED))
}
fn folder(name: &str) -> Result<verbund::Name> {
    names::folder(name).ok_or(Fault::plain(code::FUNCTION_FAILED))
}
pub(crate) const BOTH: Access = Access { read: true, write: true };
fn put(document: &mut Document, folder: Handle, name: &verbund::Name, data: &[u8]) -> Result<()> {
    let stream = document.create_child(folder, name.clone(), Kind::Stream, BOTH, false)?;
    document.write(stream, 0, data)?;
    document.close(stream);
    Ok(())
}
fn copy(from: &Document, folder: Handle, to: &mut Document, target: Handle, name: &verbund::Name) -> Result<()> {
    let stream = to.create_child(target, name.clone(), Kind::Stream, BOTH, false)?;
    let (mut piece, mut at) = (vec![0; PIECE], 0);
    loop {
        let count = from.peek(folder, name, at, &mut piece)?;
        if count == 0 {
            break;
        }
        to.write(stream, at, &piece[..count])?;
        at += count as u64;
    }
    to.close(stream);
    Ok(())
}
fn copy_folder(from: &mut Document, folder: Handle, to: &mut Document, target: Handle, name: &verbund::Name, depth: usize) -> Result<()> {
    if depth > DEEPEST {
        return Err(Fault::plain(code::BAD_DATABASE));
    }
    let inner = from.look(folder, name)?;
    let new = to.create_child(target, name.clone(), Kind::Folder, BOTH, false)?;
    to.set_class(new, from.state(inner)?.class)?;
    copy_inside(from, inner, to, new, depth)?;
    to.close(new);
    from.close(inner);
    Ok(())
}
fn copy_inside(from: &mut Document, inner: Handle, to: &mut Document, new: Handle, depth: usize) -> Result<()> {
    let mut last = None;
    while let Some((name, state)) = from.next(inner, last.as_ref())? {
        match state.kind {
            Kind::Stream => copy(from, inner, to, new, &name)?,
            Kind::Folder => copy_folder(from, inner, to, new, &name, depth + 1)?,
        }
        last = Some(name);
    }
    Ok(())
}
/// Eine ganze Verbunddatei wird zu einem Ordner in dieser hier.
fn put_storage(document: &mut Document, folder: Handle, name: &verbund::Name, data: &Rc<Vec<u8>>) -> Result<()> {
    let mut from = Document::open(Arc::new(Memory(data.to_vec())), setup(false))?;
    let new = document.create_child(folder, name.clone(), Kind::Folder, BOTH, false)?;
    document.set_class(new, from.state(ROOT)?.class)?;
    copy_inside(&mut from, ROOT, document, new, 0)?;
    document.close(new);
    Ok(())
}
/// Eine Verbunddatei im Speicher, nur zum Lesen
pub struct Memory(pub Vec<u8>);
impl Source for Memory {
    fn size(&self) -> verbund::Result<u64> {
        Ok(self.0.len() as u64)
    }
    fn read(&self, at: u64, target: &mut [u8]) -> verbund::Result<usize> {
        let from = self.0.len().min(usize::try_from(at).unwrap_or(usize::MAX));
        let count = target.len().min(self.0.len() - from);
        target[..count].copy_from_slice(&self.0[from..from + count]);
        Ok(count)
    }
    fn write(&self, _at: u64, _data: &[u8]) -> verbund::Result<()> {
        Err(verbund::Fault::DENIED)
    }
    fn resize(&self, _size: u64) -> verbund::Result<()> {
        Err(verbund::Fault::DENIED)
    }
    fn flush(&self) -> verbund::Result<()> {
        Ok(())
    }
}
/// Eine Datei im Speicher, die sich auch schreiben lässt
#[derive(Default)]
pub struct Sheet(RefCell<Vec<u8>>);
impl Sheet {
    pub fn take(&self) -> Vec<u8> {
        self.0.take()
    }
}
impl Source for Sheet {
    fn size(&self) -> verbund::Result<u64> {
        Ok(self.0.borrow().len() as u64)
    }
    fn read(&self, at: u64, target: &mut [u8]) -> verbund::Result<usize> {
        let data = self.0.borrow();
        let from = data.len().min(usize::try_from(at).unwrap_or(usize::MAX));
        let count = target.len().min(data.len() - from);
        target[..count].copy_from_slice(&data[from..from + count]);
        Ok(count)
    }
    fn write(&self, at: u64, part: &[u8]) -> verbund::Result<()> {
        let mut data = self.0.borrow_mut();
        let (from, to) = (at as usize, at as usize + part.len());
        if data.len() < to {
            data.resize(to, 0);
        }
        data[from..to].copy_from_slice(part);
        Ok(())
    }
    fn resize(&self, size: u64) -> verbund::Result<()> {
        self.0.borrow_mut().resize(size as usize, 0);
        Ok(())
    }
    fn flush(&self) -> verbund::Result<()> {
        Ok(())
    }
}
