// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine freie Fläche, die man verschiebt und vergrößert, mit Punktraster dahinter
use crate::{trace::trace, Ui};
use alloc::vec::Vec;
use grafik::{is_dark, mix, theme::CONTROL, tone, Color, Rect, Scale};

/// Welche Stelle links oben liegt, in 1/256 Punkten der Fläche, und wie groß alles ist, in Prozent
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sight {
    pub x: i64,
    pub y: i64,
    pub zoom: i32,
}
pub const LEAST: i32 = 20;
pub const MOST: i32 = 300;
/// Abstand der Punkte im Hintergrund
const DOTS: i32 = 28;

impl Sight {
    /// So viele echte Punkte hat ein Punkt der Fläche, in Prozent.
    pub fn scale(&self, screen: Scale) -> Scale {
        Scale::small(screen.percent() * self.zoom / 100)
    }
    /// Echte Punkte ab der Ecke der Fläche in Punkte der Fläche
    pub fn world(&self, screen: Scale, x: i32, y: i32) -> (i32, i32) {
        let percent = i64::from(self.scale(screen).percent());
        let to = |from: i64, at: i32| (from + i64::from(at) * 25_600 / percent).div_euclid(256) as i32;
        (to(self.x, x), to(self.y, y))
    }
    fn corner(&self, scale: Scale) -> (i32, i32) {
        let to = |value: i64| (value * i64::from(scale.percent())).div_euclid(25_600) as i32;
        (to(self.x), to(self.y))
    }
    /// Ein Bereich der Fläche in Punkten des Fensters
    pub fn place(&self, screen: Scale, pane: &Rect, area: &Rect) -> Rect {
        let scale = self.scale(screen);
        let corner = self.corner(scale);
        let to = |value: i32, corner: i32, from: i32| screen.from(scale.to(value) - corner) + from;
        Rect::new(to(area.left, corner.0, pane.left), to(area.top, corner.1, pane.top), to(area.right, corner.0, pane.left), to(area.bottom, corner.1, pane.top))
    }
    /// Zwischen zwei Lagen, `part` bis 256
    pub fn between(self, to: Sight, part: i64) -> Sight {
        // Vergrößern wirkt gleichmäßig, wenn die Mitte mitläuft.
        let mix = |a: i64, b: i64| a + (b - a) * part / 256;
        Sight { x: mix(self.x, to.x), y: mix(self.y, to.y), zoom: mix(self.zoom.into(), to.zoom.into()) as i32 }
    }
    /// Zeigt `all` ganz in einem Feld dieser Größe, mit Platz für die Werkzeuge.
    pub fn fit(all: &Rect, (wide, high): (i32, i32)) -> Sight {
        let (room_x, room_y) = ((wide - 60).max(50), (high - 130).max(50));
        let zoom = (room_x * 100 / all.width().max(1)).min(room_y * 100 / all.height().max(1)).clamp(LEAST, 120);
        let start = |from: i32, length: i32, room: i32| i64::from(from) * 256 - (i64::from(30 + room / 2) * 25_600 / i64::from(zoom) - i64::from(length) * 128);
        Sight { x: start(all.left, all.width(), room_x), y: start(all.top, all.height(), room_y), zoom }
    }
    /// Um `by`/`of` größer. Die Stelle `at` in echten Punkten ab der Ecke bleibt, wo sie ist.
    pub fn zoomed(self, screen: Scale, by: i32, of: i32, at: (i32, i32)) -> Sight {
        // Feiner als 300 % kann auf einem feinen Bildschirm nichts gezeichnet werden.
        let most = (300 * 100 / screen.percent()).min(MOST);
        let zoom = (self.zoom * by / of).clamp(LEAST, most);
        let zoom = if zoom == self.zoom && by != of { (zoom + if by > of { 1 } else { -1 }).clamp(LEAST, most) } else { zoom };
        let new = Sight { zoom, ..self };
        let (before, after) = (i64::from(self.scale(screen).percent()), i64::from(new.scale(screen).percent()));
        let to = |start: i64, at: i32| start + i64::from(at) * 25_600 / before - i64::from(at) * 25_600 / after;
        Sight { x: to(self.x, at.0), y: to(self.y, at.1), zoom }
    }
}
/// Zeichnet auf der Fläche in `pane`. Zurück kommen ihre Klickstellen, schon für das Fenster umgerechnet.
pub fn stage<A: Copy + PartialEq>(ui: &mut Ui<A>, pane: &Rect, sight: Sight, work: impl FnOnce(&mut Ui<A>)) -> Vec<(Rect, A)> {
    let screen = ui.canvas.scale();
    let scale = sight.scale(screen);
    let corner = sight.corner(scale);
    dots(ui, pane, scale, corner);
    let (hot, down, fill, link, sheet, lit) = (ui.hot, ui.down, ui.fill, ui.link, ui.sheet, ui.lit);
    let mut depths = core::mem::take(&mut ui.depths);
    let mut hits = Vec::new();
    let cache = &mut *ui.cache;
    ui.canvas.zoomed(pane, scale, corner, |canvas| {
        let mut part = Ui { canvas, cache, hits: Vec::new(), hot, down, depths: core::mem::take(&mut depths), lit, fill, link, sheet };
        work(&mut part);
        (hits, depths) = (part.hits, part.depths);
    });
    ui.depths = depths;
    hits.into_iter().map(|(area, act)| (sight.place(screen, pane, &area).meet(pane), act)).filter(|hit| hit.0.width() > 0 && hit.0.height() > 0).collect()
}
fn dots<A: Copy + PartialEq>(ui: &mut Ui<A>, pane: &Rect, scale: Scale, corner: (i32, i32)) {
    let step = i64::from(DOTS * if scale.percent() * 100 / ui.canvas.scale().percent() < 50 { 3 } else { 1 }) * i64::from(scale.percent());
    let (color, area) = (mix(ui.sheet, tone(CONTROL), if is_dark() { 90 } else { 84 }), ui.canvas.scale().rect(pane));
    let wide = ui.canvas.scale().line(1).max(1) as i64 + i64::from(scale.percent() > 90);
    ui.canvas.real().rows(&area, |y, first, row| {
        let y = i64::from(y - area.top + corner.1) * 100;
        if y.rem_euclid(step) >= wide * 100 {
            return;
        }
        // Zum ersten Punkt in der Zeile und dann in ganzen Schritten
        let start = i64::from(first - area.left + corner.0) * 100;
        let mut next = start.div_euclid(step) * step;
        while next < start + row.len() as i64 * 100 {
            for x in 0..wide {
                let at = (next - start).div_euclid(100) + x + i64::from((next - start).rem_euclid(100) > 0);
                if let Some(pixel) = usize::try_from(at).ok().and_then(|at| row.get_mut(at)) {
                    *pixel = color;
                }
            }
            next += step;
        }
    });
}
/// Eine weiche Linie durch vier Punkte, wie ein Stift sie zöge. `points` in halben Punkten, `wide` in 1/256 Punkten
pub fn curve<A: Copy + PartialEq>(ui: &mut Ui<A>, [a, one, two, b]: [(i64, i64); 4], wide: i64, color: Color) {
    let scale = i64::from(ui.canvas.scale().percent());
    let points: Vec<_> = (0..=24i64).map(|t| {
        let u = 24 - t;
        let part = |a: i64, one: i64, two: i64, b: i64| (u * u * u * a + 3 * u * u * t * one + 3 * u * t * t * two + t * t * t * b) * 128 / 13_824 * scale / 100;
        (part(a.0, one.0, two.0, b.0), part(a.1, one.1, two.1, b.1))
    }).collect();
    stroke(ui, &points, wide * scale / 100, color);
}
/// Ein Linienzug in 1/256 echten Punkten
pub fn stroke<A: Copy + PartialEq>(ui: &mut Ui<A>, points: &[(i64, i64)], wide: i64, color: Color) {
    let around = |value: fn(&(i64, i64)) -> i64| (points.iter().map(value).min().unwrap_or(0) - wide, points.iter().map(value).max().unwrap_or(0) + wide);
    let ((left, right), (top, bottom)) = (around(|point| point.0), around(|point| point.1));
    let area = Rect::new((left >> 8) as i32 - 1, (top >> 8) as i32 - 1, (right >> 8) as i32 + 2, (bottom >> 8) as i32 + 2).meet(&ui.canvas.real().visible());
    if !area.is_empty() {
        let points: Vec<_> = points.iter().map(|&point| Some(point)).collect();
        trace(ui.canvas, &area, &points, wide.max(200), color);
    }
}
