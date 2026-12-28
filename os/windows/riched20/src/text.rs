// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Text mit seinem Aussehen, Rückgängig und Suche. Absätze trennt ein einzelnes \r, wie bei RichEdit ab Fassung 2.
//!
//! Tabellen sind Absätze mit einer Tiefe: Jede Zelle hat einen oder mehrere, der letzte endet mit `CELL`. Dahinter beendet ein
//! leerer Absatz mit `Para::table` die Zeile. Eine Tabelle in einer Zelle ist dasselbe eine Stufe tiefer, danach kommt in
//! der Zelle immer noch ein Absatz.
//!
//! `RICHEDIT50W` zählt mehr Zeichen als die alten Klassen, und Programme rechnen damit: Vor jeder Zeile steht ein Absatz aus
//! `OPEN` und \r, am Ende steht `CLOSE` vor dem \r. Stücke entstehen immer ohne sie, `dress` ergänzt sie. Die alten Klassen
//! kennen in einer Zelle nur einen Absatz und keine Tabelle.
use crate::{format::*, layout::Broken, picture::{Picture, MOST_PIXELS, PICTURE}};
use alloc::{collections::BTreeMap, sync::Arc, vec, vec::Vec};
use core::{mem, ops::Range};

pub const END: u16 = 13;
/// Neue Zeile im selben Absatz
pub const BREAK: u16 = 11;
/// Ende einer Zelle
pub const CELL: u16 = 7;
/// Anfang und Ende einer Zeile, nur bei `RICHEDIT50W`
pub const OPEN: u16 = 0xfff9;
pub const CLOSE: u16 = 0xfffb;

/// Zeichen aus China, Japan und Korea stehen für sich.
fn eastern(unit: u16) -> bool {
    matches!(unit, 0x2e80..=0x3000 | 0x3003..=0x9fff | 0xac00..=0xd7a3 | 0xf900..=0xfaff)
}
/// Darf zwischen zwei Zeichen eine neue Zeile beginnen? So gemessen, die beiden Klassen unterscheiden sich.
pub fn breaks(left: u16, right: u16, modern: bool) -> bool {
    const LETTER: u16 = 1;
    const DIGIT: u16 = 2;
    const OPENING: u16 = 4;
    const PREFIX: u16 = 8;
    const SIGN: u16 = 16;
    const QUOTE: u16 = 32;
    const DASH: u16 = 64;
    const SPACE: u16 = 128;
    const TAB: u16 = 256;
    const EASTERN: u16 = 512;
    const LOW_QUOTE: u16 = 1024;
    let ascii = |unit: u16| u8::try_from(unit).unwrap_or(0);
    let to = match right {
        32 => SPACE,
        9 => TAB,
        0x30..=0x39 => DIGIT,
        0x2013 | 0x2014 if !modern => DASH,
        0x2026 => DASH,
        0xad | 0x2013 | 0x2014 | 0xbb => return false,
        0x3001 | 0x3002 => if modern { EASTERN } else { return false },
        0x201c | 0x201e if modern => LOW_QUOTE,
        0x201c | 0xab => OPENING,
        0x201e => DASH,
        0x20ac => PREFIX,
        _ if eastern(right) => EASTERN,
        _ => match ascii(right) {
            b'.' | b',' | b'!' | b'?' | b';' | b':' | b')' | b']' | b'}' | b'-' | b'/' | b'%' | b'>' => return false,
            b'(' | b'[' | b'{' | b'<' => OPENING,
            b'\\' | b'$' => PREFIX,
            b'"' | b'\'' => QUOTE,
            13 | 0xa0 | b'+' | b'_' | b'=' | b'*' | b'&' | b'#' | b'@' | b'|' | b'~' | b'^' | b'`' => SIGN,
            _ => LETTER,
        },
    };
    let all = LETTER | DIGIT | OPENING | PREFIX | SIGN | QUOTE | DASH | TAB | EASTERN | LOW_QUOTE;
    let word = PREFIX | SPACE | TAB | EASTERN | if modern { 0 } else { OPENING };
    let after = word | SIGN | LETTER | DIGIT | DASH | if modern { 0 } else { LOW_QUOTE };
    let from = match left {
        32 => all,
        9 => all | SPACE,
        0x30..=0x39 => word | SIGN,
        0xad | 0xbb => if modern { LETTER | OPENING | SPACE | TAB | DASH | EASTERN | LOW_QUOTE } else { after },
        0x2013 | 0x2014 if modern => LETTER | OPENING | SPACE | TAB | DASH | EASTERN | LOW_QUOTE,
        0x2013 | 0x2014 | 0x2026 => word,
        0x3001 | 0x3002 => if modern { 0 } else { word | SIGN },
        0x201e if !modern => word,
        0x201c | 0x201e | 0x20ac | 0xab => if modern { EASTERN } else { 0 },
        _ if eastern(left) => if modern { 0 } else { after },
        _ => match ascii(left) {
            b'.' | b',' | b';' | b':' | b'/' => word | SIGN,
            b'!' | b'?' | b'%' => after,
            b')' | b']' | b'}' | b'-' | b'>' => if modern { LETTER | OPENING | SPACE | TAB | DASH | EASTERN | LOW_QUOTE } else { after },
            b'(' | b'[' | b'{' | b'<' | b'\\' | b'$' | b'"' | b'\'' => if modern { EASTERN } else { 0 },
            13 | 0xa0 | b'+' | b'_' | b'=' | b'*' | b'&' | b'#' | b'@' | b'|' | b'~' | b'^' | b'`' => word | DIGIT,
            _ => word,
        },
    };
    from & to != 0
}

/// Beendet dieses Zeichen einen Absatz?
pub fn ends(unit: u16) -> bool {
    unit == END || unit == CELL
}
/// Absatz, mit dem die Zeile auf Stufe `level` endet, in der `at` steht
pub fn row_end(paras: &[Para], at: usize, level: u8) -> Option<usize> {
    (at..paras.len()).take_while(|&i| paras[i].depth >= level).find(|&i| paras[i].depth == level && paras[i].table.is_some())
}
/// Erster Absatz dieser Zeile
pub fn row_start(paras: &[Para], at: usize, level: u8) -> usize {
    (0..at).rev().find(|&i| paras[i].depth < level || paras[i].depth == level && paras[i].table.is_some()).map_or(0, |i| i + 1)
}

