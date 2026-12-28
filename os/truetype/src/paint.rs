// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Umrissen werden Bilder. Je Punkt entsteht, wie viel davon bedeckt ist, genau gerechnet und nicht aus Stichproben.
use crate::Pen;
use alloc::{vec, vec::Vec};

/// Größer malen wir nicht. So große Zeichen füllen Programme als Fläche.
const MOST: usize = 1 << 24;

pub fn floor(x: f32) -> f32 {
    let whole = x as i32 as f32;
    if whole > x { whole - 1.0 } else { whole }
}
pub fn ceil(x: f32) -> f32 {
    -floor(-x)
}

/// Sammelt einen Umriss als gerade Stücke, schon in Punkten des Bildes. y zeigt nach unten.
#[derive(Default)]
pub struct Shape {
    /// x' = x·a + y·c + e, y' = x·b + y·d + f
    pub matrix: [f32; 6],
    lines: Vec<[f32; 4]>,
    start: (f32, f32),
    at: (f32, f32),
}
impl Shape {
    pub fn new(matrix: [f32; 6]) -> Shape {
        Shape { matrix, ..Shape::default() }
    }
    fn place(&self, (x, y): (f32, f32)) -> (f32, f32) {
        let [a, b, c, d, e, f] = self.matrix;
        (x * a + y * c + e, x * b + y * d + f)
    }
    fn to(&mut self, end: (f32, f32)) {
        self.lines.push([self.at.0, self.at.1, end.0, end.1]);
        self.at = end;
    }
    /// Kasten um alles: links, oben, rechts, unten
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let first = self.lines.first()?;
        let mut all = [first[0], first[1], first[0], first[1]];
        for line in &self.lines {
            all = [all[0].min(line[0]).min(line[2]), all[1].min(line[1]).min(line[3]), all[2].max(line[0]).max(line[2]), all[3].max(line[1]).max(line[3])];
        }
        all.iter().all(|value| value.abs() < 1e6).then_some(all)
    }
    /// Bedeckung von 0 bis 1 für ein Bild, dessen Ecke bei `left`, `top` liegt. `None`: zu groß
    pub fn fill(&self, left: i32, top: i32, width: usize, height: usize) -> Option<Vec<f32>> {
        // Zwei Spalten mehr: Eine Kante wirkt immer auch auf den Punkt rechts davon.
        let row = width.checked_add(2)?;
        let size = row.checked_mul(height).filter(|&size| size <= MOST)?;
        let mut sums = vec![0.0; size];
        for &[x0, y0, x1, y1] in &self.lines {
            edge(&mut sums, row, height, (x0 - left as f32, y0 - top as f32), (x1 - left as f32, y1 - top as f32));
        }
        let mut result = Vec::with_capacity(width * height);
        for line in sums.chunks_exact(row) {
            let mut sum = 0.0;
            result.extend(line[..width].iter().map(|part| {
                sum += part;
                f32::min(f32::abs(sum), 1.0)
            }));
        }
        Some(result)
    }
}
/// Rechnet eine Kante ein. Von links nach rechts zusammengezählt, ergibt sich daraus die Bedeckung.
fn edge(sums: &mut [f32], row: usize, height: usize, a: (f32, f32), b: (f32, f32)) {
    if a.1 == b.1 {
        return;
    }
    let (sign, from, to) = if a.1 < b.1 { (1.0, a, b) } else { (-1.0, b, a) };
    let slope = (to.0 - from.0) / (to.1 - from.1);
    let limit = (row - 2) as f32;
    let first = floor(from.1).max(0.0) as usize;
    for y in first..height.min(ceil(to.1).max(0.0) as usize) {
        let (top, bottom) = ((y as f32).max(from.1), (y as f32 + 1.0).min(to.1));
        if bottom <= top {
            continue;
        }
        let at = |y: f32| (from.0 + (y - from.1) * slope).clamp(0.0, limit);
        let (x0, x1) = (at(top), at(bottom));
        let (x0, x1) = (x0.min(x1), x0.max(x1));
        let part = sign * (bottom - top);
        let line = &mut sums[y * row..(y + 1) * row];
        let (start, end) = (floor(x0), ceil(x1));
        let (i, last) = (start as usize, end as usize);
        if last <= i + 1 {
            let share = (x0 + x1) / 2.0 - start;
            line[i] += part * (1.0 - share);
            line[i + 1] += part * share;
            continue;
        }
        let step = 1.0 / (x1 - x0);
        let near = x0 - start;
        let begin = 0.5 * step * (1.0 - near) * (1.0 - near);
        let far = x1 - end + 1.0;
        let finish = 0.5 * step * far * far;
        line[i] += part * begin;
        if last == i + 2 {
            line[i + 1] += part * (1.0 - begin - finish);
        } else {
            let second = step * (1.5 - near);
            line[i + 1] += part * (second - begin);
            line[i + 2..last - 1].iter_mut().for_each(|sum| *sum += part * step);
            line[last - 1] += part * (1.0 - (second + (last - i - 3) as f32 * step) - finish);
        }
        line[last] += part * finish;
    }
}
/// In so viele gerade Stücke zerlegt, liegt eine Kurve höchstens ein Zwanzigstel Punkt daneben.
fn pieces(bend: f32) -> u32 {
    (1..64).find(|&n| (n * n) as f32 >= bend).unwrap_or(64)
}
impl Pen for Shape {
    fn go(&mut self, x: f32, y: f32) {
        self.at = self.place((x, y));
        self.start = self.at;
    }
    fn line(&mut self, x: f32, y: f32) {
        self.to(self.place((x, y)));
    }
    fn quad(&mut self, a: (f32, f32), end: (f32, f32)) {
        let (p, a, end) = (self.at, self.place(a), self.place(end));
        let bend = f32::max((p.0 - 2.0 * a.0 + end.0).abs(), (p.1 - 2.0 * a.1 + end.1).abs());
        let count = pieces(5.0 * bend);
        for i in 1..count {
            let t = i as f32 / count as f32;
            let mix = |p: f32, a: f32, end: f32| (1.0 - t) * ((1.0 - t) * p + 2.0 * t * a) + t * t * end;
            self.to((mix(p.0, a.0, end.0), mix(p.1, a.1, end.1)));
        }
        self.to(end);
    }
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        let (p, a, b, end) = (self.at, self.place(a), self.place(b), self.place(end));
        let bend = |p: (f32, f32), a: (f32, f32), end: (f32, f32)| f32::max((p.0 - 2.0 * a.0 + end.0).abs(), (p.1 - 2.0 * a.1 + end.1).abs());
        let count = pieces(15.0 * bend(p, a, b).max(bend(a, b, end)));
        for i in 1..count {
            let t = i as f32 / count as f32;
            let s = 1.0 - t;
            let mix = |p: f32, a: f32, b: f32, end: f32| s * s * (s * p + 3.0 * t * a) + t * t * (3.0 * s * b + t * end);
            self.to((mix(p.0, a.0, b.0, end.0), mix(p.1, a.1, b.1, end.1)));
        }
        self.to(end);
    }
    fn close(&mut self) {
        if self.at != self.start {
            self.to(self.start);
        }
    }
}
