// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Feld mit einer Zeile Text
use crate::Ui;
use alloc::string::String;
use core::ops::Range;
use grafik::{is_dark, mix, theme::*, tone, Font, Rect};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    pub text: String,
    pub caret: usize,
    pub anchor: usize,
}
/// Wie ein Feld aussieht
#[derive(Clone, Copy)]
pub struct Style {
    pub font: &'static Font,
    pub right: bool,
    pub focused: bool,
    /// Was darin steht, ergibt keinen Sinn.
    pub wrong: bool,
}
const SIZE: i32 = 14;
const SIDE: i32 = 11;
/// So viele Zeichen kommen beim Einfügen höchstens dazu. Ein Suchpfad wird leicht ein paar tausend lang.
const MOST: usize = 8192;

impl Entry {
    pub fn new(text: &str) -> Self {
        Entry { text: text.into(), caret: text.len(), anchor: text.len() }
    }
    pub fn selected(&self) -> Range<usize> {
        self.caret.min(self.anchor)..self.caret.max(self.anchor)
    }
    pub fn all(&mut self) {
        (self.anchor, self.caret) = (0, self.text.len());
    }
    pub fn insert(&mut self, text: &str) {
        let range = self.selected();
        let clean: String = text.chars().filter(|c| !c.is_control()).take(MOST).collect();
        self.text.replace_range(range.clone(), &clean);
        self.go(range.start + clean.len(), false);
    }
    pub fn go(&mut self, to: usize, extend: bool) {
        self.caret = to.min(self.text.len());
        if !extend {
            self.anchor = self.caret;
        }
    }
    fn step(&self, forward: bool) -> usize {
        if forward { self.caret + self.text[self.caret..].chars().next().map_or(0, char::len_utf8) } else { self.caret - self.text[..self.caret].chars().next_back().map_or(0, char::len_utf8) }
    }
    /// Pfeile, Pos1, Ende, Rück, Entf und Strg+A. `false`, wenn die Taste hier nichts bedeutet
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        match code {
            0x25 | 0x27 => {
                let (forward, range) = (code == 0x27, self.selected());
                let to = if ctrl { if forward { self.text.len() } else { 0 } } else if !shift && !range.is_empty() { if forward { range.end } else { range.start } } else { self.step(forward) };
                self.go(to, shift);
            }
            0x24 => self.go(0, shift),
            0x23 => self.go(self.text.len(), shift),
            8 | 0x2e => {
                if self.selected().is_empty() {
                    self.anchor = if ctrl { if code == 8 { 0 } else { self.text.len() } } else { self.step(code == 0x2e) };
                }
                self.insert("");
            }
            0x41 if ctrl => self.all(),
            _ => return false,
        }
        true
    }
    /// Wo der Text anfängt. Ist er zu lang, bleibt die Schreibstelle zu sehen.
    fn left(&self, area: &Rect, style: &Style) -> i32 {
        let (room, wide) = (area.width() - 2 * SIDE, style.font.width(&self.text, SIZE));
        if wide <= room {
            return if style.right { area.right - SIDE - wide } else { area.left + SIDE };
        }
        let caret = style.font.width(&self.text[..self.caret], SIZE);
        area.left + SIDE - (caret - room).max(0)
    }
    /// Welche Stelle im Text unter `x` liegt
    pub fn at(&self, area: &Rect, style: &Style, x: i32) -> usize {
        let mut left = self.left(area, style);
        for (at, c) in self.text.char_indices() {
            let wide = style.font.advance(c, SIZE);
            if x < left + wide / 2 {
                return at;
            }
            left += wide;
        }
        self.text.len()
    }
    pub fn draw<A: Copy + PartialEq>(&self, ui: &mut Ui<A>, area: Rect, act: A, style: &Style, hint: &str) {
        let border = if style.wrong { tone(DANGER) } else if style.focused { ui.link } else { tone(CONTROL) };
        let thick = if style.focused || style.wrong { 2 } else { 1 };
        ui.canvas.rounded(&area, 9, border);
        ui.canvas.rounded(&area.grown(-thick), 9 - thick, tone(SURFACE));
        ui.hit(area, act);
        let left = self.left(&area, style);
        let (top, high) = (area.top + (area.height() - 22) / 2, 22);
        let inside = Rect::new(area.left + SIDE - 3, area.top, area.right - SIDE + 3, area.bottom);
        let (hot, down, depths) = (ui.hot, ui.down, core::mem::take(&mut ui.depths));
        let (fill, link, sheet, lit) = (ui.fill, ui.link, ui.sheet, ui.lit);
        let mut canvas = ui.canvas.clipped(&inside);
        let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: alloc::vec![], hot, down, depths, lit, fill, link, sheet };
        let to = |at: usize| left + style.font.width(&self.text[..at], SIZE);
        let marked = self.selected();
        if style.focused && !marked.is_empty() {
            part.canvas.fill(&Rect::new(to(marked.start), top, to(marked.end), top + high), mix(tone(SURFACE), fill, if is_dark() { 130 } else { 70 }));
        }
        if self.text.is_empty() {
            part.line(style.font, SIZE, left, &area, hint, tone(FAINT));
        }
        part.line(style.font, SIZE, left, &area, &self.text, tone(INK));
        if style.focused && lit && marked.is_empty() {
            part.canvas.fill(&Rect::sized(to(self.caret) - 1, top + 2, 2, high - 4), tone(INK));
        }
        let depths = part.depths;
        ui.depths = depths;
    }
}
