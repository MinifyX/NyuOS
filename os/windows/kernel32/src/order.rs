// SPDX-License-Identifier: GPL-2.0-or-later
//! Reihenfolge von Texten, wie Windows sie auf Deutsch bildet. Erst zählen die Buchstaben, bei Gleichstand die Akzente, dann Groß und klein. Striche und
//! Apostrophe entscheiden zuletzt, damit „Co-op“ neben „Coop“ steht. Die Folge der Zeichen ist an Windows gemessen.
use crate::locale::lower;
use alloc::vec::Vec;
use core::cmp::{Ordering, Reverse};

pub const IGNORE_CASE: u32 = 0x1 | 0x10;
const IGNORE_WIDTH: u32 = 0x10;
const IGNORE_ACCENTS: u32 = 0x2 | 0x20;
const IGNORE_SYMBOLS: u32 = 0x4;
/// Striche und Apostrophe zählen wie andere Zeichen.
const STRING_SORT: u32 = 0x1000;

/// Die zählen zuletzt, dahinter die übrigen Zeichen vor den Ziffern.
const LATE: &str = "\u{1}\u{2}\u{3}\u{4}\u{5}\u{6}\u{7}\u{8}\u{e}\u{f}\u{10}\u{11}\u{12}\u{13}\u{14}\u{15}\u{16}\u{17}\u{18}\u{19}\u{1a}\u{1b}\u{1c}\u{1d}\u{1e}\u{1f}\u{7f}'-–—";
const SIGNS: &str = " \u{a0}\t\n\u{b}\u{c}\r!\"#$%&()*,./:;?@[\\]^_`{|}~¡¦¨¯´¸¿‘’“”„¢£¤¥€+<=>±«»×÷§©¬®°µ¶·…";
/// Je Akzent die Buchstaben, die ihn tragen
const ACCENTS: [(char, &str, &str); 15] = [
    ('\u{301}', "acegilnorsuyz", "áćéǵíĺńóŕśúýź"), ('\u{300}', "aeiou", "àèìòù"), ('\u{307}', "cegz", "ċėġż"), ('·', "l", "ŀ"),
    ('\u{302}', "aceghijosuwy", "âĉêĝĥîĵôŝûŵŷ"), ('\u{308}', "aeiouy", "äëïöüÿ"), ('\u{30c}', "cdelnrstz", "čďěľňřšťž"), ('\u{306}', "aegiou", "ăĕğĭŏŭ"),
    ('\u{304}', "aeiou", "āēīōū"), ('\u{303}', "ainou", "ãĩñõũ"), ('\u{30a}', "au", "åů"), ('\u{328}', "aeiu", "ąęįų"), ('\u{327}', "cgklnrst", "çģķļņŗşţ"),
    ('\u{30b}', "ou", "őű"),
    ('/', "dhlo", "đħłø"),
];
/// Der erste davon, davor steht nur der Buchstabe ohne Punkt.
const FIRST: u32 = 2;

