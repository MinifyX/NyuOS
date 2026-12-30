// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Abfrage: vorbereiten, ausführen, Zeile für Zeile abholen.
//!
//! Bei mehreren Tabellen läuft die zuletzt genannte außen. Hängt eine Tabelle mit ihrem Schlüssel an einer anderen, wird sie dort nachgeschlagen.
use crate::{base::{Cell, Row, Table}, code, sql::{self, Name, Query, Relation, Test, Value}, Column, Database, Fault, Field, Record, Result};
use alloc::{collections::{BTreeMap, BTreeSet}, string::{String, ToString}, vec, vec::Vec};

/// Mehr Treffer hat keine vernünftige Abfrage. Ein bösartiges Paket füllte sonst den Speicher.
const MOST: usize = 1 << 22;
/// So viele Zeilen darf eine Abfrage höchstens ansehen.
const MOST_STEPS: usize = 1 << 28;

/// Stelle einer Spalte: welche Tabelle der Abfrage, welche Spalte darin
type Spot = (usize, usize);
#[derive(Clone, Debug)]
enum Pick {
    Spot(Spot),
    Fixed(Value),
}
#[derive(Clone, Debug)]
enum Check {
    Both(Vec<Check>),
    Either(Vec<Check>),
    Compare(Spot, Relation, Pick),
    Empty(Spot, bool),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum State {
    Ready,
    Running,
    Done,
}
/// Ergebnis einer Prüfung mit `MsiViewModify`
pub type Trouble = (u32, String);

pub struct View {
    query: Query,
    text: String,
    tables: Vec<String>,
    picks: Vec<Pick>,
    check: Option<Check>,
    order: Vec<Spot>,
    /// Gefundene Zeilen, je Tabelle eine Nummer
    found: Vec<Vec<u32>>,
    next: usize,
    state: State,
    asked: Record,
    /// Was `MsiViewGetError` noch zu melden hat
    pub troubles: Vec<Trouble>,
}

fn above(database: &Database, fault: Fault) -> Fault {
    if fault.number == 0 {
        return fault;
    }
    let mut parts = vec![database.name.clone()];
    parts.extend(fault.parts);
    Fault { parts, ..fault }
}
fn bad(text: &str, number: u16, what: &str) -> Fault {
    Fault::new(code::BAD_QUERY_SYNTAX, number, &[what, text])
}
struct Finder<'a> {
    database: &'a Database,
    tables: &'a [String],
    text: &'a str,
}
impl Finder<'_> {
    /// `open` hat alle bereitgemacht.
    fn table(&self, at: usize) -> Result<&Table> {
        self.database.table(&self.tables[at]).ok_or_else(|| bad(self.text, 2228, &self.tables[at]))
    }
    fn spot(&self, name: &Name) -> Result<Spot> {
        let fits = |&at: &usize| name.table.as_ref().is_none_or(|table| self.tables[at] == *table);
        if let Some(table) = name.table.as_ref().filter(|_| !(0..self.tables.len()).any(|at| fits(&at))) {
            return Err(bad(self.text, 2228, table));
        }
        for at in (0..self.tables.len()).filter(fits) {
            if let Some(column) = self.table(at)?.column(&name.column) {
                return Ok((at, column));
            }
        }
        Err(bad(self.text, 2235, &name.column))
    }
    fn column(&self, spot: Spot) -> Result<&Column> {
        Ok(&self.table(spot.0)?.columns[spot.1])
    }
    fn check(&self, test: &Test) -> Result<Check> {
        Ok(match test {
            Test::Both(left, right) => Check::Both(vec![self.check(left)?, self.check(right)?]),
            Test::Either(left, right) => Check::Either(vec![self.check(left)?, self.check(right)?]),
            Test::Empty(name, empty) => Check::Empty(self.spot(name)?, *empty),
            Test::Compare(name, relation, value) => {
                let spot = self.spot(name)?;
                let is_text = self.column(spot)?.kind & Column::TEXT != 0;
                let simple = matches!(relation, Relation::Equal | Relation::Other);
                let pick = match value {
                    Value::Name(other) => {
                        let other = self.spot(other)?;
                        if is_text != (self.column(other)?.kind & Column::TEXT != 0) {
                            return Err(bad(self.text, 2232, &self.column(other)?.name));
                        }
                        Pick::Spot(other)
                    }
                    Value::Text(text) if !is_text => return Err(bad(self.text, 2232, text)),
                    Value::Int(number) if is_text => return Err(bad(self.text, 2232, &number.to_string())),
                    value => Pick::Fixed(value.clone()),
                };
                // Größer und kleiner gibt es nur zwischen einer Zahl und einem festen Wert, zwischen zwei Spalten geht nur gleich.
                if !simple && is_text || *relation != Relation::Equal && matches!(pick, Pick::Spot(_)) {
                    return Err(Fault::new(code::BAD_QUERY_SYNTAX, 2237, &[self.text, ""]));
                }
                Check::Compare(spot, *relation, pick)
            }
        })
    }
}
/// Ein fester Wert als Zelle. `None`, wenn kein Eintrag so aussehen kann.
fn cell(database: &Database, value: &Value, asked: &Record, is_text: bool) -> Option<Cell> {
    let field = match value {
        Value::Asked(at) => asked.get(*at).clone(),
        Value::Int(value) => Field::Int(*value),
        Value::Text(text) => Field::text(text),
        _ => Field::Null,
    };
    if is_text {
        let text = field.to_text()?;
        return if text.is_empty() { Some(Cell::Null) } else { database.text_number(&text).map(Cell::Text) };
    }
    match field {
        Field::Null => Some(Cell::Null),
        field => field.to_int().map(Cell::Int),
    }
}
fn compare(left: Cell, relation: Relation, right: Cell) -> bool {
    let order = match (left, right) {
        // Leer ist nur gleich oder anders, nie größer oder kleiner.
        (Cell::Null, _) | (_, Cell::Null) if !matches!(relation, Relation::Equal | Relation::Other) => return false,
        (left, right) => left.cmp(&right),
    };
    match relation {
        Relation::Equal => order.is_eq(),
        Relation::Other => order.is_ne(),
        Relation::Less => order.is_lt(),
        Relation::More => order.is_gt(),
        Relation::AtMost => order.is_le(),
        Relation::AtLeast => order.is_ge(),
    }
}
/// Verbindungen zwischen Tabellen dürfen keinen Ring bilden. Zwei zwischen denselben Tabellen zählen als eine.
fn is_ring(check: &Check, tables: usize) -> bool {
    fn pairs(check: &Check, out: &mut BTreeSet<(usize, usize)>) {
        match check {
            Check::Both(all) => all.iter().for_each(|one| pairs(one, out)),
            Check::Compare(left, _, Pick::Spot(right)) if left.0 != right.0 => drop(out.insert((left.0.min(right.0), left.0.max(right.0)))),
            _ => {}
        }
    }
    let mut all = BTreeSet::new();
    pairs(check, &mut all);
    let mut groups: Vec<usize> = (0..tables).collect();
    all.into_iter().any(|(left, right)| {
        let (from, to) = (groups[left], groups[right]);
        groups.iter_mut().filter(|group| **group == from).for_each(|group| *group = to);
        from == to
    })
}
/// Eine Prüfung mit festen Zellen statt Werten
enum Ready {
    Both(Vec<Ready>),
    Either(Vec<Ready>),
    Spots(Spot, Relation, Spot),
    Fixed(Spot, Relation, Cell),
    Empty(Spot, bool),
    Always(bool),
}
impl Ready {
    /// Sind alle Tabellen dafür schon dran? `None`: noch nicht zu sagen
    fn fits(&self, rows: &[Option<&Row>]) -> Option<bool> {
        let cell = |spot: &Spot| rows[spot.0].map(|row| row.cells[spot.1]);
        match self {
            Ready::Both(all) => {
                let mut open = false;
                for one in all {
                    match one.fits(rows) {
                        Some(false) => return Some(false),
                        Some(true) => {}
                        None => open = true,
                    }
                }
                if open { None } else { Some(true) }
            }
            Ready::Either(all) => {
                let mut open = false;
                for one in all {
                    match one.fits(rows) {
                        Some(true) => return Some(true),
                        Some(false) => {}
                        None => open = true,
                    }
                }
                if open { None } else { Some(false) }
            }
            Ready::Spots(left, relation, right) => Some(compare(cell(left)?, *relation, cell(right)?)),
            Ready::Fixed(spot, relation, value) => Some(compare(cell(spot)?, *relation, *value)),
            Ready::Empty(spot, empty) => Some((cell(spot)? == Cell::Null) == *empty),
            Ready::Always(value) => Some(*value),
        }
    }
    /// Alles, was auf jeden Fall gelten muss
    fn musts<'a>(&'a self, out: &mut Vec<&'a Ready>) {
        match self {
            Ready::Both(all) => all.iter().for_each(|one| one.musts(out)),
            one => out.push(one),
        }
    }
}


