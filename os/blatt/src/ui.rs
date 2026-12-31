// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet Knöpfe und Schrift und merkt sich dabei, wo man klicken kann.
use alloc::{string::String, vec, vec::Vec};
use grafik::{is_dark, mix, plate::{plate, Shadow, Tint}, sign::{self, drawn, Stroke}, theme::*, tone, Canvas, Color, Font, Rect, TextCache, BOLD, NORMAL};

/// Dicke der Striche in den Zeichen
const THIN: i32 = 16;
pub const CROSS: &[Stroke] = &[Stroke::Line(&[(58, 58), (142, 142)]), Stroke::Line(&[(142, 58), (58, 142)])];

pub struct Ui<'a, 'b, A> {
    pub canvas: &'a mut Canvas<'b>,
    pub cache: &'a mut TextCache,
    pub hits: Vec<(Rect, A)>,
    pub hot: Option<A>,
    pub down: Option<A>,
    /// Wie weit Knöpfe gerade eingedrückt sind, 0 bis 256
    pub depths: Vec<(A, i32)>,
    /// Die Schreibstelle ist gerade zu sehen.
    pub lit: bool,
    /// Gefüllte Knöpfe, darauf ist Schrift immer weiß
    pub fill: Color,
    /// Dieselbe Farbe als Schrift auf der Fläche
    pub link: Color,
    /// Die Fläche im Fenster
    pub sheet: Color,
}
impl<A: Copy + PartialEq> Ui<'_, '_, A> {
    pub fn hit(&mut self, area: Rect, act: A) {
        self.hits.push((area, act));
    }
    pub fn text(&mut self, font: &'static Font, size: i32, x: i32, y: i32, text: &str, color: Color) -> i32 {
        self.canvas.text(self.cache, font, size, x, y, text, color)
    }
    /// Text in der Mitte zwischen `top` und `bottom`
    pub fn line(&mut self, font: &'static Font, size: i32, x: i32, area: &Rect, text: &str, color: Color) -> i32 {
        self.text(font, size, x, area.top + (area.height() - font.line(size)) / 2, text, color)
    }
    pub fn within(&mut self, font: &'static Font, size: i32, x: i32, area: &Rect, width: i32, text: &str, color: Color) {
        self.canvas.text_within(self.cache, font, size, x, area.top + (area.height() - font.line(size)) / 2, width, text, color);
    }
    /// Bis an den rechten Rand von `area`
    pub fn right(&mut self, font: &'static Font, size: i32, area: &Rect, text: &str, color: Color) {
        self.line(font, size, area.right - font.width(text, size), area, text, color);
    }
    pub fn middle(&mut self, font: &'static Font, size: i32, area: &Rect, text: &str, color: Color) {
        self.line(font, size, area.left + (area.width() - font.width(text, size)) / 2, area, text, color);
    }
    pub fn plate(&mut self, area: &Rect, radius: i32, fill: Tint, edge: Tint, shadow: Option<Shadow>) {
        plate(self.canvas, area, radius, fill, edge, shadow);
    }
    /// Eine Karte auf der Fläche
    pub fn card(&mut self, area: &Rect, radius: i32) {
        let dark = is_dark();
        self.plate(area, radius, (tone(if dark { ELEVATED } else { SURFACE }), 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if dark { 60 } else { 34 }, blur: 9, down: 2 }));
    }
    /// Eine Karte, die über allem anderen liegt
    pub fn raised(&mut self, area: &Rect, radius: i32) {
        self.plate(area, radius, (tone(SURFACE), 255), (tone(if is_dark() { BORDER } else { HAIRLINE }), 255), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 150 } else { 60 }, blur: 26, down: 10 }));
    }
    /// Zeichen in der Mitte von `area`
    pub fn sign(&mut self, strokes: &[Stroke], area: &Rect, size: i32, color: Color) {
        drawn(self.canvas, strokes, area.left + (area.width() - size) / 2, area.top + (area.height() - size) / 2, size, color, THIN);
    }
    /// Unter der Maus bekommt eine Stelle eine Fläche.
    pub fn hover(&mut self, area: &Rect, radius: i32, act: A) {
        if self.hot == Some(act) {
            let strong = if self.down == Some(act) { 34 } else { 20 };
            self.plate(area, radius, (tone(INK), strong), (0, 0), None);
        }
    }
    /// Knopf nur aus einem Zeichen. Ist er an, liegt er als Karte da.
    pub fn tool(&mut self, strokes: &[Stroke], area: Rect, act: A, on: bool) {
        if on { self.card(&area, 9) } else { self.hover(&area, 9, act) }
        self.sign(strokes, &area, 18, if on { self.link } else { tone(INK) });
        self.hit(area, act);
    }
    fn depth(&self, act: A) -> i32 {
        self.depths.iter().filter(|one| one.0 == act).map(|one| one.1).max().unwrap_or(0)
    }
    /// Eine Taste, die unter dem Finger etwas kleiner wird. Zurück kommt die Fläche für das, was daraufsteht.
    pub fn key(&mut self, area: Rect, radius: i32, act: A, back: Color) -> Rect {
        let depth = self.depth(act);
        let by = area.height().min(area.width()) * depth / 256 / 24;
        let place = area.grown(-by);
        let back = if self.hot == Some(act) { mix(back, tone(INK), 12) } else { back };
        let dark = is_dark();
        self.plate(&place, radius - by.min(radius / 2), (back, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if dark { 56 } else { 32 }, blur: 7, down: 2 }));
        self.hit(area, act);
        place
    }
    /// Knopf mit Text und Tiefe, gefüllt ist er die wichtigste Aktion.
    pub fn button(&mut self, area: Rect, label: &str, act: A, filled: bool) {
        let back = if filled { self.fill } else { tone(if is_dark() { ELEVATED } else { SURFACE }) };
        let place = self.key(area, 9, act, back);
        self.middle(&BOLD, 13, &place, label, if filled { WHITE } else { tone(INK) });
    }
    /// Mehrere Möglichkeiten nebeneinander, gleich breit
    pub fn choice(&mut self, area: Rect, labels: &[(&str, A)], chosen: usize) {
        self.canvas.rounded(&area, 10, tone(if is_dark() { SURFACE } else { ELEVATED }));
        let count = labels.len() as i32;
        for (at, &(label, act)) in labels.iter().enumerate() {
            let cut = |at: i32| area.left + 3 + at * (area.width() - 4) / count;
            let place = Rect::new(cut(at as i32), area.top + 3, cut(at as i32 + 1) - 2, area.bottom - 3);
            if at == chosen {
                self.canvas.rounded(&place, 8, self.fill);
            } else {
                self.hover(&place, 8, act);
            }
            self.middle(if at == chosen { &BOLD } else { &NORMAL }, 13, &place, label, if at == chosen { WHITE } else { tone(INK) });
            self.hit(place, act);
        }
    }
    pub fn check(&mut self, x: i32, y: i32, on: bool) {
        let area = Rect::sized(x, y, 18, 18);
        if on {
            self.canvas.rounded(&area, 5, self.fill);
            self.sign(sign::CHECK, &area, 15, WHITE);
        } else {
            self.canvas.field(&area, 5, tone(CONTROL), tone(SURFACE));
        }
    }
}
/// Bricht Text zwischen Wörtern um. Was allein schon zu breit ist, etwa ein Pfad, trennt es nach einem Strich oder zur Not mittendrin.
pub fn wrap(font: &Font, size: i32, width: i32, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut now = String::new();
        let fits = |part: &str| font.width(part.trim_end(), size) <= width;
        let parts = line.split_inclusive(' ').flat_map(|word| if fits(word) { vec![word] } else { word.split_inclusive(['\\', '/']).collect() });
        for word in parts.flat_map(|part| if fits(part) { vec![part] } else { part.split_inclusive(|_| true).collect() }) {
            if !now.is_empty() && font.width(&now, size) + font.width(word.trim_end(), size) > width {
                out.push(core::mem::take(&mut now));
            }
            now += word;
        }
        out.push(now);
    }
    out
}
