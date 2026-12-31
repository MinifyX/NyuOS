// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Menü, das unter einem Knopf aufklappt
use crate::Ui;
use alloc::{string::String, vec::Vec};
use grafik::{is_dark, sign::{self, Stroke}, theme::*, tone, Rect, BOLD, NORMAL};

pub struct Item<A> {
    /// Leer ist es ein Strich, ohne `act` eine Überschrift.
    pub text: String,
    pub hint: String,
    pub check: bool,
    pub sign: Option<&'static [Stroke]>,
    pub act: Option<A>,
}
impl<A> Item<A> {
    pub fn new(text: &str, hint: &str, act: A) -> Self {
        Item { text: text.into(), hint: hint.into(), check: false, sign: None, act: Some(act) }
    }
    pub fn line() -> Self {
        Item { text: String::new(), hint: String::new(), check: false, sign: None, act: None }
    }
    pub fn checked(self, check: bool) -> Self {
        Item { check, ..self }
    }
    pub fn signed(self, sign: &'static [Stroke]) -> Self {
        Item { sign: Some(sign), ..self }
    }
}
pub struct Menu<A> {
    /// Darunter klappt es auf.
    pub from: Rect,
    pub items: Vec<Item<A>>,
    pub hot: Option<usize>,
}
/// Was eine Taste im offenen Menü bewirkt
pub enum Pressed<A> {
    Nothing,
    Closed,
    Chosen(A),
}
impl<A: Copy + PartialEq> Menu<A> {
    pub fn new(from: Rect, items: Vec<Item<A>>) -> Self {
        Menu { from, items, hot: None }
    }
    pub fn has(&self, act: A) -> bool {
        self.items.iter().any(|item| item.act == Some(act))
    }
    pub fn point_at(&mut self, act: Option<A>) {
        self.hot = act.and_then(|act| self.items.iter().position(|item| item.act == Some(act)));
    }
    /// Pfeile, Eingabe und Esc
    pub fn key(&mut self, code: u32) -> Pressed<A> {
        let usable: Vec<usize> = (0..self.items.len()).filter(|&at| self.items[at].act.is_some()).collect();
        let now = self.hot.and_then(|hot| usable.iter().position(|&at| at == hot));
        match code {
            0x1b => return Pressed::Closed,
            0xd | 0x20 => if let Some(act) = self.hot.and_then(|hot| self.items[hot].act) {
                return Pressed::Chosen(act);
            },
            0x26 if !usable.is_empty() => self.hot = Some(usable[now.map_or(usable.len() - 1, |now| (now + usable.len() - 1) % usable.len())]),
            0x28 if !usable.is_empty() => self.hot = Some(usable[now.map_or(0, |now| (now + 1) % usable.len())]),
            _ => {}
        }
        Pressed::Nothing
    }
    pub fn draw(&self, ui: &mut Ui<A>, (width, height): (i32, i32)) {
        let left = 14 + if self.items.iter().any(|item| item.check) { 22 } else { 0 };
        let signs = if self.items.iter().any(|item| item.sign.is_some()) { 28 } else { 0 };
        let wide = self.items.iter().map(|item| NORMAL.width(&item.text, 14) + if item.hint.is_empty() { 0 } else { NORMAL.width(&item.hint, 13) + 28 }).max().unwrap_or(0) + left + signs + 26;
        let wide = wide.clamp(150, (width - 16).clamp(150, 520));
        let real = |item: &Item<A>, row: i32| if item.act.is_some() { row } else if item.text.is_empty() { 9 } else { 26 };
        let high = |row: i32| self.items.iter().map(|item| real(item, row)).sum::<i32>() + 12;
        // Lange Menüs rücken zusammen, bis sie ganz ins Fenster passen.
        let below = self.from.bottom + 4;
        let row = (26..=32).rev().find(|row| high(*row) <= height - 8 - below).or((20..=32).rev().find(|row| high(*row) <= height - 16)).unwrap_or(20);
        let high = high(row);
        let top = if below + high <= height - 8 { below } else if self.from.top - 4 - high >= 8 { self.from.top - 4 - high } else { (height - 8 - high).max(8) };
        let area = Rect::sized(self.from.left.min(width - 8 - wide).max(8), top, wide, high);
        ui.raised(&area, 12);
        let mut y = area.top + 6;
        for (at, item) in self.items.iter().enumerate() {
            let place = Rect::sized(area.left + 6, y, wide - 12, real(item, row));
            y = place.bottom;
            let Some(act) = item.act else {
                if item.text.is_empty() {
                    ui.canvas.fill(&Rect::sized(place.left + 8, place.top + 4, place.width() - 16, 1), tone(HAIRLINE));
                } else {
                    ui.line(&BOLD, 12, place.left + left - 6, &place, &item.text, tone(MUTED));
                }
                continue;
            };
            if self.hot == Some(at) {
                ui.plate(&place, 8, (ui.fill, if is_dark() { 90 } else { 36 }), (0, 0), None);
            }
            if item.check {
                ui.sign(sign::CHECK, &Rect::sized(place.left + 6, place.top, 16, place.height()), 16, ui.link);
            }
            if let Some(strokes) = item.sign {
                ui.sign(strokes, &Rect::sized(place.left + left - 8, place.top, 20, place.height()), 18, tone(MUTED));
            }
            let hint = NORMAL.width(&item.hint, 13);
            let x = place.left + left + signs - 6;
            ui.within(&NORMAL, 14, x, &place, place.right - 10 - x - if hint > 0 { hint + 16 } else { 0 }, &item.text, tone(INK));
            ui.line(&NORMAL, 13, place.right - 10 - hint, &place, &item.hint, tone(MUTED));
            ui.hit(place, act);
        }
    }
}