/// Wie eine Abfrage durch ihre Tabellen läuft
struct Plan<'a> {
    tables: Vec<&'a Table>,
    /// Je Stufe eine Tabelle und, wenn es geht, womit sie dort nachgeschlagen wird
    levels: Vec<(usize, Option<Lookup>)>,
    ready: Option<Ready>,
}
struct Lookup {
    source: Spot,
    list: BTreeMap<Cell, Vec<u32>>,
}
#[derive(Default)]
struct Hits {
    found: Vec<Vec<u32>>,
    steps: usize,
}
impl<'a> Plan<'a> {
    fn new(tables: Vec<&'a Table>, ready: Option<Ready>) -> Plan<'a> {
        let mut musts = Vec::new();
        ready.iter().for_each(|ready| ready.musts(&mut musts));
        let pairs: Vec<(Spot, Spot)> = musts.iter().flat_map(|must| match must {
            Ready::Spots(left, Relation::Equal, right) if left.0 != right.0 => vec![(*left, *right), (*right, *left)],
            _ => Vec::new(),
        }).collect();
        // Von zwei verbundenen Tabellen läuft die kleinere außen, bei gleicher Größe die links genannte. Eine Tabelle, in der es
        // höchstens eine passende Zeile gibt, wird immer innen nachgeschlagen.
        let single = |spot: Spot| spot.1 == 0 && tables[spot.0].keys() == 1;
        let mut waits: BTreeMap<(usize, usize), bool> = BTreeMap::new();
        for pair in pairs.chunks_exact(2) {
            let (left, right) = pair[0];
            let left_waits = if single(left) != single(right) { single(left) } else { tables[left.0].rows.len() > tables[right.0].rows.len() };
            if !waits.contains_key(&(right.0, left.0)) {
                waits.entry((left.0, right.0)).or_insert(left_waits);
            }
        }
        let hangs = |at: usize, rest: &[usize]| waits.iter().any(|(&(left, right), &left_waits)| {
            let (inner, outer) = if left_waits { (left, right) } else { (right, left) };
            inner == at && rest.contains(&outer)
        });
        let mut rest: Vec<usize> = (0..tables.len()).rev().collect();
        let mut levels: Vec<(usize, Option<Lookup>)> = Vec::new();
        while !rest.is_empty() {
            let at = rest.remove(rest.iter().position(|&at| !hangs(at, &rest)).unwrap_or(0));
            let pair = pairs.iter().find(|(own, other)| own.0 == at && levels.iter().any(|level| level.0 == other.0));
            let lookup = pair.map(|&(own, source)| {
                let mut list: BTreeMap<Cell, Vec<u32>> = BTreeMap::new();
                tables[at].sorted().for_each(|(number, row)| list.entry(row.cells[own.1]).or_default().push(number));
                Lookup { source, list }
            });
            levels.push((at, lookup));
        }
        Plan { tables, levels, ready }
    }
    fn run(&self, level: usize, rows: &mut Vec<Option<&'a Row>>, numbers: &mut Vec<u32>, hits: &mut Hits) -> Result<()> {
        let Some((at, lookup)) = self.levels.get(level) else {
            if hits.found.len() >= MOST {
                return Err(Fault::plain(code::OUTOFMEMORY));
            }
            hits.found.push(numbers.clone());
            return Ok(());
        };
        let table = self.tables[*at];
        let source_row = lookup.as_ref().map_or(0, |lookup| numbers[lookup.source.0]);
        let mut one = |number: u32, row: &'a Row| {
            hits.steps += 1;
            if hits.steps > MOST_STEPS {
                return Err(Fault::plain(code::FUNCTION_FAILED));
            }
            (rows[*at], numbers[*at]) = (Some(row), number);
            let fits = self.ready.as_ref().is_none_or(|ready| ready.fits(rows) != Some(false));
            let done = if fits { self.run(level + 1, rows, numbers, hits) } else { Ok(()) };
            rows[*at] = None;
            done
        };
        match lookup {
            None => table.sorted().try_for_each(|(number, row)| one(number, row)),
            Some(Lookup { source, list }) => {
                let key = self.tables[source.0].rows.get(&source_row).map(|row| row.cells[source.1]);
                let all = key.and_then(|key| list.get(&key)).map_or(&[][..], Vec::as_slice);
                all.iter().try_for_each(|number| table.rows.get(number).map_or(Ok(()), |row| one(*number, row)))
            }
        }
    }
}

