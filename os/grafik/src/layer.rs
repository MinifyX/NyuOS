// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine durchsichtige Schicht so groß wie ein Bildschirm, die sich als Ganzes bewegen, verkleinern und ausblenden lässt.
//!
//! Zeichnen kann man nur deckend. Deshalb entsteht sie zweimal, einmal auf Schwarz und einmal auf Weiß: Wo beides gleich ist, deckt sie,
//! und je weiter es auseinanderliegt, desto mehr scheint durch.
use crate::{passage::ONE, Canvas, Color, Pixels, Rect, Surface};
use alloc::{vec, vec::Vec};

pub struct Layer {
    /// Deckkraft oben, die Farben sind schon damit malgenommen.
    image: Surface,
    /// Wo in jeder Zeile etwas ist, ab dem linken Rand
    spans: Vec<(i32, i32)>,
}
/// Wo sie gerade liegt
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Placed {
    /// Mitte, um die herum sie kleiner wird, in echten Punkten
    pub center: (i32, i32),
    /// Größe und Verschiebung, `ONE` ist die eigene Größe und ein echter Punkt.
    pub scale: i64,
    pub shift: (i64, i64),
    pub alpha: u32,
}

/// Alle vier Teile einer Farbe nebeneinander mit Platz zum Malnehmen, und zurück
const PARTS: u64 = 0xff_00ff_00ff_00ff;
fn spread(color: Color) -> u64 {
    (u64::from(color) | u64::from(color) << 24) & PARTS
}
fn joined(parts: u64) -> Color {
    (parts | parts >> 24) as u32
}
/// Alle vier Teile mal `part` von 255, gerundet
fn faded(color: Color, part: u32) -> Color {
    let sum = spread(color) * u64::from(part) + 0x80_0080_0080_0080;
    joined((sum + (sum >> 8 & PARTS)) >> 8 & PARTS)
}
/// Legt eine solche Farbe auf eine deckende.
fn over(under: Color, color: Color) -> Color {
    faded(under & 0xff_ffff, 255 - (color >> 24)) + (color & 0xff_ffff)
}
/// `part` von 256 der zweiten Farbe
fn blend(a: Color, b: Color, part: u32) -> Color {
    joined((spread(a) * u64::from(256 - part) + spread(b) * u64::from(part)) >> 8 & PARTS)
}

