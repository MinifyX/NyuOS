// SPDX-License-Identifier: GPL-2.0-or-later
//! Einheiten, in denen Programme Bereiche bewegen (`ITextRange`): Zeichen, Wort, Satz, Absatz, Zeile, gleiches Aussehen, Tabellen.
//!
//! Der letzte Absatz hat ein Ende, das nicht im Text steht. Für Einheiten zählt es mit, die Stelle `end` liegt dahinter.
use crate::{control::Control, picture::PICTURE, text::*};
use alloc::vec::Vec;
use core::ops::Range;

pub const CHAR: i32 = 1;
pub const WORD: i32 = 2;
const SENTENCE: i32 = 3;
pub const PARA: i32 = 4;
pub const LINE: i32 = 5;
pub const STORY: i32 = 6;
pub const SCREEN: i32 = 7;
const ROW: i32 = 10;
pub const WINDOW: i32 = 11;
const CELLS: i32 = 12;
const LOOK: i32 = 13;
const SHAPE: i32 = 14;
const TABLE: i32 = 15;
pub const OBJECT: i32 = 16;

#[derive(PartialEq)]
pub enum Known {
    /// Teilt den ganzen Text lückenlos.
    Whole,
    /// Gibt es nur an manchen Stellen: Teile von Tabellen und Objekte.
    Some,
    /// Nur, was gerade zu sehen ist
    Window,
    /// Kennt das Feld nicht (E_NOTIMPL).
    Refused,
    /// Gibt es nicht (E_INVALIDARG).
    Wrong,
}
pub fn known(unit: i32) -> Known {
    match unit {
        CHAR..=STORY | LOOK | SHAPE => Known::Whole,
        ROW | CELLS | TABLE | OBJECT => Known::Some,
        WINDOW => Known::Window,
        SCREEN..=9 => Known::Refused,
        _ => Known::Wrong,
    }
}

