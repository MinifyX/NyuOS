// SPDX-License-Identifier: GPL-2.0-or-later
//! Gefüllte Formen mit weichen Kanten: Schriftzeichen, Ellipsen, abgerundete Ecken.
use crate::{Rect, Scale};
use alloc::{vec, vec::Vec};

/// Koordinaten in 1/256 Punkt
const ONE: i32 = 256;
/// Abtastzeilen je Punkt. Waagerecht wird genau gerechnet.
const STEPS: i32 = 8;

/// Geschlossene Umrisse aus geraden Stücken, y nach unten.
#[derive(Clone, Default)]
pub struct Path {
    edges: Vec<[i32; 4]>,
    start: (i32, i32),
    last: (i32, i32),
}

/// Wie stark jeder Punkt bedeckt ist, 0 bis 255.
pub struct Mask {
    pub bounds: Rect,
    pub cover: Vec<u8>,
}
impl Mask {
    pub fn row(&self, y: i32) -> &[u8] {
        let width = self.bounds.width() as usize;
        let start = (y - self.bounds.top) as usize * width;
        &self.cover[start..start + width]
    }
}

impl Path {
    /// Beginnt einen neuen Umriss. Koordinaten hier und unten in 1/256 Punkt.
    pub fn go(&mut self, x: i32, y: i32) {
        self.close();
        (self.start, self.last) = ((x, y), (x, y));
    }
    pub fn line(&mut self, x: i32, y: i32) {
        // Auch waagerechte: Gedreht zählen sie.
        if (x, y) != self.last {
            self.edges.push([self.last.0, self.last.1, x, y]);
        }
        self.last = (x, y);
    }
    /// Für feine Bildschirme, siehe `Scale`
    pub fn stretch(&mut self, scale: Scale) {
        let to = |value: i32| (i64::from(value) * i64::from(scale.percent()) / 100) as i32;
        self.edges.iter_mut().flatten().for_each(|value| *value = to(*value));
        for point in [&mut self.start, &mut self.last] {
            *point = (to(point.0), to(point.1));
        }
    }
    pub fn close(&mut self) {
        let (x, y) = self.start;
        self.line(x, y);
    }
    /// Kurve mit zwei Zwischenpunkten. Eine mit einem lässt sich genau so ausdrücken.
    pub fn curve(&mut self, a: (i32, i32), b: (i32, i32), end: (i32, i32)) {
        let start = self.last;
        let size = [a, b, end].iter().map(|p| (p.0 - start.0).abs().max((p.1 - start.1).abs())).max();
        let parts = (size.unwrap_or(0) / ONE + 4).min(64) as i64;
        for i in 1..=parts {
            let (t, u) = (i, parts - i);
            let at = |p: [i32; 4]| {
                let [p0, p1, p2, p3] = p.map(i64::from);
                let sum = u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
                (sum / (parts * parts * parts)) as i32
            };
            self.line(at([start.0, a.0, b.0, end.0]), at([start.1, a.1, b.1, end.1]));
        }
    }
    pub fn quad(&mut self, a: (i32, i32), end: (i32, i32)) {
        let start = self.last;
        let near = |p: (i32, i32)| ((p.0 + 2 * a.0) / 3, (p.1 + 2 * a.1) / 3);
        self.curve(near(start), near(end), end);
    }
    pub fn polygon(&mut self, points: impl IntoIterator<Item = (i32, i32)>) {
        for (i, (x, y)) in points.into_iter().enumerate() {
            if i == 0 { self.go(x, y) } else { self.line(x, y) }
        }
        self.close();
    }
    /// Rechteck in ganzen Punkten mit runden Ecken. Halb so breit und hoch gerundet ist
    /// es eine Ellipse.
    pub fn rounded(&mut self, rect: Rect, radius_x: i32, radius_y: i32) {
        self.fine_rounded(rect, radius_x.saturating_mul(ONE), radius_y.saturating_mul(ONE));
    }
    /// Balken mit zwei halbkreisförmigen Enden, auch bei einer ungeraden Zahl von Punkten
    pub fn pill(&mut self, rect: Rect) {
        let radius = rect.width().min(rect.height()).saturating_mul(ONE) / 2;
        self.fine_rounded(rect, radius, radius);
    }
    fn fine_rounded(&mut self, rect: Rect, radius_x: i32, radius_y: i32) {
        let [l, t, r, b] = [rect.left, rect.top, rect.right, rect.bottom].map(|v| v.saturating_mul(ONE));
        let x = radius_x.min((r - l) / 2).max(0);
        let y = radius_y.min((b - t) / 2).max(0);
        // So weit stehen die Zwischenpunkte von der Ecke weg, damit es ein Kreis wird.
        let (kx, ky) = (x - x * 141 / 256, y - y * 141 / 256);
        self.go(l + x, t);
        self.line(r - x, t);
        self.curve((r - kx, t), (r, t + ky), (r, t + y));
        self.line(r, b - y);
        self.curve((r, b - ky), (r - kx, b), (r - x, b));
        self.line(l + x, b);
        self.curve((l + kx, b), (l, b - ky), (l, b - y));
        self.line(l, t + y);
        self.curve((l, t + ky), (l + kx, t), (l + x, t));
        self.close();
    }

