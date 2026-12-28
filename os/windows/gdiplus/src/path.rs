// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrisse, ihre Verzerrungen, und wie ein Stift daraus eine Fläche macht.
use crate::{brush::End, *};
use alloc::{vec, vec::Vec};
use grafik::{Mask, Rect};

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn sin(x: f64) -> f64;
    fn cos(x: f64) -> f64;
    fn atan2(y: f64, x: f64) -> f64;
    fn sqrt(x: f64) -> f64;
}

#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}
impl core::ops::Add for Point {
    type Output = Point;
    fn add(self, other: Point) -> Point {
        at(self.x + other.x, self.y + other.y)
    }
}
impl core::ops::Sub for Point {
    type Output = Point;
    fn sub(self, other: Point) -> Point {
        at(self.x - other.x, self.y - other.y)
    }
}
impl core::ops::Mul<f64> for Point {
    type Output = Point;
    fn mul(self, by: f64) -> Point {
        at(self.x * by, self.y * by)
    }
}
pub fn at(x: f64, y: f64) -> Point {
    Point { x, y }
}
fn length(point: Point) -> f64 {
    unsafe { sqrt(point.x * point.x + point.y * point.y) }
}

/// x' = x·m0 + y·m2 + m4, y' = x·m1 + y·m3 + m5
pub struct Matrix(pub [f32; 6]);
impl Matrix {
    fn apply(&self, p: Point) -> Point {
        let m = self.0.map(f64::from);
        at(p.x * m[0] + p.y * m[2] + m[4], p.x * m[1] + p.y * m[3] + m[5])
    }
}

