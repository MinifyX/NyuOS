// SPDX-License-Identifier: GPL-2.0-or-later
//! Das kleine Feld zum Festhalten. Es schreibt selbst in die Dateien, das große Fenster muss dafür nicht offen sein.
use crate::{say, store::Store};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use grafik::{Rect, Surface, TextCache};
use gui::*;
use ideenblatt::{board::{Board, Item, Kind}, capture::{Act, Capture, End, WIDE}, PAINTS};
use rahmen::{clip, window::{open, pump, raise, Held, Look, Part, Pointer, Program, Setup, Shape, Style}, Host};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> u64;
}
const CLASS: &str = "NyuIdeenFesthalten";

struct Field {
    capture: Capture,
    store: Store,
    boards: Vec<Board>,
    inbox: Vec<String>,
    /// War das Feld schon einmal vorn? Verliert es das wieder, geht es zu, wenn noch nichts darin steht.
    seen: bool,
}
impl Field {
    unsafe fn keep(&mut self, window: u64) -> bool {
        // Frisch gelesen, denn vielleicht hat das große Fenster inzwischen etwas geändert.
        let chosen = self.capture.target.checked_sub(1).and_then(|at| self.boards.get(at)).map(|board| board.file.clone());
        (self.boards, self.inbox) = self.store.read();
        let text = String::from(self.capture.pen.text().trim());
        match chosen.and_then(|file| self.boards.iter_mut().find(|board| board.file == file)) {
            Some(board) => {
                // Unter allem anderen ist immer Platz.
                let (x, y) = board.items.iter().map(|item| item.area(0, None)).reduce(|a, b| a.join(&b)).map_or((60, 30), |all| (all.left, all.bottom));
                board.add(Item { id: 0, x, y: y + 30, wide: 240, high: 0, color: PAINTS[0], kind: Kind::Note(text) });
            }
            None => self.inbox.insert(0, text),
        }
        match self.store.write(&self.boards, &mut self.inbox) {
            Ok(()) => true,
            Err(code) => {
                say(window, &format!("Das ließ sich nicht festhalten.\n\nFehler {code}"));
                false
            }
        }
    }
}
impl Program for Field {
    fn draw(&mut self, look: &Look, image: &mut Surface, cache: &mut TextCache) {
        let base = &mut self.capture.base;
        (base.scale, base.tint, base.front) = (look.scale, look.tint, look.front);
        self.capture.draw(image, cache);
    }
    fn part(&self, x: i32, y: i32) -> Part {
        if self.capture.base.at(x, y) == Some(Act::None) && self.capture.base.menu.is_none() { Part::Title } else { Part::Inside }
    }
    fn point_at(&mut self, _part: Option<Part>) {
        self.capture.base.hot = None;
    }
    fn press(&mut self, x: i32, y: i32, held: Held) {
        self.capture.press(x, y, held.shift);
    }
    fn release(&mut self, x: i32, y: i32) {
        self.capture.release(x, y);
    }
    fn hover(&mut self, x: i32, y: i32) -> bool {
        self.capture.hover(x, y)
    }
    fn leave(&mut self) {
        self.capture.base.hot = None;
    }
    fn wheel(&mut self, _delta: i32, _x: i32, _y: i32, _held: Held) {}
    fn key(&mut self, code: u32, held: Held) -> bool {
        !held.alt && self.capture.key(code, held.ctrl, held.shift)
    }
    fn letter(&mut self, c: char) {
        self.capture.letter(c);
    }
    fn pointer(&self, x: i32, y: i32) -> Pointer {
        if self.capture.base.at(x, y) == Some(Act::Field) { Pointer::Text } else { Pointer::Arrow }
    }
    fn set_time(&mut self, now: u64) {
        self.capture.base.tick = now;
    }
    fn next(&self) -> u32 {
        self.capture.base.next()
    }
    fn shape(&self) -> Option<Shape> {
        let size = (WIDE, self.capture.high());
        Some(Shape { size, least: size, above: true })
    }
    fn work(&mut self, window: u64) {
        unsafe {
            if let Some(text) = self.capture.copy.take() {
                clip::copy(window, &text);
            }
            if core::mem::take(&mut self.capture.paste) {
                self.capture.put(&clip::paste(window));
            }
            let end = match self.capture.end.take() {
                Some(End::Keep) => self.keep(window),
                Some(End::Leave) => true,
                None => self.seen && !self.capture.base.front && self.capture.pen.text().trim().is_empty(),
            };
            self.seen |= self.capture.base.front;
            if end {
                PostMessageW(window, 0x10, 0, 0);
            }
        }
    }
}
/// Mitten auf dem Bildschirm, etwas über der Mitte. Ist es schon offen, kommt es nur nach vorn.
pub unsafe fn run() -> u32 {
    let other = FindWindowW(wide(CLASS).as_ptr(), core::ptr::null());
    if other != 0 {
        raise(other);
        return 0;
    }
    let mut store = Store::new();
    let (mut boards, inbox) = store.read();
    boards.sort_by(|a, b| (a.order, &a.name).cmp(&(b.order, &b.name)));
    let capture = Capture::new(boards.iter().map(|board| (board.name.clone(), board.color)).collect());
    let host = Host::new();
    let percent = host.window_percent();
    let mut area = Rect::default();
    SystemParametersInfoW(0x30, 0, &mut area, 0);
    let (wide, high) = (WIDE * percent / 100, capture.high() * percent / 100);
    let place = Rect::sized(area.left + (area.width() - wide) / 2, area.top + area.height() * 28 / 100, wide, high);
    let size = (WIDE, capture.high());
    let setup = Setup { class: CLASS, name: "Festhalten", size, least: size, drops: false, prepare: |line| line };
    let field = Field { capture, store, boards, inbox, seen: false };
    if open(&setup, host, Style::Card(place), Box::new(field), "") == 0 {
        return 1;
    }
    pump(|| {});
    0
}
