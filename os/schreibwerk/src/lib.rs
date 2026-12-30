// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Text, den man bearbeitet: Schreibstelle, Markierung, Rückgängig, Zeichensatz und Zeilenenden. Ohne Fenster und ohne Dateien.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
pub mod colors;
pub mod encode;
pub mod markdown;
pub mod moves;
pub mod rope;
#[cfg(test)]
mod test;

use alloc::{string::String, vec::Vec};
use core::ops::Range;
use encode::{Encoding, Ending, Unknown, UTF8};
use rope::Rope;

/// Von `anchor` bis `caret` ist markiert, die Schreibstelle blinkt bei `caret`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Selection {
    pub anchor: usize,
    pub caret: usize,
}
impl Selection {
    pub fn at(caret: usize) -> Selection {
        Selection { anchor: caret, caret }
    }
    pub fn range(self) -> Range<usize> {
        self.anchor.min(self.caret)..self.anchor.max(self.caret)
    }
    pub fn is_empty(self) -> bool {
        self.anchor == self.caret
    }
}

#[derive(Clone, Debug)]
struct Edit {
    at: usize,
    old: String,
    new: String,
}
/// Was ein Rückgängig auf einmal zurücknimmt
#[derive(Clone, Debug)]
struct Turn {
    edits: Vec<Edit>,
    before: Selection,
    after: Selection,
    kind: Kind,
    /// Zeilenenden vorher und nachher
    endings: [Ending; 2],
}
/// Buchstaben hintereinander gehören zusammen, alles andere steht für sich.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Typed,
    Erased,
    Other,
}

#[derive(Clone, Debug)]
pub struct Document {
    rope: Rope,
    pub selection: Selection,
    pub encoding: Encoding,
    ending: Ending,
    undo: Vec<Turn>,
    redo: Vec<Turn>,
    /// Bei welcher Länge von `undo` zuletzt gespeichert wurde. `None`, wenn es dorthin kein Zurück mehr gibt
    saved: Option<usize>,
    /// Der nächste Buchstabe fängt ein neues Rückgängig an, etwa nach einem Klick.
    fresh: bool,
    pub damaged: bool,
}
impl Default for Document {
    fn default() -> Self {
        Document::new("", UTF8)
    }
}
impl Document {
    pub fn new(text: &str, encoding: Encoding) -> Document {
        let ending = Ending::of(text);
        // Nur bei alten Macs wird umgeschrieben. Dort gibt es kein `\n`, darum geht dabei nichts verloren.
        let rope = if ending == Ending::Cr { Rope::new(&text.replace('\r', "\n")) } else { Rope::new(text) };
        Document { rope, selection: Selection::default(), encoding, ending, undo: Vec::new(), redo: Vec::new(), saved: Some(0), fresh: true, damaged: false }
    }
    pub fn open(bytes: &[u8]) -> Document {
        Document::open_as(bytes, encode::detect(bytes))
    }
    pub fn open_as(bytes: &[u8], encoding: Encoding) -> Document {
        let read = encode::read(bytes, encoding);
        let mut document = Document::new(&read.text, read.encoding);
        document.damaged = read.damaged;
        document
    }
    pub fn rope(&self) -> &Rope {
        &self.rope
    }
    pub fn ending(&self) -> Ending {
        self.ending
    }

    /// Alles, wie es in die Datei kommt
    pub fn bytes(&self) -> Result<Vec<u8>, Unknown> {
        let parts = self.rope.parts(0..self.rope.len());
        if self.ending == Ending::Cr {
            let text: String = parts.flat_map(str::chars).map(|c| if c == '\n' { '\r' } else { c }).collect();
            return encode::write(core::iter::once(text.as_str()), self.encoding);
        }
        encode::write(parts, self.encoding)
    }
    pub fn is_changed(&self) -> bool {
        self.saved != Some(self.undo.len())
    }
    pub fn set_saved(&mut self) {
        self.saved = Some(self.undo.len());
        self.fresh = true;
    }
    /// Ein Zeichensatz oder Zeilenende wurde umgestellt, oder der Text kommt aus einer Sicherung.
    pub fn set_changed(&mut self) {
        self.saved = None;
    }

