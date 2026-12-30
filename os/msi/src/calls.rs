// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufrufe als Nachricht. Eine eigene Aktion eines Pakets läuft in einem anderen Prozess als die Installation, und ihre Aufrufe kommen über
//! eine Leitung. Damit beides denselben Weg nimmt, sieht auch ein gewöhnlicher Aufruf so aus.
use crate::{code, summary::{Property, Summary}, view::{Change, Trouble}, Column, Database, Fault, Field, Record, View};
use alloc::{collections::BTreeMap, rc::Rc, string::{String, ToString}, vec, vec::Vec};
use core::cell::RefCell;

macro_rules! ops {
    ($($name:ident),*) => {
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        #[repr(u16)]
        pub enum Op { $($name),* }
        const OPS: &[Op] = &[$(Op::$name),*];
    };
}
ops!(Close, OpenView, Keys, IsPersistent, Commit, State, Execute, Fetch, Modify, CloseView, Columns, ViewError, OpenSummary, SummaryCount, SummaryGet, SummarySet, SummarySave,
    ActiveDatabase, Property, SetProperty, Format, Condition, Language, Mode, SetMode, SourcePath, TargetPath, SetTargetPath, FeatureState, SetFeatureState, SetFeatureAttributes, ComponentState,
    SetComponentState, FeatureCost, ComponentCost, FeatureStates, InstallLevel, CheckSpace, Message, Action, Sequence, FeatureInfo);

#[derive(Clone, PartialEq, Debug)]
pub struct Ask {
    pub op: Op,
    pub handle: u32,
    pub numbers: Vec<i64>,
    pub texts: Vec<String>,
    pub record: Option<Record>,
}
impl Ask {
    pub fn new(op: Op, handle: u32, numbers: &[i64], texts: &[&str]) -> Ask {
        Ask { op, handle, numbers: numbers.into(), texts: texts.iter().map(|&text| text.into()).collect(), record: None }
    }
    pub fn with(self, record: Option<Record>) -> Ask {
        Ask { record, ..self }
    }
    pub fn number(&self, at: usize) -> i64 {
        self.numbers.get(at).copied().unwrap_or(0)
    }
    pub fn text(&self, at: usize) -> &str {
        self.texts.get(at).map_or("", |text| text)
    }
    pub fn pack(&self) -> Vec<u8> {
        pack(self.op as u32, self.handle, &self.numbers, &self.texts, self.record.as_ref())
    }
    pub fn unpack(data: &[u8]) -> Option<Ask> {
        let (op, handle, numbers, texts, record) = unpack(data)?;
        Some(Ask { op: *OPS.get(op as usize)?, handle, numbers, texts, record })
    }
}
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Answer {
    pub code: u32,
    /// Ein neues Objekt, sonst 0
    pub handle: u32,
    pub numbers: Vec<i64>,
    pub texts: Vec<String>,
    pub record: Option<Record>,
}
impl Answer {
    pub fn code(code: u32) -> Answer {
        Answer { code, ..Answer::default() }
    }
    pub fn text(text: &str) -> Answer {
        Answer { texts: vec![text.into()], ..Answer::default() }
    }
    pub fn numbers(numbers: &[i64]) -> Answer {
        Answer { numbers: numbers.into(), ..Answer::default() }
    }
    pub fn handle(handle: u32) -> Answer {
        Answer { handle, ..Answer::default() }
    }
    pub fn record(record: Record) -> Answer {
        Answer { record: Some(record), ..Answer::default() }
    }
    pub fn pack(&self) -> Vec<u8> {
        pack(self.code, self.handle, &self.numbers, &self.texts, self.record.as_ref())
    }
    pub fn unpack(data: &[u8]) -> Option<Answer> {
        let (code, handle, numbers, texts, record) = unpack(data)?;
        Some(Answer { code, handle, numbers, texts, record })
    }
}
/// Der Datensatz sagt, was falsch war: Nummer des Fehlers, Datenbank und weitere Angaben.
impl From<Fault> for Answer {
    fn from(fault: Fault) -> Answer {
        let about = (fault.number != 0).then(|| Record::of(core::iter::once(Field::Int(fault.number.into())).chain(fault.parts.iter().map(|part| Field::text(part))).collect()));
        Answer { record: about, ..Answer::code(fault.code) }
    }
}

