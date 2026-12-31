// SPDX-License-Identifier: GPL-2.0-or-later
//! Was jedes Fenster sich merkt: wo man klicken kann, worauf gezeigt wird und welches Menü offen ist
use crate::{Menu, Ui};
use alloc::{vec, vec::Vec};
use grafik::{glowing, is_dark, mix, plate::Shadow, readable, sign::Stroke, tabs::Button, theme::*, tone, Canvas, Color, Rect, Scale, Surface, TextCache};

/// Was ein Klick bewirkt. Die drei Knöpfe am Fenster hat jedes Programm.
pub trait Acts: Copy + PartialEq {
    const MINIMIZE: Self;
    const MAXIMIZE: Self;
    const CLOSE: Self;
}
/// Höhe der Titelleiste
pub const BAR: i32 = 46;
/// Abstand der Flächen zum Rand
pub const EDGE: i32 = 10;
/// So lange federt ein Knopf zurück, in Millisekunden.
const SPRING: u64 = 240;

pub struct Base<A> {
    pub scale: Scale,
    pub tint: Option<Color>,
    pub front: bool,
    pub maximized: bool,
    pub hits: Vec<(Rect, A)>,
    pub hot: Option<A>,
    pub down: Option<A>,
    pub menu: Option<Menu<A>>,
    /// Zeit in Millisekunden
    pub tick: u64,
    /// Seit wann die Schreibstelle blinkt
    pub blink: u64,
    /// Der zuletzt losgelassene Knopf und wann
    spring: Option<(A, u64)>,
}
impl<A: Acts> Default for Base<A> {
    fn default() -> Self {
        Base { scale: Scale::ONE, tint: None, front: true, maximized: false, hits: Vec::new(), hot: None, down: None, menu: None, tick: 0, blink: 0, spring: None }
    }
}
impl<A: Acts> Base<A> {
    pub fn at(&self, x: i32, y: i32) -> Option<A> {
        let (x, y) = (self.scale.from(x), self.scale.from(y));
        self.hits.iter().rev().find(|hit| hit.0.contains(x, y)).map(|hit| hit.1)
    }
    pub fn area_of(&self, act: A) -> Option<Rect> {
        self.hits.iter().rev().find(|hit| hit.1 == act).map(|hit| hit.0)
    }
    /// Taste runter. Ein Klick neben ein offenes Menü schließt nur das Menü.
    pub fn press(&mut self, x: i32, y: i32) -> Option<A> {
        let act = self.at(x, y);
        if self.menu.as_ref().is_some_and(|menu| !act.is_some_and(|act| menu.has(act))) {
            self.menu = None;
            self.down = None;
            return None;
        }
        self.down = act;
        act
    }
    /// Taste wieder hoch: was damit gewählt ist
    pub fn release(&mut self, x: i32, y: i32) -> Option<A> {
        let act = self.down.take()?;
        self.spring = Some((act, self.tick));
        if self.at(x, y) != Some(act) {
            return None;
        }
        self.menu = None;
        Some(act)
    }
    /// Ein Knopf wird über die Tastatur gedrückt und federt genauso.
    pub fn flash(&mut self, act: A) {
        self.spring = Some((act, self.tick));
    }
    /// Ob sich dadurch etwas ändert
    pub fn hover(&mut self, x: i32, y: i32) -> bool {
        let new = self.at(x, y);
        if let Some(menu) = &mut self.menu {
            menu.point_at(new);
        }
        let old = core::mem::replace(&mut self.hot, new);
        old != new
    }
    /// Wie weit ein Knopf eingedrückt ist, 0 bis 256
    fn depth(&self, act: A) -> i32 {
        if self.down == Some(act) && self.hot == Some(act) {
            return 256;
        }
        let Some((_, since)) = self.spring.filter(|spring| spring.0 == act) else { return 0 };
        // Schnell los, sanft ans Ziel
        let left = SPRING.saturating_sub(self.tick.saturating_sub(since)) as i64;
        (left * left * left * 256 / (SPRING * SPRING * SPRING) as i64) as i32
    }
    pub fn is_lit(&self) -> bool {
        self.front && self.tick.saturating_sub(self.blink) / 530 % 2 == 0
    }
    /// In so vielen Millisekunden sieht es wieder anders aus.
    pub fn next(&self) -> u32 {
        if self.spring.is_some_and(|spring| self.tick < spring.1 + SPRING) { 15 } else { 530 - (self.tick.saturating_sub(self.blink) % 530) as u32 }
    }
    /// Zeichnet den Rahmen, darin mit `inside` den Inhalt und zuletzt das Menü. `color` gehört dem Programm, bis der Benutzer selbst eine wählt.
    pub fn draw(&mut self, image: &mut Surface, cache: &mut TextCache, color: Color, inside: impl FnOnce(&mut Ui<A>, (i32, i32))) {
        let (front, maximized) = (self.front, self.maximized);
        self.draw_bare(image, cache, color, |ui, size| {
            let (light, frame) = (mix(tone(FRAME), tone(SURFACE), if is_dark() { 0 } else { 170 }), tone(FRAME));
            let high = size.1.max(1);
            ui.canvas.rows(&Rect::sized(0, 0, size.0 + 1, size.1 + 1), |y, _, row| row.fill(mix(light, frame, (y * 255 / high).clamp(0, 255) as u32)));
            for (at, (button, act)) in [(Button::Close, A::CLOSE), (Button::Maximize, A::MAXIMIZE), (Button::Minimize, A::MINIMIZE)].into_iter().enumerate() {
                let area = Rect::sized(size.0 - 47 - 31 * at as i32, 8, 30, 30);
                ui.hover(&area, 8, act);
                button.draw(ui.canvas, maximized, &area, button.color(front || ui.hot == Some(act)));
                ui.hit(area, act);
            }
            inside(ui, size);
        });
    }
    /// Dasselbe ohne Rahmen und Knöpfe, für Fenster, die nur aus ihrem Inhalt bestehen
    pub fn draw_bare(&mut self, image: &mut Surface, cache: &mut TextCache, color: Color, inside: impl FnOnce(&mut Ui<A>, (i32, i32))) {
        image.set_scale(self.scale);
        let bounds = image.bounds();
        let size = (self.scale.from(bounds.width()), self.scale.from(bounds.height()));
        let fill = readable(self.tint.unwrap_or(color));
        let mut canvas = Canvas::new(image);
        let depths = [self.down, self.spring.map(|spring| spring.0)].into_iter().flatten().map(|act| (act, self.depth(act))).collect();
        let mut ui = Ui { canvas: &mut canvas, cache, hits: Vec::new(), hot: self.hot, down: self.down, depths, lit: self.is_lit(), fill, link: if is_dark() { glowing(fill) } else { fill },
            sheet: mix(tone(CANVAS), tone(SURFACE), 150) };
        inside(&mut ui, size);
        if let Some(menu) = &self.menu {
            menu.draw(&mut ui, size);
        }
        self.hits = ui.hits;
    }
}
impl<A: Acts> Ui<'_, '_, A> {
    /// Das Zeichen des Programms links oben. Dahinter ist bei der Rückgabe Platz.
    pub fn icon(&mut self, strokes: &[Stroke], color: Color) -> i32 {
        let icon = Rect::sized(15, 11, 24, 24);
        self.plate(&icon, 7, (color, 255), (mix(color, 0, 40), 255), Some(Shadow { color, alpha: 80, blur: 6, down: 2 }));
        self.sign(strokes, &icon, 18, WHITE);
        icon.right + 4
    }
    /// Eine Fläche im Fenster
    pub fn panel(&mut self, area: &Rect) {
        self.plate(area, 14, (self.sheet, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 70 } else { 26 }, blur: 8, down: 1 }));
    }
}
/// Teilt `area` in Spalten und Zeilen mit `gap` dazwischen. Was beim Teilen übrig bleibt, verteilt sich.
pub fn grid(area: &Rect, columns: i32, rows: i32, gap: i32) -> Vec<Rect> {
    let mut out = vec![];
    let cut = |from: i32, length: i32, count: i32, at: i32| from + at * (length + gap) / count;
    for row in 0..rows {
        for column in 0..columns {
            out.push(Rect::new(cut(area.left, area.width(), columns, column), cut(area.top, area.height(), rows, row), cut(area.left, area.width(), columns, column + 1) - gap,
                cut(area.top, area.height(), rows, row + 1) - gap));
        }
    }
    out
}