    pub fn selected(&self) -> String {
        self.rope.slice(self.selection.range())
    }
    /// Setzt die Schreibstelle. `extend` lässt den Anfang der Markierung stehen, wie mit Umschalt.
    pub fn go(&mut self, caret: usize, extend: bool) {
        let caret = caret.min(self.rope.len());
        self.selection = Selection { anchor: if extend { self.selection.anchor } else { caret }, caret };
        self.fresh = true;
    }
    pub fn select(&mut self, range: Range<usize>) {
        self.selection = Selection { anchor: range.start.min(self.rope.len()), caret: range.end.min(self.rope.len()) };
        self.fresh = true;
    }

    fn turn(&mut self, edits: Vec<Edit>, after: Selection, kind: Kind) {
        if self.saved.is_some_and(|saved| saved > self.undo.len()) {
            // Der gespeicherte Stand lag im Wiederholen, und das ist jetzt weg.
            self.saved = None;
        }
        self.redo.clear();
        let before = self.selection;
        for edit in &edits {
            self.rope.replace(edit.at..edit.at + edit.old.len(), &edit.new);
        }
        self.selection = after;
        // Nach dem Speichern fängt immer ein neues an, sonst käme man nicht mehr genau zum gespeicherten Stand.
        let joined = !self.fresh && self.saved != Some(self.undo.len());
        match self.undo.last_mut().filter(|turn| joined && kind != Kind::Other && turn.kind == kind && turn.after == before) {
            Some(turn) => {
                turn.edits.extend(edits);
                turn.after = after;
            }
            None => self.undo.push(Turn { edits, before, after, kind, endings: [self.ending; 2] }),
        }
        self.fresh = false;
    }

    /// Zeilenenden so, wie die Datei sie hat
    fn fitting(&self, text: &str) -> String {
        let plain = text.replace("\r\n", "\n").replace('\r', "\n");
        if self.ending == Ending::CrLf {
            plain.replace('\n', "\r\n")
        } else {
            plain
        }
    }

    /// Getippt oder eingefügt: ersetzt die Markierung.
    pub fn insert(&mut self, text: &str) {
        let new = self.fitting(text);
        let range = self.selection.range();
        if new.is_empty() && range.is_empty() {
            return;
        }
        let after = Selection::at(range.start + new.len());
        let mut chars = text.chars();
        let one = chars.next().filter(|_| chars.next().is_none());
        // Ein Leerzeichen beginnt ein neues Wort und damit ein neues Rückgängig.
        self.fresh |= one == Some(' ') && self.rope.chars_before(range.start).next() != Some(' ');
        let kind = if one.is_some_and(|c| c != '\n' && c != '\r') && range.is_empty() { Kind::Typed } else { Kind::Other };
        self.turn([Edit { at: range.start, old: self.rope.slice(range), new }].into(), after, kind);
    }
    /// Eingabetaste: Die neue Zeile rückt so weit ein wie die alte.
    pub fn insert_break(&mut self) {
        let start = self.selection.range().start;
        let line = self.rope.line_start(self.rope.line_at(start));
        let indent: String = self.rope.chars(line).take_while(|c| matches!(c, ' ' | '\t')).collect();
        let indent = &indent[..indent.len().min(start - line)];
        self.insert(&alloc::format!("\n{indent}"));
    }
    /// Löscht die Markierung, oder wenn nichts markiert ist, bis `to`: ein Zeichen, ein Wort oder den Rest der Zeile.
    pub fn erase(&mut self, to: usize) {
        let marked = !self.selection.is_empty();
        let range = if marked { self.selection.range() } else { Selection { anchor: self.selection.caret, caret: to.min(self.rope.len()) }.range() };
        if !range.is_empty() {
            let after = Selection::at(range.start);
            self.turn([Edit { at: range.start, old: self.rope.slice(range), new: String::new() }].into(), after, if marked { Kind::Other } else { Kind::Erased });
        }
    }
    /// Viele Stellen auf einmal, wie „Alle ersetzen“. Sie müssen der Reihe nach kommen und dürfen sich nicht überdecken.
    pub fn change(&mut self, changes: Vec<(Range<usize>, String)>) {
        let mut edits = Vec::new();
        let (mut grown, mut shrunk, mut end, mut after) = (0, 0, 0, self.selection);
        for (range, new) in changes {
            if range.start < end || range.end > self.rope.len() {
                continue;
            }
            end = range.end;
            let new = self.fitting(&new);
            let at = range.start + grown - shrunk;
            // Die Schreibstelle bleibt am selben Text.
            for (place, old) in [(&mut after.anchor, self.selection.anchor), (&mut after.caret, self.selection.caret)] {
                if old >= range.end {
                    *place = old + grown + new.len() - shrunk - range.len();
                } else if old > range.start {
                    *place = at + new.len();
                }
            }
            grown += new.len();
            shrunk += range.len();
            edits.push(Edit { at, old: self.rope.slice(range), new });
        }
        if edits.iter().any(|edit| edit.old != edit.new) {
            self.turn(edits, after, Kind::Other);
        }
    }

