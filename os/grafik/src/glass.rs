// SPDX-License-Identifier: GPL-2.0-or-later
//! Sperr- und Anmeldebild: der Ring aus Milchglas über dem Hintergrund und der Schleier, auf dem die Schrift lesbar bleibt.
use crate::{logo::{angle, around, beneath, length, TURN}, mix, passage::{Arc, Hue}, pointer::rainbow, Canvas, Color, Path, Rect, Surface};
use alloc::{vec, vec::Vec};

/// Der Hintergrund stark weichgezeichnet. Ein Punkt steht für vier mal vier, mehr sieht man ihm nicht an.
pub struct Soft {
    width: usize,
    height: usize,
    pixels: Vec<Color>,
}
const PART: usize = 4;
impl Soft {
    /// `None`, wenn der Speicher nicht reicht.
    pub fn new(image: &Surface) -> Option<Self> {
        let whole = image.bounds();
        let (width, height) = ((whole.right as usize).div_ceil(PART), (whole.bottom as usize).div_ceil(PART));
        // So viele Nachbarn auf jeder Seite zählen.
        let reach = ((height + 27) / 54).max(1);
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width * height).ok()?;
        for y in 0..height {
            let rows = (y * PART..((y + 1) * PART).min(whole.bottom as usize)).map(|y| image.read(y as i32));
            pixels.extend((0..width).map(|x| {
                let (mut sums, mut count) = ([0; 3], 0);
                for &color in rows.clone().flat_map(|row| &row[x * PART..((x + 1) * PART).min(row.len())]) {
                    count += 1;
                    (0..3).for_each(|i| sums[i] += color >> (8 * i) & 255);
                }
                (0..3).map(|i| sums[i] / count << (8 * i)).sum::<Color>()
            }));
        }
        let mut soft = Soft { width, height, pixels };
        // Dreimal der Durchschnitt der Nachbarn kommt einer Glockenkurve sehr nahe.
        let mut line = vec![0; width.max(height)];
        for _ in 0..3 {
            for y in 0..height {
                average(&mut soft.pixels, y * width, 1, &mut line[..width], reach);
            }
            for x in 0..width {
                average(&mut soft.pixels, x, width, &mut line[..height], reach);
            }
        }
        Some(soft)
    }
    /// Eine Fläche aus Milchglas: der weichgezeichnete Grund, darauf `tint` mit so viel von 255 und ein Rand.
    pub fn pane(&self, canvas: &mut Canvas, area: &Rect, radius: i32, tint: (Color, u32), edge: (Color, u32, i32)) {
        let scale = canvas.scale();
        let (area, radius, line) = (scale.rect(area), scale.size(radius), scale.line(edge.2));
        canvas.real().strips(&area, |canvas| self.pane_strip(canvas, &area, radius, line, tint, (edge.0, edge.1)));
    }
    fn pane_strip(&self, canvas: &mut Canvas, area: &Rect, radius: i32, line: i32, tint: (Color, u32), edge: (Color, u32)) {
        let seen = canvas.visible();
        let [outer, inner] = [0, line].map(|line| {
            let mut path = Path::default();
            path.rounded(area.grown(-line), radius - line, radius - line);
            path.fill(&seen)
        });
        canvas.rows(&outer.bounds, |y, first, row| {
            let cover = &outer.row(y)[(first - outer.bounds.left) as usize..];
            for ((x, pixel), &all) in (first..).zip(row).zip(cover) {
                if all == 0 {
                    continue;
                }
                let own = if inner.bounds.contains(x, y) { u32::from(inner.row(y)[(x - inner.bounds.left) as usize]) } else { 0 };
                let glass = mix(self.at(x, y), tint.0, tint.1);
                *pixel = mix(*pixel, mix(glass, edge.0, u32::from(all).saturating_sub(own) * edge.1 / 255), all.into());
            }
        });
    }
    /// Farbe an einem Punkt des ganzen Bilds, zwischen den Nachbarn gemischt
    fn at(&self, x: i32, y: i32) -> Color {
        let place = |at: i32, most: usize| {
            let eighths = (2 * at + 1 - PART as i32).max(0) as usize;
            ((eighths / 8).min(most - 1), (eighths / 8 + 1).min(most - 1), (eighths % 8 * 32) as u32)
        };
        let ((left, right, across), (top, bottom, down)) = (place(x, self.width), place(y, self.height));
        let row = |y: usize| {
            let row = &self.pixels[y * self.width..][..self.width];
            blend(row[left], row[right], across)
        };
        blend(row(top), row(bottom), down)
    }
}
/// `part` von 256 der zweiten Farbe, alle drei Teile auf einmal
pub(crate) fn blend(a: Color, b: Color, part: u32) -> Color {
    let both = |mask: u32| ((a & mask) * (256 - part) + (b & mask) * part) >> 8 & mask;
    both(0xff00ff) | (((a >> 8 & 0xff) * (256 - part) + (b >> 8 & 0xff) * part) & 0xff00)
}
/// Jeder Punkt einer Zeile oder Spalte wird der Durchschnitt aus sich und `reach` Nachbarn auf jeder Seite.
pub(crate) fn average(pixels: &mut [Color], first: usize, step: usize, line: &mut [Color], reach: usize) {
    let last = line.len() - 1;
    line.iter_mut().enumerate().for_each(|(i, color)| *color = pixels[first + i * step]);
    // Alle drei Farben in einer Zahl, je 21 Bit
    let parts = |color: Color| u64::from(color & 255) | u64::from(color >> 8 & 255) << 21 | u64::from(color >> 16 & 255) << 42;
    let whole = 2 * reach as u64 + 1;
    // Teilen kostet viel mehr als Malnehmen. Bis 8 Bit je Farbe und 257 Nachbarn kommt genau dasselbe heraus.
    let share = (1 << 32) / whole + 1;
    let mut sums = (0..whole as usize).map(|i| parts(line[i.saturating_sub(reach).min(last)])).sum::<u64>();
    for i in 0..=last {
        let part = |shift: u32| (((sums >> shift & 0x1f_ffff) + whole / 2) * share >> 32) as u32;
        pixels[first + i * step] = part(42) << 16 | part(21) << 8 | part(0);
        sums = sums + parts(line[(i + reach + 1).min(last)]) - parts(line[i.saturating_sub(reach)]);
    }
}