fn pack(first: u32, handle: u32, numbers: &[i64], texts: &[String], record: Option<&Record>) -> Vec<u8> {
    let mut out = Vec::new();
    let bytes = |data: &[u8], out: &mut Vec<u8>| {
        out.extend((data.len() as u32).to_le_bytes());
        out.extend(data);
    };
    out.extend(first.to_le_bytes());
    out.extend(handle.to_le_bytes());
    out.extend((numbers.len() as u32).to_le_bytes());
    numbers.iter().for_each(|number| out.extend(number.to_le_bytes()));
    out.extend((texts.len() as u32).to_le_bytes());
    texts.iter().for_each(|text| bytes(text.as_bytes(), &mut out));
    let fields = record.map_or(&[][..], Record::fields);
    out.extend((fields.len() as u32).to_le_bytes());
    for field in fields {
        match field {
            Field::Null => out.push(0),
            Field::Int(value) => {
                out.push(1);
                out.extend(value.to_le_bytes());
            }
            Field::Text(text) => {
                out.push(2);
                bytes(text.as_bytes(), &mut out);
            }
            Field::Data(data) => {
                out.push(3);
                bytes(data, &mut out);
            }
        }
    }
    out
}
type Parts = (u32, u32, Vec<i64>, Vec<String>, Option<Record>);
fn unpack(data: &[u8]) -> Option<Parts> {
    struct Reader<'a>(&'a [u8]);
    impl<'a> Reader<'a> {
        fn take(&mut self, count: usize) -> Option<&'a [u8]> {
            let (part, rest) = self.0.split_at_checked(count)?;
            self.0 = rest;
            Some(part)
        }
        fn number(&mut self) -> Option<u32> {
            self.take(4)?.try_into().ok().map(u32::from_le_bytes)
        }
        fn bytes(&mut self) -> Option<&'a [u8]> {
            let count = self.number()?;
            self.take(count as usize)
        }
        fn text(&mut self) -> Option<String> {
            self.bytes().map(|bytes| String::from_utf8_lossy(bytes).into_owned())
        }
    }
    let mut reader = Reader(data);
    let (first, handle) = (reader.number()?, reader.number()?);
    let (mut numbers, mut texts, mut fields) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..reader.number()? {
        numbers.push(i64::from_le_bytes(reader.take(8)?.try_into().ok()?));
    }
    for _ in 0..reader.number()? {
        texts.push(reader.text()?);
    }
    let count = reader.number()?;
    for _ in 0..count {
        fields.push(match reader.take(1)?[0] {
            0 => Field::Null,
            1 => Field::Int(reader.number()? as i32),
            2 => Field::Text(reader.text()?),
            _ => Field::Data(Rc::new(reader.bytes()?.to_vec())),
        });
    }
    let record = (count > 0).then(|| {
        let first = fields.remove(0);
        let mut record = Record::of(fields);
        record.set(0, first);
        record
    });
    Some((first, handle, numbers, texts, record))
}