/// Was `MsiViewModify` tun soll
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Change {
    Seek,
    Refresh,
    Insert,
    Update,
    /// Ändern oder einfügen
    Assign,
    /// Wie `Update`, auch mit anderem Schlüssel
    Replace,
    /// Einfügen, wenn es das nicht genauso schon gibt
    Merge,
    Delete,
    InsertTemporary,
    Validate,
    ValidateNew,
    ValidateField,
    ValidateDelete,
}
impl Change {
    pub fn read(number: i32) -> Option<Change> {
        use Change::*;
        [Seek, Refresh, Insert, Update, Assign, Replace, Merge, Delete, InsertTemporary, Validate, ValidateNew, ValidateField, ValidateDelete].get(usize::try_from(number + 1).ok()?).copied()
    }
}

impl View {
    pub fn open(database: &mut Database, text: &str) -> Result<View> {
        View::prepare(database, text).map_err(|fault| above(database, fault))
    }
    fn prepare(database: &mut Database, text: &str) -> Result<View> {
        let query = sql::read(text)?;
        let tables: Vec<String> = match &query {
            Query::Select { tables, .. } | Query::Update { tables, .. } => tables.clone(),
            Query::Insert { table, .. } | Query::Delete { table, .. } | Query::Add { table, .. } | Query::Drop(table) | Query::Hold(table, _) => vec![table.clone()],
            Query::Create { table, .. } => {
                if database.prepare(table) {
                    return Err(Fault::new(code::BAD_QUERY_SYNTAX, 2204, &[table, text]));
                }
                Vec::new()
            }
        };
        for (at, table) in tables.iter().enumerate() {
            if !database.prepare(table) {
                return Err(bad(text, 2228, table));
            }
            if tables[..at].contains(table) {
                return Err(bad(text, 2230, table));
            }
        }
        let finder = Finder { database, tables: &tables, text };
        let mut new = View { query: Query::Drop(String::new()), text: text.into(), tables: Vec::new(), picks: Vec::new(), check: None, order: Vec::new(), found: Vec::new(), next: 0, state: State::Ready,
            asked: Record::default(), troubles: Vec::new() };
        let test = match &query {
            Query::Select { columns, test, order, .. } => {
                for value in columns {
                    new.picks.push(if let Value::Name(name) = value { Pick::Spot(finder.spot(name)?) } else { Pick::Fixed(value.clone()) });
                }
                if columns.is_empty() {
                    for at in 0..tables.len() {
                        new.picks.extend((0..finder.table(at)?.columns.len()).map(|column| Pick::Spot((at, column))));
                    }
                }
                for name in order {
                    new.order.push(finder.spot(name)?);
                }
                test.as_ref()
            }
            Query::Insert { columns, .. } => {
                for name in columns {
                    new.picks.push(Pick::Spot(finder.spot(name)?));
                }
                None
            }
            Query::Update { set, test, .. } => {
                for (name, _) in set {
                    new.picks.push(Pick::Spot(finder.spot(name)?));
                }
                test.as_ref()
            }
            Query::Delete { test, .. } => test.as_ref(),
            Query::Add { column, .. } if finder.table(0)?.column(&column.name).is_some() => return Err(bad(text, 2242, &column.name)),
            _ => None,
        };
        new.check = test.map(|test| finder.check(test)).transpose()?;
        if new.check.as_ref().is_some_and(|check| is_ring(check, tables.len())) {
            return Err(Fault::new(code::BAD_QUERY_SYNTAX, 2237, &[text, ""]));
        }
        (new.query, new.tables) = (query, tables);
        Ok(new)
    }
    fn is_nullable(&self, database: &Database, spot: Spot) -> bool {
        database.table(&self.tables[spot.0]).is_some_and(|table| table.columns[spot.1].is_nullable())
    }
    /// `must`: Ohne das geht gar nichts, es steht also hinter keinem `OR`.
    fn ready(&self, database: &Database, check: &Check, must: bool) -> Ready {
        let list = |all: &[Check], must| all.iter().map(|one| self.ready(database, one, must)).collect();
        match check {
            Check::Both(all) => Ready::Both(list(all, must)),
            Check::Either(all) => Ready::Either(list(all, false)),
            Check::Empty(spot, empty) => Ready::Empty(*spot, *empty),
            // Zwei Spalten derselben Tabelle vergleicht Windows hier nur, wenn beide leer sein dürfen. Sonst findet es nichts.
            Check::Compare(spot, _, Pick::Spot(other)) if must && spot.0 == other.0 && !(self.is_nullable(database, *spot) && self.is_nullable(database, *other)) => Ready::Always(false),
            Check::Compare(spot, relation, Pick::Spot(other)) => Ready::Spots(*spot, *relation, *other),
            Check::Compare(spot, relation, Pick::Fixed(value)) => {
                let is_text = database.table(&self.tables[spot.0]).is_some_and(|table| table.columns[spot.1].kind & Column::TEXT != 0);
                match cell(database, value, &self.asked, is_text) {
                    Some(cell) => Ready::Fixed(*spot, *relation, cell),
                    // Diesen Text gibt es nirgends, also ist jeder Eintrag anders.
                    None => Ready::Always(*relation == Relation::Other),
                }
            }
        }
    }
    fn search(&mut self, database: &mut Database) -> Result<()> {
        for table in &self.tables {
            if !database.prepare(table) {
                return Err(Fault::new(code::FUNCTION_FAILED, 2228, &[table, &self.text]));
            }
        }
        let ready = self.check.as_ref().map(|check| self.ready(database, check, true));
        let tables: Vec<&Table> = self.tables.iter().filter_map(|name| database.table(name)).collect();
        let count = tables.len();
        let plan = Plan::new(tables, ready);
        let mut hits = Hits::default();
        plan.run(0, &mut vec![None; count], &mut vec![0; count], &mut hits)?;
        let cell = |numbers: &[u32], spot: Spot| plan.tables[spot.0].rows.get(&numbers[spot.0]).map_or(Cell::Null, |row| row.cells[spot.1]);
        if matches!(self.query, Query::Select { distinct: true, .. }) {
            let mut seen = BTreeSet::new();
            hits.found.retain(|numbers| seen.insert(self.picks.iter().map(|pick| if let Pick::Spot(spot) = pick { cell(numbers, *spot) } else { Cell::Null }).collect::<Vec<_>>()));
        }
        if !self.order.is_empty() {
            hits.found.sort_by_cached_key(|numbers| self.order.iter().map(|&spot| cell(numbers, spot)).collect::<Vec<_>>());
        }
        (self.found, self.next) = (hits.found, 0);
        Ok(())
    }
    fn value(&self, value: &Value) -> Field {
        match value {
            Value::Asked(at) => self.asked.get(*at).clone(),
            Value::Int(value) => Field::Int(*value),
            Value::Text(text) => Field::text(text),
            _ => Field::Null,
        }
    }
    pub fn execute(&mut self, database: &mut Database, asked: Option<&Record>) -> Result<()> {
        self.asked = asked.cloned().unwrap_or_default();
        self.act(database).map_err(|fault| above(database, fault))?;
        self.state = if matches!(self.query, Query::Select { .. }) { State::Running } else { State::Done };
        Ok(())
    }
    fn act(&mut self, database: &mut Database) -> Result<()> {
        let query = self.query.clone();
        match query {
            Query::Select { .. } => return self.search(database),
            Query::Insert { table, values, temporary, .. } => {
                let columns = database.table(&table).map(|table| table.columns.clone()).ok_or(Fault::plain(code::FUNCTION_FAILED))?;
                let mut fields = vec![Field::Null; columns.len()];
                for (order, (pick, value)) in self.picks.iter().zip(&values).enumerate() {
                    let Pick::Spot((_, at)) = pick else { continue };
                    let field = self.value(value);
                    // Was in dieser Spalte gar nicht stehen kann, nennt Windows mit seiner Stelle im Auftrag.
                    let is_wrong = match (&field, value) {
                        (Field::Null, _) => !columns[*at].is_nullable(),
                        (Field::Int(i32::MIN), _) => return Err(Fault::new(code::FUNCTION_FAILED, 2259, &["", ""])),
                        (field, _) => database.cell(&columns[*at], field).is_none(),
                    };
                    if is_wrong {
                        return Err(Fault::new(code::FUNCTION_FAILED, 2210, &[&order.to_string()]));
                    }
                    fields[*at] = field;
                }
                database.insert(&table, &fields, temporary)?;
            }
            Query::Update { tables, set, .. } => {
                self.search(database)?;
                for numbers in core::mem::take(&mut self.found) {
                    for (at, table) in tables.iter().enumerate() {
                        let mut new = Vec::new();
                        for (pick, (_, value)) in self.picks.iter().zip(&set) {
                            if let Pick::Spot((which, column)) = pick {
                                if *which == at {
                                    new.push((*column, self.value(value)));
                                }
                            }
                        }
                        if !new.is_empty() {
                            database.update(table, numbers[at], &new)?;
                        }
                    }
                }
            }
            Query::Delete { table, .. } => {
                self.search(database)?;
                for numbers in core::mem::take(&mut self.found) {
                    database.delete(&table, numbers[0])?;
                }
            }
            Query::Create { table, columns, hold } => database.create_table(&table, columns, hold)?,
            Query::Drop(table) => database.drop_table(&table),
            Query::Add { table, column, hold } => {
                database.add_column(&table, column);
                if hold {
                    database.hold(&table, true);
                }
            }
            Query::Hold(table, on) => database.hold(&table, on),
        }
        Ok(())
    }
    fn record(&self, database: &Database, numbers: &[u32]) -> Option<Record> {
        let mut fields = Vec::with_capacity(self.picks.len());
        for pick in &self.picks {
            fields.push(match pick {
                Pick::Fixed(value) => self.value(value),
                Pick::Spot((table, column)) => {
                    let name = &self.tables[*table];
                    database.field(name, database.table(name)?.rows.get(&numbers[*table])?, *column)
                }
            });
        }
        Some(Record::of(fields))
    }
    /// `None`: keine mehr
    pub fn fetch(&mut self, database: &Database) -> Result<Option<Record>> {
        if self.state != State::Running {
            return Err(Fault::plain(code::FUNCTION_FAILED));
        }
        while let Some(numbers) = self.found.get(self.next) {
            self.next += 1;
            // Inzwischen gelöscht?
            if let Some(record) = self.record(database, numbers) {
                return Ok(Some(record));
            }
        }
        self.state = State::Done;
        Ok(None)
    }
    pub fn close(&mut self) {
        (self.state, self.next) = (State::Ready, 0);
        self.found.clear();
    }
    /// Alle Zeilen einer Abfrage, für den eigenen Gebrauch
    pub fn all(database: &mut Database, text: &str, asked: &[Field]) -> Result<Vec<Record>> {
        let mut view = View::open(database, text)?;
        view.execute(database, Some(&Record::of(asked.to_vec())))?;
        let mut all = Vec::new();
        if !matches!(view.query, Query::Select { .. }) {
            return Ok(all);
        }
        while let Some(record) = view.fetch(database)? {
            all.push(record);
        }
        Ok(all)
    }
    /// Namen oder Arten der Spalten
    pub fn columns(&self, database: &Database, kinds: bool) -> Record {
        let one = |pick: &Pick| match pick {
            Pick::Spot((table, column)) => database.table(&self.tables[*table]).and_then(|table| table.columns.get(*column)).map_or(Field::Null, |column| {
                Field::text(&if kinds { column.about() } else { column.name.to_string() })
            }),
            Pick::Fixed(value) => match (kinds, value) {
                (false, _) => Field::Null,
                (true, Value::Int(_)) => Field::text("f2"),
                (true, _) => Field::text("f0"),
            },
        };
        Record::of(if matches!(self.query, Query::Select { .. }) { self.picks.iter().map(one).collect() } else { Vec::new() })
    }