    /// Alle Zeilen, die die Markierung berührt. Hört sie am Anfang einer Zeile auf, zählt die nicht mehr mit.
    pub fn touched(&self) -> Range<usize> {
        let range = self.selection.range();
        let (first, last) = (self.rope.line_at(range.start), self.rope.line_at(range.end));
        let open = last > first && self.rope.line_start(last) == range.end;
        first..last + usize::from(!open)
    }
    /// Tab bei mehreren markierten Zeilen, mit `back` Umschalt und Tab. `false`, wenn es nur ein getippter Tab ist
    pub fn indent(&mut self, back: bool) -> bool {
        let lines = self.touched();
        if !back && lines.len() < 2 {
            return false;
        }
        let mut changes = Vec::new();
        for line in lines {
            let range = self.rope.line(line);
            if back {
                let tab = self.rope.chars(range.start).next() == Some('\t');
                let len = if tab { 1 } else { self.rope.chars(range.start).take(4).take_while(|c| *c == ' ').count() };
                if len > 0 {
                    changes.push((range.start..range.start + len, String::new()));
                }
            } else if !range.is_empty() {
                changes.push((range.start..range.start, "\t".into()));
            }
        }
        self.change(changes);
        true
    }

    pub fn undo(&mut self) -> bool {
        let Some(turn) = self.undo.pop() else {
            return false;
        };
        for edit in turn.edits.iter().rev() {
            self.rope.replace(edit.at..edit.at + edit.new.len(), &edit.old);
        }
        self.selection = turn.before;
        self.ending = turn.endings[0];
        self.redo.push(turn);
        self.fresh = true;
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(turn) = self.redo.pop() else {
            return false;
        };
        for edit in &turn.edits {
            self.rope.replace(edit.at..edit.at + edit.old.len(), &edit.new);
        }
        self.selection = turn.after;
        self.ending = turn.endings[1];
        self.undo.push(turn);
        self.fresh = true;
        true
    }
    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Stellt alle Zeilenenden um, Rückgängig nimmt es wieder zurück.
    pub fn set_ending(&mut self, ending: Ending) {
        if ending == self.ending {
            return;
        }
        let text = self.rope.slice(0..self.rope.len());
        let old = core::mem::replace(&mut self.ending, ending);
        let new = self.fitting(&text);
        let place = |at: usize| self.fitting(&text[..at]).len();
        let after = Selection { anchor: place(self.selection.anchor), caret: place(self.selection.caret) };
        self.turn([Edit { at: 0, old: text, new }].into(), after, Kind::Other);
        if let Some(turn) = self.undo.last_mut() {
            turn.endings[0] = old;
        }
    }
    pub fn set_encoding(&mut self, encoding: Encoding) {
        if encoding != self.encoding {
            self.encoding = encoding;
            self.set_changed();
        }
    }
}
