// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Glücksrad: Wo es stehen bleibt, ist vor dem Drehen ausgelost, und jedes Feld ist gleich wahrscheinlich.
use crate::{item::View, signs, state::{Act, Spot, Target}, text::Pen, COLOR, ICON};
use alloc::{string::String, vec::Vec};
use blatt::{entry::Style, ui::{wrap, CROSS}};
use grafik::{around, mix, plate::{root, Shadow}, sign, theme::*, tone, Color, Path, Rect, BOLD, NORMAL, TURN};

const COLORS: [Color; 8] = [0x2a9db0, 0xf0b93c, 0xe8628f, 0x5aa9f0, 0x6fbf8f, 0xa98bf0, 0xf0935a, 0x4c7fd0];
/// So lange dreht es sich, und so lange zuckt der Zeiger an jeder Grenze, in Millisekunden.
const TIME: u64 = 4600;
const TWITCH: u64 = 190;
const ROUNDS: i64 = 5;
/// Mehr Felder kann niemand mehr lesen.
pub const MOST: usize = 24;
pub const WIDE: i32 = 470;
const SIDE: i32 = 340;
const ROW: i32 = 44;
const SEEN: i32 = 9;

#[derive(Clone, Debug, PartialEq)]
pub struct Field {
    pub text: String,
    /// Woher die Aufgabe kommt, und wie ihre Fläche heißt
    pub task: Option<Spot>,
    pub from: String,
}
struct Turn {
    from: i64,
    way: i64,
    since: u64,
    result: usize,
}
pub struct Wheel {
    pub title: String,
    pub fields: Vec<Field>,
    angle: i64,
    turn: Option<Turn>,
    pub result: Option<usize>,
    pub editing: bool,
    pub scroll: i32,
    /// Wann zuletzt eine Grenze vorbeikam
    peg: u64,
}
/// Eine Zahl unter `count`, jede gleich wahrscheinlich
pub fn chance(count: u32, random: impl Fn() -> u32) -> u32 {
    let count = count.max(1);
    let fair = u32::MAX - u32::MAX % count;
    // Was am Ende übrig bliebe, würde die ersten Felder bevorzugen.
    let mut value = random();
    for _ in 0..64 {
        if value < fair {
            break;
        }
        value = random();
    }
    value % count
}
/// Zwei gleiche Farben liegen nie nebeneinander.
fn color(at: usize, count: usize) -> Color {
    COLORS[if count % COLORS.len() == 1 && at + 1 == count && count > 1 { 1 + at % (COLORS.len() - 1) } else { at % COLORS.len() }]
}
impl Wheel {
    pub fn new(title: &str, fields: Vec<Field>) -> Wheel {
        let editing = fields.len() < 2;
        Wheel { title: title.into(), fields: fields.into_iter().take(MOST).collect(), angle: 0, turn: None, result: None, editing, scroll: 0, peg: 0 }
    }
    pub fn is_turning(&self) -> bool {
        self.turn.is_some()
    }
    pub fn spin(&mut self, now: u64, random: impl Fn() -> u32) {
        let count = self.fields.len();
        if self.turn.is_some() || count < 2 {
            return;
        }
        let result = chance(count as u32, &random) as usize;
        let each = TURN / count as i64;
        // Nie genau auf einer Grenze
        let inside = each / 5 + i64::from(random() % 1000) * each * 3 / 5000;
        let goal = -(result as i64 * TURN / count as i64 + inside);
        let way = ROUNDS * TURN + (goal - self.angle).rem_euclid(TURN);
        self.turn = Some(Turn { from: self.angle, way, since: now, result });
        self.result = None;
    }
    /// Dreht weiter. `true`, wenn es dabei stehen bleibt
    pub fn go(&mut self, now: u64) -> bool {
        let Some(turn) = &self.turn else { return false };
        let time = now.saturating_sub(turn.since).min(TIME) as i64;
        let left = (TIME as i64 - time) * 4096 / TIME as i64;
        // Schnell los, sanft ans Ziel: 1 - (1 - p)^4
        let part = 4096 - (left * left / 4096) * (left * left / 4096) / 4096;
        let angle = turn.from + turn.way * part / 4096;
        let field = |angle: i64| (-angle).rem_euclid(TURN) * self.fields.len() as i64 / TURN;
        if field(angle) != field(self.angle) && time < TIME as i64 * 98 / 100 {
            self.peg = now;
        }
        self.angle = angle;
        if time < TIME as i64 {
            return false;
        }
        (self.angle, self.result) = (angle.rem_euclid(TURN), Some(turn.result));
        self.turn = None;
        true
    }
    pub fn next(&self, now: u64) -> u32 {
        if self.turn.is_some() || now < self.peg + TWITCH { 15 } else { 1000 }
    }
    pub fn high(&self) -> i32 {
        if self.editing { 130 + (self.fields.len() as i32).min(SEEN) * ROW } else { 584 }
    }
    pub fn most_scroll(&self) -> i32 {
        (self.fields.len() as i32 - SEEN).max(0) * ROW
    }
    /// Zeichnet die Karte. `now` ist die Zeit in Millisekunden.
    pub(crate) fn draw(&self, ui: &mut View, card: &Rect, writing: Option<(Target, &Pen)>, now: u64) {
        ui.raised(card, 26);
        ui.hit(*card, Act::Nothing);
        let icon = Rect::sized(card.left + 18, card.top + 20, 28, 28);
        ui.plate(&icon, 9, (ICON, 255), (mix(ICON, 0, 40), 255), Some(Shadow { color: ICON, alpha: 80, blur: 6, down: 2 }));
        ui.sign(signs::WHEEL, &icon, 20, WHITE);
        let head = Rect { left: icon.right + 11, right: card.right - 90, ..icon };
        ui.within(&BOLD, 16, head.left, &head, head.width(), &self.title, tone(INK));
        ui.tool(CROSS, Rect::sized(card.right - 50, card.top + 17, 34, 34), Act::WheelClose, false);
        if !self.is_turning() {
            ui.tool(if self.editing { sign::CHECK } else { signs::PENCIL }, Rect::sized(card.right - 88, card.top + 17, 34, 34), Act::WheelEdit, false);
        }
        if self.editing {
            return self.list(ui, card, writing);
        }
        let area = Rect::sized(card.left + (WIDE - SIDE) / 2, card.top + 78, SIDE, SIDE);
        self.disc(ui, &area, now);
        let below = Rect::sized(card.left + 20, area.bottom + 22, WIDE - 40, 26);
        match self.result.and_then(|at| self.fields.get(at)) {
            Some(field) => {
                let wide = BOLD.width(&field.text, 20).min(below.width());
                ui.within(&BOLD, 20, below.left + (below.width() - wide) / 2, &below, below.width(), &field.text, tone(INK));
                ui.middle(&NORMAL, 14, &below.moved(0, 26), &field.from, tone(MUTED));
                let mut buttons = Vec::new();
                if field.task.is_some() {
                    buttons.push(("Damit anfangen", Act::Begin, true));
                }
                buttons.push(("Nochmal", Act::Spin, false));
                if self.fields.len() > 2 {
                    buttons.push(("Ohne das nochmal", Act::Without, false));
                }
                let wides: Vec<i32> = buttons.iter().map(|one| BOLD.width(one.0, 13) + 30).collect();
                let mut x = card.left + (WIDE - wides.iter().sum::<i32>() - 8 * (wides.len() as i32 - 1)) / 2;
                for ((label, act, filled), wide) in buttons.into_iter().zip(wides) {
                    ui.button(Rect::sized(x, below.bottom + 34, wide, 38), label, act, filled);
                    x += wide + 8;
                }
            }
            None if !self.is_turning() => ui.middle(&NORMAL, 15, &below.moved(0, 6), "Womit anfangen? Einmal drehen.", tone(MUTED)),
            None => {}
        }
    }
    fn disc(&self, ui: &mut View, area: &Rect, now: u64) {
        let (x, y) = ((area.left + area.right) * 128, (area.top + area.bottom) * 128);
        let (radius, count) = (i64::from(area.width()) * 128, self.fields.len().max(1));
        ui.plate(area, SIDE / 2, (WHITE, 255), (0, 0), Some(Shadow { color: 0x141637, alpha: 80, blur: 24, down: 12 }));
        let place = |angle: i64, radius: i64| {
            let at = around(angle.rem_euclid(TURN), radius);
            (x + at.0 as i32, y + at.1 as i32)
        };
        let edge = |at: usize| self.angle + at as i64 * TURN / count as i64;
        let inner = radius - 5 * 256;
        for at in 0..count {
            let (from, to) = (edge(at), edge(at + 1));
            let steps = ((to - from) / 400).max(2);
            let arc = (0..=steps).map(|step| place(from + (to - from) * step / steps, inner));
            let mut path = Path::default();
            path.polygon(core::iter::once((x, y)).chain(arc));
            ui.canvas.path(path, color(at, count));
        }
        // Zur Mitte hin heller, zum Rand hin etwas dunkler
        let real = ui.canvas.scale().rect(area);
        let (middle, half) = ((i64::from(real.left + real.right), i64::from(real.top + real.bottom)), i64::from(real.width()));
        let within = half - i64::from(ui.canvas.scale().to(11));
        ui.canvas.real().rows(&real, |y, first, row| {
            let down = 2 * i64::from(y) + 1 - middle.1;
            for (x, pixel) in (first..).zip(row) {
                let across = 2 * i64::from(x) + 1 - middle.0;
                let square = across * across + down * down;
                if square < within * within {
                    let far = root(square) * 256 / half;
                    *pixel = if far < 150 { mix(*pixel, 0xffffff, ((150 - far) * 50 / 150) as u32) } else { mix(*pixel, 0x141437, ((far - 150) * 30 / 106) as u32) };
                }
            }
        });
        if count > 1 {
            for at in 0..count {
                grafik::stroke(ui.canvas, &[(x, y), place(edge(at), inner)], 330, WHITE, false);
            }
        }
        let size = match count { 0..=8 => 14, 9..=12 => 12, _ => 10 };
        for (at, field) in self.fields.iter().enumerate() {
            let turn = (edge(at) + edge(at + 1)) / 2 - TURN / 4;
            let (cos, sin) = { let one = around((turn + TURN / 4).rem_euclid(TURN), 1 << 14); (one.0, one.1) };
            let mut lines = if count < 11 { wrap(&BOLD, size, 95, &field.text) } else { alloc::vec![field.text.clone()] };
            if lines.len() > 2 {
                let rest = lines.split_off(1).concat();
                lines.push(rest);
            }
            for (n, line) in lines.iter().enumerate() {
                let mut line: String = line.trim_end().into();
                while BOLD.width(&line, size) > 98 && line.chars().count() > 2 {
                    line.truncate(line.trim_end_matches('…').trim_end().char_indices().next_back().map_or(0, |last| last.0));
                    line.push('…');
                }
                let mut left = (radius / 256) as i32 - 26 - BOLD.width(&line, size);
                let down = (2 * n as i32 + 1 - lines.len() as i32) * (size + 3) / 2 + size * 36 / 100;
                for c in line.chars() {
                    let (dx, dy) = (left * 256, down * 256);
                    let glyph = BOLD.outline(c, size, false).mapped(|(a, b)| {
                        let (a, b) = (i64::from(a + dx), i64::from(b + dy));
                        (x + ((a * cos - b * sin) >> 14) as i32, y + ((a * sin + b * cos) >> 14) as i32)
                    });
                    ui.canvas.path(glyph, 0x1d1d2b);
                    left += BOLD.advance(c, size);
                }
            }
        }
        // Der Zeiger oben. An jeder Grenze schlägt er aus und federt zurück.
        let left = TWITCH.saturating_sub(now.saturating_sub(self.peg)).min(TWITCH) as i64;
        let tilt = if self.peg == 0 { 0 } else { -(TURN * 17 / 360) * left * left / (TWITCH * TWITCH) as i64 };
        let (hinge_x, hinge_y) = (x, area.top * 256 - 2 * 256);
        let (cos, sin) = { let one = around((tilt + TURN / 4).rem_euclid(TURN), 1 << 14); (one.0, one.1) };
        let pin = |grow: i32| {
            let mut path = Path::default();
            let to = |value: i32| value * 256;
            path.go(0, to(26 + grow));
            path.line(to(-10 - grow), to(6));
            path.curve((to(-16 - grow), to(-6)), (to(-9), to(-12 - grow)), (0, to(-12 - grow)));
            path.curve((to(9), to(-12 - grow)), (to(16 + grow), to(-6)), (to(10 + grow), to(6)));
            path.close();
            path.mapped(|(a, b)| {
                let (a, b) = (i64::from(a), i64::from(b));
                (hinge_x + ((a * cos - b * sin) >> 14) as i32, hinge_y + ((a * sin + b * cos) >> 14) as i32)
            })
        };
        ui.canvas.path(pin(1), mix(WHITE, 0x1e1e3c, 90));
        ui.canvas.path(pin(0), WHITE);
        ui.canvas.dot((hinge_x, hinge_y), 4 * 256, COLOR, 255);
        ui.hit(*area, Act::Spin);
        let knob = Rect::sized(x / 256 - 37, y / 256 - 37, 74, 74);
        ui.plate(&knob, 37, (tone(SURFACE), 255), (0, 0), Some(Shadow { color: 0x141637, alpha: 90, blur: 12, down: 3 }));
        ui.hover(&knob, 37, Act::Spin);
        ui.sign(signs::SPIN, &knob, 28, tone(INK));
    }
    fn list(&self, ui: &mut View, card: &Rect, writing: Option<(Target, &Pen)>) {
        let top = card.top + 66;
        let room = Rect::new(card.left, top, card.right, top + SEEN.min(self.fields.len() as i32) * ROW);
        crate::view::inside(ui, &room, |ui| {
            for (at, field) in self.fields.iter().enumerate() {
                let row = Rect::sized(card.left + 22, top + at as i32 * ROW - self.scroll, WIDE - 44, ROW - 6);
                ui.canvas.rounded(&Rect::sized(row.left, row.top + 12, 14, 14), 5, color(at, self.fields.len()));
                let pen = writing.filter(|one| one.0 == Target::Field(at as u16)).map(|one| &one.1.entry);
                let own = blatt::Entry::new(&field.text);
                pen.unwrap_or(&own).draw(ui, Rect { left: row.left + 24, right: row.right - 40, ..row }, Act::Field(at as u16), &Style { font: &NORMAL, right: false, focused: pen.is_some(), wrong: false }, "Was kommt infrage?");
                ui.tool(CROSS, Rect::sized(row.right - 34, row.top + 2, 34, 34), Act::FieldDrop(at as u16), false);
            }
        });
        if self.fields.len() < MOST {
            ui.button(Rect::sized(card.left + 46, room.bottom + 4, 110, 36), "Neues Feld", Act::FieldAdd, false);
        }
        if self.fields.len() < 2 {
            let line = Rect::sized(card.left + 170, room.bottom + 4, WIDE - 190, 36);
            ui.line(&NORMAL, 13, line.left, &line, "Es braucht mindestens zwei Felder.", tone(MUTED));
        }
    }
}