/// Ein Stück mit Aussehen. Zu jedem Ende eines Absatzes gehört ein Eintrag in `paras`.
#[derive(Default, Clone)]
pub struct Piece {
    pub text: Vec<u16>,
    pub marks: Vec<u32>,
    pub paras: Vec<Para>,
}
impl Piece {
    fn push(&mut self, unit: u16, mark: u32, para: Option<Para>) {
        self.text.push(unit);
        self.marks.push(mark);
        self.paras.extend(para);
    }
    /// Ergänzt, was bei `RICHEDIT50W` Zeilen begrenzt. `level`: Stufe, auf der das Stück beginnt
    pub fn dress(&mut self, level: u8) {
        if self.paras.iter().all(|para| para.depth <= level) {
            return;
        }
        let old = mem::take(self);
        let (mut paras, mut open, mut fresh) = (old.paras.into_iter().peekable(), level, true);
        for (&unit, &mark) in old.text.iter().zip(&old.marks) {
            if mem::take(&mut fresh) {
                while paras.peek().is_some_and(|para| para.depth > open) {
                    open += 1;
                    self.push(OPEN, mark, None);
                    self.push(END, mark, Some(Para { depth: open, opens: true, ..Para::default() }));
                }
            }
            fresh = ends(unit);
            let para = if fresh { paras.next() } else { None };
            if para.as_ref().is_some_and(|para| para.table.is_some()) {
                self.push(CLOSE, mark, None);
                open -= 1;
            }
            self.push(unit, mark, para);
        }
    }
    /// Das Gegenteil von `dress`
    pub fn undress(&mut self) {
        if self.paras.iter().all(|para| para.depth == 0) {
            return;
        }
        let old = mem::take(self);
        let mut start = 0;
        for para in old.paras {
            let Some(end) = old.text[start..].iter().position(|&unit| ends(unit)).map(|n| start + n) else { break };
            let from = if para.table.is_some() { end } else { start };
            if !para.opens {
                self.text.extend(&old.text[from..=end]);
                self.marks.extend(&old.marks[from..=end]);
                self.paras.push(para);
            }
            start = end + 1;
        }
        self.text.extend(&old.text[start..]);
        self.marks.extend(&old.marks[start..]);
    }
    /// In den alten Klassen steht in einer Zelle nur ein Absatz. Was mehr ist, kommt mit Leerzeichen dahinter,
    /// innere Tabellen ganz ohne etwas dazwischen.
    pub fn simplify(&mut self) {
        if self.paras.iter().all(|para| para.depth == 0) {
            return;
        }
        let old = mem::take(self);
        let mut paras = old.paras.into_iter();
        for (mut unit, mark) in old.text.into_iter().zip(old.marks) {
            if ends(unit) {
                let Some(para) = paras.next() else { break };
                if para.depth > 1 && (unit == CELL || para.table.is_some()) {
                    continue;
                }
                if para.depth > 0 && unit == END && para.table.is_none() {
                    unit = 32;
                } else {
                    self.paras.push(para);
                }
            }
            self.text.push(unit);
            self.marks.push(mark);
        }
    }
    /// Tabellen gibt es nur ganz. Aus halben Zeilen werden Absätze mit Tabulatoren.
    pub fn tidy(&mut self) {
        if self.paras.iter().all(|para| para.depth == 0 && para.table.is_none()) && !self.text.contains(&CELL) {
            return;
        }
        let old = mem::take(self);
        let mut paras = old.paras.into_iter();
        // `open`: für jede offene Zeile, ob gerade eine Zelle zu Ende ist, und wie viele schon. `chunk`: Anfang der äußersten in Text und Absätzen.
        let (mut open, mut chunk, mut start) = (Vec::<(bool, usize)>::new(), (0, 0), 0);
        while start < old.text.len() {
            let Some(end) = old.text[start..].iter().position(|&unit| ends(unit)).map(|n| start + n) else { break };
            let mut para = paras.next().unwrap_or_default();
            if old.text[end] == CELL {
                para.table = None;
            }
            let depth = usize::from(para.depth);
            let fine = depth >= open.len() && para.depth <= DEEPEST_TABLE && match (old.text[end], para.table.is_some()) {
                (CELL, _) => depth > 0,
                (_, true) => depth > 0 && open.len() == depth && open[depth - 1].0 && end == start,
                _ => true,
            };
            if !fine {
                self.flatten(chunk);
                open.clear();
                para = Para { depth: 0, opens: false, table: None, ..para };
            }
            if open.is_empty() {
                chunk = (self.text.len(), self.paras.len());
            }
            let row = para.table.is_some();
            self.text.extend(&old.text[start..=end]);
            self.marks.extend(&old.marks[start..=end]);
            if fine {
                open.resize(depth, (false, 0));
                if row {
                    let count = open.pop().map_or(0, |open| open.1);
                    // Die Beschreibung nennt genau so viele Zellen, wie die Zeile hat.
                    if let Some(row) = para.table.as_mut().filter(|row| row.cells.len() != count) {
                        Arc::make_mut(row).fit(count);
                    }
                }
                if let Some(cell) = open.last_mut() {
                    let closed = !row && old.text[end] == CELL;
                    *cell = (closed, cell.1 + usize::from(closed));
                }
                self.paras.push(para);
            } else if old.text[end] == CELL {
                if let Some(last) = self.text.last_mut() {
                    *last = 9;
                }
            } else {
                self.paras.push(para);
            }
            start = end + 1;
        }
        if !open.is_empty() {
            self.flatten(chunk);
        }
        self.text.extend(&old.text[start.min(old.text.len())..]);
        self.marks.extend(&old.marks[start.min(old.marks.len())..]);
    }
    fn flatten(&mut self, (text, para): (usize, usize)) {
        let mut kept = self.text[text..].iter().filter(|&&unit| ends(unit)).map(|&unit| unit == END).collect::<Vec<bool>>().into_iter();
        let tail: Vec<Para> = self.paras.drain(para..).filter(|_| kept.next() == Some(true)).map(|para| Para { depth: 0, opens: false, table: None, ..para }).collect();
        self.paras.extend(tail);
        self.text[text..].iter_mut().filter(|unit| **unit == CELL).for_each(|unit| *unit = 9);
    }
}
/// Eine Änderung, so gespeichert, dass sie sich zurücknehmen lässt
enum Step {
    /// Ab `at` stehen `length` Zeichen, wo vorher `old` war.
    Text { at: usize, length: usize, old: Piece },
    Paras { first: usize, old: Vec<Para> },
}
#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Other = 0,
    Typing = 1,
    Delete = 2,
    Drop = 3,
    Cut = 4,
    Paste = 5,
}
struct Group {
    steps: Vec<Step>,
    kind: Kind,
    /// Auswahl davor
    selection: (usize, usize),
}
/// Wohin ein Bereich wandert, wenn `gone` durch `new` Zeichen ersetzt wird. So gemessen: Ein leerer am Ende des Alten rutscht an den Anfang.
pub fn follow((start, end): (usize, usize), gone: Range<usize>, new: usize) -> (usize, usize) {
    let shift = |at: usize| at - gone.len() + new;
    if start == end && start > gone.start && start <= gone.end {
        return (gone.start, gone.start);
    }
    let to = if end <= gone.start { end } else if end < gone.end { gone.start } else { shift(end) };
    let from = if start <= gone.start { start } else if start >= gone.end { shift(start) } else if end >= gone.end { gone.start + new } else { gone.start };
    (from, to)
}
pub struct Document {
    text: Vec<u16>,
    /// Aussehen je Zeichen, Nummer in `looks`
    marks: Vec<u32>,
    /// Immer einer mehr als Enden im Text
    paras: Vec<Para>,
    /// Umbruch je Absatz, soweit er noch gilt
    pub broken: Vec<Option<Broken>>,
    /// Anfang jedes Absatzes
    starts: Vec<usize>,
    looks: Vec<Look>,
    known: BTreeMap<Look, u32>,
    /// Aussehen ohne eigene Angaben
    pub normal: u32,
    undo: Vec<Group>,
    redo: Vec<Group>,
    pub limit: usize,
    /// Die nächste Änderung beginnt einen neuen Schritt.
    pub apart: bool,
    /// Bilder, ein Zeichen nennt die Nummer. 0 gibt es nicht.
    pictures: Vec<Option<Picture>>,
    /// Zählt jede Änderung.
    pub version: u64,
    /// Verhält sich wie `RICHEDIT50W`.
    pub modern: bool,
    /// Bereiche, die Programme halten (`ITextRange`). Sie wandern bei jeder Änderung mit und dürfen das letzte Absatzende einschließen.
    pub spans: BTreeMap<u32, (usize, usize)>,
    /// So oft hat ein Programm Änderungen zusammengefasst, und ob es dabei schon einen Schritt gibt
    gathering: (u32, bool),
    /// Solange merkt sich das Feld nichts.
    pub suspended: bool,
    /// Auswahl vor einer Änderung durch das Textmodell. Rückgängig stellt sie wieder her.
    pub choice: Option<(usize, usize)>,
}

