// SPDX-License-Identifier: GPL-2.0-or-later
//! Wohin die Schreibstelle springt: ein Zeichen, ein Wort, eine Zeile. Was am Bildschirm eine Zeile ist, weiß nur das Fenster.
use crate::rope::Rope;
use core::ops::Range;

/// Gehört das zum Zeichen davor, wie ein Akzent oder die Hautfarbe eines Emojis?
pub fn joins(c: char) -> bool {
    matches!(u32::from(c), 0x300..=0x36f | 0x1ab0..=0x1aff | 0x1dc0..=0x1dff | 0x200d | 0x20d0..=0x20ff | 0xfe00..=0xfe0f | 0xfe20..=0xfe2f | 0x1f3fb..=0x1f3ff | 0xe0020..=0xe007f)
}
fn flag(c: char) -> bool {
    matches!(u32::from(c), 0x1f1e6..=0x1f1ff)
}

/// Das Ende des Zeichens, das bei `at` anfängt
pub fn next(rope: &Rope, at: usize) -> usize {
    let mut chars = rope.chars(at).peekable();
    let Some(first) = chars.next() else {
        return at;
    };
    let mut end = at + first.len_utf8();
    match first {
        '\r' if chars.peek() == Some(&'\n') => return end + 1,
        '\r' | '\n' => return end,
        _ if flag(first) => {
            if let Some(second) = chars.next_if(|c| flag(*c)) {
                end += second.len_utf8();
            }
        }
        _ => {}
    }
    while let Some(c) = chars.next_if(|c| joins(*c)) {
        end += c.len_utf8();
        // Zwei Emojis mit einem Bindezeichen dazwischen sind eins.
        if c == '\u{200d}' {
            if let Some(c) = chars.next_if(|c| !matches!(c, '\r' | '\n')) {
                end += c.len_utf8();
            }
        }
    }
    end
}

/// Der Anfang des Zeichens, das bei `at` aufhört
pub fn before(rope: &Rope, at: usize) -> usize {
    let mut chars = rope.chars_before(at).peekable();
    let Some(mut last) = chars.next() else {
        return at;
    };
    let mut start = at - last.len_utf8();
    if last == '\n' {
        return start - usize::from(chars.peek() == Some(&'\r'));
    }
    if last == '\r' {
        return start;
    }
    if flag(last) {
        // Fahnen sind Paare, von vorn gezählt.
        let more = chars.take_while(|c| flag(*c)).count();
        return start - if more % 2 == 1 { last.len_utf8() } else { 0 };
    }
    while let Some(c) = chars.next_if(|c| !matches!(c, '\r' | '\n') && (joins(last) || *c == '\u{200d}')) {
        start -= c.len_utf8();
        last = c;
    }
    start
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Space,
    Break,
    Word,
    Sign,
}
fn sort(c: char) -> Sort {
    match c {
        '\r' | '\n' => Sort::Break,
        c if c.is_whitespace() => Sort::Space,
        c if c.is_alphanumeric() || c == '_' || joins(c) => Sort::Word,
        _ => Sort::Sign,
    }
}

/// Strg und Pfeil nach rechts: an den Anfang des nächsten Wortes
pub fn next_word(rope: &Rope, at: usize) -> usize {
    let mut chars = rope.chars(at).peekable();
    let Some(first) = chars.peek().map(|c| sort(*c)) else {
        return at;
    };
    if first == Sort::Break {
        return next(rope, at);
    }
    let mut end = at;
    for kind in [first, Sort::Space] {
        while let Some(c) = chars.next_if(|c| sort(*c) == kind) {
            end += c.len_utf8();
        }
    }
    end
}
/// Strg und Pfeil nach links: an den Anfang dieses oder des Wortes davor
pub fn word_before(rope: &Rope, at: usize) -> usize {
    let mut chars = rope.chars_before(at).peekable();
    let mut start = at;
    while let Some(c) = chars.next_if(|c| sort(*c) == Sort::Space) {
        start -= c.len_utf8();
    }
    let Some(kind) = chars.peek().map(|c| sort(*c)) else {
        return start;
    };
    if kind == Sort::Break {
        return if start == at { before(rope, at) } else { start };
    }
    while let Some(c) = chars.next_if(|c| sort(*c) == kind) {
        start -= c.len_utf8();
    }
    start
}

/// Doppelklick: das Wort, die Leerzeichen oder die Satzzeichen an dieser Stelle
pub fn word(rope: &Rope, at: usize) -> Range<usize> {
    let after = rope.chars(at).next().map(sort).filter(|kind| *kind != Sort::Break);
    let Some(kind) = after.or_else(|| rope.chars_before(at).next().map(sort)).filter(|kind| *kind != Sort::Break) else {
        return at..at;
    };
    let start = at - rope.chars_before(at).take_while(|c| sort(*c) == kind).map(char::len_utf8).sum::<usize>();
    let end = at + rope.chars(at).take_while(|c| sort(*c) == kind).map(char::len_utf8).sum::<usize>();
    start..end
}

/// Wörter und Zeichen, ohne Umbrüche
pub fn count<'a>(parts: impl Iterator<Item = &'a str>) -> (usize, usize) {
    let (mut words, mut signs, mut inside) = (0, 0, false);
    for c in parts.flat_map(str::chars) {
        signs += usize::from(!matches!(c, '\r' | '\n') && !joins(c));
        let word = c.is_alphanumeric() || inside && (matches!(c, '\'' | '’' | '-' | '_') || joins(c));
        words += usize::from(word && !inside);
        inside = word;
    }
    (words, signs)
}
