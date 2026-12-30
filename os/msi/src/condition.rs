// SPDX-License-Identifier: GPL-2.0-or-later
//! Bedingungen wie `VersionNT >= 601 AND NOT Installed`. Stark bindet `NOT`, dann `AND`, `OR`, `XOR`, `EQV`, zuletzt `IMP`.
//! `$` und `?` stehen für Komponenten, `&` und `!` für Merkmale, jeweils was geschehen soll und wie es jetzt ist.
use crate::record::number;
use alloc::string::String;

const DEEPEST: usize = 64;

pub trait Values {
    /// Eigenschaft, mit `%` davor eine Umgebungsvariable. Leer, wenn es sie nicht gibt
    fn property(&self, name: &str) -> String;
    /// Zustand, `sign` ist `$`, `?`, `&` oder `!`. `None`, wenn es das nicht gibt
    fn state(&self, sign: char, name: &str) -> Option<i32>;
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(i32)]
pub enum Verdict {
    False = 0,
    True = 1,
    /// Es steht keine Bedingung da.
    None = 2,
    Error = 3,
}
impl Verdict {
    /// Ohne Bedingung geschieht es.
    pub fn allows(self) -> bool {
        matches!(self, Verdict::True | Verdict::None)
    }
}
pub fn check(text: &str, values: &dyn Values) -> Verdict {
    let mut reader = Reader { rest: text.trim_start(), values };
    if reader.rest.is_empty() {
        return Verdict::None;
    }
    match reader.level(0, 0) {
        Some(value) if reader.rest.is_empty() => if value { Verdict::True } else { Verdict::False },
        _ => Verdict::Error,
    }
}

enum Value {
    Text(String),
    /// Ein Text in Anführungszeichen, der nie als Zahl gilt
    Fixed(String),
    Int(i32),
    /// Zustand von etwas, das es nicht gibt
    Unknown,
}
impl Value {
    fn is_true(&self) -> bool {
        match self {
            Value::Text(text) | Value::Fixed(text) => !text.is_empty(),
            Value::Int(value) => *value != 0,
            Value::Unknown => false,
        }
    }
    fn to_int(&self) -> Option<i32> {
        match self {
            Value::Int(value) => Some(*value),
            Value::Text(text) => number(text.trim()),
            _ => None,
        }
    }
}
/// Vom schwächsten zum stärksten
const JOINS: [&str; 5] = ["IMP", "EQV", "XOR", "OR", "AND"];
const RELATIONS: [&str; 9] = ["<>", "<=", ">=", "><", "<<", ">>", "=", "<", ">"];

struct Reader<'a> {
    rest: &'a str,
    values: &'a dyn Values,
}
fn is_name(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '.'
}
impl Reader<'_> {
    fn skip(&mut self, count: usize) {
        self.rest = self.rest[count..].trim_start();
    }
    fn word(&mut self, word: &str) -> bool {
        let fits = self.rest.get(..word.len()).is_some_and(|start| start.eq_ignore_ascii_case(word)) && !self.rest[word.len()..].starts_with(is_name);
        if fits {
            self.skip(word.len());
        }
        fits
    }
    fn level(&mut self, level: usize, depth: usize) -> Option<bool> {
        let Some(join) = JOINS.get(level) else { return self.not(depth) };
        let mut left = self.level(level + 1, depth)?;
        while self.word(join) {
            let right = self.level(level + 1, depth)?;
            left = match level {
                0 => !left || right,
                1 => left == right,
                2 => left != right,
                3 => left || right,
                _ => left && right,
            };
        }
        Some(left)
    }
    fn not(&mut self, depth: usize) -> Option<bool> {
        let mut turned = false;
        while self.word("NOT") {
            turned = !turned;
        }
        Some(self.one(depth)? != turned)
    }
    fn one(&mut self, depth: usize) -> Option<bool> {
        if depth > DEEPEST {
            return None;
        }
        if self.rest.starts_with('(') {
            self.skip(1);
            let inside = self.level(0, depth + 1)?;
            if !self.rest.starts_with(')') {
                return None;
            }
            self.skip(1);
            return Some(inside);
        }
        let left = self.value()?;
        let any_case = self.rest.starts_with('~');
        let start = &self.rest[usize::from(any_case)..];
        let Some(relation) = RELATIONS.iter().find(|&&relation| start.starts_with(relation)) else { return if any_case { None } else { Some(left.is_true()) } };
        self.skip(usize::from(any_case) + relation.len());
        let right = self.value()?;
        Some(compare(&left, relation, &right, any_case))
    }
    fn value(&mut self) -> Option<Value> {
        let first = self.rest.chars().next()?;
        if first == '"' {
            let end = self.rest[1..].find('"')?;
            let text = self.rest[1..=end].into();
            self.skip(end + 2);
            return Some(Value::Fixed(text));
        }
        if first == '-' || first.is_ascii_digit() {
            let end = 1 + self.rest[1..].find(|c: char| !c.is_ascii_digit()).unwrap_or(self.rest.len() - 1);
            // Größer als 32 Bit gibt es hier nicht, und an einer Zahl hängt kein Wort.
            let value = self.rest[..end].parse().ok().filter(|_| !self.rest[end..].starts_with(is_name))?;
            self.skip(end);
            return Some(Value::Int(value));
        }
        let sign = matches!(first, '$' | '?' | '&' | '!' | '%').then_some(first);
        let from = usize::from(sign.is_some());
        let end = from + self.rest[from..].find(|c| !is_name(c)).unwrap_or(self.rest.len() - from);
        let name = &self.rest[from..end];
        // Ein Wort mit eigener Bedeutung ist kein Name.
        if name.is_empty() || sign.is_none() && (JOINS.iter().any(|join| name.eq_ignore_ascii_case(join)) || name.eq_ignore_ascii_case("NOT")) {
            return None;
        }
        let value = match sign {
            Some('%') => Value::Text(self.values.property(&self.rest[..end])),
            Some(sign) => self.values.state(sign, name).map_or(Value::Unknown, Value::Int),
            None => Value::Text(self.values.property(name)),
        };
        self.skip(end);
        Some(value)
    }
}
fn compare(left: &Value, relation: &str, right: &Value, any_case: bool) -> bool {
    if let (Some(left), Some(right)) = (left.to_int(), right.to_int()) {
        return match relation {
            "=" => left == right,
            "<>" => left != right,
            "<" => left < right,
            ">" => left > right,
            "<=" => left <= right,
            ">=" => left >= right,
            // Bei Zahlen: gemeinsame Bits, gleiche obere und gleiche untere Hälfte
            "><" => left & right != 0,
            "<<" => (left as u32) >> 16 == right as u32,
            _ => left as u32 & 0xffff == right as u32,
        };
    }
    let text = |value: &Value| match value {
        Value::Text(text) | Value::Fixed(text) => Some(if any_case { text.to_lowercase() } else { text.clone() }),
        _ => None,
    };
    // Eine Zahl und ein Text, der keine ist, sind nur verschieden.
    let (Some(left), Some(right)) = (text(left), text(right)) else { return relation == "<>" };
    match relation {
        "=" => left == right,
        "<>" => left != right,
        "<" => left < right,
        ">" => left > right,
        "<=" => left <= right,
        ">=" => left >= right,
        "><" => left.contains(&*right),
        "<<" => left.starts_with(&*right),
        _ => left.ends_with(&*right),
    }
}