/// Wo der Ring liegt, in echten Punkten
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct GlassRing {
    pub center: (i32, i32),
    pub radius: i32,
    /// Halbe Dicke in Tausendsteln des Halbmessers
    pub thick: i32,
    /// Das Glas steht immer gleich, nur die Farbe darin bewegt sich.
    pub arc: Arc,
}
impl GlassRing {
    /// Wie im Zeichen von NyuOS
    pub const THICK: i32 = 146;
    /// Um das Profilbild
    pub const THIN: i32 = 62;
    fn half(&self, radius: i64) -> i64 {
        radius * i64::from(self.thick) / 1000
    }
    pub fn area(&self) -> Rect {
        let reach = self.radius + self.half(self.radius.into()) as i32 + 2;
        Rect::new(self.center.0 - reach, self.center.1 - reach, self.center.0 + reach, self.center.1 + reach)
    }
    /// `light`: auf einem hellen Bild ist das Glas heller. `amount` von 255 blendet alles ein.
    pub fn draw(&self, canvas: &mut Canvas, soft: &Soft, light: bool, amount: u32) {
        let fine = |value: i32| i64::from(value) * 256;
        self.draw_at(canvas, soft, light, amount, (fine(self.center.0), fine(self.center.1)), fine(self.radius));
    }
    /// Dasselbe an einer anderen Stelle und in einer anderen Größe, in 1/256 echten Punkten, damit er weich wandert.
    pub fn draw_at(&self, canvas: &mut Canvas, soft: &Soft, light: bool, amount: u32, center: (i64, i64), radius: i64) {
        if amount == 0 || radius < 256 {
            return;
        }
        // Dazwischen ändern sich Glas und Farbe so wenig, dass ein gerader Verlauf reicht.
        let step = if radius > 300 * 256 { 16 } else { 8 };
        let half = self.half(radius);
        let (glass, edge) = if light { (107, 230) } else { (43, 128) };
        let line = (radius / 200).max(256);
        // Der helle Teil reicht rundherum, bis auf 98 Grad um den bunten in Ruhe. Dünn schließt er sich.
        let closed = i64::from((Self::THICK - self.thick) * 100 / (Self::THICK - Self::THIN)).clamp(0, 100);
        let dark = (TURN * 94 * (100 - closed) / 36_000, TURN * (26_200 + 98 * closed) / 36_000);
        let glass_only = self.arc.length <= 0;
        let bright = (self.arc.from.rem_euclid(TURN), self.arc.length.clamp(1, TURN));
        let colors = self.arc.colors();
        let tone = |along: i64| if let Hue::Only(color) = self.arc.hue { color } else { rainbow(along * colors / bright.1) };
        // `around` ist auf zwei Tausendstel genau. Bei einem so großen Ring gäbe das einen Knick an den runden Enden.
        let tips = |(from, whole): (i64, i64)| [from, from + whole].map(|at| {
            let (x, y) = around(at, radius);
            let far = length(x, y).max(1);
            (x * radius / far, y * radius / far)
        });
        let (dark_tips, bright_tips) = (tips(dark), tips(bright));
        let (inner, outer) = (radius - half, radius + half);
        let (inside, outside) = ((inner - 512).max(0).pow(2), (outer + 512).pow(2));
        // Dazwischen gibt es weder Kante noch hellen Rand.
        let solid = (inner + line + 256).pow(2)..(outer - line - 256).max(0).pow(2);
        let cover = |distance: i64| (128 + distance).clamp(0, 255) as u32;
        // So weit reicht ein rundes Ende höchstens über seinen Winkel hinaus, dazu die Ungenauigkeit von `angle`. Kreisumfang durch Halbmesser: 6,28
        let cap = half * TURN * 100 / (radius * 628) + 400;
        let within = |at: i64, arc: (i64, i64), more: i64| arc.1 >= TURN || {
            let along = (at - arc.0).rem_euclid(TURN);
            along >= more && along <= arc.1 - more
        };
        let clear = |at: i64, arc: (i64, i64)| arc.1 < TURN && {
            let along = (at - arc.0).rem_euclid(TURN);
            along > arc.1 + cap && along < TURN - cap
        };
        let rainbow_at = |at: i64| tone((at - bright.0).rem_euclid(TURN));
        let reach = outer + 512;
        let area = Rect::new(((center.0 - reach) >> 8) as i32, ((center.1 - reach) >> 8) as i32, ((center.0 + reach) >> 8) as i32 + 1, ((center.1 + reach) >> 8) as i32 + 1);
        canvas.real().rows(&area, |row_y, first, row| {
            let y = i64::from(row_y) * 256 + 128 - center.1;
            let place = |column: i32| i64::from(column) * 256 + 128 - center.0;
            let last = first + row.len() as i32;
            let mut done = i32::MIN;
            // Außen herum und in der Mitte ist nichts.
            let wide = |square: i64| if square > y * y { ((square - y * y) as u64).isqrt() as i64 } else { -1 };
            let (far, near) = (wide(outside), wide(inside));
            let at = |x: i64| ((x + center.0) >> 8) as i32;
            let parts = if near < 0 { [(at(-far), at(far) + 1), (0, 0)] } else { [(at(-far), at(-near) + 1), (at(near), at(far) + 1)] };
            for (from, to) in parts {
                // Die Stücke liegen immer gleich, auch wenn nur ein Teil neu gezeichnet wird. Sonst sähe man seine Kanten.
                let from = from.max(done);
                done = to;
                let mut column = from + (first - from).max(0) / step * step;
                // Winkel und Farbe am Ende eines Stücks gelten auch für den Anfang des nächsten.
                let mut known = (angle(place(column), y), None);
                while column < to.min(last) {
                    let next = (column + step).min(to);
                    let (x, x2) = (place(column), place(next));
                    let (at, at2) = (known.0, angle(x2, y));
                    let (left, right) = (column.max(first), next.clamp(first, last));
                    let (skipped, block) = (i64::from(left - column), &mut row[(left - first) as usize..(right.max(left) - first) as usize]);
                    // Liegt das ganze Stück im Bunten oder im Glas, weit weg von allen Enden?
                    let bright_here = !glass_only && [at, at2].iter().all(|&at| within(at, bright, 0)) && {
                        let [a, b] = [at, at2].map(|at| (at - bright.0).rem_euclid(TURN));
                        (a - b).abs() < TURN / 16
                    };
                    let glass_here = !bright_here && [at, at2].iter().all(|&at| (glass_only || clear(at, bright)) && within(at, dark, 0)) && (at - at2).abs() < TURN / 16;
                    if (bright_here || glass_here) && next - column == step {
                        let color = |column: i32, at: i64| {
                            let back = soft.at(column, row_y);
                            if bright_here { mix(back, rainbow_at(at), 200) } else { mix(back, 0xffffff, glass) }
                        };
                        let (a, b) = (known.1.filter(|known: &(bool, Color)| known.0 == bright_here).map_or_else(|| color(column, at), |(_, color)| color), color(next, at2));
                        known = (at2, Some((bright_here, b)));
                        let whole = [x, x2].iter().all(|x| solid.contains(&(x * x + y * y)));
                        let lane = |i: i64| blend(a, b, i as u32 * (256 / step as u32));
                        if whole {
                            for (i, pixel) in (skipped..).zip(block) {
                                *pixel = if amount == 255 { lane(i) } else { mix(*pixel, lane(i), amount) };
                            }
                            column = next;
                            continue;
                        }
                        for (i, pixel) in (skipped..).zip(block) {
                            let own = lane(i);
                            let x = x + i * 256;
                            let square = x * x + y * y;
                            // Nahe an der Kante stimmt das ohne Wurzel auf ein Hundertstel.
                            let near = ((outer * outer - square) / (2 * outer)).min((square - inner * inner) / (2 * inner));
                            let over = cover(near);
                            let own = if bright_here { own } else { mix(own, 0xffffff, (over - cover(near - line).min(over)) * edge / 255) };
                            *pixel = mix(*pixel, own, over * amount / 255);
                        }
                        column = next;
                        continue;
                    }
                    known = (at2, None);
                    for (i, pixel) in (skipped..).zip(block) {
                        let x = x + i * 256;
                        let square = x * x + y * y;
                        if square < inside || square > outside {
                            continue;
                        }
                        let (at, middle) = (angle(x, y), (length(x, y) - radius).abs());
                        let distance = |arc: (i64, i64), tips: [(i64, i64); 2]| {
                            let along = (at - arc.0).rem_euclid(TURN);
                            if along <= arc.1 {
                                return (middle, along);
                            }
                            let [start, end] = tips.map(|tip| length(x - tip.0, y - tip.1));
                            if start < end { (start, 0) } else { (end, arc.1) }
                        };
                        let here = column + i as i32;
                        let (near, along) = distance(bright, bright_tips);
                        let over_bright = if glass_only { 0 } else { cover(half - near) };
                        let over = cover(half - distance(dark, dark_tips).0);
                        if over > 0 && over_bright < 255 {
                            let rim = over - cover(half - line - distance(dark, dark_tips).0).min(over);
                            let color = mix(mix(soft.at(here, row_y), 0xffffff, glass), 0xffffff, rim * edge / 255);
                            *pixel = mix(*pixel, color, beneath(over, over_bright) * amount / 255);
                        }
                        if over_bright > 0 {
                            let color = mix(soft.at(here, row_y), tone(along), 200);
                            *pixel = mix(*pixel, color, over_bright * amount / 255);
                        }
                    }
                    column = next;
                }
            }
        });
    }
}

