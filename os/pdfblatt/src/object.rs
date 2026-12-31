// SPDX-License-Identifier: GPL-2.0-or-later
//! Woraus eine PDF-Datei besteht: Zahlen, Namen, Texte, Listen und Verzeichnisse. Der gleiche Leser nimmt auch die Befehle einer Seite.
use alloc::{collections::BTreeMap, rc::Rc, string::String, vec::Vec};

/// So tief dürfen Listen ineinander stecken.
const DEEP: u32 = 60;

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Object {
    #[default]
    Null,
    Bool(bool),
    Number(f64),
    Text(Vec<u8>),
    Name(String),
    List(Rc<Vec<Object>>),
    Dict(Rc<Dict>),
    /// Steht woanders in der Datei.
    Ref(u32),
    Stream(Rc<Stream>),
    /// Ein Befehl, `obj`, `endstream` und was sonst ohne Schrägstrich dasteht
    Word(String),
}
pub type Dict = BTreeMap<String, Object>;
/// Daten mit ihrem Verzeichnis. Wo sie liegen, zählt vom Anfang der Datei.
#[derive(Clone, Debug, PartialEq)]
pub struct Stream {
    pub dict: Dict,
    pub from: usize,
    pub to: usize,
    pub number: u32,
    pub turn: u32,
}
impl Object {
    pub fn number(&self) -> Option<f32> {
        if let Object::Number(value) = self { Some(*value as f32) } else { None }
    }
    pub fn whole(&self) -> Option<i64> {
        if let Object::Number(value) = self { Some(*value as i64) } else { None }
    }
    pub fn name(&self) -> Option<&str> {
        if let Object::Name(name) = self { Some(name) } else { None }
    }
    pub fn text(&self) -> Option<&[u8]> {
        if let Object::Text(text) = self { Some(text) } else { None }
    }
    pub fn list(&self) -> Option<&[Object]> {
        if let Object::List(all) = self { Some(all) } else { None }
    }
    /// Auch das Verzeichnis vor Daten
    pub fn dict(&self) -> Option<&Dict> {
        match self {
            Object::Dict(dict) => Some(dict),
            Object::Stream(stream) => Some(&stream.dict),
            _ => None,
        }
    }
}

