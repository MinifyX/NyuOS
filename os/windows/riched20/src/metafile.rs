// SPDX-License-Identifier: GPL-2.0-or-later
//! Spielt Metadateien (WMF und EMF) in ein Bild ab: Linien, Flächen, Kurven, Pfade, Text und Bitmaps, alles geglättet.
//!
//! Der Inhalt gilt als feindlich: Jede Länge wird geprüft, und `work` begrenzt, wie viel eine Datei rechnen lassen darf.
use crate::{picture::{bitmap, half, number, Found}, rtf::latin};
use alloc::{rc::Rc, vec, vec::Vec};
use base::text::from_utf16;
#[cfg(target_arch = "x86")]
use core::arch::x86 as cpu;
#[cfg(target_arch = "x86_64")]
use core::arch::x86_64 as cpu;
use cpu::{_mm_cvtsd_f64, _mm_set_sd, _mm_sqrt_sd};
use grafik::{Color, Font, Mask, Path, Rect};

type P = (f64, f64);
/// Abbildung: x' = x * m0 + y * m2 + m4, y' = x * m1 + y * m3 + m5
type Matrix = [f64; 6];
const SAME: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
const PI: f64 = core::f64::consts::PI;
/// Größer wird kein Bild gezeichnet, auch wenn es mehr Platz hat.
const SIDE: f64 = 2048.0;
/// So viele Punkte und Kanten darf eine Datei anfassen.
const WORK: usize = 600_000_000;
/// Genauer als der Bildschirm, für Zoom und Druck
const FINE: f64 = 2.0;

fn sqrt(value: f64) -> f64 {
    let value = unsafe { _mm_set_sd(value.max(0.0)) };
    unsafe { _mm_cvtsd_f64(_mm_sqrt_sd(value, value)) }
}
fn long((x, y): P) -> f64 {
    sqrt(x * x + y * y)
}
fn sin(angle: f64) -> f64 {
    let turns = (angle / (2.0 * PI)) as i64 as f64;
    let mut x = angle - turns * 2.0 * PI;
    x = if x > PI { x - 2.0 * PI } else if x < -PI { x + 2.0 * PI } else { x };
    x = if x > PI / 2.0 { PI - x } else if x < -PI / 2.0 { -PI - x } else { x };
    let square = x * x;
    (1..10).rev().fold(1.0, |sum, i| 1.0 - sum * square / f64::from(2 * i * (2 * i + 1))) * x
}
fn cos(angle: f64) -> f64 {
    sin(angle + PI / 2.0)
}
fn angle((x, y): P) -> f64 {
    let length = long((x, y));
    if length <= 0.0 {
        return 0.0;
    }
    // Zweimal halbiert ist der Winkel so klein, dass die Reihe schnell genau ist.
    let once = |t: f64| t / (1.0 + sqrt(1.0 + t * t));
    if x < 0.0 && y == 0.0 {
        return PI;
    }
    let t = once(once(y / (length + x)));
    let square = t * t;
    8.0 * (0..12).rev().fold(0.0, |sum, i| 1.0 / f64::from(2 * i + 1) - sum * square) * t
}
fn chain(a: &Matrix, b: &Matrix) -> Matrix {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3],
        a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}
