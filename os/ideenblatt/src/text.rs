// SPDX-License-Identifier: GPL-2.0-or-later
//! Text in mehreren Zeilen: umbrechen, zeichnen und darin schreiben
use alloc::{vec, vec::Vec};
use blatt::{Entry, Ui};
use core::ops::Range;
use grafik::{is_dark, mix, theme::*, tone, Color, Font, Rect, BOLD, NORMAL};

pub struct Row {
    pub range: Range<usize>,
    pub top: i32,
    pub font: &'static Font,
}
/// Wie Text aussieht
#[derive(Clone, Copy)]
pub struct Look {
    pub size: i32,
    pub high: i32,
    pub bold: bool,
    /// Gibt es mehrere Zeilen, ist die erste die Überschrift.
    pub headed: bool,
}
pub const NOTE: Look = Look { size: 15, high: 21, bold: false, headed: true };
pub const TASK: Look = Look { size: 15, high: 20, bold: false, headed: false };
pub const TITLE: Look = Look { size: 15, high: 22, bold: true, headed: false };
pub const HEAD: Look = Look { size: 16, high: 24, bold: true, headed: false };
pub const SMALL: Look = Look { size: 13, high: 18, bold: false, headed: false };
/// Zwischen Überschrift und Text
const GAP: i32 = 4;