    /// Ändert über einen Datensatz, so wie ihn `fetch` geliefert hat. Das geht nur bei einer einzelnen Tabelle.
    pub fn modify(&mut self, database: &mut Database, change: Change, record: &mut Record) -> Result<()> {
        let fail = || Fault::plain(code::FUNCTION_FAILED);
        let [table] = &self.tables[..] else { return Err(fail()) };
        let table = table.clone();
        if !matches!(self.query, Query::Select { .. }) || self.state == State::Ready {
            return Err(fail());
        }
        let columns = database.table(&table).ok_or_else(fail)?.columns.clone();
        let keys = columns.iter().take_while(|column| column.is_key()).count();
        // Zuordnung: Feld im Datensatz zu Spalte
        let places: Vec<(usize, usize)> = self.picks.iter().enumerate().filter_map(|(at, pick)| if let Pick::Spot((_, column)) = pick { Some((at + 1, *column)) } else { None }).collect();
        let mut fields = vec![Field::Null; columns.len()];
        places.iter().for_each(|&(at, column)| fields[column] = record.get(at).clone());
        let current = self.next.checked_sub(1).and_then(|at| self.found.get(at)).map(|numbers| numbers[0]);
        let mut key = Vec::new();
        for (column, field) in columns.iter().zip(&fields).take(keys) {
            key.push(database.cell(column, field).unwrap_or(Cell::Null));
        }
        let same = database.table(&table).and_then(|table| table.find(&key));
        let set = |keys_too: bool| -> Vec<(usize, Field)> { places.iter().filter(|place| keys_too || place.1 >= keys).map(|&(at, column)| (column, record.get(at).clone())).collect() };
        match change {
            Change::Seek | Change::Refresh => {
                let number = if change == Change::Seek { same } else { current };
                let new = number.and_then(|number| self.record(database, &[number])).ok_or_else(fail)?;
                *record = new;
                if let Some(at) = number.and_then(|number| self.found.iter().position(|numbers| numbers[0] == number)) {
                    self.next = at + 1;
                }
            }
            Change::Insert | Change::InsertTemporary => {
                let number = database.insert(&table, &fields, change == Change::InsertTemporary)?;
                self.found.insert(self.next.min(self.found.len()), vec![number]);
                self.next = (self.next + 1).min(self.found.len());
            }
            Change::Update => database.update(&table, current.ok_or_else(fail)?, &set(true))?,
            Change::Assign => match same {
                Some(number) => database.update(&table, number, &set(false))?,
                None => drop(database.insert(&table, &fields, false)?),
            },
            Change::Replace => {
                let old = current.ok_or_else(fail)?;
                if same == Some(old) {
                    database.update(&table, old, &set(false))?;
                } else {
                    // Was die Abfrage nicht zeigt, zieht mit um.
                    let row = database.table(&table).and_then(|table| table.rows.get(&old)).cloned().ok_or_else(fail)?;
                    for at in (0..columns.len()).filter(|at| !places.iter().any(|place| place.1 == *at)) {
                        fields[at] = database.field(&table, &row, at);
                    }
                    if same.is_some() {
                        return Err(fail());
                    }
                    let number = database.insert(&table, &fields, row.temporary)?;
                    database.delete(&table, old)?;
                    let at = self.next - 1;
                    self.found[at] = vec![number];
                }
            }
            Change::Merge => match same {
                Some(number) => {
                    let row = database.table(&table).and_then(|table| table.rows.get(&number)).cloned().ok_or_else(fail)?;
                    let equal = places.iter().all(|&(at, column)| database.field(&table, &row, column).to_text() == record.get(at).to_text());
                    if !equal {
                        return Err(fail());
                    }
                }
                None => drop(database.insert(&table, &fields, false)?),
            },
            Change::Delete => database.delete(&table, current.ok_or_else(fail)?)?,
            Change::Validate | Change::ValidateNew | Change::ValidateField => {
                self.troubles.clear();
                for &(at, column) in &places {
                    let (about, field) = (&columns[column], record.get(at));
                    let kind = match field {
                        Field::Null if !about.is_nullable() => 2,
                        field => {
                            let long = field.to_text().is_some_and(|text| about.is_text() && about.kind & 0xff != 0 && text.encode_utf16().count() > usize::from(about.kind & 0xff));
                            if long { 24 } else if database.cell(about, field).is_none() { 4 } else { 0 }
                        }
                    };
                    if kind != 0 {
                        self.troubles.push((kind, about.name.to_string()));
                    }
                }
                if change == Change::ValidateNew && same.is_some() {
                    self.troubles.insert(0, (1, columns[0].name.to_string()));
                }
                if !self.troubles.is_empty() {
                    return Err(Fault::plain(code::INVALID_DATA));
                }
            }
            Change::ValidateDelete => {}
        }
        Ok(())
    }
}