fn to(m: &Matrix, (x, y): P) -> P {
    (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
}
fn back(m: &Matrix) -> Option<Matrix> {
    let whole = m[0] * m[3] - m[1] * m[2];
    if !whole.is_finite() || whole.abs() < 1e-12 {
        return None;
    }
    let (a, b, c, d) = (m[3] / whole, -m[1] / whole, -m[2] / whole, m[0] / whole);
    Some([a, b, c, d, -m[4] * a - m[5] * c, -m[4] * b - m[5] * d])
}
fn fixed((x, y): P) -> (i32, i32) {
    let part = |value: f64| (value * 256.0).clamp(-4e6, 4e6) as i32;
    (part(x), part(y))
}

#[derive(Clone, Default)]
struct Shape {
    parts: Vec<(Vec<P>, bool)>,
}
impl Shape {
    fn go(&mut self, at: P) {
        self.parts.push((vec![at], false));
    }
    fn last(&self) -> P {
        self.parts.last().and_then(|(points, _)| points.last()).copied().unwrap_or_default()
    }
    fn line(&mut self, at: P) {
        if let Some((points, _)) = self.parts.last_mut() {
            points.push(at);
        }
    }
    fn curve(&mut self, a: P, b: P, end: P) {
        let from = self.last();
        let size = long((a.0 - from.0, a.1 - from.1)) + long((b.0 - a.0, b.1 - a.1)) + long((end.0 - b.0, end.1 - b.1));
        let count = (sqrt(size) * 1.5).clamp(4.0, 64.0) as i32;
        for i in 1..=count {
            let (t, u) = (f64::from(i) / f64::from(count), 1.0 - f64::from(i) / f64::from(count));
            let at = |p: [f64; 4]| u * u * u * p[0] + 3.0 * u * u * t * p[1] + 3.0 * u * t * t * p[2] + t * t * t * p[3];
            self.line((at([from.0, a.0, b.0, end.0]), at([from.1, a.1, b.1, end.1])));
        }
    }
    fn close(&mut self) {
        if let Some(part) = self.parts.last_mut() {
            part.1 = true;
        }
    }
    fn polygon(points: impl IntoIterator<Item = P>, closed: bool) -> Self {
        Shape { parts: vec![(points.into_iter().collect(), closed)] }
    }
    fn mapped(mut self, matrix: &Matrix) -> Self {
        self.parts.iter_mut().flat_map(|(points, _)| points).for_each(|point| *point = to(matrix, *point));
        self
    }
    fn path(&self) -> Path {
        let mut path = Path::default();
        self.parts.iter().for_each(|(points, _)| path.polygon(points.iter().map(|&point| fixed(point))));
        path
    }
}

#[derive(Clone, Copy)]
struct Pen {
    style: u32,
    width: f64,
    color: Color,
}
#[derive(Clone)]
enum Brush {
    None,
    Solid(Color),
    Hatch(u32, Color),
    Pattern(Rc<Found>),
}
#[derive(Clone, Copy)]
struct Letters {
    height: f64,
    /// In Grad gegen den Uhrzeiger
    angle: f64,
    weight: i32,
    italic: bool,
    underline: bool,
    strike: bool,
    console: bool,
}
#[derive(Clone)]
enum Thing {
    Pen(Pen),
    Brush(Brush),
    Letters(Letters),
    Other,
}
#[derive(Clone)]
struct State {
    world: Matrix,
    mode: u32,
    window: [f64; 4],
    port: [f64; 4],
    pen: Pen,
    brush: Brush,
    letters: Letters,
    ink: Color,
    paper: Color,
    opaque: bool,
    even: bool,
    align: u32,
    extra: f64,
    rop: u32,
    miter: f64,
    against: bool,
    place: P,
    clip: Option<Rc<Vec<u8>>>,
}
struct Player {
    pixels: Vec<u32>,
    size: (i32, i32),
    /// Vom Gerät der Aufnahme zum Bild
    base: Matrix,
    /// Punkte des Geräts je Millimeter
    dots: P,
    now: State,
    kept: Vec<State>,
    things: Vec<Option<Thing>>,
    path: Option<Shape>,
    /// Pfad fertig, wartet aufs Füllen
    done: Shape,
    work: usize,
    drawn: bool,
}
fn color(value: u32) -> Color {
    (value & 255) << 16 | value & 0xff00 | value >> 16 & 255
}
/// Verknüpft Muster, Quelle und Ziel, so wie die Nummer es sagt: Bit n gilt für die Kombination n aus den dreien.
fn combine(code: u32, pattern: u32, source: u32, target: u32) -> u32 {
    (0..8).filter(|bit| code >> bit & 1 != 0).fold(0, |sum, bit| {
        let pick = |value: u32, on: u32| if bit & on != 0 { value } else { !value };
        sum | pick(pattern, 4) & pick(source, 2) & pick(target, 1)
    }) & 0xff_ffff
}
const COPY: u32 = 0xcc;
const PATTERN: u32 = 0xf0;
/// Die alten Verknüpfungen von Stiften (1 bis 16) als solche mit Muster und Ziel
fn pen_code(rop: u32) -> u32 {
    let n = rop.clamp(1, 16) - 1;
    // Bit 0: beide 0, Bit 1: nur Ziel, Bit 2: nur Stift, Bit 3: beide
    (0..8).filter(|&bit| n >> ((bit >> 2 & 1) * 2 + (bit & 1)) & 1 != 0).fold(0, |sum, bit| sum | 1 << bit)
}

impl Player {
    fn new(size: (i32, i32), base: Matrix, dots: P) -> Self {
        let letters = Letters { height: -13.0, angle: 0.0, weight: 400, italic: false, underline: false, strike: false, console: false };
        Player { pixels: vec![0; (size.0 * size.1) as usize], size, base, dots, kept: Vec::new(), things: Vec::new(), path: None, done: Shape::default(), work: WORK,
            drawn: false, now: State { world: SAME, mode: 1, window: [0.0, 0.0, 1.0, 1.0], port: [0.0, 0.0, 1.0, 1.0], pen: Pen { style: 0, width: 0.0, color: 0 },
                brush: Brush::Solid(0xff_ffff), letters, ink: 0, paper: 0xff_ffff, opaque: true, even: true, align: 0, extra: 0.0, rop: 13, miter: 10.0,
                against: true, place: (0.0, 0.0), clip: None } }
    }
    fn page(&self) -> Matrix {
        let (window, port, mm) = (&self.now.window, &self.now.port, self.dots);
        let metric = |unit: f64| [mm.0 * unit, 0.0, 0.0, -mm.1 * unit, port[0] - window[0] * mm.0 * unit, port[1] + window[1] * mm.1 * unit];
        match self.now.mode {
            2 => metric(0.1),
            3 => metric(0.01),
            4 => metric(0.254),
            5 => metric(0.0254),
            6 => metric(25.4 / 1440.0),
            7 | 8 => {
                let side = |port: f64, window: f64| if window == 0.0 { 1.0 } else { port / window };
                let (mut x, mut y) = (side(port[2], window[2]), side(port[3], window[3]));
                if self.now.mode == 7 {
                    let least = x.abs().min(y.abs());
                    (x, y) = (if x < 0.0 { -least } else { least }, if y < 0.0 { -least } else { least });
                }
                [x, 0.0, 0.0, y, port[0] - window[0] * x, port[1] - window[1] * y]
            }
            _ => [1.0, 0.0, 0.0, 1.0, port[0] - window[0], port[1] - window[1]],
        }
    }
    fn matrix(&self) -> Matrix {
        chain(&chain(&self.now.world, &self.page()), &self.base)
    }
    /// Breite einer Linie im Bild
    fn thick(&self, width: f64) -> f64 {
        let m = self.matrix();
        width * sqrt((m[0] * m[3] - m[1] * m[2]).abs())
    }
    fn spend(&mut self, work: usize) -> bool {
        let left = self.work.checked_sub(work);
        self.work = left.unwrap_or(0);
        left.is_some()
    }
    fn mask(&mut self, path: Path, even: bool) -> Mask {
        let view = Rect::new(0, 0, self.size.0, self.size.1);
        let cost = path.cost();
        if !self.spend(cost) {
            return Mask { bounds: Rect::default(), cover: Vec::new() };
        }
        let mask = path.fill_by(&view, even);
        self.spend(mask.cover.len());
        mask
    }
    /// Mischt eine Farbe in einen Punkt. `code` wie bei BitBlt, `source` gilt für das Muster und die Quelle.
    fn put(&mut self, at: usize, source: Color, cover: u32, code: u32) {
        let cover = match &self.now.clip { Some(clip) => cover * u32::from(clip[at]) / 255, None => cover };
        if cover == 0 {
            return;
        }
        let old = self.pixels[at];
        let there = old >> 24;
        let new = if code == COPY || code == PATTERN { source & 0xff_ffff } else {
            // Wo noch nichts ist, gilt das Papier als weiß. Bleibt es weiß, ist dort weiter nichts.
            let target = if there == 0 { 0xff_ffff } else { old & 0xff_ffff };
            let new = combine(code, source, source, target);
            if there == 0 && new == 0xff_ffff {
                return;
            }
            new
        };
        self.drawn = true;
        let all = cover + there * (255 - cover) / 255;
        let part = |shift: u32| {
            let (under, over) = (old >> shift & 255, new >> shift & 255);
            ((over * cover * 255 + under * there * (255 - cover)) / (all * 255)).min(255) << shift
        };
        self.pixels[at] = all << 24 | part(16) | part(8) | part(0);
    }
    fn paint(&mut self, mask: &Mask, brush: &Brush, code: u32) {
        let wide = self.size.0;
        let bounds = mask.bounds;
        if bounds.is_empty() {
            return;
        }
        for y in bounds.top..bounds.bottom {
            for (x, &cover) in (bounds.left..bounds.right).zip(mask.row(y)) {
                if cover == 0 {
                    continue;
                }
                let step = FINE as i32;
                let ink = match brush {
                    Brush::None => return,
                    Brush::Solid(ink) => *ink,
                    Brush::Hatch(style, ink) => {
                        let (x, y) = ((x / step) & 7, (y / step) & 7);
                        let on = match style { 0 => y == 4, 1 => x == 4, 2 => x == y, 3 => x + y == 7, 4 => x == 4 || y == 4, _ => x == y || x + y == 7 };
                        if !on && !self.now.opaque {
                            continue;
                        }
                        if on { *ink } else { self.now.paper }
                    }
                    Brush::Pattern(found) => found.2[((y / step) % found.1 * found.0 + (x / step) % found.0) as usize],
                };
                self.put((y * wide + x) as usize, ink, cover.into(), code);
            }
        }
    }
    fn fill(&mut self, shape: &Shape) {
        if matches!(self.now.brush, Brush::None) {
            return;
        }
        let (even, brush, code) = (self.now.even, self.now.brush.clone(), pen_code(self.now.rop));
        let mask = self.mask(shape.path(), even);
        self.paint(&mask, &brush, code);
    }
    fn stroke(&mut self, shape: &Shape) {
        let pen = self.now.pen;
        if pen.style & 15 == 5 {
            return;
        }
        // Ein Stift ist nie dünner als ein Punkt auf dem Bildschirm.
        let wide = self.thick(pen.width).clamp(FINE, 4096.0) / 2.0;
        let dashes: &[f64] = match pen.style & 15 { 1 => &[18.0, 6.0], 2 => &[3.0, 3.0], 3 => &[9.0, 6.0, 3.0, 6.0], 4 => &[9.0, 3.0, 3.0, 3.0, 3.0, 3.0], _ => &[] };
        let (mut path, mut parts) = (Path::default(), Vec::new());
        for (points, closed) in &shape.parts {
            let mut points = points.clone();
            points.dedup_by(|a, b| long((a.0 - b.0, a.1 - b.1)) < 0.01);
            if *closed && points.len() > 2 && points.first() != points.last() {
                points.push(points[0]);
            }
            if dashes.is_empty() {
                parts.push((points, *closed));
                continue;
            }
            let unit = wide.max(FINE / 2.0) * 2.0;
            let (mut number, mut left, mut run) = (0, dashes[0] * unit, vec![points[0]]);
            for pair in points.windows(2) {
                let (mut from, length) = (pair[0], long((pair[1].0 - pair[0].0, pair[1].1 - pair[0].1)).min(20_000.0));
                let mut rest = length;
                while rest > left {
                    let part = left / rest;
                    from = (from.0 + (pair[1].0 - from.0) * part, from.1 + (pair[1].1 - from.1) * part);
                    if number % 2 == 0 {
                        run.push(from);
                        parts.push((core::mem::take(&mut run), false));
                    }
                    (rest, number) = (rest - left, (number + 1) % dashes.len());
                    (left, run) = (dashes[number] * unit, vec![from]);
                }
                left -= rest;
                if number % 2 == 0 {
                    run.push(pair[1]);
                }
            }
            if number % 2 == 0 && run.len() > 1 {
                parts.push((run, false));
            }
            if parts.len() > 100_000 {
                return;
            }
        }
        let mut add = |points: &[P]| {
            // Alle in derselben Richtung, sonst löschten sie sich gegenseitig aus.
            let turn: f64 = (0..points.len()).map(|i| (points[i], points[(i + 1) % points.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
            if turn < 0.0 { path.polygon(points.iter().rev().map(|&point| fixed(point))) } else { path.polygon(points.iter().map(|&point| fixed(point))) }
        };
        let (cap, join) = (if dashes.is_empty() { pen.style & 0xf00 } else { 0x200 }, pen.style & 0xf000);
        let circle = |at: P| {
            let count = (sqrt(wide) * 6.0).clamp(8.0, 64.0) as i32;
            (0..count).map(|i| 2.0 * PI * f64::from(i) / f64::from(count)).map(|turn| (at.0 + wide * cos(turn), at.1 + wide * sin(turn))).collect::<Vec<P>>()
        };
        for (points, closed) in &parts {
            if points.len() < 2 {
                if cap == 0 && points.len() == 1 {
                    add(&circle(points[0]));
                }
                continue;
            }
            let along = |a: P, b: P| {
                let length = long((b.0 - a.0, b.1 - a.1)).max(1e-9);
                ((b.0 - a.0) / length * wide, (b.1 - a.1) / length * wide)
            };
            for (i, pair) in points.windows(2).enumerate() {
                let (mut a, mut b, d) = (pair[0], pair[1], along(pair[0], pair[1]));
                if cap == 0x100 && !closed {
                    if i == 0 { a = (a.0 - d.0, a.1 - d.1) }
                    if i + 2 == points.len() { b = (b.0 + d.0, b.1 + d.1) }
                }
                add(&[(a.0 - d.1, a.1 + d.0), (b.0 - d.1, b.1 + d.0), (b.0 + d.1, b.1 - d.0), (a.0 + d.1, a.1 - d.0)]);
            }
            let count = points.len() - 1;
            for i in 0..=count {
                let (inner, at) = (i > 0 && i < count || *closed, points[i]);
                if !inner {
                    if cap == 0 && wide > 0.75 { add(&circle(at)) }
                    continue;
                }
                if join == 0 {
                    if wide > 0.75 { add(&circle(at)) }
                    continue;
                }
                let before = along(points[if i == 0 { count - 1 } else { i - 1 }], at);
                let after = along(at, points[if i == count { 1 } else { i + 1 }]);
                let side = if before.0 * after.1 - before.1 * after.0 > 0.0 { -1.0 } else { 1.0 };
                let (a, b) = ((at.0 - before.1 * side, at.1 + before.0 * side), (at.0 - after.1 * side, at.1 + after.0 * side));
                let middle = ((a.0 + b.0) / 2.0 - at.0, (a.1 + b.1) / 2.0 - at.1);
                let near = long(middle).max(1e-9);
                let far = wide * wide / near;
                if join == 0x2000 && far <= self.now.miter.max(1.0) * wide {
                    add(&[at, a, (at.0 + middle.0 / near * far, at.1 + middle.1 / near * far), b]);
                } else {
                    add(&[at, a, b]);
                }
            }
        }
        let code = pen_code(self.now.rop);
        let mask = self.mask(path, false);
        self.paint(&mask, &Brush::Solid(pen.color), code);
    }
    /// Zeichnet eine Form oder hängt sie an den offenen Pfad. Sie steht schon in Punkten des Bilds.
    fn shape(&mut self, shape: Shape, fill: bool) {
        if let Some(path) = &mut self.path {
            path.parts.extend(shape.parts);
            return;
        }
        if fill {
            self.fill(&shape);
        }
        self.stroke(&shape);
    }
    /// Weiter von der jetzigen Stelle aus
    fn onward(&mut self, points: &[P], curves: bool) {
        let m = self.matrix();
        let mut shape = Shape::default();
        shape.go(to(&m, self.now.place));
        if curves {
            points.chunks_exact(3).for_each(|p| shape.curve(to(&m, p[0]), to(&m, p[1]), to(&m, p[2])));
        } else {
            points.iter().for_each(|&point| shape.line(to(&m, point)));
        }
        if let Some(&last) = points.last() {
            self.now.place = last;
        }
        if let Some(path) = &mut self.path {
            // Im Pfad geht dieselbe Linie weiter.
            if let Some((old, false)) = path.parts.last_mut() {
                if old.last() == Some(&shape.parts[0].0[0]) {
                    old.extend(&shape.parts[0].0[1..]);
                    return;
                }
            }
            path.parts.push(shape.parts.remove(0));
            return;
        }
        self.stroke(&shape);
    }
    fn curves(points: &[P]) -> Shape {
        let mut shape = Shape::default();
        if let Some(&first) = points.first() {
            shape.go(first);
            points[1..].chunks_exact(3).for_each(|p| shape.curve(p[0], p[1], p[2]));
        }
        shape
    }
    fn rectangle([l, t, r, b]: [f64; 4]) -> Shape {
        Shape::polygon([(l, t), (r, t), (r, b), (l, b)], true)
    }
    fn rounded(&mut self, [l, t, r, b]: [f64; 4], (w, h): P) {
        let (x, y) = ((w.abs() / 2.0).min((r - l).abs() / 2.0), (h.abs() / 2.0).min((b - t).abs() / 2.0));
        let (l, t, r, b) = (l.min(r), t.min(b), l.max(r), t.max(b));
        let m = self.matrix();
        let (kx, ky) = (x * 0.4477, y * 0.4477);
        let p = |x: f64, y: f64| to(&m, (x, y));
        let mut shape = Shape::default();
        shape.go(p(l + x, t));
        shape.line(p(r - x, t));
        shape.curve(p(r - kx, t), p(r, t + ky), p(r, t + y));
        shape.line(p(r, b - y));
        shape.curve(p(r, b - ky), p(r - kx, b), p(r - x, b));
        shape.line(p(l + x, b));
        shape.curve(p(l + kx, b), p(l, b - ky), p(l, b - y));
        shape.line(p(l, t + y));
        shape.curve(p(l, t + ky), p(l + kx, t), p(l + x, t));
        shape.close();
        self.shape(shape, true);
    }
    /// Bogen auf einer Ellipse, als Punkte in den Maßen der Datei
    fn arc([l, t, r, b]: [f64; 4], from: f64, sweep: f64) -> Vec<P> {
        let (middle, half) = (((l + r) / 2.0, (t + b) / 2.0), ((r - l) / 2.0, (b - t) / 2.0));
        (0..=96).map(|i| from + sweep * f64::from(i) / 96.0).map(|turn| (middle.0 + half.0 * cos(turn), middle.1 + half.1 * sin(turn))).collect()
    }
    /// `kind`: 0 = Bogen, 1 = Sehne, 2 = Tortenstück, 3 = Bogen, mit der Stelle davor verbunden
    fn round(&mut self, area: [f64; 4], start: P, end: P, kind: u8) {
        let [l, t, r, b] = area;
        let middle = ((l + r) / 2.0, (t + b) / 2.0);
        let turn = |at: P| angle(((at.0 - middle.0) / ((r - l) / 2.0).abs().max(1e-9), (at.1 - middle.1) / ((b - t) / 2.0).abs().max(1e-9)));
        let area = [l.min(r), t.min(b), l.max(r), t.max(b)];
        let (from, until) = (turn(start), turn(end));
        let mut sweep = if self.now.against { until - from } else { from - until };
        // y zeigt nach unten, gegen den Uhrzeiger heißt also rückwärts.
        sweep = if self.now.against { if sweep >= 0.0 { sweep - 2.0 * PI } else { sweep } } else if sweep >= 0.0 { 2.0 * PI - sweep } else { -sweep };
        let mut points = Self::arc(area, from, sweep);
        if kind == 3 {
            self.onward(&points, false);
            return;
        }
        if kind == 2 {
            points.push(middle);
        }
        let m = self.matrix();
        self.shape(Shape::polygon(points, kind != 0).mapped(&m), kind != 0);
    }
    /// Rechteck, auch ein dicker Rand hat spitze Ecken.
    fn boxed(&mut self, area: [f64; 4]) {
        let (m, pen) = (self.matrix(), self.now.pen);
        self.now.pen.style |= if pen.style & 0xf000 == 0 { 0x2000 } else { 0 };
        self.shape(Self::rectangle(area).mapped(&m), true);
        self.now.pen = pen;
    }
    fn region_shape(rects: &[[f64; 4]], m: &Matrix) -> Shape {
        Shape { parts: rects.iter().flat_map(|&area| Self::rectangle(area).mapped(m).parts).collect() }
    }
    /// `mode`: 1 = und, 2 = oder, 3 = entweder oder, 4 = ohne, 5 = ersetzen
    fn clip(&mut self, shape: &Shape, mode: u32, even: bool) {
        let mask = self.mask(shape.path(), even);
        let (wide, high) = self.size;
        if !self.spend((wide * high) as usize) {
            return;
        }
        let mut new = vec![0u8; (wide * high) as usize];
        if !mask.bounds.is_empty() {
            for y in mask.bounds.top..mask.bounds.bottom {
                let start = (y * wide + mask.bounds.left) as usize;
                new[start..start + mask.bounds.width() as usize].copy_from_slice(mask.row(y));
            }
        }
        if mode != 5 {
            let old = self.now.clip.clone();
            for (at, new) in new.iter_mut().enumerate() {
                let (old, more) = (old.as_ref().map_or(255, |old| u32::from(old[at])), u32::from(*new));
                *new = match mode { 1 => old * more / 255, 2 => old.max(more), 3 => old.abs_diff(more), _ => old * (255 - more) / 255 } as u8;
            }
        }
        self.now.clip = Some(Rc::new(new));
    }
    /// Bitmap in ein Parallelogramm: `corner` und die beiden Seiten davon, in den Maßen der Datei
    #[allow(clippy::too_many_arguments)]
    fn picture(&mut self, found: &Found, source: [f64; 4], corner: P, right: P, down: P, code: u32, alpha: Option<u32>, clear: Option<Color>) {
        let place = chain(&[right.0, right.1, down.0, down.1, corner.0, corner.1], &self.matrix());
        let Some(inverse) = back(&place) else { return };
        let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)].map(|corner| to(&place, corner));
        let least = |pick: fn(&P) -> f64, most: i32| {
            let (low, high) = corners.iter().map(pick).fold((f64::MAX, f64::MIN), |(low, high), value| (low.min(value), high.max(value)));
            (low.clamp(0.0, most.into()) as i32, (high.clamp(0.0, most.into()) as i32 + 1).min(most))
        };
        let ((left, end), (top, bottom)) = (least(|p| p.0, self.size.0), least(|p| p.1, self.size.1));
        // Verkleinert zählen alle Punkte, auf die einer fällt.
        let dense = (source[2] * inverse[0]).abs().max((source[2] * inverse[2]).abs()).max((source[3] * inverse[1]).abs()).max((source[3] * inverse[3]).abs());
        let fine = (dense + 0.999).clamp(1.0, 6.0) as i32;
        if !self.spend(((end - left) * (bottom - top)).max(0) as usize * (fine * fine) as usize) {
            return;
        }
        let pattern = match self.now.brush { Brush::Solid(ink) | Brush::Hatch(_, ink) => ink, _ => 0xff_ffff };
        for y in top..bottom {
            for x in left..end {
                let (mut sum, mut count) = ([0u32; 4], 0);
                for part in 0..fine * fine {
                    let near = |i: i32| (f64::from(i) + 0.5) / f64::from(fine);
                    let (u, v) = to(&inverse, (f64::from(x) + near(part % fine), f64::from(y) + near(part / fine)));
                    if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                        continue;
                    }
                    let (u, v) = (source[0] + u * source[2], source[1] + v * source[3]);
                    if u < 0.0 || v < 0.0 || u >= f64::from(found.0) || v >= f64::from(found.1) {
                        continue;
                    }
                    let ink = found.2[(v as i32 * found.0 + u as i32) as usize];
                    if clear.is_some_and(|clear| clear == ink & 0xff_ffff) {
                        continue;
                    }
                    count += 1;
                    sum.iter_mut().enumerate().for_each(|(i, sum)| *sum += ink >> (8 * i) & 255);
                }
                if count == 0 {
                    continue;
                }
                let mean = |i: usize| sum[i] / count;
                let (mut ink, mut cover) = (mean(2) << 16 | mean(1) << 8 | mean(0), 255 * count / (fine * fine) as u32);
                if let Some(blend) = alpha {
                    if blend >> 24 & 1 != 0 {
                        // Die Farben sind schon mit der Deckkraft malgenommen.
                        let own = mean(3);
                        let part = |i: usize| (mean(i) * 255).checked_div(own).unwrap_or(0).min(255);
                        ink = part(2) << 16 | part(1) << 8 | part(0);
                        cover = cover * own / 255;
                    }
                    cover = cover * (blend >> 16 & 255) / 255;
                }
                let at = (y * self.size.0 + x) as usize;
                if code == COPY || alpha.is_some() || clear.is_some() {
                    self.put(at, ink, cover, COPY);
                } else {
                    let old = self.pixels[at];
                    let target = if old >> 24 == 0 { 0xff_ffff } else { old & 0xff_ffff };
                    let new = combine(code, pattern, ink, target);
                    if old >> 24 != 0 || new != 0xff_ffff {
                        self.put(at, new, cover, COPY);
                    }
                }
            }
        }
    }
    /// Text. `steps` sind die Abstände der Zeichen, wenn die Datei sie nennt.
    fn text(&mut self, text: &[u16], place: P, steps: &[f64], options: u32, area: Option<[f64; 4]>) {
        let letters = self.now.letters;
        let font: &Font = if letters.console { &grafik::CONSOLE } else if letters.weight >= 600 { &grafik::BOLD } else { &grafik::NORMAL };
        // Negativ zählt die Schrift selbst, positiv die ganze Zeile.
        let em = if letters.height < 0.0 { -letters.height } else if letters.height == 0.0 { 13.0 } else { letters.height * 10.0 / 13.0 };
        let (ascent, descent) = (f64::from(font.ascent(1000)) * em / 1000.0, f64::from(font.descent(1000)) * em / 1000.0);
        let mut chars = Vec::new();
        let (mut x, mut at) = (0.0, 0);
        for c in from_utf16(text) {
            let units = c.len_utf16();
            let wide = if steps.len() >= at + units { steps[at..at + units].iter().sum() } else { f64::from(font.advance(c, 1000)) * em / 1000.0 + self.now.extra };
            chars.push((c, x));
            (x, at) = (x + wide, at + units);
        }
        let align = self.now.align;
        let place = if align & 1 != 0 { self.now.place } else { place };
        let left = match align & 6 { 2 => -x, 6 => -x / 2.0, _ => 0.0 };
        let base = match align & 24 { 24 => 0.0, 8 => -descent, _ => ascent };
        // Zeigt y nach oben, stehen die Buchstaben trotzdem richtig herum.
        let page = self.page();
        let up = if page[3] < 0.0 { -1.0 } else { 1.0 };
        let turn = letters.angle * PI / 180.0;
        let own = [cos(turn), -sin(turn) * up, sin(turn), cos(turn) * up, place.0, place.1];
        let m = chain(&own, &self.matrix());
        if align & 1 != 0 && align & 6 == 0 {
            self.now.place = to(&own, (x, 0.0));
        }
        let paper = Brush::Solid(self.now.paper);
        let whole = self.matrix();
        if let Some(area) = area.filter(|_| options & 2 != 0) {
            let mask = self.mask(Self::rectangle(area).mapped(&whole).path(), false);
            self.paint(&mask, &paper, COPY);
        } else if self.now.opaque && self.path.is_none() && !chars.is_empty() {
            let mask = self.mask(Self::rectangle([left, base - ascent, left + x, base + descent]).mapped(&m).path(), false);
            self.paint(&mask, &paper, COPY);
        }
        let old = self.now.clip.clone();
        if let Some(area) = area.filter(|_| options & 4 != 0) {
            self.clip(&Self::rectangle(area).mapped(&whole), 1, false);
        }
        let ink = Brush::Solid(self.now.ink);
        const UNIT: i32 = 64;
        for (c, x) in chars {
            let to_place = |(gx, gy): (i32, i32)| {
                let scale = em / f64::from(UNIT * 256);
                fixed(to(&m, (left + x + f64::from(gx) * scale, base + f64::from(gy) * scale)))
            };
            let mask = self.mask(font.outline(c, UNIT, letters.italic).mapped(to_place), false);
            self.paint(&mask, &ink, COPY);
        }
        for (_, y) in [(letters.underline, 0.12), (letters.strike, -0.28)].into_iter().filter(|(on, _)| *on) {
            let mask = self.mask(Self::rectangle([left, base + y * em, left + x, base + (y + 0.06) * em]).mapped(&m).path(), false);
            self.paint(&mask, &ink, COPY);
        }
        self.now.clip = old;
    }
    fn select(&mut self, thing: Option<Thing>) {
        match thing {
            Some(Thing::Pen(pen)) => self.now.pen = pen,
            Some(Thing::Brush(brush)) => self.now.brush = brush,
            Some(Thing::Letters(letters)) => self.now.letters = letters,
            _ => {}
        }
    }
    fn keep(&mut self, thing: Thing, at: Option<usize>) {
        let at = at.unwrap_or_else(|| self.things.iter().position(Option::is_none).unwrap_or(self.things.len()));
        if at < 1 << 16 {
            if at >= self.things.len() {
                self.things.resize(at + 1, None);
            }
            self.things[at] = Some(thing);
        }
    }
    fn save(&mut self) {
        if self.kept.len() < 256 {
            self.kept.push(self.now.clone());
        }
    }
    fn restore(&mut self, level: i32) {
        let count = if level < 0 { self.kept.len() as i32 + level } else { level - 1 };
        if let Ok(count) = usize::try_from(count) {
            if count < self.kept.len() {
                self.now = self.kept.swap_remove(count);
                self.kept.truncate(count);
            }
        }
    }
    fn scale(&mut self, port: bool, [a, b, c, d]: [f64; 4]) {
        let area = if port { &mut self.now.port } else { &mut self.now.window };
        if b != 0.0 && d != 0.0 {
            (area[2], area[3]) = (area[2] * a / b, area[3] * c / d);
        }
    }
    fn dot(&mut self, at: P, ink: Color) {
        let mask = { let m = self.matrix(); self.mask(Self::rectangle([at.0, at.1, at.0 + 1.0, at.1 + 1.0]).mapped(&m).path(), false) };
        self.paint(&mask, &Brush::Solid(ink), COPY);
    }
    fn pattern_blit(&mut self, area: [f64; 4], code: u32) {
        let (m, brush) = (self.matrix(), self.now.brush.clone());
        let mask = self.mask(Self::rectangle([area[0], area[1], area[0] + area[2], area[1] + area[3]]).mapped(&m).path(), false);
        // Schwarz, Weiß und Umkehren brauchen keinen Pinsel.
        let brush = if matches!(code, 0 | 0xff | 0x55) { Brush::Solid(0) } else { brush };
        self.paint(&mask, &brush, code);
    }
    fn finish(self) -> Option<Vec<u32>> {
        self.drawn.then_some(self.pixels)
    }
}
fn make_brush(style: u32, ink: u32, hatch: u32) -> Brush {
    match style { 0 => Brush::Solid(color(ink)), 2 => Brush::Hatch(hatch, color(ink)), _ => Brush::None }
}
fn letters(sizes: [i32; 3], flags: [u8; 3], family: u8, name: impl Iterator<Item = char>) -> Letters {
    let name: alloc::string::String = name.take_while(|&c| c != '\0').map(|c| c.to_ascii_lowercase()).collect();
    Letters { height: sizes[0].into(), angle: f64::from(sizes[1]) / 10.0, weight: sizes[2], italic: flags[0] != 0, underline: flags[1] != 0, strike: flags[2] != 0,
        console: family & 3 == 1 || ["consol", "courier", "mono", "fixed", "terminal"].iter().any(|part| name.contains(part)) }
}
fn stock(number: u32) -> Option<Thing> {
    let solid = |ink| Some(Thing::Brush(Brush::Solid(ink)));
    match number {
        0 => solid(0xff_ffff),
        1 => solid(0xc0_c0c0),
        2 => solid(0x80_8080),
        3 => solid(0x40_4040),
        4 => solid(0),
        5 => Some(Thing::Brush(Brush::None)),
        6..=8 => Some(Thing::Pen(Pen { style: if number == 8 { 5 } else { 0 }, width: 0.0, color: if number == 6 { 0xff_ffff } else { 0 } })),
        10 | 11 | 16 => Some(Thing::Letters(letters([-13, 0, 400], [0; 3], 1, "".chars()))),
        12..=17 => Some(Thing::Letters(letters([-13, 0, 400], [0; 3], 0, "".chars()))),
        _ => None,
    }
}
/// Punkte des Bilds für eine Größe in Twips
fn canvas((wide, high): (i32, i32)) -> (i32, i32) {
    let (wide, high) = (f64::from(wide) * FINE / 15.0, f64::from(high) * FINE / 15.0);
    let less = (SIDE / wide.max(high)).min(1.0);
    ((wide * less).max(1.0) as i32, (high * less).max(1.0) as i32)
}
/// Ein abgespieltes Bild und die Größe in Twips, die es haben will
pub struct Played {
    pub size: (i32, i32),
    pub found: Found,
}
fn sized(given: (i32, i32), own: P) -> (i32, i32) {
    let side = |given: i32, own: f64| if given > 0 { given } else { own.clamp(15.0, crate::format::FAR.into()) as i32 };
    (side(given.0, own.0), side(given.1, own.1))
}

/// Windows-Metadatei. `size` 0 heißt: so groß, wie sie selbst sein will.
pub fn wmf(data: &[u8], size: (i32, i32), room: usize) -> Option<Played> {
    let signed = |data: &[u8], at: usize| Some(f64::from(half(data, at)? as i16));
    // Davor kann ein zweiter Kopf mit der Größe stehen.
    let (mut window, mut data, mut own) = (None, data, (0.0, 0.0));
    if number(data, 0)? == 0x9ac6_cdd7 {
        let (l, t, r, b) = (signed(data, 6)?, signed(data, 8)?, signed(data, 10)?, signed(data, 12)?);
        let inch = f64::from(half(data, 14)?.max(1));
        window = Some([l, t, r - l, b - t]);
        own = ((r - l).abs() * 1440.0 / inch, (b - t).abs() * 1440.0 / inch);
        data = data.get(22..)?;
    }
    let start = 2 * half(data, 2)? as usize;
    // Ohne den Kopf nennt sie ihre Maße erst unterwegs.
    if window.is_none() {
        let (mut at, mut corner, mut found, mut spread) = (start, (0.0, 0.0), None, None::<[f64; 4]>);
        while let Some(length) = number(data, at).map(|words| (words as usize).saturating_mul(2)).filter(|&length| length >= 6) {
            let kind = half(data, at + 4)?;
            // Ganz ohne Maße gilt die Fläche, die ihre Bitmaps füllen.
            if let Some(first) = match kind { 0x940 => Some(4), 0xb41 => Some(6), 0xf43 => Some(7), _ => None } {
                let n = |i: usize| signed(data, at + 6 + 2 * (first + i));
                if let (Some(high), Some(wide), Some(y), Some(x)) = (n(0), n(1), n(2), n(3)) {
                    let old = spread.unwrap_or([x, y, x, y]);
                    spread = Some([old[0].min(x), old[1].min(y), old[2].max(x + wide), old[3].max(y + high)]);
                }
            }
            match kind {
                0 => break,
                0x20b => corner = (signed(data, at + 8)?, signed(data, at + 6)?),
                0x20c if found.is_none() => found = Some((signed(data, at + 8)?, signed(data, at + 6)?)),
                _ => {}
            }
            at = at.checked_add(length)?;
        }
        if let Some([l, t, r, b]) = spread.filter(|area| found.is_none() && area[2] > area[0] && area[3] > area[1]) {
            (corner, found) = ((l, t), Some((r - l, b - t)));
        }
        if let Some(extent) = found {
            window = Some([corner.0, corner.1, extent.0, extent.1]);
            own = (extent.0.abs() * 15.0, extent.1.abs() * 15.0);
        }
    }
    let own_size = sized(size, own);
    let window = window.unwrap_or([0.0, 0.0, f64::from(own_size.0) / 15.0, f64::from(own_size.1) / 15.0]);
    let (wide, high) = canvas(own_size);
    if (wide * high) as usize > room {
        return None;
    }
    let mut player = Player::new((wide, high), SAME, (1.0, 1.0));
    (player.now.mode, player.now.window, player.now.port) = (8, window, [0.0, 0.0, wide.into(), high.into()]);
    let mut at = start;
    while let Some(length) = number(data, at).map(|words| (words as usize).saturating_mul(2)).filter(|&length| length >= 6) {
        let Some(record) = data.get(at..at.checked_add(length)?) else { break };
        let kind = half(record, 4)?;
        if kind == 0 || !player.spend(20) {
            break;
        }
        wmf_record(&mut player, kind, &record[6..]);
        at += length;
    }
    Some(Played { size: own_size, found: (wide, high, player.finish()?) })
}
fn wmf_record(player: &mut Player, kind: u32, r: &[u8]) -> Option<()> {
    let n = |i: usize| Some(f64::from(half(r, 2 * i)? as i16));
    let w = |i: usize| half(r, 2 * i);
    // Bei fast allen stehen die Angaben rückwärts: erst unten, dann rechts, oben, links.
    let area = |i: usize| Some([n(i + 3)?, n(i + 2)?, n(i + 1)?, n(i)?]);
    let points = |from: usize, count: usize| (0..count).map(|i| Some((n(from + 2 * i)?, n(from + 2 * i + 1)?))).collect::<Option<Vec<P>>>();
    let m = player.matrix();
    match kind {
        0x1e => player.save(),
        0x127 => player.restore(n(0)? as i32),
        0x102 => player.now.opaque = w(0)? == 2,
        0x104 => player.now.rop = w(0)?,
        0x106 => player.now.even = w(0)? != 2,
        0x108 => player.now.extra = n(0)?,
        0x12e => player.now.align = w(0)?,
        0x201 => player.now.paper = color(number(r, 0)?),
        0x209 => player.now.ink = color(number(r, 0)?),
        0x20b => (player.now.window[0], player.now.window[1]) = (n(1)?, n(0)?),
        0x20c => (player.now.window[2], player.now.window[3]) = (n(1)?, n(0)?),
        0x20f => (player.now.window[0], player.now.window[1]) = (player.now.window[0] + n(1)?, player.now.window[1] + n(0)?),
        0x410 => player.scale(false, [n(3)?, n(2)?, n(1)?, n(0)?]),
        0x12d => {
            let thing = player.things.get(w(0)? as usize)?.clone();
            player.select(thing);
        }
        0x1f0 => *player.things.get_mut(w(0)? as usize)? = None,
        0x2fa => player.keep(Thing::Pen(Pen { style: w(0)?, width: n(1)?, color: color(number(r, 6)?) }), None),
        0x2fc => player.keep(Thing::Brush(make_brush(w(0)?, number(r, 2)?, w(3)?)), None),
        0x2fb => {
            let flags = [*r.get(10)?, *r.get(11)?, *r.get(12)?];
            player.keep(Thing::Letters(letters([n(0)? as i32, n(2)? as i32, n(4)? as i32], flags, *r.get(17)?, r.get(18..)?.iter().map(|&c| char::from(c)))), None);
        }
        0x142 => player.keep(bitmap(r.get(4..)?, None, false).map_or(Thing::Other, |found| Thing::Brush(Brush::Pattern(Rc::new(found)))), None),
        // Auch was es hier nicht gibt, belegt eine Nummer.
        0xf7 | 0x1f9 | 0x6ff => player.keep(Thing::Other, None),
        0x214 => player.now.place = (n(1)?, n(0)?),
        0x213 => player.onward(&[(n(1)?, n(0)?)], false),
        0x415 | 0x416 => player.clip(&Player::rectangle(area(0)?).mapped(&m), if kind == 0x416 { 1 } else { 4 }, false),
        0x418 => player.shape(Shape::polygon(Player::arc(area(0)?, 0.0, 2.0 * PI), true).mapped(&m), true),
        0x41b => player.boxed(area(0)?),
        0x61c => player.rounded(area(2)?, (n(1)?, n(0)?)),
        0x817 | 0x81a | 0x830 => player.round(area(4)?, (n(3)?, n(2)?), (n(1)?, n(0)?), match kind { 0x817 => 0, 0x830 => 1, _ => 2 }),
        0x41f => player.dot((n(3)?, n(2)?), color(number(r, 0)?)),
        0x324 | 0x325 => player.shape(Shape::polygon(points(1, w(0)? as usize)?, kind == 0x324).mapped(&m), kind == 0x324),
        0x538 => {
            let count = w(0)? as usize;
            let (mut shape, mut from) = (Shape::default(), 1 + count);
            for i in 0..count {
                let more = w(1 + i)? as usize;
                shape.parts.push((points(from, more)?, true));
                from += 2 * more;
            }
            player.shape(shape.mapped(&m), true);
        }
        0x61d => player.pattern_blit([n(5)?, n(4)?, n(3)?, n(2)?], number(r, 0)? >> 16 & 255),
        0x521 => {
            let count = w(0)? as usize;
            let text: Vec<u16> = r.get(2..2 + count)?.iter().map(|&byte| latin(byte)).collect();
            let after = 1 + count.div_ceil(2);
            player.text(&text, (n(after + 1)?, n(after)?), &[], 0, None);
        }
        0xa32 => {
            let (count, options) = (w(2)? as usize, w(3)?);
            let boxed = options & 6 != 0;
            let from = if boxed { 16 } else { 8 };
            let text: Vec<u16> = r.get(from..from + count)?.iter().map(|&byte| latin(byte)).collect();
            let after = from / 2 + count.div_ceil(2);
            let steps: Vec<f64> = (0..count).map_while(|i| n(after + i)).collect();
            player.text(&text, (n(1)?, n(0)?), if steps.len() == count { &steps } else { &[] }, options, if boxed { Some([n(4)?, n(5)?, n(6)?, n(7)?]) } else { None });
        }
        0x940 | 0xb41 | 0xf43 | 0xd33 => {
            // Fehlt die Bitmap, ist es nur eine Fläche.
            let code = number(r, 0)? >> 16 & 255;
            let (from, source, target) = match kind {
                0x940 => (8, [n(3)?, n(2)?, n(5)?, n(4)?], [n(7)?, n(6)?, n(5)?, n(4)?]),
                0xb41 => (10, [n(5)?, n(4)?, n(3)?, n(2)?], [n(9)?, n(8)?, n(7)?, n(6)?]),
                0xf43 => (11, [n(6)?, n(5)?, n(4)?, n(3)?], [n(10)?, n(9)?, n(8)?, n(7)?]),
                _ => (9, [n(4)?, n(3)?, n(6)?, n(5)?], [n(8)?, n(7)?, n(6)?, n(5)?]),
            };
            let Some(found) = bitmap(r.get(2 * from..)?, None, false) else {
                if kind == 0x940 {
                    player.pattern_blit([n(8)?, n(7)?, n(6)?, n(5)?], code);
                }
                return None;
            };
            player.spend(found.2.len());
            let source = if kind == 0xf43 || kind == 0xd33 { [source[0], f64::from(found.1) - source[1] - source[3], source[2], source[3]] } else { source };
            player.picture(&found, source, (target[0], target[1]), (target[2], 0.0), (0.0, target[3]), if kind == 0xd33 { COPY } else { code }, None, None);
        }
        _ => {}
    }
    Some(())
}

/// Erweiterte Metadatei
pub fn emf(data: &[u8], size: (i32, i32), room: usize) -> Option<Played> {
    let n = |at: usize| Some(f64::from(number(data, at)? as i32));
    if number(data, 0)? != 1 || number(data, 40)? != 0x464d_4520 {
        return None;
    }
    let (frame, device, metre) = ([n(24)?, n(28)?, n(32)?, n(36)?], (n(72)?.max(1.0), n(76)?.max(1.0)), (n(80)?.max(1.0), n(84)?.max(1.0)));
    let dots = (device.0 / metre.0, device.1 / metre.1);
    // Der Rahmen steht in Hundertstelmillimetern.
    let area = [frame[0] * dots.0 / 100.0, frame[1] * dots.1 / 100.0, frame[2] * dots.0 / 100.0, frame[3] * dots.1 / 100.0];
    if area[2] <= area[0] || area[3] <= area[1] {
        return None;
    }
    let own = sized(size, ((frame[2] - frame[0]) * 1440.0 / 2540.0, (frame[3] - frame[1]) * 1440.0 / 2540.0));
    let (wide, high) = canvas(own);
    if (wide * high) as usize > room {
        return None;
    }
    let (x, y) = (f64::from(wide) / (area[2] - area[0]), f64::from(high) / (area[3] - area[1]));
    let mut player = Player::new((wide, high), [x, 0.0, 0.0, y, -area[0] * x, -area[1] * y], dots);
    let mut at = 0usize;
    while let (Some(kind), Some(length)) = (number(data, at), number(data, at + 4).map(|length| length as usize).filter(|&length| length >= 8)) {
        let Some(record) = data.get(at..at.checked_add(length)?) else { break };
        if kind == 14 || !player.spend(20) {
            break;
        }
        emf_record(&mut player, kind, record);
        at += length;
    }
    Some(Played { size: own, found: (wide, high, player.finish()?) })
}
fn rects(record: &[u8], at: usize) -> Option<Vec<[f64; 4]>> {
    let (head, count) = (number(record, at)? as usize, number(record, at + 8)? as usize);
    let from = at.checked_add(head)?;
    if count > record.len() / 16 {
        return None;
    }
    (0..count).map(|i| {
        let n = |k: usize| Some(f64::from(number(record, from + 16 * i + 4 * k)? as i32));
        Some([n(0)?, n(1)?, n(2)?, n(3)?])
    }).collect()
}
fn emf_record(player: &mut Player, kind: u32, r: &[u8]) -> Option<()> {
    let u = |at: usize| number(r, at);
    let n = |at: usize| Some(f64::from(number(r, at)? as i32));
    let area = |at: usize| Some([n(at)?, n(at + 4)?, n(at + 8)?, n(at + 12)?]);
    let floats = |at: usize| Some([0, 1, 2, 3, 4, 5].map(|i| number(r, at + 4 * i).map_or(0.0, |bits| f64::from(f32::from_bits(bits)))));
    let short = matches!(kind, 85..=92);
    let points = |from: usize, count: usize| {
        if count > r.len() {
            return None;
        }
        (0..count).map(|i| {
            let half = |at: usize| Some(f64::from(half(r, at)? as i16));
            if short { Some((half(from + 4 * i)?, half(from + 4 * i + 2)?)) } else { Some((n(from + 8 * i)?, n(from + 8 * i + 4)?)) }
        }).collect::<Option<Vec<P>>>()
    };
    let bits = |at: usize, alpha: bool| {
        let part = |at: usize| {
            let from = u(at)? as usize;
            r.get(from..from.checked_add(u(at + 4)? as usize)?)
        };
        bitmap(part(at)?, Some(part(at + 8)?), alpha)
    };
    let m = player.matrix();
    let mapped = |points: Vec<P>| points.into_iter().map(|point| to(&m, point)).collect::<Vec<P>>();
    match kind {
        2 | 85 => player.shape(Player::curves(&mapped(points(28, u(24)? as usize)?)), false),
        3 | 86 | 4 | 87 => {
            let closed = matches!(kind, 3 | 86);
            player.shape(Shape::polygon(mapped(points(28, u(24)? as usize)?), closed), closed);
        }
        5 | 88 | 6 | 89 => player.onward(&points(28, u(24)? as usize)?, matches!(kind, 5 | 88)),
        7 | 90 | 8 | 91 => {
            let (count, all, closed) = (u(24)? as usize, u(28)? as usize, matches!(kind, 8 | 91));
            let all = mapped(points(32usize.checked_add(count.checked_mul(4)?)?, all)?);
            let (mut shape, mut from) = (Shape::default(), 0usize);
            for i in 0..count {
                let end = from.checked_add(u(32 + 4 * i)? as usize)?;
                shape.parts.push((all.get(from..end)?.to_vec(), closed));
                from = end;
            }
            player.shape(shape, closed);
        }
        56 | 92 => {
            let count = u(24)? as usize;
            let list = points(28, count)?;
            let kinds = r.get(28 + count * if short { 4 } else { 8 }..)?.get(..count)?;
            let (mut shape, mut i) = (Shape::default(), 0);
            shape.go(to(&m, player.now.place));
            while i < count {
                let at = to(&m, list[i]);
                let more = kinds[i] & 6 == 4 && i + 2 < count;
                match kinds[i] & 6 {
                    6 => shape.go(at),
                    4 if more => shape.curve(at, to(&m, list[i + 1]), to(&m, list[i + 2])),
                    _ => shape.line(at),
                }
                i += if more { 2 } else { 0 };
                if kinds[i] & 1 != 0 {
                    shape.close();
                }
                player.now.place = list[i];
                i += 1;
            }
            shape.parts.retain(|(points, _)| points.len() > 1);
            player.shape(shape, false);
        }
        9 | 11 => {
            let area = if kind == 9 { &mut player.now.window } else { &mut player.now.port };
            (area[2], area[3]) = (n(8)?, n(12)?);
        }
        10 | 12 => {
            let area = if kind == 10 { &mut player.now.window } else { &mut player.now.port };
            (area[0], area[1]) = (n(8)?, n(12)?);
        }
        31 | 32 => player.scale(kind == 31, [n(8)?, n(12)?, n(16)?, n(20)?]),
        15 => player.dot((n(8)?, n(12)?), color(u(16)?)),
        17 => player.now.mode = u(8)?,
        18 => player.now.opaque = u(8)? == 2,
        19 => player.now.even = u(8)? != 2,
        20 => player.now.rop = u(8)?,
        22 => player.now.align = u(8)?,
        24 => player.now.ink = color(u(8)?),
        25 => player.now.paper = color(u(8)?),
        27 => player.now.place = (n(8)?, n(12)?),
        29 | 30 => player.clip(&Player::rectangle(area(8)?).mapped(&m), if kind == 30 { 1 } else { 4 }, false),
        33 => player.save(),
        34 => player.restore(u(8)? as i32),
        35 => player.now.world = floats(8)?,
        36 => {
            let new = floats(8)?;
            player.now.world = match u(32)? { 1 => SAME, 2 => chain(&new, &player.now.world), 3 => chain(&player.now.world, &new), _ => new };
        }
        37 => {
            let number = u(8)?;
            let thing = if number >> 31 != 0 { stock(number & 0x7fff_ffff) } else { player.things.get(number as usize)?.clone() };
            player.select(thing);
        }
        38 => player.keep(Thing::Pen(Pen { style: u(12)?, width: n(16)?, color: color(u(24)?) }), Some(u(8)? as usize)),
        95 => {
            // Kosmetische Stifte sind immer einen Punkt breit.
            let style = if u(36)? == 1 { 5 } else { u(28)? };
            player.keep(Thing::Pen(Pen { style, width: if style & 0xf_0000 == 0 { 0.0 } else { n(32)? }, color: color(u(40)?) }), Some(u(8)? as usize));
        }
        39 => player.keep(Thing::Brush(make_brush(u(12)?, u(16)?, u(20)?)), Some(u(8)? as usize)),
        93 | 94 => player.keep(bits(16, false).map_or(Thing::Other, |found| Thing::Brush(Brush::Pattern(Rc::new(found)))), Some(u(8)? as usize)),
        82 => {
            let name: Vec<u16> = r.get(40..104)?.chunks(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
            player.keep(Thing::Letters(letters([u(12)? as i32, u(20)? as i32, u(28)? as i32], [r[32], r[33], r[34]], r[39], from_utf16(&name))), Some(u(8)? as usize));
        }
        40 => *player.things.get_mut(u(8)? as usize)? = None,
        41 => {
            let (x, y, radius) = (n(8)?, n(12)?, n(16)?);
            let (from, sweep) = (f64::from(f32::from_bits(u(20)?)) * PI / 180.0, f64::from(f32::from_bits(u(24)?)).clamp(-360.0, 360.0) * PI / 180.0);
            player.onward(&Player::arc([x - radius, y - radius, x + radius, y + radius], -from, -sweep), false);
        }
        42 => player.shape(Shape::polygon(Player::arc(area(8)?, 0.0, 2.0 * PI), true).mapped(&m), true),
        43 => player.boxed(area(8)?),
        44 => player.rounded(area(8)?, (n(24)?, n(28)?)),
        45 | 46 | 47 | 55 => player.round(area(8)?, (n(24)?, n(28)?), (n(32)?, n(36)?), match kind { 45 => 0, 46 => 1, 47 => 2, _ => 3 }),
        54 => player.onward(&[(n(8)?, n(12)?)], false),
        57 => player.now.against = u(8)? != 2,
        58 => player.now.miter = f64::from(u(8)?),
        59 => player.path = Some(Shape::default()),
        60 => player.done = player.path.take()?,
        61 => player.path.as_mut()?.close(),
        62..=64 => {
            let shape = core::mem::take(&mut player.done);
            if kind != 64 {
                player.fill(&shape);
            }
            if kind != 62 {
                player.stroke(&shape);
            }
        }
        67 => {
            let (shape, even) = (core::mem::take(&mut player.done), player.now.even);
            player.clip(&shape, u(8)?, even);
        }
        68 => (player.path, player.done) = (None, Shape::default()),
        71 | 74 | 73 => {
            let (list, old) = (rects(r, if kind == 71 { 32 } else { 28 })?, player.now.brush.clone());
            if kind == 71 {
                let number = u(28)?;
                let thing = if number >> 31 != 0 { stock(number & 0x7fff_ffff) } else { player.things.get(number as usize)?.clone() };
                player.select(thing);
            }
            for area in list {
                player.pattern_blit([area[0], area[1], area[2] - area[0], area[3] - area[1]], if kind == 73 { 0x55 } else { PATTERN });
            }
            player.now.brush = old;
        }
        75 => {
            let mode = u(12)?;
            if u(8)? == 0 {
                player.now.clip = None;
            } else {
                // Diese Angaben stehen schon in Punkten des Geräts.
                let shape = Player::region_shape(&rects(r, 16)?, &player.base);
                player.clip(&shape, mode, false);
            }
        }
        76..=78 | 114 | 116 => {
            let (target, code) = (area(24)?, u(40)?);
            if u(88)? == 0 {
                player.pattern_blit(target, code >> 16 & 255);
                return None;
            }
            let found = bits(84, kind == 114)?;
            player.spend(found.2.len());
            let source = [n(44)?, n(48)?, if matches!(kind, 76 | 78) { target[2] } else { n(100)? }, if matches!(kind, 76 | 78) { target[3] } else { n(104)? }];
            let (right, down) = ((target[2], 0.0), (0.0, target[3]));
            player.picture(&found, source, (target[0], target[1]), right, down, code >> 16 & 255, (kind == 114).then_some(code), (kind == 116).then(|| color(code)));
        }
        79 => {
            let (list, found) = (points(24, 3)?, bits(96, false)?);
            let side = |i: usize| (list[i].0 - list[0].0, list[i].1 - list[0].1);
            player.picture(&found, area(48)?, list[0], side(1), side(2), COPY, None, None);
        }
        80 | 81 => {
            let found = bits(48, false)?;
            player.spend(found.2.len());
            let source = area(32)?;
            let (wide, high) = if kind == 80 { (source[2], source[3]) } else { (n(72)?, n(76)?) };
            let source = [source[0], f64::from(found.1) - source[1] - source[3], source[2], source[3]];
            player.picture(&found, source, (n(24)?, n(28)?), (wide, 0.0), (0.0, high), if kind == 80 { COPY } else { u(68)? >> 16 & 255 }, None, None);
        }
        83 | 84 => {
            let (count, from, options) = (u(44)? as usize, u(48)? as usize, u(52)?);
            let text: Vec<u16> = if kind == 84 { r.get(from..from.checked_add(count.checked_mul(2)?)?)?.chunks(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect() }
                else { r.get(from..from.checked_add(count)?)?.iter().map(|&byte| latin(byte)).collect() };
            let steps = u(72)? as usize;
            // Mit ETO_PDY stehen zu jedem Zeichen zwei Abstände.
            let wide = if options & 0x2000 != 0 { 8 } else { 4 };
            let steps: Vec<f64> = if steps == 0 { Vec::new() } else { (0..count).map_while(|i| n(steps.checked_add(wide * i)?)).collect() };
            // Ohne eigene Zeichen (ETO_GLYPH_INDEX) sind es Nummern einer fremden Schrift.
            if options & 0x10 == 0 {
                player.text(&text, (n(36)?, n(40)?), if steps.len() == count { &steps } else { &[] }, options, Some(area(56)?));
            }
        }
        108 => {
            let (count, options) = (u(16)? as usize, u(20)?);
            let boxed = options & 0x100 == 0;
            let from = if boxed { 52usize } else { 36 };
            let text: Vec<u16> = if options & 0x200 != 0 { r.get(from..from.checked_add(count)?)?.iter().map(|&byte| byte.into()).collect() }
                else { r.get(from..from.checked_add(count.checked_mul(2)?)?)?.chunks(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect() };
            player.text(&text, (n(8)?, n(12)?), &[], options & 6, if boxed { Some(area(36)?) } else { None });
        }
        118 => gradient(player, r, &m)?,
        _ => {}
    }
    Some(())
}
fn gradient(player: &mut Player, r: &[u8], m: &Matrix) -> Option<()> {
    let (count, meshes, mode) = (number(r, 24)? as usize, number(r, 28)? as usize, number(r, 32)?);
    if count > r.len() / 16 || meshes > r.len() / 8 {
        return None;
    }
    let vertex = |i: usize| {
        let at = 36 + 16 * i;
        let ink = |k: usize| Some(f64::from(half(r, at + 8 + 2 * k)?) / 256.0);
        Some(((f64::from(number(r, at)? as i32), f64::from(number(r, at + 4)? as i32)), [ink(0)?, ink(1)?, ink(2)?]))
    };
    let from = 36 + 16 * count;
    let wide = player.size.0;
    for mesh in 0..meshes {
        let pick = |k: usize| vertex((number(r, from + if mode == 2 { 12 } else { 8 } * mesh + 4 * k)? as usize).min(count));
        let (a, b) = (pick(0)?, pick(1)?);
        let triangles = if mode == 2 { vec![[a, b, pick(2)?]] } else {
            let (one, two) = if mode == 0 { (((b.0.0, a.0.1), b.1), ((a.0.0, b.0.1), a.1)) } else { (((b.0.0, a.0.1), a.1), ((a.0.0, b.0.1), b.1)) };
            vec![[a, one, b], [a, b, two]]
        };
        for triangle in triangles {
            let p = triangle.map(|(point, _)| to(m, point));
            let whole = (p[1].0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (p[1].1 - p[0].1);
            if whole.abs() < 1e-9 {
                continue;
            }
            let mask = player.mask(Shape::polygon(p, true).path(), false);
            if mask.bounds.is_empty() {
                continue;
            }
            for y in mask.bounds.top..mask.bounds.bottom {
                for (x, &cover) in (mask.bounds.left..mask.bounds.right).zip(mask.row(y)) {
                    let q = (f64::from(x) + 0.5, f64::from(y) + 0.5);
                    let second = ((q.0 - p[0].0) * (p[2].1 - p[0].1) - (p[2].0 - p[0].0) * (q.1 - p[0].1)) / whole;
                    let third = ((p[1].0 - p[0].0) * (q.1 - p[0].1) - (q.0 - p[0].0) * (p[1].1 - p[0].1)) / whole;
                    let part = |i: usize| (triangle[0].1[i] * (1.0 - second - third) + triangle[1].1[i] * second + triangle[2].1[i] * third).clamp(0.0, 255.0) as u32;
                    player.put((y * wide + x) as usize, part(0) << 16 | part(1) << 8 | part(2), cover.into(), COPY);
                }
            }
        }
    }
    Some(())
}