/// Ein Zeichen nach seinen Stufen
struct Key {
    letter: u32,
    accent: u32,
    form: u8,
}
#[derive(Default)]
struct Keys {
    keys: Vec<Key>,
    /// Wo ein Strich steht und welcher es ist. Weiter vorn zählt mehr.
    late: Vec<(Reverse<usize>, u32)>,
}
fn letter(c: char, step: u32) -> u32 {
    0x300 + (c as u32 - 'a' as u32) * 4 + step
}
impl Keys {
    fn of(flags: u32, text: &[u16]) -> Self {
        let mut all = Keys::default();
        for &unit in text {
            all.add(flags, unit);
        }
        all
    }
    fn push(&mut self, letter: u32, accent: u32, form: u8) {
        self.keys.push(Key { letter, accent, form });
    }
    fn add(&mut self, flags: u32, unit: u16) {
        let no_symbols = flags & IGNORE_SYMBOLS != 0;
        if (b'a'.into()..=b'z'.into()).contains(&unit) || (b'0'.into()..=b'9'.into()).contains(&unit) {
            let c = unit as u8 as char;
            return self.push(if c.is_ascii_digit() { 0x200 + (unit as u32 - 48) * 4 } else { letter(c, 0) }, 0, 0);
        }
        // Hälften eines Zeichens jenseits von 16 Bit stehen vor den chinesischen Schriftzeichen.
        let Some(c) = char::from_u32(unit.into()) else { return self.push(0x1000 + 0x2e00 + u32::from(unit - 0xd800), 0, 0) };
        if matches!(c, '\0' | '\u{ad}' | '\u{200b}'..='\u{200f}' | '\u{2060}' | '\u{feff}') {
            return;
        }
        if let Some(at) = LATE.chars().position(|late| late == c) {
            if no_symbols {
            } else if flags & STRING_SORT != 0 {
                self.push(1 + at as u32, 0, 0);
            } else {
                self.late.push((Reverse(self.keys.len()), at as u32));
            }
            return;
        }
        if let Some(at) = SIGNS.chars().position(|sign| sign == c) {
            return if no_symbols {} else { self.push(0x40 + at as u32, 0, 0) };
        }
        let accent = |mark: char| ACCENTS.iter().position(|one| one.0 == mark).map(|at| at as u32 + FIRST);
        if ('\u{300}'..='\u{36f}').contains(&c) {
            let mark = accent(c).unwrap_or(0x20 + (u32::from(c) & 0x7f));
            match self.keys.last_mut() {
                Some(key) => key.accent = key.accent << 8 | mark,
                None => self.push(0, mark, 0),
            }
            return;
        }
        let small = char::from_u32(lower(unit).into()).unwrap_or(c);
        let form = u8::from(small != c);
        // Verschmolzenes zählt wie die einzelnen Buchstaben.
        let pair = match small {
            'æ' => "ae",
            'œ' => "oe",
            'ĳ' => "ij",
            'ß' => "ss",
            'þ' => "th",
            _ => "",
        };
        if !pair.is_empty() {
            return pair.chars().for_each(|c| self.push(letter(c, 0), 0, form));
        }
        let (value, mark, form) = match small {
            'a'..='z' => (letter(small, 0), 0, form),
            'ª' => (letter('a', 0), 0, 2),
            'º' => (letter('o', 0), 0, 2),
            '¹' => (0x204, 0, 2),
            '²' => (0x208, 0, 2),
            '³' => (0x20c, 0, 2),
            '¼'..='¾' => (0x201 + small as u32 - '¼' as u32, 0, 0),
            'ı' => (letter('i', 0), 1, 0),
            'İ' => (letter('i', 0), FIRST + 2, 1),
            'ð' => (letter('d', 0), FIRST + 15, form),
            'ĸ' => (letter('k', 0), 1, 0),
            'ŉ' => (letter('n', 1), 0, 0),
            'ŋ' => (letter('n', 2), 0, form),
            'ſ' => (letter('s', 1), 0, 0),
            'ŧ' => (letter('t', 1), 0, form),
            '\u{80}'..='\u{9f}' => (0x100 + small as u32, 0, 0),
            _ => {
                let found = ACCENTS.iter().enumerate().find_map(|(at, one)| {
                    one.2.chars().position(|own| own == small).and_then(|place| one.1.chars().nth(place)).map(|base| (letter(base, 0), at as u32 + FIRST, form))
                });
                found.unwrap_or_else(|| {
                    let value = u32::from(small);
                    (0x1000 + value + if value >= 0x2e00 { 0x800 } else { 0 }, 0, form)
                })
            }
        };
        self.push(value, mark, form);
    }
}
pub fn compare(flags: u32, a: &[u16], b: &[u16]) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let (a, b) = (Keys::of(flags, a), Keys::of(flags, b));
    let form = |key: &Key| match key.form {
        1 if flags & IGNORE_CASE != 0 => 0,
        2 if flags & IGNORE_WIDTH != 0 => 0,
        form => form,
    };
    let accent = |key: &Key| if flags & IGNORE_ACCENTS != 0 { 0 } else { key.accent };
    a.keys.iter().map(|key| key.letter).cmp(b.keys.iter().map(|key| key.letter)).then_with(|| a.keys.iter().map(accent).cmp(b.keys.iter().map(accent)))
        .then_with(|| a.keys.iter().map(form).cmp(b.keys.iter().map(form))).then_with(|| a.late.cmp(&b.late))
}
