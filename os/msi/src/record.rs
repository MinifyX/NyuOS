// SPDX-License-Identifier: GPL-2.0-or-later
//! Datensätze: Felder ohne feste Art, das erste hat die Nummer 1. Feld 0 nimmt den Text zum Formatieren auf.
use alloc::{rc::Rc, string::{String, ToString}, vec, vec::Vec};

#[derive(Clone, Default, PartialEq, Debug)]
pub enum Field {
    #[default]
    Null,
    Int(i32),
    Text(String),
    /// Ein ganzer Strom im Speicher
    Data(Rc<Vec<u8>>),
}
impl Field {
    /// Ein leerer Text ist dasselbe wie keiner.
    pub fn text(text: &str) -> Field {
        if text.is_empty() { Field::Null } else { Field::Text(text.into()) }
    }
    /// So liest es sich als Text. `None` bei einem Strom.
    pub fn to_text(&self) -> Option<String> {
        match self {
            Field::Null => Some(String::new()),
            Field::Int(value) => Some(value.to_string()),
            Field::Text(text) => Some(text.clone()),
            Field::Data(_) => None,
        }
    }
    pub fn to_int(&self) -> Option<i32> {
        match self {
            Field::Int(value) => Some(*value),
            Field::Text(text) => number(text),
            _ => None,
        }
    }
}
/// Eine ganze Zahl, sonst nichts. Zu große laufen wie bei Windows über.
pub fn number(text: &str) -> Option<i32> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text), |rest| (true, rest));
    if digits.is_empty() || !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let value = digits.bytes().fold(0u32, |all, digit| all.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'))) as i32;
    let value = if negative { value.wrapping_neg() } else { value };
    // Diese eine Zahl steht für „leer“.
    Some(value).filter(|&value| value != i32::MIN)
}

#[derive(Clone, Default, PartialEq, Debug)]
pub struct Record(Vec<Field>);
impl Record {
    pub fn new(count: usize) -> Record {
        Record(vec![Field::Null; count + 1])
    }
    pub fn of(fields: Vec<Field>) -> Record {
        Record(core::iter::once(Field::Null).chain(fields).collect())
    }
    /// Ohne Feld 0
    pub fn count(&self) -> usize {
        self.0.len().saturating_sub(1)
    }
    pub fn get(&self, at: usize) -> &Field {
        self.0.get(at).unwrap_or(&Field::Null)
    }
    pub fn set(&mut self, at: usize, field: Field) -> bool {
        self.0.get_mut(at).map(|place| *place = field).is_some()
    }
    /// Alle, auch Feld 0
    pub fn fields(&self) -> &[Field] {
        &self.0
    }
    pub fn clear(&mut self) {
        self.0.fill(Field::Null);
    }
    pub fn text(&self, at: usize) -> String {
        self.get(at).to_text().unwrap_or_default()
    }
}