impl Document {
    pub fn new(normal: Look, modern: bool) -> Self {
        let mut document = Document { text: Vec::new(), marks: Vec::new(), paras: vec![Para::default()], broken: vec![None], starts: vec![0],
            looks: Vec::new(), known: BTreeMap::new(), normal: 0, undo: Vec::new(), redo: Vec::new(), limit: 100, apart: true, pictures: vec![None], version: 0, modern, spans: BTreeMap::new(), gathering: (0, false), suspended: false, choice: None };
        document.normal = document.intern(normal);
        document
    }
    pub fn intern(&mut self, look: Look) -> u32 {
        if let Some(&number) = self.known.get(&look) {
            return number;
        }
        let number = self.looks.len() as u32;
        self.looks.push(look.clone());
        self.known.insert(look, number);
        number
    }
    pub fn look(&self, mark: u32) -> &Look {
        &self.looks[mark as usize]
    }
    pub fn picture(&self, mark: u32) -> Option<&Picture> {
        self.pictures.get(self.look(mark).picture as usize)?.as_ref()
    }
    /// So viele Punkte dürfen noch dazukommen.
    pub fn room(&self) -> usize {
        let mut seen: Vec<(*const u32, usize)> = self.pictures.iter().flatten().map(|picture| (picture.pixels.as_ptr(), picture.pixels.len())).collect();
        // Dasselbe Bild in anderer Größe zählt nur einmal.
        seen.sort_unstable();
        seen.dedup();
        MOST_PIXELS.saturating_sub(seen.iter().map(|(_, count)| count).sum())
    }
    pub fn add_picture(&mut self, picture: Picture, look: &Look) -> u32 {
        self.pictures.push(Some(picture));
        self.intern(Look { picture: self.pictures.len() as u32 - 1, ..look.clone() })
    }
    /// So tief in Tabellen steht eine Stelle.
    pub fn depth_at(&self, at: usize) -> u8 {
        self.paras[self.para_at(at)].depth
    }
    /// Zellen der Zeile um einen Absatz, je mit ihren Zeichen, und der Absatz am Ende der Zeile
    pub fn cells(&self, para: usize) -> Option<(Vec<Range<usize>>, usize)> {
        let level = self.paras[para].depth;
        let end = row_end(&self.paras, para, level).filter(|_| level > 0)?;
        let mut start = self.starts[self.first_cell(para, level)];
        let mut cells = Vec::new();
        for para in self.para_at(start)..end {
            let last = self.para_range(para).end;
            if self.paras[para].depth == level && self.text[last] == CELL {
                cells.push(start..last);
                start = last + 1;
            }
        }
        Some((cells, end))
    }
    /// Erster Absatz in der ersten Zelle einer Zeile
    pub fn first_cell(&self, para: usize, level: u8) -> usize {
        let start = row_start(&self.paras, para, level);
        start + usize::from(self.paras[start].opens)
    }
    /// Letzter Absatz der äußersten Zeile um `para`, die ganz im Bereich liegt
    fn swallowed(&self, para: usize, range: &Range<usize>) -> Option<usize> {
        (1..=self.paras[para].depth).find_map(|level| {
            let end = row_end(&self.paras, para, level)?;
            (self.para_range(end).end < range.end && self.starts[row_start(&self.paras, para, level)] >= range.start).then_some(end)
        })
    }
    /// So tief steht, was einen Bereich ersetzt.
    fn landing(&self, range: &Range<usize>) -> u8 {
        let first = self.para_at(range.start);
        if self.modern {
            return self.swallowed(first, range).map_or(self.paras[first].depth, |end| self.paras[end].depth - 1);
        }
        // Ganze Absätze sind danach weg, und der neue Text steht im nächsten.
        self.paras[if range.start == self.starts[first] { self.para_at(range.end) } else { first }].depth
    }
    /// Verschwinden nur ganze Zeilen, und dahinter geht die Tabelle weiter? Dann bleibt neuer Text ein eigener Absatz davor.
    pub fn parts(&self, range: &Range<usize>) -> bool {
        let (mut para, last) = (self.para_at(range.start), self.para_at(range.end));
        while let Some(end) = self.swallowed(para, range).filter(|_| self.modern && para < last) {
            para = end + 1;
        }
        para == last && !range.is_empty() && self.paras[last].depth > self.landing(range)
    }
    /// Zeilen, die ganz im Bereich liegen: die erste, als ihr letzter Absatz
    pub fn row_in(&self, range: &Range<usize>) -> Option<usize> {
        (self.para_at(range.start)..self.para_at(range.end)).find(|&para| self.paras[para].table.is_some())
    }
    /// Stelle für neuen Text. Am Ende einer Zeile ist das die nächste dahinter.
    pub fn place(&self, at: usize) -> usize {
        let mut para = self.para_at(at);
        if self.modern && self.paras[para].table.is_some() {
            para += 1;
        }
        if para == self.para_at(at) && !self.paras[para].opens {
            return at;
        }
        while self.paras[para].opens {
            para += 1;
        }
        self.starts[para]
    }
    /// Zeichen, die beim Löschen stehen bleiben, damit keine halbe Zeile einer Tabelle übrig ist. `more`: Es kommt Text dazu.
    pub fn keep(&self, range: &Range<usize>, more: bool) -> Piece {
        let last = self.para_at(range.end);
        let (mut kept, mut para) = (Piece::default(), self.para_at(range.start));
        if range.is_empty() || self.paras[para..=last].iter().all(|para| para.depth == 0) {
            return kept;
        }
        // Steht vor der Stelle schon etwas im selben Absatz?
        let mut before = more && self.modern || range.start > self.starts[para];
        while para < last {
            if let Some(end) = self.swallowed(para, range) {
                para = end + 1;
                continue;
            }
            let whole = self.para_range(para);
            let at = whole.end;
            let edge = self.paras[para].opens || self.paras[para].table.is_some();
            let mut next = para + 1;
            while let Some(end) = self.swallowed(next, range).filter(|&end| end < last) {
                next = end + 1;
            }
            // Ein Absatz darf nicht in die Zelle dahinter rutschen. Bei den alten Klassen darf er es, wenn dazwischen eine Zeile fehlt.
            let deeper = self.paras[next].depth > self.paras[para].depth && (self.modern || next == para + 1);
            if self.text[at] == CELL || edge || before && deeper {
                let from = if edge { whole.start.max(range.start) } else { at };
                kept.text.extend(&self.text[from..=at]);
                kept.marks.extend(&self.marks[from..=at]);
                kept.paras.push(self.paras[para].clone());
                before = false;
            }
            para += 1;
        }
        if more && self.parts(range) {
            let first = self.para_at(range.start);
            kept.text.push(END);
            kept.marks.push(self.marks[range.start]);
            kept.paras.push(Para { depth: self.landing(range), opens: false, table: None, ..self.paras[first].clone() });
        }
        kept
    }
    /// Passt neuen Text an die Stelle an, an die er kommt.
    pub fn adapt(&self, range: &Range<usize>, new: &mut Piece) {
        new.tidy();
        let (depth, first) = (self.landing(range), self.para_at(range.start));
        if !self.modern {
            new.simplify();
            if range.is_empty() && self.paras[first].table.is_some() {
                // Hinter der letzten Zelle steht nichts.
                *new = Piece::default();
            } else if new.paras.iter().any(|para| para.depth > 0) {
                // In eine Zelle passt keine Tabelle.
                if depth > 0 {
                    *new = Piece::default();
                }
            } else if self.paras[first].depth > 0 {
                new.text.iter_mut().filter(|unit| matches!(**unit, END | 9)).for_each(|unit| *unit = 32);
                new.paras.clear();
            }
        }
        if !self.modern && !new.paras.iter().any(|para| para.depth > 0 && para.table.is_some()) {
            new.paras.iter_mut().for_each(|para| *para = Para { depth: 0, opens: false, table: None, ..para.clone() });
        }
        // Steht da schon Text? Nur dann kommt er vom Anfang des Bereichs.
        let fresh = range.start == self.starts[first];
        if new.paras.iter().any(|para| para.depth + depth > DEEPEST_TABLE) {
            // Zu tief: Dann ist es nur noch Text.
            new.paras.iter_mut().for_each(|para| *para = Para { depth: DEEPEST_TABLE + 1, table: None, ..para.clone() });
            new.tidy();
        } else if new.paras.first().is_some_and(|para| para.depth > 0) && !fresh {
            new.text.insert(0, END);
            new.marks.insert(0, new.marks[0]);
            new.paras.insert(0, Para { depth: 0, opens: false, table: None, ..self.paras[first].clone() });
        }
        if self.modern {
            new.dress(0);
        }
        if self.modern {
            new.paras.iter_mut().for_each(|para| para.depth += depth);
        }
    }
    /// Absatz, der die Zelle um `para` auf dieser Stufe beendet
    fn cell_end(&self, para: usize, level: u8) -> Option<usize> {
        (para..self.paras.len()).take_while(|&i| self.paras[i].depth >= level).find(|&i| self.paras[i].depth == level && self.closes(i))
    }
    /// Endet mit diesem Absatz eine Zelle?
    pub fn closes(&self, para: usize) -> bool {
        self.text.get(self.para_range(para).end) == Some(&CELL)
    }
    /// Erweitert eine Auswahl: Reicht sie aus einer Zelle heraus, gelten ganze Zellen, aus einer Zeile heraus ganze Zeilen.
    pub fn span(&self, range: Range<usize>) -> Range<usize> {
        if range.is_empty() || self.paras.len() == 1 {
            return range;
        }
        let (first, last) = (self.para_at(range.start), self.para_at(range.end - 1));
        let paras = &self.paras[first..=last];
        let mut level = paras.iter().map(|para| para.depth).min().unwrap_or(0);
        if level > 0 && paras.iter().any(|para| para.depth == level && (para.opens || para.table.is_some())) {
            level -= 1;
        }
        let (mut start, mut end) = (range.start, range.end);
        if self.paras[first].depth > level {
            start = self.starts[row_start(&self.paras, first, level + 1)];
        }
        if self.paras[last].depth > level {
            end = row_end(&self.paras, last, level + 1).map_or(end, |row| self.para_range(row).end + 1);
        }
        if level > 0 && (first..=last).any(|para| self.paras[para].depth == level && self.closes(para) && self.para_range(para).end < range.end) {
            let cell = (self.first_cell(first, level)..first).rev().find(|&para| self.paras[para].depth == level && self.closes(para));
            start = self.starts[cell.map_or(self.first_cell(first, level), |cell| cell + 1)];
            end = self.cell_end(last, level).map_or(end, |cell| self.para_range(cell).end + 1);
        }
        if !self.modern && self.paras[first].depth != self.paras[last].depth {
            // Die alten Klassen nehmen auch neben der Tabelle nur ganze Absätze.
            if self.paras[last].depth > 0 {
                start = self.starts[first];
            } else {
                end = self.para_range(last).end + 1;
            }
        }
        start..end.min(self.text.len())
    }
    /// Stelle, an der eine Schreibmarke stehen kann. Vor und hinter einer Zeile gibt es bei `RICHEDIT50W` keine.
    pub fn stop(&self, at: usize) -> usize {
        let mut para = self.para_at(at);
        if !self.modern || self.paras[para].depth == 0 {
            return at;
        }
        while self.paras[para].opens {
            if para == 0 {
                return self.starts[self.paras.iter().position(|para| !para.opens).unwrap_or(0)];
            }
            para -= 1;
            if !self.paras[para].opens && self.paras[para].table.is_none() {
                return self.para_range(para).end;
            }
        }
        if self.paras[para].table.is_some() { self.starts[para] } else { at }
    }
    pub fn text(&self) -> &[u16] {
        &self.text
    }
    pub fn len(&self) -> usize {
        self.text.len()
    }
    pub fn marks(&self) -> &[u32] {
        &self.marks
    }
    pub fn paras(&self) -> &[Para] {
        &self.paras
    }
    /// Absatz zu einer Stelle
    pub fn para_at(&self, at: usize) -> usize {
        self.starts.partition_point(|&start| start <= at) - 1
    }
    /// Zeichen eines Absatzes ohne sein \r
    pub fn para_range(&self, para: usize) -> Range<usize> {
        self.starts[para]..self.starts.get(para + 1).map_or(self.text.len(), |next| next - 1)
    }
    /// Aussehen für neuen Text an dieser Stelle: wie davor, am Anfang eines Absatzes wie dahinter
    pub fn mark_at(&self, at: usize) -> u32 {
        let before = at.checked_sub(1).filter(|&before| !ends(self.text[before]));
        before.or((at < self.text.len()).then_some(at)).or(at.checked_sub(1)).map_or(self.normal, |place| self.marks[place])
    }
    /// Ein Stück so, dass es für sich stehen kann. Mehrere Zellen werden eine Zeile, eine allein ist nur Text.
    pub fn extract(&self, range: Range<usize>) -> Piece {
        let range = self.span(range);
        let mut piece = self.piece(range.clone());
        piece.undress();
        let level = piece.paras.iter().map(|para| para.depth).chain([self.depth_at(range.end)]).min().unwrap_or(0);
        let row = piece.paras.iter().any(|para| para.depth == level && para.table.is_some());
        let level = level - u8::from(row && level > 0);
        piece.paras.iter_mut().for_each(|para| para.depth = para.depth.saturating_sub(level));
        let mut paras = piece.paras.iter();
        let cells: Vec<usize> = (0..piece.text.len()).filter(|&i| ends(piece.text[i]) && paras.next().is_some_and(|para| para.depth == 0) && piece.text[i] == CELL).collect();
        if let [cell] = cells[..] {
            piece.text[cell] = END;
        } else if !cells.is_empty() {
            let first = self.para_at(range.start);
            let place = self.cells(first).filter(|_| self.paras[first].depth == level).and_then(|(all, end)| {
                let row = self.paras[end].table.as_deref()?;
                let from = all.iter().position(|cell| cell.start == range.start)?;
                let left = from.checked_sub(1).and_then(|before| row.cells.get(before)).map_or(row.left, |cell| cell.right);
                let cells = row.cells.iter().skip(from).take(cells.len()).map(|cell| Cell { right: cell.right - left + row.left, ..cell.clone() }).collect();
                Some(Row { cells, ..row.clone() })
            });
            let mark = piece.marks[0];
            piece.paras.iter_mut().for_each(|para| para.depth += 1);
            piece.push(END, mark, Some(Para { depth: 1, table: Some(Arc::new(place.unwrap_or_default())), ..Para::default() }));
        }
        piece.tidy();
        piece
    }
    /// Text für andere Programme. `raw`: mit allem, was Zeilen begrenzt
    pub fn shown(&self, range: Range<usize>, raw: bool) -> Vec<u16> {
        let text = &self.text[range.clone()];
        if raw && self.modern || self.paras.iter().all(|para| para.depth == 0) {
            return text.to_vec();
        }
        let mut result = Vec::with_capacity(text.len());
        let (mut para, first) = (self.para_at(range.start), range.start);
        for (i, &unit) in text.iter().enumerate() {
            let edge = self.modern && (self.paras[para].opens || self.paras[para].table.is_some() && unit != END);
            // Hinter der letzten Zelle steht kein Tabulator.
            let last = self.modern && unit == CELL && self.text.get(first + i + 1) == Some(&CLOSE) && self.paras.get(para + 1).is_some_and(|para| para.table.is_some());
            if !edge && !last {
                result.push(if unit == CELL { 9 } else { unit });
            }
            para += usize::from(ends(unit));
        }
        result
    }
    pub fn piece(&self, range: Range<usize>) -> Piece {
        Piece { text: self.text[range.clone()].to_vec(), marks: self.marks[range.clone()].to_vec(),
            paras: self.paras[self.para_at(range.start)..self.para_at(range.end)].to_vec() }
    }
    /// Text ohne eigenes Aussehen
    pub fn plain(&self, text: Vec<u16>, mark: u32, at: usize) -> Piece {
        let count = text.iter().filter(|&&unit| ends(unit)).count();
        let para = Para { depth: 0, opens: false, table: None, ..self.paras[self.para_at(at)].clone() };
        Piece { marks: vec![mark; text.len()], paras: vec![para; count], text }
    }
    fn swap(&mut self, step: Step) -> Step {
        self.version += 1;
        match step {
            Step::Text { at, length, old } => {
                let (first, last) = (self.para_at(at), self.para_at(at + length));
                let new_length = old.text.len();
                let count = old.paras.len();
                if new_length != length || self.text[at..at + length] != old.text {
                    self.spans.values_mut().for_each(|span| *span = follow(*span, at..at + length, new_length));
                }
                let paras = self.paras.splice(first..last, old.paras).collect();
                self.broken.splice(first..=last, (0..=count).map(|_| None));
                let piece = Piece { text: self.text.splice(at..at + length, old.text).collect(),
                    marks: self.marks.splice(at..at + length, old.marks).collect(), paras };
                self.starts.clear();
                self.starts.push(0);
                self.starts.extend(self.text.iter().enumerate().filter(|(_, &unit)| ends(unit)).map(|(i, _)| i + 1));
                Step::Text { at, length: new_length, old: piece }
            }
            Step::Paras { first, old } => {
                let range = first..first + old.len();
                self.broken[range.clone()].iter_mut().for_each(|broken| *broken = None);
                Step::Paras { first, old: self.paras.splice(range, old).collect() }
            }
        }
    }
    fn record(&mut self, step: Step, kind: Kind, selection: (usize, usize)) {
        self.redo.clear();
        if self.limit == 0 || self.suspended {
            return;
        }
        if self.gathering == (self.gathering.0.max(1), true) {
            if let Some(group) = self.undo.last_mut() {
                return group.steps.push(step);
            }
        }
        self.gathering.1 = self.gathering.0 > 0;
        let apart = mem::take(&mut self.apart);
        if let Some(group) = self.undo.last_mut().filter(|group| !apart && kind == Kind::Typing && group.kind == kind) {
            // Ein Zeichen nach dem anderen ist ein einziger Schritt.
            if let (Some(Step::Text { at, length, .. }), Step::Text { at: next, length: more, old }) = (group.steps.last_mut(), &step) {
                if *at + *length == *next && old.text.is_empty() {
                    *length += *more;
                    return;
                }
            }
            group.steps.push(step);
            return;
        }
        if self.undo.len() >= self.limit {
            self.undo.remove(0);
        }
        self.undo.push(Group { steps: vec![step], kind, selection: self.choice.unwrap_or(selection) });
    }
    /// Ersetzt einen Bereich.
    pub fn replace(&mut self, range: Range<usize>, new: Piece, kind: Kind, selection: (usize, usize)) {
        let step = self.swap(Step::Text { at: range.start, length: range.len(), old: new });
        self.record(step, kind, selection);
    }
    /// Alles neu, ohne Rückgängig
    pub fn reset(&mut self, mut new: Piece, last: Option<Para>) {
        new.tidy();
        if self.modern { new.dress(0) } else { new.simplify() }
        self.swap(Step::Text { at: 0, length: self.text.len(), old: new });
        if let (Some(place), Some(last)) = (self.paras.last_mut(), last) {
            *place = Para { depth: 0, opens: false, table: None, ..last };
        }
        self.forget();
        // Ohne Rückgängig braucht niemand mehr die Bilder von vorher.
        self.drop_pictures();
    }
    /// Vergisst Bilder, die weder im Text stehen noch zurückkommen können.
    pub fn drop_pictures(&mut self) {
        let mut used = vec![false; self.pictures.len()];
        let steps = self.undo.iter().chain(&self.redo).flat_map(|group| &group.steps);
        let old = steps.filter_map(|step| if let Step::Text { old, .. } = step { Some(&old.marks) } else { None });
        for marks in old.chain([&self.marks]) {
            let mut before = None;
            for &mark in marks {
                if before != Some(mark) {
                    used[self.looks[mark as usize].picture as usize] = true;
                    before = Some(mark);
                }
            }
        }
        self.pictures.iter_mut().zip(used).filter(|(_, used)| !used).for_each(|(picture, _)| *picture = None);
    }
    /// Gibt es so ein Bild noch, im Text oder zum Zurückholen?
    pub fn keeps(&self, wanted: impl Fn(&Picture) -> bool) -> bool {
        self.pictures.iter().flatten().any(wanted)
    }
    pub fn has_objects(&self) -> bool {
        self.keeps(|picture| picture.object.is_some())
    }
    /// Ohne Rückgängig
    pub fn change_pictures(&mut self, work: impl FnMut(&mut Picture)) {
        self.pictures.iter_mut().flatten().for_each(work);
    }
    /// Auswahl vor der letzten Änderung, falls mehr gewählt war, als sich geändert hat
    pub fn chosen_before(&mut self, selection: (usize, usize)) {
        if let Some(group) = self.undo.last_mut() {
            group.selection = selection;
        }
    }
    pub fn forget(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.apart = true;
    }
    /// Ändert das Aussehen der Zeichen. Der Text bleibt.
    pub fn restyle(&mut self, range: Range<usize>, format: &CharFormat, selection: (usize, usize)) {
        if range.is_empty() {
            return;
        }
        let mut piece = self.piece(range.clone());
        self.map(&mut piece.marks, |look| look.apply(format));
        self.apart = true;
        self.replace(range, piece, Kind::Other, selection);
        self.apart = true;
    }
    fn map(&mut self, marks: &mut [u32], work: impl Fn(&Look) -> Look) {
        let mut done = BTreeMap::new();
        for mark in marks {
            let old = *mark;
            *mark = *done.entry(old).or_insert_with(|| self.intern(work(&self.looks[old as usize])));
        }
    }
    /// Ohne Rückgängig: Verweise finden, Schrift für alles setzen
    pub fn repaint(&mut self, range: Range<usize>, work: impl Fn(&Look) -> Look) {
        let mut marks = self.marks[range.clone()].to_vec();
        self.map(&mut marks, work);
        if marks != self.marks[range.clone()] {
            self.version += 1;
            let (first, last) = (self.para_at(range.start), self.para_at(range.end));
            self.broken[first..=last].iter_mut().for_each(|broken| *broken = None);
            self.marks[range].copy_from_slice(&marks);
        }
    }
    pub fn reshape(&mut self, range: Range<usize>, format: &ParaFormat, selection: (usize, usize)) {
        let (first, last) = self.paras_of(range.clone());
        let new = self.paras[first..=last].iter().map(|para| if para.opens || para.table.is_some() { para.clone() } else { para.apply(format) }).collect();
        let step = self.swap(Step::Paras { first, old: new });
        self.apart = true;
        self.record(step, Kind::Other, selection);
        self.apart = true;
    }
    /// Erster und letzter Absatz einer Auswahl. Endet sie genau am Anfang eines Absatzes, zählt der nicht mehr.
    pub fn paras_of(&self, range: Range<usize>) -> (usize, usize) {
        let first = self.para_at(range.start);
        (first, self.para_at(if range.is_empty() { range.end } else { range.end - 1 }).max(first))
    }
    pub fn can(&self, redo: bool) -> Option<Kind> {
        if redo { &self.redo } else { &self.undo }.last().map(|group| group.kind)
    }
    /// Nimmt eine Gruppe zurück oder holt sie wieder. Liefert die neue Auswahl.
    pub fn step(&mut self, redo: bool) -> Option<(usize, usize)> {
        self.gathering.1 = false;
        let group = if redo { &mut self.redo } else { &mut self.undo }.pop()?;
        let mut selection = group.selection;
        let mut steps = Vec::new();
        for step in group.steps.into_iter().rev() {
            let step = self.swap(step);
            if let Step::Text { at, length, .. } = step {
                if redo {
                    selection = (at + length, at + length);
                }
            }
            steps.push(step);
        }
        let other = if redo { &mut self.undo } else { &mut self.redo };
        other.push(Group { steps, kind: group.kind, selection: group.selection });
        self.apart = true;
        Some(selection)
    }
    /// Sagt, was der letzte Schritt war.
    pub fn name_last(&mut self, kind: Kind) {
        if let Some(group) = self.undo.last_mut() {
            group.kind = kind;
        }
    }
    /// Fasst alles bis zum Ende zu einem Schritt zusammen. Falsch: Es war nichts offen.
    pub fn gather(&mut self, more: bool) -> bool {
        self.apart = true;
        match (more, self.gathering.0) {
            (true, count) => self.gathering.0 = count + 1,
            (_, 0) => return false,
            (_, count) => self.gathering = (count - 1, count > 1 && self.gathering.1),
        }
        true
    }
    pub fn set_limit(&mut self, limit: usize) {
        self.limit = limit;
        self.redo.clear();
        let extra = self.undo.len().saturating_sub(limit);
        self.undo.drain(..extra);
    }

