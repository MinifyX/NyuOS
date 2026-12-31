// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie stark eine Form jeden Punkt bedeckt, und wie sie damit aufs Bild kommt. Stellen zählen in 1/256 Punkten.
use alloc::{vec, vec::Vec};
use grafik::{mix, plate::root, Color, Path, Pixels, Rect, Surface};

pub type Place = (i32, i32);
pub struct Cover {
    pub area: Rect,
    pub values: Vec<u8>,
}
/// Was diese Stellen mit `wide` Dicke ringsum höchstens berühren
pub fn around(points: &[Place], wide: i32) -> Rect {
    let by = wide / 2 + 256;
    let side = |pick: fn(&Place) -> i32| (points.iter().map(pick).min().unwrap_or(0) - by >> 8, (points.iter().map(pick).max().unwrap_or(0) + by >> 8) + 1);
    let ((left, right), (top, bottom)) = (side(|p| p.0), side(|p| p.1));
    Rect::new(left, top, right, bottom)
}
impl Cover {
    pub fn new(area: Rect) -> Self {
        Cover { area, values: vec![0; (area.width().max(0) as usize) * area.height().max(0) as usize] }
    }
    /// Ein Zug mit runden Ecken. Mit `flat` sind seine beiden Enden gerade abgeschnitten.
    pub fn line(&mut self, points: &[Place], wide: i32, flat: bool) {
        let single = [points[0], points[0]];
        let points = if points.len() == 1 { &single[..] } else { points };
        let half = i64::from(wide) / 2;
        let (inner, outer) = ((half - 128).max(0), half + 128);
        // Wohin der Zug an seinen Enden zeigt. Dahinter endet er, auch wenn das nächste Stück runde Ecken hat.
        let end = |from: Place, more: &mut dyn Iterator<Item = &Place>| {
            let far = |to: &Place| (i64::from(to.0 - from.0), i64::from(to.1 - from.1));
            let to = more.map(far).filter(|by| *by != (0, 0)).find(|by| by.0 * by.0 + by.1 * by.1 >= half * half);
            to.map(|by| (i64::from(from.0), i64::from(from.1), by))
        };
        let ends = if flat { [end(points[0], &mut points.iter()), end(points[points.len() - 1], &mut points.iter().rev())] } else { [None; 2] };
        let beyond = |x: i64, y: i64| ends.iter().flatten().any(|&(from_x, from_y, by)| {
            let at = (x - from_x, y - from_y);
            at.0 * by.0 + at.1 * by.1 < 0 && at.0 * at.0 + at.1 * at.1 <= 2 * outer * outer
        });
        for two in points.windows(2) {
            let [a, b] = [two[0], two[1]].map(|p| (i64::from(p.0), i64::from(p.1)));
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let whole = dx * dx + dy * dy;
            let place = around(two, wide).meet(&self.area);
            for y in place.top..place.bottom {
                let row = (y - self.area.top) as usize * self.area.width() as usize;
                for x in place.left..place.right {
                    let from = (i64::from(x) * 256 + 128 - a.0, i64::from(y) * 256 + 128 - a.1);
                    let part = from.0 * dx + from.1 * dy;
                    let part = part.clamp(0, whole);
                    let (x_away, y_away) = if whole == 0 { from } else { (from.0 - dx * part / whole, from.1 - dy * part / whole) };
                    let away = x_away * x_away + y_away * y_away;
                    if away >= outer * outer || flat && beyond(i64::from(x) * 256 + 128, i64::from(y) * 256 + 128) {
                        continue;
                    }
                    let strong = if half >= 128 && away <= inner * inner { 255 } else { (outer - root(away)).clamp(0, 255) as u8 };
                    let cell = &mut self.values[row + (x - self.area.left) as usize];
                    *cell = (*cell).max(strong);
                }
            }
        }
    }
    pub fn path(&mut self, path: Path) {
        let mask = path.fill(&self.area);
        let place = mask.bounds.meet(&self.area);
        for y in place.top..place.bottom {
            let from = &mask.row(y)[(place.left - mask.bounds.left) as usize..];
            let start = (y - self.area.top) as usize * self.area.width() as usize + (place.left - self.area.left) as usize;
            self.values[start..start + place.width() as usize].iter_mut().zip(from).for_each(|(to, &new)| *to = (*to).max(new));
        }
    }
    /// Legt `color` darüber. Als Marker dunkelt sie nur ab, damit man darunter noch lesen kann.
    pub fn put(&self, image: &mut Surface, color: Color, strong: u32, marker: bool) {
        for (y, line) in (self.area.top..).zip(self.values.chunks(self.area.width().max(1) as usize)) {
            let row = &mut image.row(y)[self.area.left as usize..self.area.right as usize];
            for (pixel, &cover) in row.iter_mut().zip(line).filter(|one| *one.1 > 0) {
                let new = if marker { dim(*pixel, color) } else { color };
                *pixel = mix(*pixel, new, u32::from(cover) * strong / 255);
            }
        }
    }
}
/// Beide Farben malgenommen
fn dim(one: Color, other: Color) -> Color {
    [16, 8, 0].iter().fold(0, |all, shift| all | ((one >> shift & 255) * (other >> shift & 255) / 255) << shift)
}
/// Glättet, was die Maus in Sprüngen meldet: Zwischen zwei Stellen liegt immer eine Kurve.
pub fn smooth(points: &[Place]) -> Vec<Place> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let middle = |a: Place, b: Place| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
    let mut out = vec![points[0]];
    let mut from = points[0];
    for at in 1..points.len() - 1 {
        let (grip, to) = (points[at], if at == points.len() - 2 { points[at + 1] } else { middle(points[at], points[at + 1]) });
        let long = (to.0 - from.0).abs().max((to.1 - from.1).abs());
        let parts = i64::from((long / 512 + 1).min(32));
        for part in 1..=parts {
            let left = parts - part;
            let side = |a: i32, b: i32, c: i32| ((left * left * i64::from(a) + 2 * left * part * i64::from(b) + part * part * i64::from(c)) / (parts * parts)) as i32;
            out.push((side(from.0, grip.0, to.0), side(from.1, grip.1, to.1)));
        }
        from = to;
    }
    out
}
/// Der Umriss eines Rechtecks mit runden Ecken
pub fn frame(a: Place, b: Place, radius: i32) -> Vec<Place> {
    let (left, top, right, bottom) = (a.0.min(b.0), a.1.min(b.1), a.0.max(b.0), a.1.max(b.1));
    let radius = radius.min((right - left) / 2).min((bottom - top) / 2);
    let corners = [(right - radius, top + radius, 0), (right - radius, bottom - radius, 1), (left + radius, bottom - radius, 2), (left + radius, top + radius, 3)];
    let mut out = Vec::new();
    for (x, y, turn) in corners {
        for step in 0..=6 {
            let at = grafik::around((turn * 6 + step) * grafik::TURN / 24, radius.into());
            out.push((x + at.0 as i32, y + at.1 as i32));
        }
    }
    out.push(out[0]);
    out
}
