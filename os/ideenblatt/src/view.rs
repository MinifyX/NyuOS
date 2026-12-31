// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Fenster: links die Flächen, rechts eine davon, der Eingang oder „Heute“
use crate::{date, item::{self, soft, View}, signs, state::{Act, Page, Spot, State, Target}, text::{self, NOTE, TASK}, wheel, COLOR, ICON, PAINTS};
use alloc::{format, vec, vec::Vec};
use blatt::{base::{BAR, EDGE}, entry::Style, Ui};
use grafik::{is_dark, mix, plate::Shadow, sign::{self, Stroke}, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};

pub const SIZE: (i32, i32) = (1240, 780);
pub const LEAST: (i32, i32) = (760, 520);
pub const FIELD: Style = Style { font: &NORMAL, right: false, focused: true, wrong: false };
/// Breite der Spalte links
const SIDE: i32 = 212;
const ROW: i32 = 40;

/// Zeichnet mit `work` nur innerhalb von `area`, dort liegen auch nur die Klickstellen.
pub(crate) fn inside(ui: &mut View, area: &Rect, work: impl FnOnce(&mut View)) {
    let (hot, down, depths) = (ui.hot, ui.down, core::mem::take(&mut ui.depths));
    let (fill, link, sheet, lit) = (ui.fill, ui.link, ui.sheet, ui.lit);
    let mut canvas = ui.canvas.clipped(area);
    let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: vec![], hot, down, depths, lit, fill, link, sheet };
    work(&mut part);
    let (hits, depths) = (part.hits, part.depths);
    ui.depths = depths;
    ui.hits.extend(hits.into_iter().map(|(place, act)| (place.meet(area), act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0));
}
fn dot(ui: &mut View, x: i32, middle: i32, size: i32, color: Color) {
    ui.canvas.rounded(&Rect::sized(x, middle - size / 2, size, size), size * 3 / 10, color);
}
fn empty(ui: &mut View, area: &Rect, strokes: &[Stroke], title: &str, text: &str) {
    let middle = area.top + area.height() / 2 - 40;
    ui.sign(strokes, &Rect::new(area.left, middle - 34, area.right, middle + 34), 56, tone(FAINT));
    ui.middle(&BOLD, 18, &Rect::sized(area.left, middle + 44, area.width(), 26), title, tone(INK));
    ui.middle(&NORMAL, 14, &Rect::sized(area.left, middle + 72, area.width(), 22), text, tone(MUTED));
}
impl State {
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        // Danach richtet sich, was sich gerade bewegt.
        self.base.tick = base.tick;
        base.draw(image, cache, COLOR, |ui, size| self.window(ui, size));
        self.base = base;
    }
    fn window(&mut self, ui: &mut View, (width, height): (i32, i32)) {
        let x = ui.icon(signs::SPACE, ICON) + 6;
        let title = Rect::sized(x, 8, 0, 30);
        let mut right = width - 109 - 12;
        if self.field(Target::Search).is_some() {
            let area = Rect::sized(right - 250, 7, 250, 32);
            if let Some(entry) = self.field(Target::Search) {
                entry.draw(ui, area, Act::SearchField, &FIELD, "Auf allen Flächen suchen");
            }
            right = area.left - 6;
        } else {
            let area = Rect::sized(right - 34, 6, 34, 34);
            ui.tool(signs::GLASS, area, Act::Search, false);
            right = area.left - 4;
        }
        let area = Rect::sized(right - 34, 6, 34, 34);
        ui.tool(signs::UNDO, area, Act::Undo, false);
        right = area.left - 10;
        let name = match self.page {
            Page::Inbox => "Eingang",
            Page::Today => "Heute",
            Page::Board(at) => self.boards.get(at).map_or("", |board| &board.name),
        };
        if let Some(entry) = self.field(Target::Board) {
            entry.draw(ui, Rect::sized(x, 7, 260.min(right - x), 32), Act::Rename, &FIELD, "Name der Fläche");
        } else {
            let wide = BOLD.width(name, 13).min(right - x - 34);
            let area = Rect { right: x + wide + 34, ..title };
            if self.board().is_some() {
                ui.hover(&area, 8, Act::Name);
                ui.sign(sign::DOWN, &Rect { left: area.right - 26, ..area }, 14, tone(INK));
                ui.hit(area, Act::Name);
            }
            ui.within(&BOLD, 13, x + 6, &area, wide + 2, name, tone(INK));
        }
        self.side(ui, &Rect::new(EDGE, BAR, EDGE + SIDE, height - EDGE));
        let pane = Rect::new(EDGE + SIDE + 10, BAR, width - EDGE, height - EDGE);
        ui.panel(&pane);
        match self.page {
            Page::Board(_) => self.surface(ui, &pane),
            Page::Inbox => self.inbox(ui, &pane),
            Page::Today => self.days(ui, &pane),
        }
        if let Some((text, act)) = self.toast() {
            let wide = BOLD.width(text, 14) + 36 + act.map_or(0, |act| BOLD.width(act, 13) + 34);
            let pill = Rect::sized(pane.left + (pane.width() - wide) / 2, pane.bottom - if self.board().is_some() { 128 } else { 62 }, wide, 42);
            ui.raised(&pill, 14);
            ui.hit(pill, Act::Nothing);
            ui.line(&BOLD, 14, pill.left + 18, &pill, text, tone(INK));
            if let Some(act) = act {
                let wide = BOLD.width(act, 13) + 22;
                ui.button(Rect::sized(pill.right - wide - 6, pill.top + 6, wide, 30), act, Act::Toast, true);
            }
        }
        if let Some(wheel) = &self.wheel {
            let under = Rect::new(0, BAR, width, height);
            ui.plate(&under, 0, (0x0e0f1c, if is_dark() { 120 } else { 70 }), (0, 0), None);
            ui.hit(under, Act::Nothing);
            let high = wheel.high();
            let card = Rect::sized((width - wheel::WIDE) / 2, ((height - high) / 2).max(6), wheel::WIDE, high);
            wheel.draw(ui, &card, self.writing.as_ref().map(|one| (one.0, &one.1)), self.base.tick);
        }
    }
    fn side(&self, ui: &mut View, area: &Rect) {
        let top = Rect::sized(area.left + 2, area.top + 2, area.width() - 4, 40);
        let place = ui.key(top, 11, Act::Capture, ui.fill);
        let wide = BOLD.width("Festhalten", 14) + 26;
        let left = place.left + (place.width() - wide) / 2;
        ui.sign(sign::PLUS, &Rect { left, right: left + 18, ..place }, 17, WHITE);
        ui.line(&BOLD, 14, left + 26, &place, "Festhalten", WHITE);
        let mut y = top.bottom + 12;
        let line = |ui: &mut View, y: i32, act: Act, on: bool, name: &str, count: usize| {
            let row = Rect::sized(area.left + 2, y, area.width() - 4, ROW - 3);
            if on {
                ui.card(&row, 10);
            } else {
                ui.hover(&row, 10, act);
            }
            let number = if count > 0 { format!("{count}") } else { alloc::string::String::new() };
            let room = row.width() - 52 - NORMAL.width(&number, 13);
            ui.within(if on { &BOLD } else { &NORMAL }, 14, row.left + 40, &row, room, name, tone(INK));
            ui.right(&NORMAL, 13, &Rect { right: row.right - 12, ..row }, &number, tone(MUTED));
            ui.hit(row, act);
            row
        };
        for (act, page, strokes, name, count) in [(Act::Inbox, Page::Inbox, signs::INBOX, "Eingang", self.inbox.len()), (Act::Today, Page::Today, signs::DAY, "Heute", self.due())] {
            let row = line(ui, y, act, self.page == page, name, count);
            ui.sign(strokes, &Rect { left: row.left + 10, right: row.left + 30, ..row }, 18, tone(INK));
            y += ROW;
        }
        ui.line(&BOLD, 12, area.left + 14, &Rect::sized(area.left, y + 8, area.width(), 26), "Flächen", tone(MUTED));
        y += 38;
        let list = Rect { top: y, ..*area };
        inside(ui, &list, |ui| {
            let mut y = y - self.shelf;
            for (at, board) in self.boards.iter().enumerate() {
                let row = line(ui, y, Act::Board(at as u16), self.page == Page::Board(at), &board.name, self.hits_on(at).unwrap_or(0));
                dot(ui, row.left + 14, (row.top + row.bottom) / 2, 12, board.color);
                y += ROW;
            }
            let row = Rect::sized(area.left + 2, y, area.width() - 4, ROW - 3);
            ui.hover(&row, 10, Act::NewBoard);
            ui.sign(sign::PLUS, &Rect { left: row.left + 10, right: row.left + 30, ..row }, 16, tone(MUTED));
            ui.line(&NORMAL, 14, row.left + 40, &row, "Neue Fläche", tone(MUTED));
            ui.hit(row, Act::NewBoard);
        });
    }
    fn head(&self, ui: &mut View, pane: &Rect, title: &str, text: &str) {
        ui.line(&BOLD, 22, pane.left + 28, &Rect::sized(pane.left, pane.top + 20, pane.width(), 32), title, tone(INK));
        ui.line(&NORMAL, 14, pane.left + 28, &Rect::sized(pane.left, pane.top + 52, pane.width(), 22), text, tone(MUTED));
    }
    fn inbox(&mut self, ui: &mut View, pane: &Rect) {
        self.head(ui, pane, "Eingang", "Schnell Festgehaltenes, bis du es auf eine Fläche legst");
        let room = Rect { top: pane.top + 84, ..*pane };
        if self.inbox.is_empty() {
            self.most = 0;
            return empty(ui, &room, signs::INBOX, "Nichts im Eingang", "Was du schnell festhältst, wartet hier auf dich.");
        }
        let columns = ((room.width() - 40) / 300).max(1) as usize;
        let wide = (room.width() - 56 - 16 * (columns as i32 - 1)) / columns as i32;
        let mut ends = vec![room.top + 6; columns];
        let (inbox, scroll) = (&self.inbox, self.scroll);
        inside(ui, &room, |ui| for (at, note) in inbox.iter().enumerate() {
            // Immer in die kürzeste Spalte
            let column = (0..columns).min_by_key(|&column| ends[column]).unwrap_or(0);
            let color = PAINTS[at % PAINTS.len()];
            let high = text::high(note, NOTE, wide - 32) + 72;
            let card = Rect::sized(room.left + 28 + column as i32 * (wide + 16), ends[column] - scroll, wide, high);
            ends[column] += high + 16;
            let fill = soft(color, 116);
            ui.plate(&card, 15, (fill, 255), (mix(fill, color, 60), 255), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 70 } else { 34 }, blur: 9, down: 3 }));
            text::draw(ui, note, NOTE, (card.left + 16, card.top + 14), wide - 32, tone(INK));
            let button = Rect::sized(card.left + 12, card.bottom - 44, NORMAL.width("Ablegen in", 14) + 44, 32);
            let act = Act::File(at as u16);
            ui.plate(&button, 9, (tone(INK), if ui.hot == Some(act) { 34 } else { 18 }), (0, 0), None);
            ui.line(&NORMAL, 14, button.left + 12, &button, "Ablegen in", tone(INK));
            ui.sign(sign::DOWN, &Rect { left: button.right - 28, ..button }, 14, tone(INK));
            ui.hit(button, act);
            ui.tool(signs::TRASH, Rect::sized(card.right - 44, button.top, 32, 32), Act::Drop(at as u16), false);
        });
        let end = ends.into_iter().max().unwrap_or(0);
        self.most = (end + 10 - room.bottom).max(0);
        self.scroll = self.scroll.min(self.most);
    }
    fn days(&mut self, ui: &mut View, pane: &Rect) {
        self.head(ui, pane, "Heute", "Aus allen deinen Flächen");
        let today = self.today;
        let mut parts: [Vec<Spot>; 3] = Default::default();
        for spot in self.tasks() {
            let Some(task) = self.task(spot) else { continue };
            match task.day {
                // Was heute schon geschafft ist, darf man noch sehen.
                Some(day) if day <= today && (!task.done || day == today) => parts[0].push(spot),
                Some(day) if day > today && !task.done => parts[1].push(spot),
                None if !task.done => parts[2].push(spot),
                _ => {}
            }
        }
        let day = |spot: &Spot| self.task(*spot).and_then(|task| task.day).unwrap_or(0);
        parts[0].sort_by_key(|spot| (self.task(*spot).is_some_and(|task| task.done), day(spot)));
        parts[1].sort_by_key(day);
        let room = Rect { top: pane.top + 88, ..*pane };
        if parts.iter().all(Vec::is_empty) {
            self.most = 0;
            return empty(ui, &room, signs::DAY, "Nichts zu tun", "Aufgaben von deinen Flächen erscheinen hier von selbst.");
        }
        let button = Rect::sized(pane.right - 28 - 124, pane.top + 26, 124, 36);
        let place = ui.key(button, 10, Act::WheelToday, tone(if is_dark() { ELEVATED } else { SURFACE }));
        ui.sign(signs::WHEEL, &Rect { left: place.left + 12, right: place.left + 32, ..place }, 18, tone(INK));
        ui.line(&BOLD, 13, place.left + 40, &place, "Glücksrad", tone(INK));
        let wide = (room.width() - 56 - 2 * 18) / 3;
        let mut end = room.top;
        let this = &*self;
        inside(ui, &room, |ui| for (at, (name, spots)) in ["Heute", "Demnächst", "Ohne Tag"].into_iter().zip(&parts).enumerate() {
            let left = room.left + 28 + at as i32 * (wide + 18);
            let top = room.top - this.scroll;
            ui.line(&BOLD, 14, left + 2, &Rect::sized(left, top, wide, 28), name, tone(MUTED));
            if spots.is_empty() {
                quiet(ui, &Rect::sized(left, top + 36, wide, 30), ["Alles geschafft", "Nichts geplant", "Alles hat einen Tag"][at]);
                continue;
            }
            // Erst die Höhen, denn die Karte liegt darunter.
            let texts = |spot: &Spot| this.task(*spot).map_or(24, |task| text::high(&task.text, TASK, wide - 62 - label(task.day, today)));
            let high: i32 = spots.iter().map(|spot| texts(spot) + 40).sum();
            let card = Rect::sized(left, top + 34, wide, high);
            ui.card(&card, 14);
            let mut y = card.top;
            for (n, spot) in spots.iter().enumerate() {
                let Some(task) = this.task(*spot) else { continue };
                let row = Rect::sized(left, y, wide, texts(spot) + 40);
                if n > 0 {
                    ui.canvas.fill(&Rect::sized(left + 14, y, wide - 28, 1), tone(HAIRLINE));
                }
                if matches!(ui.hot, Some(Act::Row(it) | Act::Check(it) | Act::Day(it)) if it == *spot) {
                    ui.plate(&row.grown(-4), 10, (tone(INK), 12), (0, 0), None);
                }
                ui.hit(row, Act::Row(*spot));
                ui.hit(Rect { right: left + 44, ..row }, Act::Check(*spot));
                item::checkbox(ui, left + 16, y + (row.height() - 20) / 2, task.done);
                item::task_text(ui, task, (left + 48, y + 10), wide - 62 - label(task.day, today));
                let below = Rect::sized(left + 48, row.bottom - 29, wide - 62, 20);
                let board = &this.boards[spot.board as usize];
                dot(ui, below.left, (below.top + below.bottom) / 2, 9, board.color);
                ui.within(&NORMAL, 13, below.left + 16, &below, below.width() - 16, &board.name, tone(MUTED));
                // „Heute“ steht schon über der Spalte.
                if let Some(day) = task.day.filter(|&day| day != today) {
                    let line = Rect::sized(row.right - 114, y, 100, row.height());
                    let wide = item::day_label(ui, day, today, task.done, &line);
                    ui.hit(Rect { left: line.right - wide - 6, right: row.right, ..row }, Act::Day(*spot));
                } else if ui.hot == Some(Act::Row(*spot)) || ui.hot == Some(Act::Day(*spot)) {
                    let area = Rect::sized(row.right - 40, y + (row.height() - 28) / 2, 28, 28);
                    ui.sign(signs::DAY, &area, 17, tone(MUTED));
                    ui.hit(area, Act::Day(*spot));
                }
                y = row.bottom;
            }
            end = end.max(y + this.scroll);
        });
        self.most = (end + 24 - room.bottom).max(0);
        self.scroll = self.scroll.min(self.most);
    }
}
fn label(day: Option<i32>, today: i32) -> i32 {
    match day {
        Some(day) if day != today => BOLD.width(&date::name(day, today), 13) + 12,
        _ => 26,
    }
}
fn quiet(ui: &mut View, area: &Rect, text: &str) {
    ui.line(&NORMAL, 14, area.left + 2, area, text, tone(FAINT));
}
/// Wo man schreiben kann
pub fn is_text(act: Option<Act>) -> bool {
    matches!(act, Some(Act::SearchField | Act::Field(_) | Act::Rename))
}