pub type Shared = Rc<RefCell<Database>>;
enum Object {
    Database(Shared),
    View(View, Shared),
    /// Mit den Änderungen, die noch möglich sind
    Summary(Summary, Option<Shared>, u32),
}
/// Alles, was ein Prozess gerade offen hat
#[derive(Default)]
pub struct Store {
    objects: BTreeMap<u32, Object>,
    last: u32,
}
impl Store {
    pub const fn new() -> Store {
        Store { objects: BTreeMap::new(), last: 0 }
    }
    fn add(&mut self, object: Object) -> Answer {
        self.last += 1;
        self.objects.insert(self.last, object);
        Answer::handle(self.last)
    }
    pub fn add_database(&mut self, database: Shared) -> Answer {
        self.add(Object::Database(database))
    }
    pub fn add_summary(&mut self, summary: Summary, database: Option<Shared>, changes: u32) -> Answer {
        self.add(Object::Summary(summary, database, changes))
    }
    pub fn database(&self, handle: u32) -> Option<Shared> {
        if let Some(Object::Database(database)) = self.objects.get(&handle) { Some(database.clone()) } else { None }
    }
    pub fn len(&self) -> usize {
        self.objects.len()
    }
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
    }
    pub fn run(&mut self, ask: &Ask) -> Answer {
        if ask.op == Op::Close {
            return Answer::code(if self.objects.remove(&ask.handle).is_some() { code::SUCCESS } else { code::INVALID_HANDLE });
        }
        let new = match self.objects.get_mut(&ask.handle) {
            None => return Answer::code(code::INVALID_HANDLE),
            Some(Object::Database(database)) => match ask.op {
                Op::OpenView => View::open(&mut database.borrow_mut(), ask.text(0)).map(|view| Object::View(view, database.clone())),
                Op::OpenSummary => {
                    let summary = Summary::of(&database.borrow());
                    Ok(Object::Summary(summary, Some(database.clone()), ask.number(0) as u32))
                }
                _ => return on_database(&mut database.borrow_mut(), ask),
            },
            Some(Object::View(view, database)) => return on_view(view, &mut database.borrow_mut(), ask).unwrap_or_else(Answer::from),
            Some(Object::Summary(summary, database, left)) => return on_summary(summary, database.as_ref(), left, ask).unwrap_or_else(Answer::from),
        };
        match new {
            Ok(object) => self.add(object),
            Err(fault) => fault.into(),
        }
    }
}
fn on_database(database: &mut Database, ask: &Ask) -> Answer {
    match ask.op {
        Op::Commit => database.commit().map_or_else(Answer::from, |()| Answer::default()),
        Op::State => Answer::numbers(&[i64::from(database.mode != crate::Mode::Read)]),
        // 0 falsche Angabe, 1 ja, 2 gibt es nicht, 3 nur auf Zeit
        Op::IsPersistent | Op::Keys if ask.text(0).starts_with('_') && !database.has_table(ask.text(0)) => match ask.op {
            Op::Keys => Answer::code(code::INVALID_TABLE),
            _ => Answer::numbers(&[2]),
        },
        Op::IsPersistent => Answer::numbers(&[match (database.prepare(ask.text(0)), database.table(ask.text(0))) {
            (true, Some(table)) if !table.temporary => 1,
            (true, _) => 0,
            _ => 2,
        }]),
        Op::Keys => {
            if !database.prepare(ask.text(0)) {
                return Answer::code(code::INVALID_TABLE);
            }
            let Some(table) = database.table(ask.text(0)) else { return Answer::code(code::INVALID_TABLE) };
            let mut record = Record::of(table.columns.iter().filter(|column| column.is_key()).map(|column: &Column| Field::text(&column.name)).collect());
            record.set(0, Field::text(ask.text(0)));
            Answer::record(record)
        }
        _ => Answer::code(code::INVALID_HANDLE),
    }
}
fn on_view(view: &mut View, database: &mut Database, ask: &Ask) -> crate::Result<Answer> {
    Ok(match ask.op {
        Op::Execute => {
            view.execute(database, ask.record.as_ref())?;
            Answer::default()
        }
        Op::Fetch => view.fetch(database)?.map_or(Answer::code(code::NO_MORE_ITEMS), Answer::record),
        Op::CloseView => {
            view.close();
            Answer::default()
        }
        Op::Columns => match ask.number(0) {
            kind @ (0 | 1) => Answer::record(view.columns(database, kind == 1)),
            _ => Answer::code(code::INVALID_PARAMETER),
        },
        Op::Modify => {
            let Some(change) = Change::read(ask.number(0) as i32) else { return Ok(Answer::code(code::INVALID_PARAMETER)) };
            let mut record = ask.record.clone().unwrap_or_default();
            view.modify(database, change, &mut record)?;
            Answer::record(record)
        }
        Op::ViewError => {
            let next: Option<Trouble> = if view.troubles.is_empty() { None } else { Some(view.troubles.remove(0)) };
            let (number, column) = next.unwrap_or_default();
            Answer { numbers: vec![number.into()], ..Answer::text(&column) }
        }
        _ => Answer::code(code::INVALID_HANDLE),
    })
}
/// Texte und Zahlen einer Angabe: Art, Zahl, Zeit, Text
fn on_summary(summary: &mut Summary, database: Option<&Shared>, left: &mut u32, ask: &Ask) -> crate::Result<Answer> {
    let id = ask.number(0) as u32;
    Ok(match ask.op {
        Op::SummaryCount => Answer::numbers(&[summary.count() as i64]),
        Op::SummaryGet if id > 19 => Answer::code(code::UNKNOWN_PROPERTY),
        Op::SummaryGet => {
            let (kind, number, time, text) = match summary.get(id) {
                None => (0, 0, 0, String::new()),
                Some(Property::Short(value)) => (2, (*value).into(), 0, String::new()),
                Some(Property::Int(value)) => (3, *value, 0, String::new()),
                Some(Property::Time(time)) => (64, 0, *time as i64, String::new()),
                Some(Property::Text(text)) => (30, 0, 0, text.to_string()),
            };
            Answer { numbers: vec![kind, number.into(), time], ..Answer::text(&text) }
        }
        Op::SummarySet => {
            if id > 19 {
                return Ok(Answer::code(code::UNKNOWN_PROPERTY));
            }
            if *left == 0 {
                return Ok(Answer::code(code::FUNCTION_FAILED));
            }
            let property = match ask.number(1) {
                0 => None,
                2 | 3 => Some(Property::Int(ask.number(2) as i32)),
                30 => Some(Property::Text(ask.text(0).into())),
                64 => Some(Property::Time(ask.number(3) as u64)),
                _ => return Ok(Answer::code(code::DATATYPE_MISMATCH)),
            };
            summary.set(id, property)?;
            *left -= 1;
            Answer::default()
        }
        Op::SummarySave => {
            let Some(database) = database else { return Ok(Answer::code(code::FUNCTION_FAILED)) };
            summary.save(&mut database.borrow_mut())?;
            Answer::default()
        }
        _ => Answer::code(code::INVALID_HANDLE),
    })
}

#[cfg(test)]
#[test]
fn messages_survive_the_pipe() {
    let record = Record::of(vec![Field::text("[1]"), Field::Int(-7), Field::Null, Field::Data(Rc::new(vec![1u8, 2, 3])), Field::text("Grüße")]);
    let ask = Ask::new(Op::FeatureInfo, 9, &[i64::MIN, 3], &["", "Ü"]).with(Some(record.clone()));
    let (data, back) = (ask.pack(), Ask::unpack(&ask.pack()).unwrap());
    assert!(back.op == ask.op && back.numbers == ask.numbers && back.texts == ask.texts && back.handle == 9);
    assert!(back.record.unwrap().text(5) == "Grüße");
    let answer = Answer { code: 1603, handle: 4, ..Answer::text("x").clone() };
    assert_eq!(Answer::unpack(&answer.pack()), Some(answer));
    // Abgeschnitten oder verbogen heißt abgelehnt, nie abgestürzt.
    assert!((0..data.len()).all(|end| Ask::unpack(&data[..end]).is_none()));
    for at in 0..data.len() {
        let mut bad = data.clone();
        bad[at] ^= 0xff;
        let _ = Ask::unpack(&bad);
    }
}