impl Layer {
    /// `None`, wenn der Speicher nicht reicht.
    pub fn new(area: Rect) -> Option<Self> {
        let mut image = Surface::new(area.width(), area.height(), 0)?;
        image.set_corner((area.left, area.top));
        let mut spans = Vec::new();
        spans.try_reserve_exact(area.height().max(0) as usize).ok()?;
        spans.resize(area.height().max(0) as usize, (0, 0));
        Some(Layer { image, spans })
    }
    /// Zuerst, was auf Schwarz zu sehen ist, `first` ist die Spalte von `row[0]`.
    pub fn on_black(&mut self, y: i32, first: i32, row: &[Color]) {
        let from = (first - self.image.bounds().left) as usize;
        self.image.row(y)[from..from + row.len()].copy_from_slice(row);
    }
    /// Dann dasselbe auf Weiß.
    pub fn on_white(&mut self, y: i32, first: i32, row: &[Color]) {
        let area = self.image.bounds();
        let from = (first - area.left) as usize;
        let own = self.image.row(y);
        for (pixel, &white) in own[from..from + row.len()].iter_mut().zip(row) {
            let black = *pixel & 0xff_ffff;
            *pixel = black | (255 - (white >> 8 & 255).saturating_sub(black >> 8 & 255)) << 24;
            // Rundet jede Farbe für sich, darf trotzdem keine heller sein als die Deckkraft.
            if *pixel >> 24 == 0 {
                *pixel = 0;
            }
        }
        let start = own.iter().position(|&pixel| pixel != 0).unwrap_or(0);
        let end = own.iter().rposition(|&pixel| pixel != 0).map_or(0, |last| last + 1);
        self.spans[(y - area.top) as usize] = (start as i32, end as i32);
    }
    /// Zeichnet das Stück `area` davon. Nur was in `area` liegt, gehört dazu, auch wenn es sich bewegt. `within` sagt für jede Zeile, von wo bis wo.
    pub fn draw(&self, canvas: &mut Canvas, area: &Rect, at: &Placed, within: impl Fn(i32) -> (i32, i32)) {
        let (all, alpha) = (self.image.bounds(), at.alpha.min(255));
        let area = area.meet(&all);
        if alpha == 0 || area.is_empty() || at.scale <= 0 {
            return;
        }
        let canvas = &mut canvas.real();
        let canvas = &mut canvas.clipped(&area);
        // Stelle im Bild zu einem Punkt auf dem Bildschirm, in 1/256
        let back = |place: i32, center: i32, shift: i64| (((i64::from(place - center) * 2 + 1) * ONE / 2 - shift) * 256 / at.scale + i64::from(center) * 256 - 128) as i32;
        // Und umgekehrt, großzügig gerundet
        let forth = |place: i32, center: i32, shift: i64| ((i64::from(place - center) * at.scale + shift) >> 16) as i32 + center;
        let still = at.scale == ONE && at.shift.0 % ONE == 0;
        let whole = (at.shift.0 / ONE) as i32;
        let columns: Vec<(u32, u32)> = if still { Vec::new() } else {
            (area.left..area.right).map(|x| {
                let place = back(x, at.center.0, at.shift.0).clamp(area.left * 256, (area.right - 1) * 256) - all.left * 256;
                ((place >> 8) as u32, (place & 255) as u32)
            }).collect()
        };
        let mut line = vec![0; all.width() as usize + 1];
        let visible = canvas.visible();
        for y in visible.top.max(area.top)..visible.bottom.min(area.bottom) {
            let place = back(y, at.center.1, at.shift.1);
            let (top, part) = (place >> 8, (place & 255) as u32);
            let rows = [top, top + 1].map(|row| if (area.top..area.bottom).contains(&row) { Some((row, self.spans[(row - all.top) as usize])) } else { None });
            let rows = rows.map(|row| row.filter(|(_, span)| span.0 < span.1));
            let Some((start, end)) = rows.iter().flatten().map(|row| row.1).reduce(|a, b| (a.0.min(b.0), a.1.max(b.1))) else { continue };
            let (left, right) = within(y);
            let edge = |place: i32| if still { place + all.left + whole } else { forth(place + all.left, at.center.0, at.shift.0) };
            let (left, right) = (left.max(edge(start) - 2 * i32::from(!still)).max(area.left), right.min(edge(end) + 2 * i32::from(!still)).min(area.right));
            if left >= right {
                continue;
            }
            // Liegt die Zeile genau auf einer eigenen, braucht es nichts zu mischen.
            let (start, end) = (start as usize, end as usize);
            let own = match rows {
                [Some((row, _)), _] if part == 0 => self.image.read(row),
                _ => {
                    let [above, below] = rows.map(|row| row.map(|row| &self.image.read(row.0)[start..end]));
                    // Daneben liest nur noch der Nachbar.
                    line[start.saturating_sub(2)..start].fill(0);
                    let past = (end + 2).min(line.len());
                    line[end..past].fill(0);
                    let into = &mut line[start..end];
                    match (above, below) {
                        (Some(above), Some(below)) => into.iter_mut().zip(above.iter().zip(below)).for_each(|(pixel, (&a, &b))| *pixel = if a == b { a } else { blend(a, b, part) }),
                        (Some(one), None) => into.iter_mut().zip(one).for_each(|(pixel, &a)| *pixel = blend(a, 0, part)),
                        (None, Some(one)) => into.iter_mut().zip(one).for_each(|(pixel, &b)| *pixel = blend(0, b, part)),
                        (None, None) => {}
                    }
                    &line[..]
                }
            };
            let lay = |pixel: &mut Color, color: Color| match color >> 24 {
                0 => {}
                255 if alpha == 255 => *pixel = color & 0xff_ffff,
                _ => *pixel = over(*pixel, if alpha == 255 { color } else { faded(color, alpha) }),
            };
            canvas.rows(&Rect::new(left, y, right, y + 1), |_, first, row| {
                if still {
                    let from = first - all.left - whole;
                    return row.iter_mut().zip(from..).for_each(|(pixel, at)| if let Some(&color) = usize::try_from(at).ok().and_then(|at| own.get(at)) { lay(pixel, color) });
                }
                for (pixel, &(column, part)) in row.iter_mut().zip(&columns[(first - area.left) as usize..]) {
                    let column = column as usize;
                    // Weiter als zwei Punkte neben der Zeile steht noch, was vorher darin war.
                    if column + 1 < start || column >= end {
                        continue;
                    }
                    let (a, b) = (own[column], own.get(column + 1).copied().unwrap_or(0));
                    lay(pixel, if a == b { a } else { blend(a, b, part) });
                }
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mix;

    const SIZE: (i32, i32) = (300, 200);
    fn draw(canvas: &mut Canvas) {
        canvas.rounded(&Rect::new(40, 30, 200, 150), 14, 0x3366aa);
        canvas.blend(&Rect::new(150, 100, 280, 190), 0xff8020, 90);
    }
    fn layer() -> Layer {
        let mut layer = Layer::new(Rect::sized(0, 0, SIZE.0, SIZE.1)).unwrap();
        for (white, ground) in [(false, 0), (true, 0xff_ffff)] {
            let mut image = Surface::new(SIZE.0, SIZE.1, ground).unwrap();
            draw(&mut Canvas::new(&mut image));
            (0..SIZE.1).for_each(|y| if white { layer.on_white(y, 0, image.read(y)) } else { layer.on_black(y, 0, image.read(y)) });
        }
        layer
    }
    const OWN: Placed = Placed { center: (150, 100), scale: ONE, shift: (0, 0), alpha: 255 };
    fn shown(at: &Placed, within: (i32, i32)) -> Surface {
        let mut image = Surface::new(SIZE.0, SIZE.1, 0x40a060).unwrap();
        layer().draw(&mut Canvas::new(&mut image), &Rect::sized(0, 0, SIZE.0, SIZE.1), at, |_| within);
        image
    }
    fn near(a: Color, b: Color, by: u32) -> bool {
        [0, 8, 16].iter().all(|&shift| (a >> shift & 255).abs_diff(b >> shift & 255) <= by)
    }
    /// An ihrem Platz sieht sie aus wie direkt gezeichnet, auf jedem Grund.
    #[test]
    fn looks_like_drawn() {
        let mut wanted = Surface::new(SIZE.0, SIZE.1, 0x40a060).unwrap();
        draw(&mut Canvas::new(&mut wanted));
        let found = shown(&OWN, (0, SIZE.0));
        for y in 0..SIZE.1 {
            assert!(found.read(y).iter().zip(wanted.read(y)).all(|(&a, &b)| near(a, b, 2)), "Zeile {y}");
        }
        let half = shown(&Placed { alpha: 128, ..OWN }, (0, SIZE.0));
        assert!(near(half.read(80)[80], mix(0x40a060, 0x3366aa, 128), 2));
        // Verschoben um ganze Punkte ist es dasselbe Bild woanders.
        let moved = shown(&Placed { shift: (7 * ONE, -5 * ONE), ..OWN }, (0, SIZE.0));
        assert!((10..180).all(|y| (10..280).all(|x| moved.read(y)[x + 7] == found.read(y + 5)[x])));
        // Nur ein Teil jeder Zeile
        let cut = shown(&OWN, (60, 70));
        assert!((0..300).all(|x| cut.read(80)[x] == if (60..70).contains(&x) { 0x3366aa } else { 0x40a060 }));
    }
    /// Kleiner rückt alles zur Mitte, und fast in eigener Größe springt nichts.
    #[test]
    fn shrinks_to_the_middle() {
        let small = shown(&Placed { scale: ONE / 2, ..OWN }, (0, SIZE.0));
        assert!(small.read(90)[100] == 0x3366aa && small.read(90)[90] == 0x40a060 && small.read(60)[100] == 0x40a060);
        assert!(small.read(20).iter().all(|&color| color == 0x40a060));
        let (own, almost) = (shown(&OWN, (0, SIZE.0)), shown(&Placed { scale: ONE - 8, shift: (0, 5), ..OWN }, (0, SIZE.0)));
        for y in 0..SIZE.1 {
            assert!(own.read(y).iter().zip(almost.read(y)).all(|(&a, &b)| near(a, b, 6)), "Zeile {y}");
        }
    }
}