    /// Nächste oder vorige Stelle, ohne Paare zu trennen
    pub fn next(&self, at: usize, forward: bool) -> usize {
        if self.modern {
            let mut para = self.para_at(at);
            if forward && (self.paras[para].table.is_some() || at == self.para_range(para).end && self.paras.get(para + 1).is_some_and(|para| para.opens)) {
                para += 1;
                while self.paras[para].opens {
                    para += 1;
                }
                return self.starts[para];
            }
            if !forward && at == self.starts[para] && para > 0 {
                return self.stop(at - 1);
            }
        }
        let pair = |i: usize| self.text.get(i).is_some_and(|c| c & 0xfc00 == 0xd800) && self.text.get(i + 1).is_some_and(|c| c & 0xfc00 == 0xdc00);
        if forward {
            (at + if pair(at) { 2 } else { 1 }).min(self.text.len())
        } else if at >= 2 && pair(at - 2) {
            at - 2
        } else {
            at.saturating_sub(1)
        }
    }
    /// 0 = Buchstabe oder Ziffer, 1 = anderes Zeichen, 2 = Lücke, 3 = Ende eines Absatzes, 4 = Tabulator, 5 = neue Zeile im Absatz
    pub fn class(&self, at: usize) -> u8 {
        match self.text[at] {
            unit if ends(unit) || self.modern && matches!(unit, OPEN | CLOSE) => 3,
            9 => 4,
            BREAK | 12 | 0x2028 => 5,
            32 | 0xa0 => 2,
            unit if unit == 0x20ac || unit & 0xf800 == 0xd800 || char::from_u32(unit.into()).is_some_and(char::is_alphanumeric) => 0,
            _ => 1,
        }
    }
    /// Gehört die Stelle zu einem Wort aus Buchstaben? Ein Apostroph darin trennt nicht.
    fn letter(&self, at: usize) -> bool {
        let is = |at: usize| at < self.text.len() && self.class(at) == 0;
        is(at) || self.text[at] == 0x27 && at > 0 && is(at - 1) && is(at + 1)
    }
    /// Anfang des nächsten oder vorigen Worts
    pub fn word(&self, mut at: usize, forward: bool) -> usize {
        let length = self.text.len();
        let single = |at: usize| self.class(at) == 5 || eastern(self.text[at]);
        if forward {
            if at >= length {
                return length;
            }
            let class = self.class(at);
            if class == 3 {
                return at + 1;
            }
            // In den alten Klassen beginnt an einem Apostroph selbst ein neues Stück.
            let letters = class == 0 || self.modern && self.letter(at);
            let alone = single(at);
            at += 1;
            while !alone && at < length && !single(at) && if letters { self.letter(at) } else { self.class(at) == class } {
                at += 1;
            }
            while class != 5 && at < length && self.class(at) == 2 {
                at += 1;
            }
        } else {
            let Some(before) = at.checked_sub(1) else { return 0 };
            if self.class(before) == 3 {
                return before;
            }
            while at > 0 && self.class(at - 1) == 2 {
                at -= 1;
            }
            let Some(before) = at.checked_sub(1) else { return 0 };
            let class = self.class(before);
            let letters = class == 0 || self.modern && self.letter(before);
            at = before;
            while !single(before) && at > 0 && !single(at - 1) && if letters { self.letter(at - 1) } else { self.class(at - 1) == class } {
                at -= 1;
            }
        }
        at
    }
    /// Wort an einer Stelle samt der Lücke dahinter, wie es ein Doppelklick wählt
    pub fn word_at(&self, at: usize) -> Range<usize> {
        self.word((at + 1).min(self.text.len()), false)..self.word(at, true)
    }
    /// Stellen für `EM_FINDWORDBREAK`. Hinter dem Text steht noch das Ende des letzten Absatzes.
    pub fn word_break(&self, code: u64, at: usize) -> usize {
        let length = self.text.len();
        let at = at.min(length);
        let unit = |at: usize| self.text.get(at).copied().unwrap_or(END);
        let space = |at: usize| at < length && self.text[at] == 32;
        let pair = |at: usize| breaks(unit(at - 1), unit(at), self.modern);
        // Hinter einer Lücke beginnt etwas Neues, davor endet etwas.
        let starts = |at: usize| at == 0 || at > length || !space(at) && pair(at);
        let stops = |at: usize| at == 0 || at > length || !space(at - 1) && pair(at);
        match code {
            0 if space(at) || at > 0 && space(at - 1) => {
                let mut from = at;
                while from > 0 && space(from - 1) {
                    from -= 1;
                }
                from
            }
            0 => (0..=at).rev().find(|&at| starts(at)).unwrap_or(0),
            1 => (at..=length + 1).find(|&at| starts(at)).unwrap_or(length + 1),
            4 => self.word(at, false),
            5 if at == length => length + 1,
            5 => self.word(at, true),
            6 => (0..=at).rev().find(|&at| stops(at)).unwrap_or(0),
            7 if space(at) || at > 0 && space(at - 1) && starts(at) => (at..=length).find(|&at| !space(at)).unwrap_or(length),
            7 => (at..=length + 1).find(|&at| stops(at)).unwrap_or(length + 1),
            2 => space(at).into(),
            3 => match unit(at) {
                32 => 0x32,
                0xa0 => 0x12,
                9 => 0x13,
                0x2d => 0x41,
                _ if at == length => 0x14,
                _ => [0, 1, 0x32, 0x14, 0x13, 0x14][usize::from(self.class(at))],
            },
            _ => 0,
        }
    }
    /// Sucht in einem Bereich. Rückwärts, wenn `down` falsch ist.
    pub fn find(&self, range: Range<usize>, wanted: &[u16], down: bool, whole: bool, exact: bool) -> Option<Range<usize>> {
        let fold = |unit: u16| match char::from_u32(unit.into()) {
            Some(c) if !exact => {
                let mut lower = c.to_lowercase();
                lower.next().filter(|_| lower.next().is_none()).map_or(unit, |c| c as u32 as u16)
            }
            _ => unit,
        };
        let wanted: Vec<u16> = wanted.iter().map(|&unit| fold(unit)).collect();
        if wanted.is_empty() || wanted.len() > range.len() {
            return None;
        }
        let hit = |&at: &usize| {
            let end = at + wanted.len();
            self.text[at..end].iter().zip(&wanted).all(|(&unit, &wanted)| fold(unit) == wanted)
                && (!whole || (at == 0 || self.class(at - 1) != 0) && (end == self.text.len() || self.class(end) != 0))
        };
        let mut places = range.start..=range.end - wanted.len();
        let at = if down { places.find(hit) } else { places.rev().find(hit) }?;
        Some(at..at + wanted.len())
    }