/// Nimmt dem Bild hinter der Schrift die Unruhe. Alles in echten Punkten, Stärken von 255
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Veil {
    /// Bis `inner` voll, bei `outer` vorbei
    Around { center: (i32, i32), inner: i32, outer: i32, strength: u32 },
    /// Von links bis `inner` voll, bei `outer` vorbei
    Left { inner: i32, outer: i32, strength: u32 },
    All { strength: u32 },
}
/// Volle Stärke in 256steln
const FULL: u32 = 255 * 256;
impl Veil {
    /// Bis `FULL`
    fn at(&self, x: i32, y: i32) -> u32 {
        let (distance, inner, outer, strength) = match *self {
            Veil::Around { center, inner, outer, strength } => {
                let (x, y) = (i64::from(x - center.0), i64::from(y - center.1));
                (((x * x + y * y) as u64).isqrt() as i32, inner, outer, strength)
            }
            Veil::Left { inner, outer, strength } => (x, inner, outer, strength),
            Veil::All { strength } => return strength * 256,
        };
        let part = (i64::from(distance - inner) * 1024 / i64::from((outer - inner).max(1))).clamp(0, 1024);
        let rest = 1024 - part * part * (3 * 1024 - 2 * part) / (1024 * 1024);
        strength * rest as u32 / 4
    }
    /// Mehrere übereinander in einem Durchgang, denn jeder geht über das ganze Bild.
    pub fn draw(veils: &[Veil], canvas: &mut Canvas, color: Color) {
        /// Dazwischen ist der Verlauf so gut wie gerade.
        const STEP: i32 = 8;
        let area = canvas.real().visible();
        canvas.real().rows(&area, |y, first, row| {
            let at = |x: i32| FULL - veils.iter().fold(FULL, |clear, veil| clear * (FULL - veil.at(x, y)) / FULL);
            let mut left = at(first);
            for (piece, x) in row.chunks_mut(STEP as usize).zip((first..).step_by(STEP as usize)) {
                let right = at(x + STEP);
                if left != 0 || right != 0 {
                    for (i, pixel) in piece.iter_mut().enumerate() {
                        let strength = (left * (STEP as u32 - i as u32) + right * i as u32) / STEP as u32;
                        // Ein festes Muster verteilt, was beim Runden übrig bleibt. Sonst sähe man Stufen.
                        let noise = ((x + i as i32) as u32 * 97 ^ y as u32 * 57).wrapping_mul(0x9e37_79b1) >> 24;
                        *pixel = mix(*pixel, color, (strength + noise) >> 8);
                    }
                }
                left = right;
            }
        });
    }
}

