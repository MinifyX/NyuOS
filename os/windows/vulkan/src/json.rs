// SPDX-License-Identifier: GPL-2.0-or-later
//! Just enough JSON for the description of a driver. Comes from programs, so nothing in it is taken for granted.
use alloc::{string::String, vec::Vec};

pub enum Value {
    Text(String),
    Object(Vec<(String, Value)>),
    /// Lists, numbers and the rest: correct, but nobody asks for them
    Other,
}
impl Value {
    pub fn get(&self, name: &str) -> Option<&Value> {
        let Value::Object(all) = self else { return None };
        all.iter().find(|(key, _)| key == name).map(|(_, value)| value)
    }
    pub fn text(&self) -> Option<&str> {
        if let Value::Text(text) = self { Some(text) } else { None }
    }
}

const DEEPEST: u32 = 32;

pub fn read(text: &str) -> Option<Value> {
    let mut rest = text;
    let value = value(&mut rest, 0)?;
    rest.trim_ascii().is_empty().then_some(value)
}
fn takes(rest: &mut &str, sign: char) -> bool {
    *rest = rest.trim_ascii_start();
    let after = rest.strip_prefix(sign);
    *rest = after.unwrap_or(rest);
    after.is_some()
}
fn value(rest: &mut &str, depth: u32) -> Option<Value> {
    if depth > DEEPEST {
        return None;
    }
    if takes(rest, '{') {
        let mut all = Vec::new();
        if takes(rest, '}') {
            return Some(Value::Object(all));
        }
        loop {
            let name = takes(rest, '"').then(|| string(rest))??;
            let inside = takes(rest, ':').then(|| value(rest, depth + 1))??;
            all.push((name, inside));
            if !takes(rest, ',') {
                return takes(rest, '}').then_some(Value::Object(all));
            }
        }
    }
    if takes(rest, '[') {
        if takes(rest, ']') {
            return Some(Value::Other);
        }
        loop {
            value(rest, depth + 1)?;
            if !takes(rest, ',') {
                return takes(rest, ']').then_some(Value::Other);
            }
        }
    }
    if takes(rest, '"') {
        return string(rest).map(Value::Text);
    }
    let end = rest.find(|c: char| !c.is_ascii_alphanumeric() && !"+-.".contains(c)).unwrap_or(rest.len());
    let (word, after) = rest.split_at(end);
    *rest = after;
    let is_number = word.starts_with(|c: char| c == '-' || c.is_ascii_digit());
    (is_number || matches!(word, "true" | "false" | "null")).then_some(Value::Other)
}
/// The opening quotation mark is already gone.
fn string(rest: &mut &str) -> Option<String> {
    let mut out = String::new();
    let mut letters = rest.chars();
    let code = |letters: &mut core::str::Chars| (0..4).try_fold(0, |sum, _| Some(sum * 16 + letters.next()?.to_digit(16)?));
    loop {
        out.push(match letters.next()? {
            '"' => break,
            '\\' => match letters.next()? {
                'n' => '\n',
                't' => '\t',
                'r' => '\r',
                'b' => '\u{8}',
                'f' => '\u{c}',
                'u' => {
                    let mut number = code(&mut letters)?;
                    // Two halves make one character.
                    if (0xd800..0xdc00).contains(&number) {
                        let low = (letters.next()? == '\\' && letters.next()? == 'u').then(|| code(&mut letters))??;
                        number = (0xdc00..0xe000).contains(&low).then(|| 0x1_0000 + ((number - 0xd800) << 10) + low - 0xdc00)?;
                    }
                    char::from_u32(number)?
                }
                c @ ('"' | '\\' | '/') => c,
                _ => return None,
            },
            c => c,
        });
    }
    *rest = letters.as_str();
    Some(out)
}