/// Nach dem Anfang geht es immer in Kurven weiter. Eine Gerade ist auch eine.
#[derive(Clone)]
pub struct Figure {
    start: Point,
    parts: Vec<Part>,
    closed: bool,
}
#[derive(Clone, Copy)]
enum Part {
    Line(Point),
    Curve([Point; 3]),
}
impl Part {
    fn end(&self) -> Point {
        match self {
            Part::Line(end) | Part::Curve([_, _, end]) => *end,
        }
    }
    fn mapped(self, work: &impl Fn(Point) -> Point) -> Part {
        match self {
            Part::Line(end) => Part::Line(work(end)),
            Part::Curve(points) => Part::Curve(points.map(work)),
        }
    }
}
impl Figure {
    fn end(&self) -> Point {
        self.parts.last().map_or(self.start, Part::end)
    }
    /// Alles aus geraden Stücken, ohne doppelte Punkte
    fn points(&self) -> Vec<Point> {
        let mut all = vec![self.start];
        let mut add = |point: Point| if all.last() != Some(&point) { all.push(point) };
        let mut last = self.start;
        for part in &self.parts {
            if let Part::Curve([a, b, end]) = *part {
                let size = length(a - last).max(length(b - last)).max(length(end - last));
                let count = (size as usize / 2 + 6).min(96);
                for i in 1..count {
                    let (t, u) = (i as f64 / count as f64, 1.0 - i as f64 / count as f64);
                    add(last * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + end * (t * t * t));
                }
            }
            last = part.end();
            add(last);
        }
        all
    }
}
#[derive(Clone, Default)]
pub struct Path {
    figures: Vec<Figure>,
    /// Wo sich Umrisse überlagern, ist abwechselnd ein Loch.
    pub even: bool,
}
impl Path {
    /// Setzt den offenen Umriss mit einer Geraden dorthin fort oder beginnt einen neuen.
    fn reach(&mut self, point: Point) -> &mut Figure {
        if self.figures.last().is_none_or(|figure| figure.closed) {
            self.figures.push(Figure { start: point, parts: Vec::new(), closed: false });
        }
        let last = self.figures.len() - 1;
        let figure = &mut self.figures[last];
        if figure.end() != point {
            figure.parts.push(Part::Line(point));
        }
        figure
    }
    pub fn arc(&mut self, corner: Point, size: Point, start: f64, sweep: f64) {
        const DEGREE: f64 = core::f64::consts::PI / 180.0;
        let (middle, rx, ry) = (corner + size * 0.5, size.x / 2.0, size.y / 2.0);
        // Die Winkel gelten so, wie man sie sieht. Auf einer flachen Ellipse sind das andere als auf dem Kreis dahinter.
        let real = |degrees: f64| {
            let turns = (degrees / 360.0) as i64 as f64 * 360.0;
            let angle = (degrees - turns) * DEGREE;
            let seen = unsafe { atan2(sin(angle) * rx, cos(angle) * ry) };
            // `atan2` liefert höchstens eine halbe Drehung, der Rest kommt wieder dazu.
            let missing = ((angle - seen) / (2.0 * core::f64::consts::PI) + if angle > seen { 0.5 } else { -0.5 }) as i64 as f64;
            seen + (missing * 360.0 + turns) * DEGREE
        };
        let sweep = sweep.clamp(-360.0, 360.0);
        let (from, to) = (real(start), real(start + sweep));
        let on = |angle: f64| unsafe { middle + at(cos(angle) * rx, sin(angle) * ry) };
        let toward = |angle: f64| unsafe { at(-sin(angle) * rx, cos(angle) * ry) };
        let quarters = sweep.abs() / 90.0;
        let whole = quarters as usize;
        let count = (whole + usize::from(whole as f64 != quarters)).max(1);
        let step = (to - from) / count as f64;
        // So lang sind die Arme der Zwischenpunkte, damit die Kurve ein Kreis wird.
        let arm = unsafe { 4.0 / 3.0 * (1.0 - cos(step / 2.0)) / if sin(step / 2.0) == 0.0 { 1.0 } else { sin(step / 2.0) } };
        let figure = self.reach(on(from));
        for i in 0..count {
            let (a, b) = (from + step * i as f64, from + step * (i + 1) as f64);
            figure.parts.push(Part::Curve([on(a) + toward(a) * arm, on(b) - toward(b) * arm, on(b)]));
        }
    }
    pub fn ellipse(corner: Point, size: Point) -> Path {
        let mut path = Path::default();
        path.arc(corner, size, 0.0, 360.0);
        path.close();
        path
    }
    pub fn rectangle(corner: Point, size: Point) -> Path {
        let mut path = Path::default();
        path.reach(corner);
        for point in [at(corner.x + size.x, corner.y), corner + size, at(corner.x, corner.y + size.y)] {
            path.reach(point);
        }
        path.close();
        path
    }
    /// Fehlt einem der Umrisse der Schluss?
    pub fn is_open(&self) -> bool {
        self.figures.iter().any(|figure| !figure.closed)
    }
    pub fn line(from: Point, to: Point) -> Path {
        let mut path = Path::default();
        path.reach(from);
        path.reach(to);
        path
    }
    fn close(&mut self) {
        if let Some(figure) = self.figures.last_mut() {
            figure.closed = true;
        }
    }
    pub fn mapped(&self, work: impl Fn(Point) -> Point) -> Path {
        let figures = self.figures.iter().map(|figure| Figure {
            start: work(figure.start),
            parts: figure.parts.iter().map(|part| part.mapped(&work)).collect(),
            closed: figure.closed,
        });
        Path { figures: figures.collect(), even: self.even }
    }
    pub fn filled(&self) -> Outline {
        Outline(self.figures.iter().map(Figure::points).collect())
    }
    /// Die Fläche, die ein Stift dieser Breite überstreicht. Ecken laufen spitz zu.
    pub fn stroked(&self, width: f64, ends: [End; 2]) -> Outline {
        const LONGEST: f64 = 10.0; // so weit steht eine Spitze höchstens vor, in halben Breiten
        let (mut shape, half) = (Outline::default(), width / 2.0);
        for figure in &self.figures {
            let mut points = figure.points();
            if figure.closed && points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            let count = points.len();
            if count < 2 {
                continue;
            }
            let lines = if figure.closed { count } else { count - 1 };
            let side = |i: usize| {
                let way = points[(i + 1) % count] - points[i % count];
                at(-way.y, way.x) * (half / length(way))
            };
            if !figure.closed {
                add_end(&mut shape, ends[0], points[0], side(0) * -1.0);
                add_end(&mut shape, ends[1], points[count - 1], side(lines - 1));
            }
            for i in 0..lines {
                let (from, to, out) = (points[i], points[(i + 1) % count], side(i));
                add_forward(&mut shape, &[from + out, to + out, to - out, from - out]);
                if i + 1 < lines || figure.closed {
                    let next = side((i + 1) % count);
                    let turn = out.x * next.y - out.y * next.x;
                    let (a, b) = if turn > 0.0 { (out * -1.0, next * -1.0) } else { (out, next) };
                    let both = a + b;
                    let reach = both.x * both.x + both.y * both.y;
                    // Die Spitze liegt auf der Mitte zwischen beiden Richtungen.
                    let tip = both * (2.0 * half * half / reach.max(1e-9));
                    if length(tip) <= LONGEST * half {
                        add_forward(&mut shape, &[to, to + a, to + tip, to + b]);
                    } else {
                        add_forward(&mut shape, &[to, to + a, to + b]);
                    }
                }
            }
        }
        shape
    }
}
/// Weiter draußen ist ohnehin nichts zu sehen.
fn fine(value: f64) -> i32 {
    const FAR: f64 = 8_000_000.0;
    let value = value * 256.0;
    (value + if value < 0.0 { -0.5 } else { 0.5 }).clamp(-FAR, FAR) as i32
}