pub fn rows(text: &str, look: Look, wide: i32) -> Vec<Row> {
    let mut out = vec![];
    let (mut start, mut top) = (0, 0);
    let headed = look.headed && text.find('\n').is_some_and(|at| !text[..at].trim().is_empty());
    for (count, line) in text.split('\n').enumerate() {
        let font: &'static Font = if look.bold || headed && count == 0 { &BOLD } else { &NORMAL };
        if headed && count == 1 {
            top += GAP;
        }
        let mut push = |range: Range<usize>| {
            out.push(Row { range, top, font });
            top += look.high;
        };
        let (mut from, mut last, mut x) = (0, None, 0);
        for (at, c) in line.char_indices() {
            let step = font.advance(c, look.size);
            if x + step > wide && at > from && c != ' ' {
                // Am letzten Leerzeichen, ein zu langes Wort mittendrin
                let cut = last.filter(|&cut| cut > from).unwrap_or(at);
                push(start + from..start + cut);
                x = font.width(&line[cut..at], look.size);
                from = cut;
            }
            x += step;
            if c == ' ' {
                last = Some(at + 1);
            }
        }
        push(start + from..start + line.len());
        start += line.len() + 1;
    }
    out
}
pub fn high(text: &str, look: Look, wide: i32) -> i32 {
    rows(text, look, wide).last().map_or(look.high, |row| row.top + look.high)
}
pub fn draw<A: Copy + PartialEq>(ui: &mut Ui<A>, text: &str, look: Look, (x, y): (i32, i32), wide: i32, color: Color) {
    for row in rows(text, look, wide) {
        ui.line(row.font, look.size, x, &Rect::sized(x, y + row.top, wide, look.high), &text[row.range], color);
    }
}
/// Ein Text, in dem gerade geschrieben wird
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pen {
    pub entry: Entry,
    /// Beim Gehen nach oben und unten bleibt die Schreibstelle in dieser Spalte.
    column: Option<i32>,
}
impl Pen {
    pub fn new(text: &str) -> Self {
        Pen { entry: Entry::new(text), column: None }
    }
    pub fn text(&self) -> &str {
        &self.entry.text
    }
    pub fn put(&mut self, text: &str, lines: bool) {
        let clean = text.replace("\r\n", "\n").replace('\t', "    ");
        let clean: alloc::string::String = clean.chars().map(|c| if c == '\n' && !lines { ' ' } else { c }).filter(|&c| c == '\n' || !c.is_control()).take(20_000).collect();
        let range = self.entry.selected();
        self.entry.text.replace_range(range.clone(), &clean);
        self.entry.go(range.start + clean.len(), false);
        self.column = None;
    }
    pub fn picked(&self) -> &str {
        &self.entry.text[self.entry.selected()]
    }
    /// Die Zeile mit der Schreibstelle. An einem Umbruch zählt die untere.
    fn row(&self, rows: &[Row]) -> usize {
        rows.iter().rposition(|row| row.range.start <= self.entry.caret).unwrap_or(0)
    }
    /// Welche Stelle im Text unter diesem Punkt liegt, gerechnet ab der Ecke des Texts
    pub fn at(&self, look: Look, wide: i32, (x, y): (i32, i32)) -> usize {
        let rows = rows(self.text(), look, wide);
        let at = rows.iter().rposition(|row| row.top <= y).unwrap_or(0);
        self.within(&rows, at, look, x)
    }
    fn within(&self, rows: &[Row], at: usize, look: Look, x: i32) -> usize {
        let row = &rows[at];
        let mut left = 0;
        for (place, c) in self.text()[row.range.clone()].char_indices() {
            let wide = row.font.advance(c, look.size);
            if x < left + wide / 2 {
                return row.range.start + place;
            }
            left += wide;
        }
        // Hinter dem letzten Zeichen einer umbrochenen Zeile stünde sie schon in der nächsten.
        if rows.get(at + 1).is_some_and(|next| next.range.start == row.range.end) && row.range.end > row.range.start {
            return row.range.end - self.text()[row.range.clone()].chars().next_back().map_or(0, char::len_utf8);
        }
        row.range.end
    }
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool, look: Look, wide: i32) -> bool {
        let column = self.column.take();
        if matches!(code, 0x23 | 0x24 | 0x26 | 0x28) && !ctrl {
            let rows = rows(self.text(), look, wide);
            let now = self.row(&rows);
            let to = match code {
                0x24 => rows[now].range.start,
                0x23 => self.within(&rows, now, look, i32::MAX / 2),
                _ => {
                    let x = column.unwrap_or_else(|| rows[now].font.width(&self.text()[rows[now].range.start..self.entry.caret], look.size));
                    self.column = Some(x);
                    match (code, now) {
                        (0x26, 0) => 0,
                        (0x26, _) => self.within(&rows, now - 1, look, x),
                        _ if now + 1 == rows.len() => self.text().len(),
                        _ => self.within(&rows, now + 1, look, x),
                    }
                }
            };
            self.entry.go(to, shift);
            return true;
        }
        self.entry.key(code, ctrl, shift)
    }
    pub fn draw<A: Copy + PartialEq>(&self, ui: &mut Ui<A>, look: Look, (x, y): (i32, i32), wide: i32, color: Color, hint: &str) {
        let (rows, marked, text) = (rows(self.text(), look, wide), self.entry.selected(), self.text());
        for (at, row) in rows.iter().enumerate() {
            let line = Rect::sized(x, y + row.top, wide, look.high);
            let to = |at: usize| x + row.font.width(&text[row.range.start..at.clamp(row.range.start, row.range.end)], look.size);
            if marked.start < marked.end && marked.start <= row.range.end && marked.end > row.range.start {
                // Ein mit markierter Zeilenwechsel ist als kleiner Rest zu sehen.
                let more = if marked.end > row.range.end && rows.get(at + 1).is_some_and(|next| next.range.start > row.range.end) { 5 } else { 0 };
                ui.plate(&Rect { left: to(marked.start), right: to(marked.end) + more, ..line }, 3, (ui.fill, if is_dark() { 150 } else { 80 }), (0, 0), None);
            }
            ui.line(row.font, look.size, x, &line, &text[row.range.clone()], color);
        }
        if text.is_empty() {
            ui.line(&NORMAL, look.size, x, &Rect::sized(x, y, wide, look.high), hint, mix(color, tone(SURFACE), 140));
        }
        if ui.lit && marked.is_empty() {
            let row = &rows[self.row(&rows)];
            let left = x + row.font.width(&text[row.range.start..self.entry.caret], look.size);
            ui.canvas.fill(&Rect::sized(left, y + row.top + (look.high - look.size - 4) / 2, 2, look.size + 4), color);
        }
    }
}
