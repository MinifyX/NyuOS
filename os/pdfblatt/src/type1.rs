// SPDX-License-Identifier: GPL-2.0-or-later
//! Schriften in Type 1, wie sie TeX und ältere Programme einbetten: vorn lesbar, dahinter verschlüsselt mit einem festen Schlüssel
use crate::{glyph::{Outline, Walker}, math::Matrix, names, object::{is_space, Lexer, Object}};
use alloc::{collections::BTreeMap, string::String, vec::Vec};

pub struct Type1 {
    glyphs: BTreeMap<String, Vec<u8>>,
    subrs: Vec<Vec<u8>>,
    pub codes: BTreeMap<u8, String>,
    pub matrix: Matrix,
}
fn plain(data: &[u8], mut key: u16, skip: usize) -> Vec<u8> {
    let out: Vec<u8> = data.iter().map(|&byte| {
        let one = byte ^ (key >> 8) as u8;
        key = (u16::from(byte).wrapping_add(key)).wrapping_mul(52845).wrapping_add(22719);
        one
    }).collect();
    out.get(skip..).unwrap_or(&[]).to_vec()
}
fn find(data: &[u8], what: &[u8]) -> Option<usize> {
    data.windows(what.len()).position(|part| part == what)
}
impl Type1 {
    pub fn open(data: &[u8]) -> Option<Type1> {
        // Manche sind in Stücke mit eigener Länge geteilt.
        let mut joined = Vec::new();
        let mut rest = data;
        while let [0x80, 1 | 2, a, b, c, d, more @ ..] = rest {
            let size = u32::from_le_bytes([*a, *b, *c, *d]) as usize;
            let (part, after) = more.split_at(size.min(more.len()));
            joined.extend(part);
            rest = after;
        }
        let data = if joined.is_empty() { data } else { &joined };
        let start = find(data, b"eexec")? + 5;
        let head = &data[..start];
        let mut from = start;
        while data.get(from).is_some_and(|&c| is_space(c)) {
            from += 1;
        }
        let secret = &data[from.min(data.len())..];
        let is_hex = secret.len() > 4 && secret[..4].iter().all(u8::is_ascii_hexdigit);
        let secret = if is_hex {
            let digits: Vec<u8> = secret.iter().filter_map(|&c| (c as char).to_digit(16)).map(|value| value as u8).collect();
            plain(&digits.chunks_exact(2).map(|two| two[0] << 4 | two[1]).collect::<Vec<_>>(), 55665, 4)
        } else {
            plain(secret, 55665, 4)
        };
        let mut font = Type1 { glyphs: BTreeMap::new(), subrs: Vec::new(), codes: BTreeMap::new(), matrix: Matrix([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]) };
        if let Some(at) = find(head, b"/FontMatrix") {
            if let Some(Object::List(all)) = Lexer::new(head, at + 11).next() {
                let all: Vec<f32> = all.iter().filter_map(Object::number).collect();
                font.matrix = Matrix::of(&all).filter(|matrix| matrix.size() > 0.0).unwrap_or(font.matrix);
            }
        }
        if let Some(at) = find(head, b"/Encoding") {
            let mut lexer = Lexer::new(head, at + 9);
            let mut last = [const { Object::Null }; 2];
            for _ in 0..4000 {
                let Some(next) = lexer.next_plain() else { break };
                match &next {
                    Object::Word(word) if word == "def" || word == "readonly" => break,
                    Object::Word(word) if word == "StandardEncoding" => {
                        font.codes = names::encoding(names::STANDARD).enumerate().filter(|one| one.1 != ".").map(|(code, name)| (code as u8, name.into())).collect();
                        break;
                    }
                    // `dup 65 /A put`
                    Object::Word(word) if word == "put" => if let [Object::Number(code), Object::Name(name)] = &last {
                        font.codes.insert(*code as u8, name.clone());
                    },
                    _ => {}
                }
                last = [core::mem::take(&mut last[1]), next];
            }
        }
        font.read(&secret);
        (!font.glyphs.is_empty()).then_some(font)
    }
    /// `dup 5 23 RD …` und `/A 120 RD …`: Hinter dem Wort und einem Leerzeichen stehen so viele Bytes.
    fn read(&mut self, data: &[u8]) {
        let mut lexer = Lexer::new(data, 0);
        let mut skip = 4;
        let mut last = [const { Object::Null }; 2];
        let mut in_glyphs = false;
        while let Some(next) = lexer.next_plain() {
            if let (Object::Name(name), Object::Number(value)) = (&last[1], &next) {
                if name == "lenIV" {
                    skip = value.max(0.0) as usize;
                }
            }
            match (&last, &next) {
                (_, Object::Name(name)) if name == "CharStrings" => in_glyphs = true,
                ([first, Object::Number(size)], Object::Word(word)) if matches!(word.as_str(), "RD" | "-|") || !in_glyphs && word == "-|" || in_glyphs && matches!(first, Object::Name(_)) && word != "dict" && word != "array" => {
                    let from = lexer.at + 1;
                    let Some(part) = data.get(from..from.saturating_add(*size as usize)) else { break };
                    let code = plain(part, 4330, skip);
                    match first {
                        Object::Name(name) => _ = self.glyphs.entry(name.clone()).or_insert(code),
                        Object::Number(at) if (0.0..65536.0).contains(at) => {
                            let at = *at as usize;
                            if self.subrs.len() <= at {
                                self.subrs.resize(at + 1, Vec::new());
                            }
                            self.subrs[at] = code;
                        }
                        _ => {}
                    }
                    lexer.at = from + part.len();
                }
                _ => {}
            }
            last = [core::mem::take(&mut last[1]), next];
        }
    }
    pub fn has(&self, name: &str) -> bool {
        self.glyphs.contains_key(name)
    }
    pub fn outline(&self, name: &str) -> Outline {
        self.outline_in(name, 0)
    }
    fn outline_in(&self, name: &str, deep: u32) -> Outline {
        let mut run = Run { font: self, walker: Walker::default(), stack: Vec::new(), handed: Vec::new(), bend: None, side: 0.0, steps: 0, deep };
        if let Some(code) = self.glyphs.get(name) {
            run.go(code, 0);
        }
        run.walker.close();
        run.walker.out
    }
}
struct Run<'a> {
    font: &'a Type1,
    walker: Walker,
    stack: Vec<f32>,
    /// Was ein fremdes Unterprogramm zurückgibt
    handed: Vec<f32>,
    /// Zwischen zwei Aufrufen sammeln sich die Punkte einer flachen Kurve.
    bend: Option<Vec<(f32, f32)>>,
    side: f32,
    steps: u32,
    deep: u32,
}
impl Run<'_> {
    fn hop(&mut self, x: f32, y: f32) {
        match &mut self.bend {
            Some(points) => points.push((x, y)),
            None => self.walker.go(x, y),
        }
    }
    fn go(&mut self, code: &[u8], deep: u32) -> bool {
        let mut at = 0;
        while let Some(&op) = code.get(at) {
            at += 1;
            self.steps += 1;
            if self.steps > 100_000 {
                return true;
            }
            let byte = |i: usize| f32::from(code.get(at + i).copied().unwrap_or(0));
            let one = |i: usize| self.stack.get(i).copied().unwrap_or(0.0);
            match op {
                32..=246 => {
                    self.stack.push(f32::from(op) - 139.0);
                    continue;
                }
                247..=250 => {
                    self.stack.push((f32::from(op) - 247.0) * 256.0 + byte(0) + 108.0);
                    at += 1;
                    continue;
                }
                251..=254 => {
                    self.stack.push(-(f32::from(op) - 251.0) * 256.0 - byte(0) - 108.0);
                    at += 1;
                    continue;
                }
                255 => {
                    let bytes = code.get(at..).and_then(|rest| rest.first_chunk()).copied().unwrap_or_default();
                    self.stack.push(i32::from_be_bytes(bytes) as f32);
                    at += 4;
                    continue;
                }
                4 => self.hop(0.0, one(0)),
                5 => self.walker.line(one(0), one(1)),
                6 => self.walker.line(one(0), 0.0),
                7 => self.walker.line(0.0, one(0)),
                8 => self.walker.curve([one(0), one(1), one(2), one(3), one(4), one(5)]),
                9 => self.walker.close(),
                10 => {
                    let which = self.stack.pop().unwrap_or(-1.0);
                    let font = self.font;
                    if let Some(part) = font.subrs.get(which as usize).filter(|_| which >= 0.0 && deep < 12) {
                        if self.go(part, deep + 1) {
                            return true;
                        }
                    }
                    continue;
                }
                11 => return false,
                13 => {
                    self.side = one(0);
                    self.walker.at = (one(0), 0.0);
                }
                14 => return true,
                21 => self.hop(one(0), one(1)),
                22 => self.hop(one(0), 0.0),
                30 => self.walker.curve([0.0, one(0), one(1), one(2), one(3), 0.0]),
                31 => self.walker.curve([one(0), 0.0, one(1), one(2), 0.0, one(3)]),
                12 => {
                    let op = code.get(at).copied().unwrap_or(0);
                    at += 1;
                    match op {
                        6 => {
                            // Buchstabe und Akzent
                            let [side, x, y] = [one(0), one(1), one(2)];
                            let name = |code: f32| names::encoding(names::STANDARD).nth(code as usize).unwrap_or("");
                            let parts = [(name(one(3)), 0.0, 0.0), (name(one(4)), self.side - side + x, y)];
                            for (name, x, y) in parts.into_iter().filter(|_| self.deep < 2) {
                                let mut part = self.font.outline_in(name, self.deep + 1);
                                part.change(&Matrix([1.0, 0.0, 0.0, 1.0, x, y]));
                                self.walker.out.0.extend(part.0);
                            }
                            return true;
                        }
                        7 => {
                            self.side = one(0);
                            self.walker.at = (one(0), one(1));
                        }
                        12 => {
                            let (b, a) = (self.stack.pop().unwrap_or(1.0), self.stack.pop().unwrap_or(0.0));
                            self.stack.push(if b == 0.0 { 0.0 } else { a / b });
                            continue;
                        }
                        16 => {
                            let (which, count) = (self.stack.pop().unwrap_or(0.0), self.stack.pop().unwrap_or(0.0).max(0.0) as usize);
                            let handed = self.stack.split_off(self.stack.len().saturating_sub(count));
                            self.other(which as i32, handed);
                            continue;
                        }
                        17 => {
                            let one = self.handed.pop().unwrap_or(0.0);
                            self.stack.push(one);
                            continue;
                        }
                        // Danach steht der Stift dort, wo er schon ist.
                        _ => {}
                    }
                }
                _ => {}
            }
            self.stack.clear();
        }
        false
    }
    fn other(&mut self, which: i32, mut handed: Vec<f32>) {
        match which {
            1 => self.bend = Some(Vec::new()),
            2 => {}
            0 => {
                if let Some(points) = self.bend.take().filter(|points| points.len() >= 7) {
                    // Der erste Punkt ist nur ein Bezug für den zweiten.
                    let p = |i: usize| points[i];
                    self.walker.curve([p(0).0 + p(1).0, p(0).1 + p(1).1, p(2).0, p(2).1, p(3).0, p(3).1]);
                    self.walker.curve([p(4).0, p(4).1, p(5).0, p(5).1, p(6).0, p(6).1]);
                }
                self.handed = alloc::vec![self.walker.at.1, self.walker.at.0];
            }
            3 => self.handed = alloc::vec![3.0],
            _ => {
                handed.reverse();
                self.handed = handed;
            }
        }
    }
}