    /// Kennzeichnet Adressen im Netz als Verweise. Öffnen muss sie das Programm.
    pub fn find_links(&mut self, range: Range<usize>) {
        let (first, last) = (self.para_at(range.start), self.para_at(range.end));
        let range = self.para_range(first).start..self.para_range(last).end;
        let mut links = Vec::new();
        let mut at = range.start;
        while at < range.end {
            let end = self.text[at..range.end].iter().position(|&unit| matches!(unit, CELL | PICTURE | 9 | 11 | 13 | 32 | 0x22 | 0x3c | 0x3e | 0xa0)).map_or(range.end, |n| at + n);
            let word = &self.text[at..end];
            let skip = word.iter().take_while(|unit| matches!(unit, 0x27 | 0x28 | 0x5b)).count();
            let word = &word[skip..];
            let starts = |what: &str| word.len() > what.len() && word.iter().zip(what.bytes()).all(|(&unit, byte)| unit | 0x20 == u16::from(byte) | 0x20);
            if ["http://", "https://", "ftp://", "mailto:", "www."].into_iter().any(starts) {
                // Satzzeichen am Ende gehören nicht dazu.
                let tail = word.iter().rev().take_while(|unit| matches!(unit, 0x21 | 0x27 | 0x29 | 0x2c | 0x2e | 0x3a | 0x3b | 0x3f | 0x5d)).count();
                links.push(at + skip..end - tail);
            }
            at = end + 1;
        }
        let mut from = range.start;
        for link in links {
            self.repaint(from..link.start, |look| Look { effects: look.effects & !LINK, ..look.clone() });
            from = link.end;
            self.repaint(link, |look| Look { effects: look.effects | LINK, ..look.clone() });
        }
        self.repaint(from..range.end, |look| Look { effects: look.effects & !LINK, ..look.clone() });
    }
    /// Zusammenhängender Verweis um eine Stelle
    pub fn link_at(&self, at: usize) -> Option<Range<usize>> {
        let is = |i: usize| self.look(self.marks[i]).effects & LINK != 0;
        if at >= self.text.len() || !is(at) {
            return None;
        }
        let start = (0..at).rev().find(|&i| !is(i)).map_or(0, |i| i + 1);
        Some(start..(at..self.text.len()).find(|&i| !is(i)).unwrap_or(self.text.len()))
    }
}
/// Zeilenenden, wie das Feld sie speichert
pub fn normalize(text: impl IntoIterator<Item = u16>) -> Vec<u16> {
    let mut result = Vec::new();
    let mut after_return = false;
    for unit in text {
        match unit {
            10 if after_return => {}
            10 => result.push(END),
            // Ein Seitenvorschub trennt hier wie eine neue Zeile.
            12 => result.push(BREAK),
            0..=8 | 14..=31 => {}
            _ => result.push(unit),
        }
        after_return = unit == 13;
    }
    result
}
/// Zeilenenden, wie andere Programme sie erwarten
pub fn with_line_feeds(text: &[u16]) -> Vec<u16> {
    let mut result = Vec::with_capacity(text.len());
    for &unit in text {
        match unit {
            END | BREAK => result.extend([13, 10]),
            // Zellen und Bilder kennt reiner Text nicht.
            CELL => result.push(9),
            PICTURE => result.push(32),
            _ => result.push(unit),
        }
    }
    result
}
