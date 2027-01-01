// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus einer Zeile im Text werden Zeilen am Bildschirm. Jedes Zeichen ist ein Feld breit, chinesische und bunte zwei, ein Tab reicht bis zum nächsten Vierer.
//! Gerechnet wird immer nur für das, was zu sehen ist. So ist es gleich, wie lang der Text ist.
use alloc::{rc::Rc, string::String, vec, vec::Vec};
use schreibwerk::{moves::joins, rope::Rope, Document};

const TAB: usize = 4;
/// So viele Felder braucht das Zeichen, wenn vor ihm schon `column` sind.
pub fn cells(c: char, column: usize) -> usize {
    match c {
        '\t' => TAB - column % TAB,
        c if joins(c) => 0,
        c if grafik::far::is_wide(c) => 2,
        _ => 1,
    }
}
pub struct Line {
    /// Ohne den Umbruch
    pub text: String,
    /// Wo sie im ganzen Text anfängt
    pub start: usize,
    /// Wo in der Zeile jede Zeile am Bildschirm anfängt, die erste bei 0
    pub breaks: Vec<usize>,
}
impl Line {
    fn new(rope: &Rope, line: usize, columns: Option<usize>) -> Line {
        let range = rope.line(line);
        let (start, text) = (range.start, rope.slice(range));
        let mut breaks = vec![0];
        if let Some(columns) = columns {
            // `word` ist das letzte Wort, das in dieser Zeile anfing.
            let (mut column, mut word, mut space) = (0, 0, false);
            for (at, c) in text.char_indices() {
                let from = breaks.last().copied().unwrap_or(0);
                let blank = c == ' ' || c == '\t';
                if space && !blank {
                    word = at;
                }
                space = blank;
                let wide = cells(c, column);
                // Leerzeichen dürfen über den Rand hängen, sonst finge die nächste Zeile mit einem an.
                if column + wide > columns && !blank && column > 0 {
                    let cut = if word > from { word } else { at };
                    breaks.push(cut);
                    column = text[cut..at].chars().fold(0, |column, c| column + cells(c, column));
                }
                column += cells(c, column);
            }
        }
        Line { text, start, breaks }
    }
    pub fn rows(&self) -> usize {
        self.breaks.len()
    }
    /// Anfang und Ende einer Zeile am Bildschirm
    pub fn row(&self, row: usize) -> (usize, usize) {
        (self.breaks[row], self.breaks.get(row + 1).copied().unwrap_or(self.text.len()))
    }
    /// In welcher Zeile am Bildschirm und in welchem Feld `at` liegt
    pub fn place(&self, at: usize) -> (usize, usize) {
        let row = self.breaks.partition_point(|from| *from <= at) - 1;
        (row, self.column(row, at))
    }
    pub fn column(&self, row: usize, at: usize) -> usize {
        self.text[self.breaks[row]..at.min(self.text.len())].chars().fold(0, |column, c| column + cells(c, column))
    }
    /// Die Stelle, die `half` am nächsten ist, gemessen in halben Feldern. Hinten bleibt sie in ihrer Zeile.
    pub fn at(&self, row: usize, half: usize) -> usize {
        let (from, to) = self.row(row);
        let last = row + 1 == self.rows();
        let (mut column, mut before) = (0, from);
        for (at, c) in self.text[from..to].char_indices() {
            let wide = cells(c, column);
            if wide > 0 && half < 2 * column + wide {
                return from + at;
            }
            if wide > 0 {
                before = from + at;
            }
            column += wide;
        }
        // Am Ende einer umbrochenen Zeile ist schon die nächste, darum vor das letzte Zeichen.
        if last { to } else { before }
    }
}

/// Die Zeilen, die zuletzt gebraucht wurden
#[derive(Default)]
pub struct Lines {
    /// Stand des Texts und Felder je Zeile, für die sie gelten
    key: (u64, Option<usize>),
    kept: Vec<(usize, Rc<Line>)>,
}
impl Lines {
    pub fn get(&mut self, document: &Document, version: u64, columns: Option<usize>, line: usize) -> Rc<Line> {
        if self.key != (version, columns) || self.kept.len() > 400 {
            self.key = (version, columns);
            self.kept.clear();
        }
        match self.kept.binary_search_by_key(&line, |one| one.0) {
            Ok(at) => self.kept[at].1.clone(),
            Err(at) => {
                let new = Rc::new(Line::new(document.rope(), line, columns));
                self.kept.insert(at, (line, new.clone()));
                new
            }
        }
    }
}
