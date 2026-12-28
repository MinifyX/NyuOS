// SPDX-License-Identifier: GPL-2.0-or-later
//! `set /a`: ganze Zahlen mit 32 Bit, Klammern, Zuweisungen
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Problem {
    /// Etwas fehlt oder gehört dort nicht hin.
    Syntax,
    Operand,
    ByZero,
    /// Das ist keine Zahl.
    Number,
    TooLarge,
}
pub struct Math<'a> {
    text: Vec<char>,
    at: usize,
    pub get: &'a dyn Fn(&str) -> Option<String>,
    pub set: &'a mut dyn FnMut(&str, i32),
}
/// Zweistellige, von schwach nach stark
const LEVELS: [&[&str]; 6] = [&["|"], &["^"], &["&"], &["<<", ">>"], &["+", "-"], &["*", "/", "%"]];

/// Anfang einer Zahl, wie `if` und `set /a` sie lesen: dezimal, `0x…` oder mit führender Null zur Basis 8
pub fn number(text: &str) -> Result<i32, Problem> {
    let (negative, digits) = text.strip_prefix('-').map_or((false, text.strip_prefix('+').unwrap_or(text)), |rest| (true, rest));
    let low = digits.to_ascii_lowercase();
    let (base, digits) = match low.strip_prefix("0x") {
        Some(rest) => (16, rest),
        None if low.len() > 1 && low.starts_with('0') => (8, &low[1..]),
        None => (10, &low[..]),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(base)) {
        return Err(Problem::Number);
    }
    let value = digits.chars().try_fold(0i64, |all, c| all.checked_mul(base.into())?.checked_add(c.to_digit(base)?.into()).filter(|&all| all <= 1 << 40));
    let value = value.map(|value| if negative { -value } else { value }).ok_or(Problem::TooLarge)?;
    let largest = if base == 10 { i64::from(i32::MAX) + i64::from(negative) } else { u32::MAX.into() };
    if value.abs() > largest { Err(Problem::TooLarge) } else { Ok(value as i32) }
}

impl<'a> Math<'a> {
    pub fn run(text: &str, get: &'a dyn Fn(&str) -> Option<String>, set: &'a mut dyn FnMut(&str, i32)) -> Result<i32, Problem> {
        let mut math = Math { text: text.chars().filter(|&c| c != '"').collect(), at: 0, get, set };
        let value = math.list()?;
        math.skip();
        if math.at < math.text.len() { Err(Problem::Syntax) } else { Ok(value) }
    }
    fn skip(&mut self) {
        while self.text.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
    }
    fn take(&mut self, sign: &str) -> bool {
        self.skip();
        let found = self.text[self.at..].iter().copied().take(sign.len()).eq(sign.chars());
        self.at += if found { sign.len() } else { 0 };
        found
    }
    fn list(&mut self) -> Result<i32, Problem> {
        let mut value = self.assign()?;
        while self.take(",") {
            value = self.assign()?;
        }
        Ok(value)
    }
    fn word(&mut self) -> String {
        self.skip();
        let start = self.at;
        while self.text.get(self.at).is_some_and(|&c| !c.is_whitespace() && !"()!~-*/%+<>&^|=,".contains(c)) {
            self.at += 1;
        }
        self.text[start..self.at].iter().collect()
    }
    fn assign(&mut self) -> Result<i32, Problem> {
        let start = self.at;
        let name = self.word();
        if !name.is_empty() && !name.starts_with(|c: char| c.is_ascii_digit()) {
            for sign in ["", "<<", ">>", "*", "/", "%", "+", "-", "&", "^", "|"] {
                let before = self.at;
                if self.take(sign) && self.text.get(self.at) == Some(&'=') {
                    self.at += 1;
                    let right = self.assign()?;
                    let value = if sign.is_empty() { right } else { combine(sign, self.variable(&name)?, right)? };
                    (self.set)(&name, value);
                    return Ok(value);
                }
                self.at = before;
            }
        }
        self.at = start;
        self.level(0)
    }
    fn level(&mut self, level: usize) -> Result<i32, Problem> {
        let Some(signs) = LEVELS.get(level) else { return self.single() };
        let mut value = self.level(level + 1)?;
        while let Some(sign) = signs.iter().find(|sign| self.take(sign)) {
            value = combine(sign, value, self.level(level + 1)?)?;
        }
        Ok(value)
    }
    fn single(&mut self) -> Result<i32, Problem> {
        for (sign, work) in [("-", i32::wrapping_neg as fn(i32) -> i32), ("+", |value| value), ("~", |value| !value), ("!", |value| i32::from(value == 0))] {
            if self.take(sign) {
                return self.single().map(work);
            }
        }
        if self.take("(") {
            let value = self.list()?;
            return if self.take(")") { Ok(value) } else { Err(Problem::Syntax) };
        }
        let word = self.word();
        match word.chars().next() {
            None => Err(Problem::Operand),
            Some(c) if c.is_ascii_digit() => number(&word),
            Some(_) => self.variable(&word),
        }
    }
    /// Unbekanntes und Text zählen als 0.
    fn variable(&self, name: &str) -> Result<i32, Problem> {
        let Some(value) = (self.get)(name) else { return Ok(0) };
        let value = value.trim();
        // Es zählt der Anfang, soweit er eine Zahl ist.
        let ends = value.char_indices().map(|(at, _)| at).chain([value.len()]).take(24).filter(|&end| end > 0);
        let mut found = Ok(0);
        for end in ends {
            match number(&value[..end]) {
                Err(Problem::Number) => {}
                other => found = other,
            }
        }
        found
    }
}
fn combine(sign: &str, left: i32, right: i32) -> Result<i32, Problem> {
    Ok(match sign {
        "|" => left | right,
        "^" => left ^ right,
        "&" => left & right,
        "<<" => if (0..32).contains(&right) { left << right } else { 0 },
        ">>" => if (0..32).contains(&right) { left >> right } else { left >> 31 },
        "+" => left.wrapping_add(right),
        "-" => left.wrapping_sub(right),
        "*" => left.wrapping_mul(right),
        _ if right == 0 => return Err(Problem::ByZero),
        "/" => left.wrapping_div(right),
        _ => left.wrapping_rem(right),
    })
}
