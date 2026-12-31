// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Text in kleinen Stücken, damit ein Buchstabe vorn in einer sehr großen Datei nicht alles dahinter verschiebt.
//! Alle Stellen sind Bytes und liegen immer zwischen zwei Zeichen.
use alloc::{string::String, vec, vec::Vec};
use core::ops::Range;

/// So groß wird ein neues Stück, ab dem Doppelten wird geteilt.
const PIECE: usize = 8192;

#[derive(Clone, Debug)]
struct Piece {
    text: String,
    breaks: usize,
}
impl Piece {
    fn new(text: String) -> Piece {
        let breaks = breaks(&text);
        Piece { text, breaks }
    }
}
fn breaks(text: &str) -> usize {
    text.bytes().filter(|byte| *byte == b'\n').count()
}
fn cut(text: &str) -> impl Iterator<Item = Piece> + '_ {
    let mut rest = text;
    core::iter::from_fn(move || {
        let mut end = PIECE.min(rest.len());
        while !rest.is_char_boundary(end) {
            end += 1;
        }
        let (piece, after) = rest.split_at(end);
        rest = after;
        (!piece.is_empty()).then(|| Piece::new(piece.into()))
    })
}

#[derive(Clone, Debug, Default)]
pub struct Rope {
    pieces: Vec<Piece>,
    len: usize,
    breaks: usize,
}
impl Rope {
    pub fn new(text: &str) -> Rope {
        let mut rope = Rope::default();
        rope.append(text);
        rope
    }
    /// Hängt hinten an, zum Beispiel beim Laden Stück für Stück
    pub fn append(&mut self, text: &str) {
        self.len += text.len();
        for piece in cut(text) {
            self.breaks += piece.breaks;
            self.pieces.push(piece);
        }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Auch ein leerer Text hat eine Zeile.
    pub fn lines(&self) -> usize {
        self.breaks + 1
    }

    /// Welches Stück, wo es anfängt und wie viele Zeilen davor enden. Genau zwischen zweien ist es das hintere.
    fn piece(&self, at: usize) -> (usize, usize, usize) {
        let (mut start, mut line) = (0, 0);
        for (i, piece) in self.pieces.iter().enumerate() {
            if at < start + piece.text.len() {
                return (i, start, line);
            }
            start += piece.text.len();
            line += piece.breaks;
        }
        (self.pieces.len(), start, line)
    }

    /// Die Stücke in einem Bereich, ohne sie zu kopieren
    pub fn parts(&self, range: Range<usize>) -> impl Iterator<Item = &str> {
        let (first, mut start, _) = self.piece(range.start);
        self.pieces[first..].iter().map_while(move |piece| {
            let from = range.start.saturating_sub(start);
            let to = range.end.saturating_sub(start).min(piece.text.len());
            start += piece.text.len();
            (from < to).then(|| &piece.text[from..to])
        })
    }
    pub fn slice(&self, range: Range<usize>) -> String {
        let mut out = String::with_capacity(range.len());
        self.parts(range).for_each(|part| out += part);
        out
    }
    pub fn chars(&self, from: usize) -> impl Iterator<Item = char> + '_ {
        self.parts(from..self.len).flat_map(str::chars)
    }
    /// Rückwärts, das Zeichen vor `from` zuerst
    pub fn chars_before(&self, from: usize) -> impl Iterator<Item = char> + '_ {
        let (last, start, _) = self.piece(from);
        let head = self.pieces.get(last).map_or("", |piece| &piece.text[..from - start]);
        head.chars().rev().chain(self.pieces[..last].iter().rev().flat_map(|piece| piece.text.chars().rev()))
    }

    /// In welcher Zeile die Stelle liegt, ab 0
    pub fn line_at(&self, at: usize) -> usize {
        let (i, start, line) = self.piece(at);
        line + self.pieces.get(i).map_or(0, |piece| breaks(&piece.text[..at - start]))
    }
    /// Wo die Zeile anfängt. Hinter der letzten ist es das Ende.
    pub fn line_start(&self, line: usize) -> usize {
        if line == 0 {
            return 0;
        }
        let (mut start, mut before) = (0, 0);
        for piece in &self.pieces {
            if before + piece.breaks >= line {
                let nth = piece.text.bytes().enumerate().filter(|(_, byte)| *byte == b'\n').nth(line - before - 1);
                return start + nth.map_or(0, |(i, _)| i + 1);
            }
            start += piece.text.len();
            before += piece.breaks;
        }
        self.len
    }
    /// Die Zeile ohne ihren Umbruch
    pub fn line(&self, line: usize) -> Range<usize> {
        let start = self.line_start(line);
        if line + 1 >= self.lines() {
            return start..self.len;
        }
        let end = self.line_start(line + 1) - 1;
        let carriage = end > start && self.chars_before(end).next() == Some('\r');
        start..end - usize::from(carriage)
    }

    pub fn replace(&mut self, range: Range<usize>, text: &str) {
        let (first, start, _) = self.piece(range.start);
        let (mut last, mut last_start, _) = self.piece(range.end);
        // Hört der Bereich genau an einer Grenze auf, bleibt das Stück dahinter heil.
        if last > first && range.end == last_start {
            last -= 1;
            last_start -= self.pieces[last].text.len();
        }
        if first == self.pieces.len() {
            // Hinten angehängt wird an das letzte Stück, solange dort Platz ist.
            match self.pieces.last_mut().filter(|piece| piece.text.len() + text.len() <= PIECE * 2) {
                Some(piece) => {
                    let more = breaks(text);
                    piece.text += text;
                    piece.breaks += more;
                    self.breaks += more;
                    self.len += text.len();
                }
                None => self.append(text),
            }
            return;
        }
        let head = &self.pieces[first].text[..range.start - start];
        let tail = &self.pieces[last].text[range.end - last_start..];
        let mut all = String::with_capacity(head.len() + text.len() + tail.len());
        all += head;
        all += text;
        all += tail;
        let new = if all.is_empty() {
            Vec::new()
        } else if all.len() <= PIECE * 2 {
            vec![Piece::new(all)]
        } else {
            cut(&all).collect()
        };
        self.breaks -= self.pieces[first..=last].iter().map(|piece| piece.breaks).sum::<usize>();
        self.breaks += new.iter().map(|piece| piece.breaks).sum::<usize>();
        self.len = self.len - range.len() + text.len();
        self.pieces.splice(first..=last, new);
    }
}