/// Vielecke, die zusammen eine Fläche umschließen
#[derive(Default)]
pub struct Outline(Vec<Vec<Point>>);
impl Outline {
    /// Mit weichen Kanten zählt, wie viel von jedem Punkt bedeckt ist, sonst nur seine Mitte.
    pub fn mask(&self, clip: &Rect, even: bool, smooth: bool) -> Mask {
        let mut shape = grafik::Path::default();
        self.0.iter().for_each(|points| shape.polygon(points.iter().map(|point| (fine(point.x), fine(point.y)))));
        let mut mask = shape.fill_by(clip, even);
        if !smooth {
            self.sharpen(&mut mask, even);
        }
        mask
    }
    fn sharpen(&self, mask: &mut Mask, even: bool) {
        let (bounds, width) = (mask.bounds, mask.bounds.width().max(1) as usize);
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        for (y, row) in (bounds.top..).zip(mask.cover.chunks_exact_mut(width)) {
            row.fill(0);
            crossings.clear();
            let middle = f64::from(y) + 0.5;
            for points in &self.0 {
                for (i, &from) in points.iter().enumerate() {
                    let to = points[(i + 1) % points.len()];
                    // Genau auf der Kante gehört der Punkt zu dem, was unter ihr liegt.
                    if (from.y <= middle) != (to.y <= middle) {
                        let x = from.x + (middle - from.y) / (to.y - from.y) * (to.x - from.x);
                        crossings.push((x, if from.y <= middle { 1 } else { -1 }));
                    }
                }
            }
            crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut depth = 0;
            for pair in crossings.windows(2) {
                depth += pair[0].1;
                if depth != 0 && (!even || depth % 2 != 0) {
                    let column = |x: f64| {
                        let place = (x - 0.5 - f64::from(bounds.left)).clamp(0.0, width as f64);
                        place as usize + usize::from(place > place as usize as f64)
                    };
                    let (from, to) = (column(pair[0].0), column(pair[1].0));
                    row[from..to.max(from)].fill(255);
                }
            }
        }
    }
}
/// Was am Ende einer Linie noch dazukommt. `out` zeigt quer zu ihr und ist halb so lang, wie sie breit ist.
fn add_end(shape: &mut Outline, end: End, tip: Point, out: Point) {
    let on = at(out.y, -out.x); // weiter in Richtung der Linie
    match end {
        End::Flat => {}
        End::Square => add_forward(shape, &[tip + out, tip + out + on, tip - out + on, tip - out]),
        End::Pointed => add_forward(shape, &[tip + out, tip + on, tip - out]),
        End::Round => {
            const STEPS: usize = 16;
            let points: Vec<Point> = (0..=STEPS).map(|i| {
                let angle = core::f64::consts::PI * i as f64 / STEPS as f64;
                unsafe { tip + out * cos(angle) + on * sin(angle) }
            }).collect();
            add_forward(shape, &points);
        }
    }
}
/// Alle in derselben Richtung, damit sich überlagernde Stücke nicht aufheben
fn add_forward(shape: &mut Outline, points: &[Point]) {
    let area: f64 = (0..points.len()).map(|i| {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        a.x * b.y - b.x * a.y
    }).sum();
    if area < 0.0 {
        shape.0.push(points.iter().rev().copied().collect());
    } else {
        shape.0.push(points.to_vec());
    }
}