pub struct Lexer<'a> {
    pub data: &'a [u8],
    pub at: usize,
}
pub fn is_space(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn is_mark(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}
fn hex(c: u8) -> Option<u8> {
    (c as char).to_digit(16).map(|value| value as u8)
}
impl<'a> Lexer<'a> {
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Lexer { data, at }
    }
    pub fn peek(&self) -> Option<u8> {
        self.data.get(self.at).copied()
    }
    pub fn skip(&mut self) {
        while let Some(c) = self.peek() {
            if c == b'%' {
                while self.peek().is_some_and(|c| c != 10 && c != 13) {
                    self.at += 1;
                }
            } else if is_space(c) {
                self.at += 1;
            } else {
                break;
            }
        }
    }
    /// Das nächste Stück. `None`: Hier ist Schluss.
    pub fn next(&mut self) -> Option<Object> {
        self.deeper(0, true)
    }
    /// Wie `next`, aber `5 0 R` bleibt drei Stücke. So stehen Zahlen vor einem Befehl.
    pub fn next_plain(&mut self) -> Option<Object> {
        self.deeper(0, false)
    }
    fn deeper(&mut self, deep: u32, refs: bool) -> Option<Object> {
        self.skip();
        let c = self.peek()?;
        match c {
            b'/' => Some(Object::Name(self.name())),
            b'(' => Some(Object::Text(self.text())),
            b'<' if self.data.get(self.at + 1) == Some(&b'<') => {
                self.at += 2;
                let mut dict = Dict::new();
                loop {
                    self.skip();
                    match self.peek() {
                        None => break,
                        Some(b'>') => {
                            self.at += 1;
                            self.at += usize::from(self.peek() == Some(b'>'));
                            break;
                        }
                        Some(b'/') => {
                            let name = self.name();
                            self.skip();
                            if self.peek() == Some(b'>') {
                                continue;
                            }
                            let value = if deep < DEEP { self.deeper(deep + 1, refs)? } else { return None };
                            // Kaputt: Hier fehlt das Ende.
                            if matches!(&value, Object::Word(word) if word == "endobj" || word == "stream") {
                                break;
                            }
                            dict.insert(name, value);
                        }
                        Some(_) => {
                            let before = self.at;
                            if deep >= DEEP || self.deeper(deep + 1, refs).is_none() || self.at == before {
                                break;
                            }
                        }
                    }
                }
                Some(Object::Dict(Rc::new(dict)))
            }
            b'<' => {
                self.at += 1;
                let (mut out, mut half) = (Vec::new(), None);
                while let Some(c) = self.peek() {
                    self.at += 1;
                    if c == b'>' {
                        break;
                    }
                    if let Some(value) = hex(c) {
                        match half.take() {
                            Some(high) => out.push(high << 4 | value),
                            None => half = Some(value),
                        }
                    }
                }
                out.extend(half.map(|high| high << 4));
                Some(Object::Text(out))
            }
            b'[' => {
                self.at += 1;
                let mut all = Vec::new();
                loop {
                    self.skip();
                    match self.peek() {
                        None => break,
                        Some(b']') => {
                            self.at += 1;
                            break;
                        }
                        Some(_) if deep >= DEEP => return None,
                        Some(_) => match self.deeper(deep + 1, refs)? {
                            Object::Word(word) if word == "endobj" => break,
                            one => all.push(one),
                        },
                    }
                }
                Some(Object::List(Rc::new(all)))
            }
            b']' | b'>' | b')' | b'{' | b'}' => {
                self.at += 1;
                Some(Object::Word((c as char).into()))
            }
            b'0'..=b'9' | b'+' | b'-' | b'.' => Some(self.number(refs)),
            _ => {
                let from = self.at;
                while self.peek().is_some_and(|c| !is_space(c) && !is_mark(c)) {
                    self.at += 1;
                }
                let word: String = self.data[from..self.at].iter().map(|&c| c as char).collect();
                Some(match word.as_str() {
                    "true" => Object::Bool(true),
                    "false" => Object::Bool(false),
                    "null" => Object::Null,
                    _ => Object::Word(word),
                })
            }
        }
    }
    fn name(&mut self) -> String {
        self.at += 1;
        let mut out = String::new();
        while let Some(c) = self.peek().filter(|&c| !is_space(c) && !is_mark(c)) {
            self.at += 1;
            let pair = [0, 1].map(|i| self.data.get(self.at + i).copied().and_then(hex));
            match (c, pair) {
                (b'#', [Some(high), Some(low)]) => {
                    out.push((high << 4 | low) as char);
                    self.at += 2;
                }
                _ => out.push(c as char),
            }
        }
        out
    }
    fn number(&mut self, refs: bool) -> Object {
        let value = self.plain_number();
        if !refs || value < 0.0 || value as i64 as f64 != value || !self.peek().is_some_and(is_space) {
            return Object::Number(value);
        }
        // `12 0 R`
        let kept = self.at;
        self.skip();
        if self.peek().is_some_and(|c| c.is_ascii_digit()) {
            self.plain_number();
            self.skip();
            if self.peek() == Some(b'R') && self.data.get(self.at + 1).is_none_or(|&c| is_space(c) || is_mark(c)) {
                self.at += 1;
                return Object::Ref(value as u32);
            }
        }
        self.at = kept;
        Object::Number(value)
    }
    fn plain_number(&mut self) -> f64 {
        let (mut value, mut part, mut minus) = (0.0f64, 0.0f64, false);
        while let Some(c) = self.peek() {
            match c {
                b'-' => minus = true,
                b'+' => {}
                b'.' if part == 0.0 => part = 1.0,
                b'0'..=b'9' => {
                    if part > 0.0 {
                        part /= 10.0;
                        value += f64::from(c - b'0') * part;
                    } else {
                        value = value * 10.0 + f64::from(c - b'0');
                    }
                }
                _ if is_space(c) || is_mark(c) => break,
                _ => {
                    // `0.5w`: Der Befehl klebt an der Zahl.
                    break;
                }
            }
            self.at += 1;
        }
        let value = value.min(1e15);
        if minus { -value } else { value }
    }
    fn text(&mut self) -> Vec<u8> {
        self.at += 1;
        let (mut out, mut open) = (Vec::new(), 1);
        while let Some(c) = self.peek() {
            self.at += 1;
            match c {
                b'(' => open += 1,
                b')' => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                b'\\' => {
                    let Some(c) = self.peek() else { break };
                    self.at += 1;
                    match c {
                        b'n' => out.push(10),
                        b'r' => out.push(13),
                        b't' => out.push(9),
                        b'b' => out.push(8),
                        b'f' => out.push(12),
                        b'0'..=b'7' => {
                            let mut value = u32::from(c - b'0');
                            for _ in 0..2 {
                                let Some(c) = self.peek().filter(|c| (b'0'..=b'7').contains(c)) else { break };
                                value = value * 8 + u32::from(c - b'0');
                                self.at += 1;
                            }
                            out.push(value as u8);
                        }
                        13 => self.at += usize::from(self.peek() == Some(10)),
                        10 => {}
                        _ => out.push(c),
                    }
                    continue;
                }
                13 => {
                    self.at += usize::from(self.peek() == Some(10));
                    out.push(10);
                    continue;
                }
                _ => {}
            }
            out.push(c);
        }
        out
    }
}
