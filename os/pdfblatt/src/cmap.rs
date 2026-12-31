// SPDX-License-Identifier: GPL-2.0-or-later
//! Zuordnungen von Bytes zu Zeichen: wie viele Bytes eins sind, welche Nummer es hat und welcher Buchstabe es ist
use crate::object::{Lexer, Object};
use alloc::{collections::BTreeMap, vec::Vec};

#[derive(Clone, Default)]
pub struct Cmap {
    /// Länge in Bytes und von wo bis wo
    rooms: Vec<(usize, u32, u32)>,
    ranges: Vec<(u32, u32, u32)>,
    letters: BTreeMap<u32, char>,
    /// Die Nummer ist der Code selbst.
    same: bool,
    pub upright: bool,
}
fn number(text: &[u8]) -> u32 {
    text.iter().take(4).fold(0, |all, &byte| all << 8 | u32::from(byte))
}
fn letter(text: &[u8]) -> Option<char> {
    if let &[one] = text {
        return char::from_u32(one.into());
    }
    char::decode_utf16(text.chunks_exact(2).map(|two| u16::from_be_bytes([two[0], two[1]]))).next()?.ok()
}
impl Cmap {
    /// Zwei Bytes je Zeichen, die Nummer steht darin.
    pub fn identity(upright: bool) -> Cmap {
        Cmap { rooms: alloc::vec![(2, 0, 0xffff)], same: true, upright, ..Cmap::default() }
    }
    pub fn read(data: &[u8]) -> Cmap {
        let mut out = Cmap::default();
        let mut lexer = Lexer::new(data, 0);
        let mut stack: Vec<Object> = Vec::new();
        while let Some(next) = lexer.next_plain() {
            let Object::Word(word) = &next else {
                stack.push(next);
                continue;
            };
            let text = |at: usize| stack.get(at).and_then(Object::text);
            match word.as_str() {
                "endcodespacerange" => for i in (0..stack.len()).step_by(2) {
                    if let (Some(from), Some(to)) = (text(i), text(i + 1)) {
                        out.rooms.push((from.len().clamp(1, 4), number(from), number(to)));
                    }
                },
                "endcidrange" => for three in stack.chunks_exact(3) {
                    if let [Object::Text(from), Object::Text(to), Object::Number(first)] = three {
                        out.ranges.push((number(from), number(to), *first as u32));
                    }
                },
                "endcidchar" => for two in stack.chunks_exact(2) {
                    if let [Object::Text(code), Object::Number(first)] = two {
                        out.ranges.push((number(code), number(code), *first as u32));
                    }
                },
                "endbfchar" => for two in stack.chunks_exact(2) {
                    if let [Object::Text(code), Object::Text(to)] = two {
                        out.letters.extend(letter(to).map(|c| (number(code), c)));
                    }
                },
                "endbfrange" => for three in stack.chunks_exact(3) {
                    let [Object::Text(from), Object::Text(to), target] = three else { continue };
                    let (from, to) = (number(from), number(to));
                    match target {
                        Object::Text(text) => if let Some(first) = letter(text) {
                            out.letters.extend((from..=to.min(from.saturating_add(0xffff))).filter_map(|code| Some((code, char::from_u32(first as u32 + code - from)?))));
                        },
                        Object::List(all) => out.letters.extend(all.iter().enumerate().filter_map(|(i, one)| Some((from + i as u32, letter(one.text()?)?)))),
                        _ => {}
                    }
                },
                "def" => if let [.., Object::Name(name), Object::Number(value)] = &stack[..] {
                    out.upright |= name == "WMode" && *value == 1.0;
                },
                _ => {}
            }
            stack.clear();
        }
        out
    }
    /// Der nächste Code und wie viele Bytes er hat
    pub fn next(&self, text: &[u8]) -> (u32, usize) {
        for size in 1..=text.len().min(4) {
            let code = number(&text[..size]);
            // Jedes Byte muss für sich im Bereich liegen.
            let fits = |&(own, from, to): &(usize, u32, u32)| own == size && (0..size).all(|i| (from >> (8 * i) & 255..=to >> (8 * i) & 255).contains(&(code >> (8 * i) & 255)));
            if self.rooms.iter().any(fits) {
                return (code, size);
            }
        }
        let size = self.rooms.iter().map(|room| room.0).min().unwrap_or(2).min(text.len());
        (number(&text[..size]), size)
    }
    pub fn cid(&self, code: u32) -> u32 {
        if self.same {
            return code;
        }
        self.ranges.iter().rev().find(|range| (range.0..=range.1).contains(&code)).map_or(0, |range| range.2.saturating_add(code - range.0))
    }
    pub fn letter(&self, code: u32) -> Option<char> {
        self.letters.get(&code).copied()
    }
}
