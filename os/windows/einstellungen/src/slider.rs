// SPDX-License-Identifier: GPL-2.0-or-later
//! Schieberegler: welcher sich gerade bewegt, und wo sein Knopf zu einem Wert steht. Wie er aussieht, steht in `grafik::slide`.
use client::kernel32::GetTickCount64;
use grafik::{slide::{self, Ink, Skin, Slide, EDGE}, theme::BORDER, Canvas, Color, Rect};

/// Zeit in Nanosekunden
fn now() -> u64 {
    unsafe { GetTickCount64() as u64 * 1_000_000 }
}
/// Mitte des Knopfs in 1/256 Punkten ab dem Anfang der Bahn
fn place(width: i32, (value, most): (i32, i32)) -> i32 {
    EDGE * 256 + (width - 2 * EDGE) * 256 / most.max(1) * value
}
/// Was ein Regler um seine Bahn herum übermalt. Sie liegt in der Mitte, das reicht für Knopf und Schatten.
pub fn band(area: &Rect) -> Rect {
    let middle = (area.top + area.bottom) / 2;
    Rect::new(area.left - 14, middle - 14, area.right + 14, middle + 17)
}
/// Malt ihn in seine Bahn.
pub fn draw(canvas: &mut Canvas, area: &Rect, slide: &Slide, back: Color) {
    let skin = Skin { ink: Ink::Bright(crate::tint()), empty: (grafik::washed(BORDER, crate::tint()), 255), body: grafik::washed(back, crate::tint()) };
    slide::draw(&mut canvas.clipped(&band(area)), area, slide, &skin);
}

/// Der Regler, den die Maus oder eine Taste zuletzt bewegt hat. Alle anderen stehen.
pub struct Moving<K> {
    what: Option<K>,
    slide: Slide,
    /// So weit neben der Mitte ist er gepackt, und dort stand er da.
    beside: i32,
    from: i32,
    width: i32,
}
impl<K> Default for Moving<K> {
    fn default() -> Self {
        Moving { what: None, slide: Slide::default(), beside: 0, from: 0, width: 0 }
    }
}
impl<K: Copy + PartialEq> Moving<K> {
    /// Welcher sich noch bewegt
    pub fn what(&self) -> Option<K> {
        self.what.filter(|_| self.slide.is_moving())
    }
    fn take(&mut self, what: K, width: i32, value: (i32, i32)) {
        if self.what() != Some(what) {
            self.slide = Slide::at(place(width, value));
        }
        (self.what, self.width) = (Some(what), width);
    }
    /// Die Maus packt ihn bei `x`, gezählt ab dem Anfang der Bahn. Daneben fährt er erst dorthin.
    pub fn grab(&mut self, what: K, x: i32, width: i32, value: (i32, i32)) {
        self.take(what, width, value);
        (self.beside, self.from) = (x - place(width, value) / 256, place(width, value));
        let hit = self.beside.abs() <= slide::HALF.0;
        if !hit {
            self.beside = 0;
        }
        self.slide.press(now(), !hit);
    }
    /// Welcher Wert zur Maus gehört
    pub fn value(&self, x: i32, width: i32, most: i32) -> i32 {
        let long = (width - 2 * EDGE).max(1);
        ((x - self.beside - EDGE).clamp(0, long) * most + long / 2) / long
    }
    pub fn let_go(&mut self, value: (i32, i32)) {
        if self.slide.is_held() {
            self.slide.release(now(), (place(self.width, value) - self.from) / 256 * 1000 / self.width.max(1));
        }
    }
    /// Mit einer Taste von einem Wert zum anderen
    pub fn step(&mut self, what: K, width: i32, old: i32, value: (i32, i32)) {
        if old != value.0 {
            self.take(what, width, (old, value.1));
            self.slide.step(now(), (value.0 - old) * 1000 / value.1.max(1));
        }
    }
    /// So sieht er gerade aus.
    pub fn shown(&self, what: K, width: i32, value: (i32, i32)) -> Slide {
        if self.what() == Some(what) { self.slide.clone() } else { Slide::at(place(width, value)) }
    }
    /// Rechnet bis jetzt weiter. Liefert, ob er danach anders aussieht.
    pub fn advance(&mut self, value: (i32, i32), calm: bool) -> bool {
        self.slide.advance(now(), place(self.width, value), self.width, calm)
    }
}
