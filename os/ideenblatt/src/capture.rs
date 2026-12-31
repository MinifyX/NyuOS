// SPDX-License-Identifier: GPL-2.0-or-later
//! Das kleine Feld zum schnellen Festhalten, das von überall aufgeht
use crate::{signs, text::{Look, Pen}, COLOR, ICON};
use alloc::{string::String, vec::Vec};
use blatt::{menu::Pressed, Acts, Base, Item, Menu, Ui};
use grafik::{mix, plate::Shadow, sign, theme::*, tone, Color, Rect, Surface, TextCache, BOLD, NORMAL};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    None,
    Field,
    Target,
    /// 0 ist der Eingang, danach kommen die Flächen.
    To(u16),
    Keep,
}
impl Acts for Act {
    const MINIMIZE: Self = Act::None;
    const MAXIMIZE: Self = Act::None;
    const CLOSE: Self = Act::None;
}
/// Was nach dem Schreiben geschieht
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum End {
    Keep,
    Leave,
}
pub const WIDE: i32 = 640;
const TEXT: Look = Look { size: 20, high: 29, bold: false, headed: false };
const LEFT: i32 = 72;
/// Mehr Zeilen zeigt es nicht auf einmal.
const ROWS: i32 = 8;

pub struct Capture {
    pub base: Base<Act>,
    pub pen: Pen,
    /// Name und Farbe jeder Fläche
    boards: Vec<(String, Color)>,
    pub target: usize,
    pub end: Option<End>,
    pub paste: bool,
    pub copy: Option<String>,
    dragging: bool,
}
impl Capture {
    pub fn new(boards: Vec<(String, Color)>) -> Capture {
        Capture { base: Base::default(), pen: Pen::default(), boards, target: 0, end: None, paste: false, copy: None, dragging: false }
    }
    fn wide(&self) -> i32 {
        WIDE - LEFT - 24
    }
    fn text_high(&self) -> i32 {
        crate::text::high(self.pen.text(), TEXT, self.wide()).min(ROWS * TEXT.high)
    }
    /// So hoch soll das Fenster gerade sein. Das Menü braucht darunter Platz.
    pub fn high(&self) -> i32 {
        let own = self.text_high() + 87;
        if self.base.menu.is_some() { own + 12 + 34 * (self.boards.len() as i32 + 1).min(12) + 20 } else { own }
    }
    /// Bei sehr langem Text rückt er nach oben, damit man sieht, wo man schreibt.
    fn above(&self) -> i32 {
        let before = &self.pen.text()[..self.pen.entry.caret];
        (crate::text::high(before, TEXT, self.wide()) - ROWS * TEXT.high).max(0)
    }
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache) {
        let mut base = core::mem::take(&mut self.base);
        base.draw_bare(image, cache, COLOR, |ui, size| self.inside(ui, size));
        self.base = base;
    }
    fn inside(&self, ui: &mut Ui<Act>, (width, height): (i32, i32)) {
        let all = Rect::sized(0, 0, width + 1, height + 1);
        let back = mix(tone(SURFACE), tone(CANVAS), 60);
        ui.canvas.fill(&all, back);
        ui.hit(all, Act::None);
        let icon = Rect::sized(18, 18, 38, 38);
        ui.plate(&icon, 11, (ICON, 255), (mix(ICON, 0, 40), 255), Some(Shadow { color: ICON, alpha: 80, blur: 8, down: 3 }));
        ui.sign(signs::SPACE, &icon, 24, WHITE);
        let high = self.text_high();
        let room = Rect::sized(LEFT - 4, 21, self.wide() + 10, high + 4);
        ui.hit(room, Act::Field);
        {
            let (hot, down, fill, link, sheet, lit) = (ui.hot, ui.down, ui.fill, ui.link, ui.sheet, ui.lit);
            let mut canvas = ui.canvas.clipped(&room);
            let mut part = Ui { canvas: &mut canvas, cache: ui.cache, hits: Vec::new(), hot, down, depths: Vec::new(), lit, fill, link, sheet };
            self.pen.draw(&mut part, TEXT, (LEFT, 23 - self.above()), self.wide(), tone(INK), "Was fällt dir ein?");
        }
        let line = Rect::sized(18, 23 + high + 18, width - 36, 34);
        let (name, color) = self.target.checked_sub(1).and_then(|at| self.boards.get(at)).map_or(("Eingang", None), |board| (&board.0, Some(board.1)));
        let wide = NORMAL.width(name, 14).min(240);
        let button = Rect::sized(line.left, line.top, wide + 68, 32);
        ui.plate(&button, 9, (tone(INK), if ui.hot == Some(Act::Target) || self.base.menu.is_some() { 30 } else { 15 }), (0, 0), None);
        let sign = Rect::sized(button.left + 9, button.top, 20, 32);
        match color {
            Some(color) => ui.canvas.rounded(&Rect::sized(sign.left + 4, button.top + 10, 12, 12), 4, color),
            None => ui.sign(signs::INBOX, &sign, 17, tone(INK)),
        }
        ui.within(&NORMAL, 14, button.left + 36, &button, wide + 2, name, tone(INK));
        ui.sign(sign::DOWN, &Rect { left: button.right - 28, ..button }, 14, tone(MUTED));
        ui.hit(button, Act::Target);
        if self.pen.text().trim().is_empty() {
            ui.right(&NORMAL, 13, &Rect { bottom: line.top + 32, ..line }, "Eingabe legt es ab, Esc schließt", tone(MUTED));
        } else {
            let wide = BOLD.width("Ablegen", 13) + 30;
            ui.button(Rect::sized(line.right - wide, line.top, wide, 32), "Ablegen", Act::Keep, true);
        }
    }
    fn choose(&mut self) {
        let Some(from) = self.base.area_of(Act::Target) else { return };
        let mut items = Vec::from([Item::new("Eingang", "", Act::To(0)).checked(self.target == 0)]);
        items.extend(self.boards.iter().take(11).enumerate().map(|(at, board)| Item::new(&board.0, "", Act::To(at as u16 + 1)).checked(self.target == at + 1)));
        self.base.menu = Some(Menu::new(from, items));
    }
    fn act(&mut self, act: Act) {
        match act {
            Act::Target => self.choose(),
            Act::To(at) => self.target = at as usize,
            Act::Keep => self.keep(),
            Act::None | Act::Field => {}
        }
    }
    fn keep(&mut self) {
        self.end = Some(if self.pen.text().trim().is_empty() { End::Leave } else { End::Keep });
    }
    pub fn press(&mut self, x: i32, y: i32, shift: bool) {
        if self.base.press(x, y) == Some(Act::Field) {
            self.dragging = true;
            self.go(x, y, shift);
        }
    }
    fn go(&mut self, x: i32, y: i32, extend: bool) {
        let scale = self.base.scale;
        let at = self.pen.at(TEXT, self.wide(), (scale.from(x) - LEFT, scale.from(y) - 23 + self.above()));
        self.pen.entry.go(at, extend);
        self.base.blink = self.base.tick;
    }
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        if self.dragging {
            self.go(x, y, true);
            return true;
        }
        self.base.hover(x, y)
    }
    pub fn release(&mut self, x: i32, y: i32) {
        self.dragging = false;
        if let Some(act) = self.base.release(x, y) {
            self.act(act);
        }
    }
    pub fn letter(&mut self, c: char) {
        self.put(c.encode_utf8(&mut [0; 4]));
    }
    pub fn put(&mut self, text: &str) {
        self.pen.put(text, true);
        self.base.blink = self.base.tick;
    }
    pub fn key(&mut self, code: u32, ctrl: bool, shift: bool) -> bool {
        self.base.blink = self.base.tick;
        if let Some(menu) = &mut self.base.menu {
            match menu.key(code) {
                Pressed::Closed => self.base.menu = None,
                Pressed::Chosen(act) => {
                    self.base.menu = None;
                    self.act(act);
                }
                Pressed::Nothing => {}
            }
            return true;
        }
        match code {
            0x1b => self.end = Some(End::Leave),
            0xd if shift => self.pen.put("\n", true),
            0xd => self.keep(),
            0x9 => self.choose(),
            0x56 if ctrl => self.paste = true,
            0x43 | 0x58 if ctrl => {
                self.copy = Some(self.pen.picked().into()).filter(|text: &String| !text.is_empty());
                if code == 0x58 && self.copy.is_some() {
                    self.pen.put("", true);
                }
            }
            _ => {
                let wide = self.wide();
                return self.pen.key(code, ctrl, shift, TEXT, wide);
            }
        }
        true
    }
}