/// Ist das Bild in diesem Bereich eher hell? Danach richtet sich die Farbe der Schrift.
pub fn is_light(image: &Surface, area: &Rect) -> bool {
    is_above(image, area, 140)
}
pub(crate) fn is_above(image: &Surface, area: &Rect, limit: u64) -> bool {
    let area = area.meet(&image.bounds());
    let (mut sum, mut count) = (0u64, 0u64);
    for y in (area.top..area.bottom).step_by(8) {
        for &color in image.span(y, area.left, area.right).iter().step_by(8) {
            sum += u64::from((color >> 16 & 255) * 54 + (color >> 8 & 255) * 183 + (color & 255) * 19);
            count += 1;
        }
    }
    sum > count * 256 * limit
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Pixels;

    fn picture(width: i32, height: i32, color: impl Fn(i32, i32) -> Color) -> Surface {
        let mut image = Surface::new(width, height, 0).unwrap();
        for y in 0..height {
            image.row(y).iter_mut().zip(0..).for_each(|(pixel, x)| *pixel = color(x, y));
        }
        image
    }
    /// Eine Fläche bleibt genau, wie sie ist, eine Kante wird weich, ungerade Größen gehen auch.
    #[test]
    fn softens() {
        for (width, height) in [(1, 1), (5, 3), (320, 200), (333, 201)] {
            let soft = Soft::new(&picture(width, height, |_, _| 0x8040c0)).unwrap();
            assert!((0..height).all(|y| (0..width).all(|x| soft.at(x, y) == 0x8040c0)), "{width}x{height}");
        }
        let soft = Soft::new(&picture(640, 400, |x, _| if x < 320 { 0 } else { 0xffffff })).unwrap();
        let row: Vec<_> = (0..640).map(|x| soft.at(x, 200) & 255).collect();
        assert!(row[0] == 0 && row[639] == 255 && row.is_sorted() && (100..156).contains(&row[320]));
        assert!(row.windows(2).all(|two| two[1] - two[0] < 24));
    }
    /// Der Ring ist an der richtigen Stelle offen, und das Bunte liegt, wo es soll. Ganz bunt ist er ohne Lücke und ohne Kante.
    #[test]
    fn ring_opens() {
        let image = picture(400, 400, |_, _| 0x203040);
        let soft = Soft::new(&image).unwrap();
        let shown = |arc: Arc, amount: u32| {
            let mut shown = picture(400, 400, |_, _| 0x203040);
            GlassRing { center: (200, 200), radius: 150, thick: GlassRing::THICK, arc }.draw(&mut Canvas::new(&mut shown), &soft, false, amount);
            shown
        };
        let at = |shown: &Surface, degrees: i64| {
            let (x, y) = around(degrees * TURN / 360, 150);
            shown.read(200 + y as i32)[(200 + x) as usize]
        };
        let gray = |color: Color| (color >> 16 & 255).abs_diff(color & 255);
        let rest = shown(Arc::REST, 255);
        assert!(gray(at(&rest, 35)) > 60 && gray(at(&rest, 55)) > 30, "bunt");
        assert!([95, 180, 270, 350].iter().all(|&degrees| gray(at(&rest, degrees)) < 40 && at(&rest, degrees) != 0x203040), "Glas");
        assert!([5, 80].iter().all(|&degrees| at(&rest, degrees) == 0x203040), "offen");
        assert!(rest.read(200)[200] == 0x203040 && rest.read(0)[0] == 0x203040);
        let half = shown(Arc { from: TURN / 2, length: TURN / 2, hue: Hue::Spread }, 255);
        assert!(gray(at(&half, 200)) > 60 && at(&half, 140) == at(&rest, 140) && at(&half, 45) == 0x203040);
        // Rundherum bunt, und nirgends ändert es sich schnell.
        for from in [0, TURN / 3, TURN - 1] {
            let whole = shown(Arc { from, length: TURN, hue: Hue::Spread }, 255);
            let around: Vec<_> = (0..=720).map(|half| { let (x, y) = around(half * TURN / 720, 150); whole.read(200 + y as i32)[(200 + x) as usize] }).collect();
            assert!(around.windows(2).all(|two| [0, 8, 16].iter().all(|&shift| (two[0] >> shift & 255).abs_diff(two[1] >> shift & 255) < 16)), "Kante bei {from}");
            assert!(around.iter().all(|&color| color != 0x203040));
        }
        let gone = shown(Arc::REST, 0);
        assert!((0..400).all(|y| gone.read(y).iter().all(|&color| color == 0x203040)));
    }
    /// Ein neu gezeichneter Teil passt genau in das Bild von vorher, egal wo er anfängt und aufhört.
    #[test]
    fn ring_has_no_seams() {
        let soft = Soft::new(&picture(400, 400, |x, y| (x as u32 / 2) << 16 | (y as u32 / 2) << 8 | 0x70)).unwrap();
        let shown = |left: i32, right: i32, arc: Arc| {
            let mut shown = picture(400, 400, |_, _| 0x506070);
            GlassRing { center: (200, 200), radius: 130, thick: GlassRing::THICK, arc }.draw(&mut Canvas::new(&mut shown).clipped(&Rect::new(left, 0, right, 400)), &soft, false, 255);
            shown
        };
        for arc in [Arc::REST, Arc { from: TURN / 5, length: TURN * 2 / 3, hue: Hue::Spread }, Arc { from: 0, length: TURN, hue: Hue::Spread }] {
            let whole = shown(0, 400, arc);
            for (left, right) in [(203, 400), (61, 214), (300, 307), (75, 76)] {
                let part = shown(left, right, arc);
                for y in 0..400 {
                    for x in left as usize..right as usize {
                        let (a, b) = (whole.read(y)[x], part.read(y)[x]);
                        assert!(a == b, "{arc:?} {x}, {y}: {a:06x} {b:06x}");
                    }
                }
            }
        }
    }
    #[test]
    fn veils_end() {
        for veil in [Veil::Around { center: (100, 100), inner: 20, outer: 90, strength: 200 }, Veil::Left { inner: 30, outer: 150, strength: 200 }] {
            let mut image = picture(200, 200, |_, _| 0xffffff);
            Veil::draw(&[veil], &mut Canvas::new(&mut image), 0);
            let row: Vec<_> = image.read(100).iter().map(|color| color & 255).collect();
            assert!(row[199] == 255 && row[if matches!(veil, Veil::Left { .. }) { 5 } else { 100 }] < 60, "{row:?}");
        }
        // Zwei auf einmal sind so stark wie nacheinander.
        let mut image = picture(64, 1, |_, _| 0xffffff);
        Veil::draw(&[Veil::All { strength: 128 }, Veil::All { strength: 128 }], &mut Canvas::new(&mut image), 0);
        assert!(image.read(0).iter().all(|color| (60..68).contains(&(color & 255))));
        assert!(is_light(&picture(64, 64, |_, _| 0xf0f0f0), &Rect::new(0, 0, 64, 64)) && !is_light(&picture(64, 64, |_, _| 0x1a2050), &Rect::new(0, 0, 64, 64)));
    }
}