    /// Dieselbe Form andersherum: Sie schneidet ein Loch in alles darum.
    pub fn hole(&mut self, rect: Rect, radius_x: i32, radius_y: i32) {
        let mut shape = Path::default();
        shape.rounded(rect, radius_x, radius_y);
        self.close();
        self.edges.extend(shape.edges.iter().map(|&[a, b, c, d]| [c, d, a, b]));
    }

    /// Dieselbe Form an anderer Stelle, gedreht oder verzerrt
    pub fn mapped(mut self, work: impl Fn((i32, i32)) -> (i32, i32)) -> Path {
        self.close();
        for edge in &mut self.edges {
            let (from, to) = (work((edge[0], edge[1])), work((edge[2], edge[3])));
            *edge = [from.0, from.1, to.0, to.1];
        }
        (self.start, self.last) = (work(self.start), work(self.last));
        self
    }
    /// Jeder Umriss als Folge seiner Ecken, zum Weitergeben an etwas, das selbst füllt
    pub fn figures(&self) -> Vec<Vec<(i32, i32)>> {
        let mut all: Vec<Vec<(i32, i32)>> = Vec::new();
        for &[a, b, c, d] in &self.edges {
            match all.last_mut().filter(|figure| figure.last() == Some(&(a, b))) {
                Some(figure) => figure.push((c, d)),
                // Bei einem Loch kommen die Stücke von hinten nach vorn.
                None => match all.last_mut().filter(|figure| figure.first() == Some(&(c, d)) && figure.last() != Some(&(c, d))) {
                    Some(figure) => figure.insert(0, (a, b)),
                    None => all.push(vec![(a, b), (c, d)]),
                },
            }
        }
        all
    }
    /// So viele Abtastzeilen schneiden die Kanten zusammen.
    pub fn cost(&self) -> usize {
        self.edges.iter().map(|edge| (edge[1].abs_diff(edge[3]) / (ONE / STEPS) as u32) as usize + 1).sum()
    }
    /// So weit reicht die Form in ganzen Punkten.
    pub fn bounds(&self) -> Rect {
        let xs = || self.edges.iter().flat_map(|e| [e[0], e[2]]);
        let ys = || self.edges.iter().flat_map(|e| [e[1], e[3]]);
        let (Some(left), Some(right), Some(top), Some(bottom)) =
            (xs().min(), xs().max(), ys().min(), ys().max()) else { return Rect::default() };
        Rect::new(left.div_euclid(ONE), top.div_euclid(ONE), right.div_euclid(ONE) + 1, bottom.div_euclid(ONE) + 1)
    }
    /// Füllt alles, was die Umrisse umschließen, höchstens innerhalb von `clip`.
    pub fn fill(self, clip: &Rect) -> Mask {
        self.fill_by(clip, false)
    }
    /// `even`: Wo sich Umrisse überlagern, ist abwechselnd ein Loch.
    #[inline(never)]
    pub fn fill_by(mut self, clip: &Rect, even: bool) -> Mask {
        self.close();
        let bounds = self.bounds().meet(clip);
        if bounds.is_empty() {
            return Mask { bounds: Rect::default(), cover: Vec::new() };
        }
        let (width, height) = (bounds.width() as usize, bounds.height() as usize);
        let (ends, mut crossings) = self.crossings(&bounds);
        let mut cover = vec![0u8; width * height];
        // Je Punkt: was nur er hat, und um wie viel es ab hier für alle mehr oder weniger wird
        let mut sums = vec![[0i32; 2]; width + 1];
        let mut from = 0;
        for (row, ends) in cover.chunks_exact_mut(width).zip(ends.chunks_exact(STEPS as usize)) {
            if ends[STEPS as usize - 1] as usize == from {
                continue;
            }
            sums.fill([0; 2]);
            for &end in ends {
                let line = &mut crossings[from..end as usize];
                from = end as usize;
                // Meist sind es zwei.
                if line.len() != 2 {
                    line.sort_unstable();
                } else if line[0] > line[1] {
                    line.swap(0, 1);
                }
                let mut depth = 0;
                for pair in line.windows(2) {
                    depth += pair[0].1;
                    if depth != 0 && (!even || depth % 2 != 0) {
                        add_span(&mut sums, pair[0].0 - bounds.left * ONE, pair[1].0 - bounds.left * ONE);
                    }
                }
            }
            let mut all = 0;
            for (to, &[own, change]) in row.iter_mut().zip(&sums) {
                all += change;
                *to = ((own + all) * 255 / (ONE * STEPS)).min(255) as u8;
            }
        }
        Mask { bounds, cover }
    }
    /// Wo die Umrisse jede Abtastzeile schneiden, als (Stelle, Richtung) Zeile für Zeile, und wo jede Zeile darin endet. Eine eigene
    /// Funktion, weil im Kernel jede der beiden Hälften in eine Seite passen muss, siehe `linker.ld`.
    #[inline(never)]
    fn crossings(&self, bounds: &Rect) -> (Vec<u32>, Vec<(i32, i32)>) {
        let lines = bounds.height() * STEPS;
        // Abtastzeile `line` liegt in der Mitte ihres Streifens.
        let y_of = |line: i32| bounds.top * ONE + line * (ONE / STEPS) + ONE / STEPS / 2;
        let line_from = |y: i32| {
            ((y - bounds.top * ONE - ONE / STEPS / 2) as i64 + i64::from(ONE / STEPS) - 1)
                .div_euclid((ONE / STEPS).into()).clamp(0, lines.into()) as i32
        };
        // Wo eine Zeile anfängt, sagt das Abzählen vorweg.
        let mut starts = vec![0u32; lines as usize + 2];
        for &[_, y0, _, y1] in &self.edges {
            let (first, last) = (line_from(y0.min(y1)), line_from(y0.max(y1)));
            if first < last {
                starts[first as usize + 1] = starts[first as usize + 1].wrapping_add(1);
                starts[last as usize + 1] = starts[last as usize + 1].wrapping_sub(1);
            }
        }
        let (mut open, mut all) = (0u32, 0u32);
        for start in &mut starts {
            open = open.wrapping_add(*start);
            all += open;
            *start = all;
        }
        let mut crossings = vec![(0i32, 0i32); all as usize];
        // Beim Eintragen rückt der Anfang jeder Zeile bis zu ihrem Ende, also dem Anfang der nächsten.
        for &[x0, y0, x1, y1] in &self.edges {
            let (direction, x0, y0, x1, y1) = if y0 < y1 { (1, x0, y0, x1, y1) } else { (-1, x1, y1, x0, y0) };
            let (first, last) = (line_from(y0), line_from(y1));
            if first >= last {
                continue;
            }
            // Geteilt wird einmal, danach wandert der Rest mit. Das trifft dieselbe Stelle wie das Teilen in jeder Zeile.
            let (tall, wide) = (i64::from(y1) - i64::from(y0), i64::from(x1) - i64::from(x0));
            let (begun, step) = ((i64::from(y_of(first)) - i64::from(y0)) * wide.abs(), i64::from(ONE / STEPS) * wide.abs());
            let (mut moved, mut rest) = (begun / tall, begun % tall);
            let (more, left) = (step / tall, step % tall);
            for line in first..last {
                let at = &mut starts[line as usize];
                crossings[*at as usize] = ((i64::from(x0) + if wide < 0 { -moved } else { moved }) as i32, direction);
                *at += 1;
                (moved, rest) = (moved + more, rest + left);
                if rest >= tall {
                    (moved, rest) = (moved + 1, rest - tall);
                }
            }
        }
        (starts, crossings)
    }
}

/// Zählt zu jedem Punkt dazu, wie viel von ihm zwischen `from` und `to` liegt.
fn add_span(sums: &mut [[i32; 2]], from: i32, to: i32) {
    let end = (sums.len() as i32 - 1) * ONE;
    let (from, to) = (from.clamp(0, end), to.clamp(0, end));
    if from >= to {
        return;
    }
    let (first, last) = (from / ONE, (to - 1) / ONE);
    if first == last {
        sums[first as usize][0] += to - from;
        return;
    }
    sums[first as usize][0] += (first + 1) * ONE - from;
    sums[first as usize + 1][1] += ONE;
    sums[last as usize][1] -= ONE;
    sums[last as usize][0] += to - last * ONE;
}