impl Control {
    /// Hinter dem Ende des letzten Absatzes
    pub fn end(&self) -> usize {
        self.document.len() + 1
    }
    pub fn unit_at(&self, at: usize) -> u16 {
        self.document.text().get(at).copied().unwrap_or(END)
    }
    /// Beginnt hier ein Satz? Ein Satz endet mit . ! oder ? und nimmt Lücken und Absatzenden dahinter mit.
    fn starts_sentence(&self, at: usize) -> bool {
        let gap = |at: usize| matches!(self.unit_at(at), 9..=13 | 32 | 0xa0);
        if at == 0 || at >= self.end() {
            return true;
        }
        if gap(at) || !gap(at - 1) {
            return false;
        }
        (0..at).rev().find(|&i| !gap(i)).is_some_and(|i| matches!(self.unit_at(i), 0x21 | 0x2e | 0x3f))
    }
    /// Beginnt hier eine Einheit? Nur für die, die sich so leicht beantworten lassen.
    fn starts(&self, unit: i32, at: usize) -> bool {
        let (document, last) = (&self.document, self.document.len());
        match unit {
            _ if at == 0 || at > last => true,
            CHAR => self.unit_at(at) & 0xfc00 != 0xdc00 || self.unit_at(at - 1) & 0xfc00 != 0xd800,
            SENTENCE => self.starts_sentence(at),
            PARA => ends(document.text()[at - 1]),
            LOOK => at < last && document.marks()[at] != document.marks()[at - 1],
            SHAPE => ends(document.text()[at - 1]) && document.paras()[document.para_at(at)] != document.paras()[document.para_at(at - 1)],
            _ => false,
        }
    }
    /// Einheit um eine Stelle
    fn piece_around(&self, unit: i32, at: usize) -> Range<usize> {
        let (last, end) = (self.document.len(), self.end());
        let at = at.min(last);
        match unit {
            PARA => {
                let range = self.document.para_range(self.document.para_at(at));
                range.start..range.end + 1
            }
            LINE => {
                let range = self.line_range(self.line_at(at));
                let next = range.end == last || ends(self.document.text()[range.end]);
                range.start..range.end + usize::from(next)
            }
            WORD if at == last => last..end,
            WORD => {
                let mut start = self.document.word(at, false);
                loop {
                    let next = self.document.word(start, true);
                    if next > at || next <= start {
                        return start..next.max(at + 1);
                    }
                    start = next;
                }
            }
            STORY => 0..end,
            _ => {
                let start = (0..=at).rev().find(|&at| self.starts(unit, at)).unwrap_or(0);
                start..(at + 1..end).find(|&at| self.starts(unit, at)).unwrap_or(end)
            }
        }
    }
    /// Zeile, Zelle, Tabelle oder Objekt an einer Stelle
    fn part_around(&self, unit: i32, at: usize) -> Option<Range<usize>> {
        let document = &self.document;
        if unit == OBJECT {
            return (document.text().get(at) == Some(&PICTURE)).then_some(at..at + 1);
        }
        let para = document.para_at(at.min(document.len()));
        let level = document.paras()[para].depth;
        if level == 0 {
            return None;
        }
        if unit == CELLS {
            return document.cells(para)?.0.into_iter().map(|cell| cell.start..cell.end + 1).find(|cell| cell.contains(&at));
        }
        let paras = document.paras();
        let level = if unit == TABLE { 1 } else { level };
        let (mut first, mut last) = (row_start(paras, para, level), row_end(paras, para, level)?);
        if unit == TABLE {
            while first > 0 && paras[first - 1].depth > 0 {
                first -= 1;
            }
            while paras[last + 1].depth > 0 {
                last += 1;
            }
        }
        Some(document.para_range(first).start..document.para_range(last).end + 1)
    }
    /// Alle Zellen einer Tabelle um eine Stelle, auf der Stufe der Stelle
    fn cells_around(&self, at: usize) -> Vec<Range<usize>> {
        let document = &self.document;
        let Some(table) = self.part_around(TABLE, at) else { return Vec::new() };
        let level = document.paras()[document.para_at(at.min(document.len()))].depth;
        let (first, last) = (document.para_at(table.start), document.para_at(table.end - 1));
        (first..=last).filter(|&para| document.paras()[para].depth == level && document.paras()[para].table.is_some())
            .filter_map(|para| document.cells(para)).flat_map(|(cells, _)| cells).map(|cell| cell.start..cell.end + 1).collect()
    }
    /// Erste Stelle in jeder Zeile einer Tabelle
    fn rows_around(&self, at: usize) -> Vec<usize> {
        let mut rows = Vec::new();
        for cell in self.cells_around(at) {
            let place = self.part_around(ROW, cell.start).map_or(0, |row| row.start);
            if rows.last().is_none_or(|&(row, _)| row != place) {
                rows.push((place, cell.start));
            }
        }
        rows.into_iter().map(|(_, cell)| cell).collect()
    }
    /// Sichtbarer Teil
    fn window(&self) -> Range<usize> {
        let area = self.area();
        let last = self.piece_around(LINE, self.index_at(area.right, area.bottom - 1));
        self.piece_around(LINE, self.index_at(area.left, area.top)).start..last.end
    }
    /// Einheit, in der eine Stelle liegt. `None`: Hier gibt es keine.
    pub fn around(&self, unit: i32, at: usize) -> Option<Range<usize>> {
        match known(unit) {
            Known::Whole => Some(self.piece_around(unit, at)),
            Known::Window => Some(self.window()),
            _ => self.part_around(unit, at),
        }
    }
    /// Wohin eine Einheit weiter führt. `None`: nirgendwohin.
    pub fn beside(&self, unit: i32, at: usize, forward: bool) -> Option<usize> {
        let end = self.end();
        if known(unit) == Known::Whole {
            if forward {
                return (at < end).then(|| self.piece_around(unit, at).end);
            }
            if unit == WORD && at > 0 && at < end {
                return Some(self.document.word(at, false));
            }
            return (at > 0).then(|| if at == end { self.piece_around(unit, end - 1).start } else { self.piece_around(unit, at - 1).start });
        }
        match unit {
            CELLS => {
                let cells = self.cells_around(at);
                if forward { cells.iter().map(|cell| cell.end).find(|&to| to > at) } else { cells.iter().rev().map(|cell| cell.start).find(|&to| to < at) }
            }
            ROW => {
                let rows = self.rows_around(at);
                if forward { rows.into_iter().find(|&row| row > at) } else { rows.into_iter().rev().find(|&row| row < at) }
            }
            TABLE => {
                let paras = self.document.paras();
                let mut starts = (0..paras.len()).filter(|&i| paras[i].depth > 0 && (i == 0 || paras[i - 1].depth == 0)).map(|i| self.document.para_range(i).start);
                let own = self.part_around(TABLE, at).map_or(at, |table| table.start);
                if forward { starts.find(|&start| start > at) } else { starts.filter(|&start| start < own).last() }
            }
            OBJECT => {
                let text = self.document.text();
                if forward { (at + 1..text.len()).find(|&i| text[i] == PICTURE) } else { (0..at.min(text.len())).rev().find(|&i| text[i] == PICTURE) }
            }
            _ => None,
        }
    }
    /// Ende der Einheit, außer die Stelle ist schon eines. Am Anfang des Texts endet nichts.
    pub fn until(&self, unit: i32, at: usize) -> Option<usize> {
        if at == 0 || known(unit) != Known::Whole {
            let around = self.around(unit, at);
            if known(unit) == Known::Some && at > 0 && self.part_around(unit, at - 1).is_some_and(|before| before.end == at) {
                return Some(at);
            }
            return around.map(|part| part.end).or_else(|| self.beside(unit, at, true).filter(|_| unit == CELLS));
        }
        if at >= self.end() || self.piece_around(unit, at).start == at { Some(at) } else { Some(self.piece_around(unit, at).end) }
    }
    /// Nummer der Einheit, ab 1
    pub fn number_of(&self, unit: i32, at: usize) -> Option<usize> {
        let at = at.min(self.document.len());
        match unit {
            CHAR => Some(at + 1),
            LINE => Some(self.line_number(self.line_at(at)) + 1),
            PARA => Some(self.document.para_at(at) + 1),
            CELLS => Some(self.cells_around(at).iter().filter(|cell| cell.start <= at).count().max(1)),
            OBJECT => self.part_around(OBJECT, at).map(|_| self.document.text()[..=at].iter().filter(|&&unit| unit == PICTURE).count()),
            ROW | TABLE => Some(1),
            _ => {
                if unit == WORD {
                    // Gezählt wird rückwärts, dabei gelten leere Absätze nicht einzeln.
                    let (mut count, mut place) = (usize::from(self.piece_around(WORD, at).start == at), at);
                    while let Some(before) = self.beside(WORD, place, false).filter(|&before| before < place) {
                        (count, place) = (count + 1, before);
                    }
                    return Some(count);
                }
                let (mut count, mut place) = (0, 0);
                while place <= at {
                    count += 1;
                    place = self.piece_around(unit, place).end;
                }
                Some(count)
            }
        }
    }
    /// Die Einheit mit einer Nummer, negativ von hinten gezählt
    pub fn nth(&self, unit: i32, number: i32) -> Option<Range<usize>> {
        if known(unit) == Known::Some {
            let mut starts = (0..self.document.len()).filter(|&at| self.part_around(unit, at).is_some_and(|part| part.start == at));
            let found = usize::try_from(number).ok()?.checked_sub(1).and_then(|number| starts.nth(number)).and_then(|at| self.part_around(unit, at));
            // Ohne Tabelle und Objekt nimmt Windows bei 1 den Anfang des Texts.
            return found.or((number == 1).then_some(0..0));
        }
        if unit == CHAR {
            let end = self.end();
            let at = if number > 0 { number as usize - 1 } else { end.checked_sub(number.unsigned_abs() as usize)? };
            return (at < end).then(|| self.piece_around(CHAR, at));
        }
        if number < 0 {
            let mut piece = self.piece_around(unit, self.document.len());
            for _ in 1..number.unsigned_abs() {
                piece = self.piece_around(unit, piece.start.checked_sub(1)?);
            }
            return Some(piece);
        }
        let mut piece = self.piece_around(unit, 0);
        for _ in 1..number {
            piece = Some(piece.end).filter(|&end| end < self.end()).map(|end| self.piece_around(unit, end))?;
        }
        Some(piece)
    }
}
