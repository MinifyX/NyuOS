// SPDX-License-Identifier: GPL-2.0-or-later
//! Das kleine SQL des Installers: vom Text zum Auftrag. Ob es Tabellen und Spalten gibt, prüft erst `view`.
use crate::{code, record, Column, Fault, Result};
use alloc::{boxed::Box, string::String, vec::Vec};

/// Tiefer geschachtelte Klammern sind Unsinn.
const DEEPEST: usize = 64;

#[derive(Clone, PartialEq, Debug)]
pub struct Name {
    pub table: Option<String>,
    pub column: String,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Value {
    Null,
    Int(i32),
    Text(String),
    /// Das wievielte Fragezeichen, ab 1
    Asked(usize),
    Name(Name),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Relation {
    Equal,
    Other,
    Less,
    More,
    AtMost,
    AtLeast,
}
#[derive(Clone, PartialEq, Debug)]
pub enum Test {
    Both(Box<Test>, Box<Test>),
    Either(Box<Test>, Box<Test>),
    Compare(Name, Relation, Value),
    /// `true`: ist leer
    Empty(Name, bool),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Query {
    /// Ohne Spalten sind alle gemeint.
    Select { distinct: bool, columns: Vec<Value>, tables: Vec<String>, test: Option<Test>, order: Vec<Name> },
    Insert { table: String, columns: Vec<Name>, values: Vec<Value>, temporary: bool },
    Update { tables: Vec<String>, set: Vec<(Name, Value)>, test: Option<Test> },
    Delete { table: String, test: Option<Test> },
    Create { table: String, columns: Vec<Column>, hold: bool },
    Drop(String),
    Add { table: String, column: Column, hold: bool },
    Hold(String, bool),
}

#[derive(Clone, PartialEq, Debug)]
enum Token<'a> {
    /// Ein Wort, und ob es in Schrägstrichen stand
    Word(&'a str, bool),
    Text(&'a str),
    Number(&'a str),
    Sign(&'a str),
}
impl<'a> Token<'a> {
    fn plain(&self) -> &'a str {
        match self {
            Token::Word(text, _) | Token::Text(text) | Token::Number(text) | Token::Sign(text) => text,
        }
    }
}
fn tokens(text: &str) -> Vec<Token<'_>> {
    let mut all = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let word = |c: char| c.is_ascii_alphanumeric() || c == '_';
        let length = |fits: &dyn Fn(char) -> bool| rest.find(|c: char| !fits(c)).unwrap_or(rest.len());
        let (token, used) = match first {
            '`' | '\'' => match rest[1..].find(first) {
                Some(end) if first == '`' => (Token::Word(&rest[1..=end], true), end + 2),
                Some(end) => (Token::Text(&rest[1..=end]), end + 2),
                None => (Token::Sign(rest), rest.len()),
            },
            '0'..='9' => length(&word).pipe(|end| (Token::Number(&rest[..end]), end)),
            '-' if rest[1..].starts_with(|c: char| c.is_ascii_digit()) => (1 + rest[1..].find(|c: char| !word(c)).unwrap_or(rest.len() - 1)).pipe(|end| (Token::Number(&rest[..end]), end)),
            _ if word(first) => length(&word).pipe(|end| (Token::Word(&rest[..end], false), end)),
            '<' if rest[1..].starts_with(['>', '=']) => (Token::Sign(&rest[..2]), 2),
            '>' if rest[1..].starts_with('=') => (Token::Sign(&rest[..2]), 2),
            '+' => length(&|c| c == '+' || word(c)).pipe(|end| (Token::Word(&rest[..end], true), end)),
            _ => (Token::Sign(&rest[..first.len_utf8()]), first.len_utf8()),
        };
        all.push(token);
        rest = rest[used..].trim_start();
    }
    all
}
trait Pipe: Sized {
    fn pipe<T>(self, work: impl FnOnce(Self) -> T) -> T {
        work(self)
    }
}
impl Pipe for usize {}

struct Parser<'a> {
    all: Vec<Token<'a>>,
    at: usize,
    text: &'a str,
    asked: usize,
}
/// Meldet auch, welche Stelle nicht passt. Den Pfad der Datenbank setzt `view` davor.
pub fn read(text: &str) -> Result<Query> {
    let mut parser = Parser { all: tokens(text), at: 0, text, asked: 0 };
    let query = parser.query()?;
    if parser.at < parser.all.len() { Err(parser.wrong()) } else { Ok(query) }
}
const TYPES: [(&str, u16); 8] = [("CHAR", Column::TEXT | Column::SHORT), ("CHARACTER", Column::TEXT | Column::SHORT), ("LONGCHAR", Column::TEXT | Column::SHORT), ("SHORT", Column::SHORT | 2),
    ("INT", Column::SHORT | 2), ("INTEGER", Column::SHORT | 2), ("LONG", 4), ("OBJECT", Column::TEXT)];

impl<'a> Parser<'a> {
    fn wrong(&self) -> Fault {
        Fault::new(code::BAD_QUERY_SYNTAX, 2237, &[self.text, ""])
    }
    fn bad(&self, number: u16, what: &str) -> Fault {
        Fault::new(code::BAD_QUERY_SYNTAX, number, &[what, self.text])
    }
    fn next_text(&self) -> &'a str {
        self.all.get(self.at).map_or("", Token::plain)
    }
    fn word(&mut self, wanted: &str) -> bool {
        let fits = matches!(self.all.get(self.at), Some(Token::Word(word, false)) if word.eq_ignore_ascii_case(wanted));
        self.at += usize::from(fits);
        fits
    }
    fn sign(&mut self, wanted: &str) -> bool {
        let fits = matches!(self.all.get(self.at), Some(Token::Sign(sign)) if *sign == wanted);
        self.at += usize::from(fits);
        fits
    }
    fn need(&mut self, fits: impl FnOnce(&mut Self) -> bool) -> Result<()> {
        if fits(self) { Ok(()) } else { Err(self.wrong()) }
    }
    fn table(&mut self) -> Result<String> {
        match self.all.get(self.at) {
            Some(Token::Word(name, _)) => {
                self.at += 1;
                Ok((*name).into())
            }
            _ => Err(self.wrong()),
        }
    }
    fn name(&mut self) -> Result<Name> {
        let first = self.table()?;
        Ok(if self.sign(".") { Name { table: Some(first), column: self.table()? } } else { Name { table: None, column: first } })
    }
    fn list<T>(&mut self, mut one: impl FnMut(&mut Self) -> Result<T>) -> Result<Vec<T>> {
        let mut all = alloc::vec![one(self)?];
        while self.sign(",") {
            all.push(one(self)?);
        }
        Ok(all)
    }
    /// Ein fester Wert oder ein Fragezeichen
    fn fixed(&mut self) -> Option<Value> {
        let value = match self.all.get(self.at)? {
            Token::Text(text) => Value::Text((*text).into()),
            Token::Number(digits) => Value::Int(record::number(digits).unwrap_or(i32::MIN)),
            Token::Sign("?") => {
                self.asked += 1;
                Value::Asked(self.asked)
            }
            Token::Word(word, false) if word.eq_ignore_ascii_case("NULL") => Value::Null,
            _ => return None,
        };
        self.at += 1;
        Some(value)
    }
    fn query(&mut self) -> Result<Query> {
        if self.word("SELECT") {
            return self.select();
        }
        if self.word("INSERT") {
            self.need(|all| all.word("INTO"))?;
            let table = self.table()?;
            self.need(|all| all.sign("("))?;
            let columns = self.list(Self::name)?;
            self.need(|all| all.sign(")") && all.word("VALUES") && all.sign("("))?;
            let values = self.list(|all| all.fixed().ok_or_else(|| all.wrong()))?;
            self.need(|all| all.sign(")"))?;
            if columns.len() != values.len() {
                return Err(Fault::new(code::BAD_QUERY_SYNTAX, 2239, &[self.text, ""]));
            }
            return Ok(Query::Insert { table, columns, values, temporary: self.word("TEMPORARY") });
        }
        if self.word("UPDATE") {
            let tables = self.list(Self::table)?;
            self.need(|all| all.word("SET"))?;
            let set = self.list(|all| {
                let name = all.name()?;
                all.need(|all| all.sign("="))?;
                Ok((name, all.fixed().ok_or_else(|| all.wrong())?))
            })?;
            return Ok(Query::Update { tables, set, test: self.tests()? });
        }
        if self.word("DELETE") {
            self.need(|all| all.word("FROM"))?;
            return Ok(Query::Delete { table: self.table()?, test: self.tests()? });
        }
        if self.word("CREATE") {
            self.need(|all| all.word("TABLE"))?;
            return self.create();
        }
        if self.word("DROP") {
            self.need(|all| all.word("TABLE"))?;
            return Ok(Query::Drop(self.table()?));
        }
        self.need(|all| all.word("ALTER") && all.word("TABLE"))?;
        let table = self.table()?;
        if self.word("ADD") {
            let column = self.column()?;
            return Ok(Query::Add { table, column, hold: self.word("HOLD") });
        }
        let hold = self.word("HOLD");
        self.need(|all| hold || all.word("FREE"))?;
        Ok(Query::Hold(table, hold))
    }
    fn select(&mut self) -> Result<Query> {
        let distinct = self.word("DISTINCT");
        let mut columns = Vec::new();
        if !self.sign("*") {
            // Ein unquotiertes `FROM` beendet die Liste, auch eine leere.
            if matches!(self.all.get(self.at), Some(Token::Word(word, false)) if word.eq_ignore_ascii_case("FROM")) {
                return Err(self.bad(2227, self.next_text()));
            }
            columns = self.list(|all| match all.fixed() {
                Some(value) => Ok(value),
                None => all.name().map(Value::Name),
            })?;
        }
        if !self.word("FROM") {
            // Windows sieht erst nach, ob es die Spalte überhaupt gibt.
            return Err(match (self.next_text(), columns.last()) {
                ("(", Some(Value::Name(name))) => self.bad(2235, &name.column),
                _ => self.wrong(),
            });
        }
        let tables = self.list(Self::table)?;
        let test = self.tests()?;
        let mut order = Vec::new();
        if self.word("ORDER") {
            self.need(|all| all.word("BY"))?;
            order = self.list(Self::name)?;
        }
        Ok(Query::Select { distinct, columns, tables, test, order })
    }
    fn tests(&mut self) -> Result<Option<Test>> {
        if self.word("WHERE") { self.either(0).map(Some) } else { Ok(None) }
    }
    fn either(&mut self, depth: usize) -> Result<Test> {
        let mut left = self.both(depth)?;
        while self.word("OR") {
            left = Test::Either(Box::new(left), Box::new(self.both(depth)?));
        }
        Ok(left)
    }
    fn both(&mut self, depth: usize) -> Result<Test> {
        let mut left = self.one(depth)?;
        while self.word("AND") {
            left = Test::Both(Box::new(left), Box::new(self.one(depth)?));
        }
        Ok(left)
    }
    fn one(&mut self, depth: usize) -> Result<Test> {
        if depth > DEEPEST {
            return Err(self.wrong());
        }
        if self.sign("(") {
            let inside = self.either(depth + 1)?;
            self.need(|all| all.sign(")"))?;
            return Ok(inside);
        }
        // Links steht immer eine Spalte.
        if !matches!(self.all.get(self.at), Some(Token::Word(word, quoted)) if *quoted || !word.eq_ignore_ascii_case("NOT")) {
            return Err(self.bad(2232, self.next_text()));
        }
        let name = self.name()?;
        if self.word("IS") {
            let not = self.word("NOT");
            self.need(|all| all.word("NULL"))?;
            return Ok(Test::Empty(name, !not));
        }
        let relation = [("=", Relation::Equal), ("<>", Relation::Other), ("<=", Relation::AtMost), (">=", Relation::AtLeast), ("<", Relation::Less), (">", Relation::More)];
        let relation = relation.into_iter().find(|&(sign, _)| self.sign(sign)).ok_or_else(|| self.wrong())?.1;
        let value = match self.fixed() {
            Some(value) => value,
            None => Value::Name(self.name()?),
        };
        Ok(Test::Compare(name, relation, value))
    }
    fn column(&mut self) -> Result<Column> {
        let name = self.table()?;
        let kind = self.next_text();
        let (kind, mut bits) = *TYPES.iter().find(|known| known.0.eq_ignore_ascii_case(kind)).ok_or_else(|| self.wrong())?;
        self.at += 1;
        if kind.starts_with("CHAR") && self.sign("(") {
            let Some(Value::Int(size @ 0..=255)) = self.fixed() else { return Err(self.wrong()) };
            bits |= size as u16;
            self.need(|all| all.sign(")"))?;
        }
        bits |= Column::VALID;
        if self.word("NOT") {
            self.need(|all| all.word("NULL"))?;
        } else {
            bits |= Column::NULLABLE;
        }
        let temporary = self.word("TEMPORARY");
        if self.word("LOCALIZABLE") {
            bits |= Column::LOCAL;
        }
        Ok(Column { name: name.into(), kind: bits, temporary: temporary || self.word("TEMPORARY") })
    }
    fn create(&mut self) -> Result<Query> {
        let table = self.table()?;
        self.need(|all| all.sign("("))?;
        let mut columns = self.list(Self::column)?;
        for (at, column) in columns.iter().enumerate() {
            if columns[..at].iter().any(|other| other.name == column.name) {
                return Err(self.bad(2242, &column.name));
            }
        }
        self.need(|all| all.word("PRIMARY") && all.word("KEY"))?;
        let keys = self.list(Self::table)?;
        self.need(|all| all.sign(")"))?;
        // Der Schlüssel kommt nach vorn, in der Reihenfolge von hier.
        for (to, key) in keys.iter().enumerate() {
            let from = columns.iter().position(|column| *column.name == **key).filter(|&from| from >= to).ok_or_else(|| self.bad(2235, key))?;
            let mut column = columns.remove(from);
            column.kind |= Column::KEY;
            columns.insert(to, column);
        }
        Ok(Query::Create { table, columns, hold: self.word("HOLD") })
    }
}