fn is_good(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePath(mode: i32, path: *mut u64) -> Status {
    if ready() { give(path, Path { figures: Vec::new(), even: mode == 0 }) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeletePath(path: u64) -> Status {
    drop_of::<Path>(path)
}
#[bridge::export]
pub unsafe extern "system" fn GdipClosePathFigure(path: u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    path.close();
    OK
}
/// Nur die Umrisse verschwinden, wie gefüllt wird, stellt Windows dabei auf den Anfang zurück.
#[bridge::export]
pub unsafe extern "system" fn GdipResetPath(path: u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    *path = Path { figures: Vec::new(), even: true };
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathArcI(path: u64, x: i32, y: i32, width: i32, height: i32, start: f32, sweep: f32) -> Status {
    GdipAddPathArc(path, x as f32, y as f32, width as f32, height as f32, start, sweep)
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathLine(path: u64, x1: f32, y1: f32, x2: f32, y2: f32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| is_good(&[x1, y1, x2, y2])) else { return INVALID };
    path.reach(at(x1.into(), y1.into()));
    path.reach(at(x2.into(), y2.into()));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathLineI(path: u64, x1: i32, y1: i32, x2: i32, y2: i32) -> Status {
    GdipAddPathLine(path, x1 as f32, y1 as f32, x2 as f32, y2 as f32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathArc(path: u64, x: f32, y: f32, width: f32, height: f32, start: f32, sweep: f32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| is_good(&[x, y, width, height, start, sweep]) && width > 0.0 && height > 0.0) else { return INVALID };
    path.arc(at(x.into(), y.into()), at(width.into(), height.into()), start.into(), sweep.into());
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipAddPathBezier(path: u64, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32) -> Status {
    let Some(path) = take::<Path>(path).filter(|_| is_good(&[x1, y1, x2, y2, x3, y3, x4, y4])) else { return INVALID };
    let point = |x: f32, y: f32| at(x.into(), y.into());
    path.reach(point(x1, y1)).parts.push(Part::Curve([point(x2, y2), point(x3, y3), point(x4, y4)]));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateMatrix2(m11: f32, m12: f32, m21: f32, m22: f32, dx: f32, dy: f32, matrix: *mut u64) -> Status {
    if ready() { give(matrix, Matrix([m11, m12, m21, m22, dx, dy])) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteMatrix(matrix: u64) -> Status {
    drop_of::<Matrix>(matrix)
}
#[bridge::export]
pub unsafe extern "system" fn GdipTransformPath(path: u64, matrix: u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    if let Some(matrix) = take::<Matrix>(matrix) {
        if !is_good(&matrix.0) {
            return INVALID;
        }
        *path = path.mapped(|point| matrix.apply(point));
    }
    OK
}
