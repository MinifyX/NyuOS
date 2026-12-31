// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrisse, ihre Verzerrungen, und wie ein Stift daraus eine Fläche macht.
use crate::{matrix::*, pen::{End, Style}, *};
use alloc::{vec, vec::Vec};
use grafik::{Mask, Rect};

#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn atan2(y: f64, x: f64) -> f64;
    fn sin(x: f64) -> f64;
    fn cos(x: f64) -> f64;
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
pub fn length(point: Point) -> f64 {
    unsafe { sqrt(point.x * point.x + point.y * point.y) }
}

/// Sinus und Kosinus eines Winkels in Grad
pub fn angle(degrees: f64) -> (f64, f64) {
    // Viertel genau, sonst kippen gerade Kanten um ein Millionstel.
    let turn = degrees / 90.0;
    let whole = turn.clamp(-1e9, 1e9) as i64;
    if whole as f64 == turn {
        return [(0.0, 1.0), (1.0, 0.0), (0.0, -1.0), (-1.0, 0.0)][whole.rem_euclid(4) as usize];
    }
    let angle = degrees * core::f64::consts::PI / 180.0;
    unsafe { (sin(angle), cos(angle)) }
}
pub fn root(value: f64) -> f64 {
    unsafe { sqrt(value) }
}
/// Nach dem Anfang geht es immer in Kurven weiter. Eine Gerade ist auch eine.
#[derive(Clone)]
pub struct Figure {
    pub start: Point,
    pub parts: Vec<Part>,
    pub closed: bool,
}
#[derive(Clone, Copy)]
pub enum Part {
    Line(Point),
    Curve([Point; 3]),
}
impl Part {
    pub fn end(&self) -> Point {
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
    pub fn end(&self) -> Point {
        self.parts.last().map_or(self.start, Part::end)
    }
    /// Alles aus geraden Stücken, ohne doppelte Punkte
    pub fn points(&self) -> Vec<Point> {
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
    pub figures: Vec<Figure>,
    /// Der nächste Strich beginnt einen neuen Umriss, auch wenn der letzte offen ist.
    pub cut: bool,
    /// Wo sich Umrisse überlagern, ist abwechselnd ein Loch.
    pub even: bool,
}
impl Path {
    /// Setzt den offenen Umriss mit einer Geraden dorthin fort oder beginnt einen neuen.
    pub fn reach(&mut self, point: Point) -> &mut Figure {
        if core::mem::take(&mut self.cut) || self.figures.last().is_none_or(|figure| figure.closed) {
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
    pub fn close(&mut self) {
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
        Path { figures: figures.collect(), even: self.even, cut: self.cut }
    }
    pub fn filled(&self) -> Outline {
        Outline(self.figures.iter().map(Figure::points).collect())
    }
    /// Die Fläche, die ein Stift dieser Breite überstreicht
    pub fn stroked(&self, width: f64, style: &Style) -> Outline {
        let mut shape = Outline::default();
        for figure in &self.figures {
            let mut points = figure.points();
            if figure.closed && points.len() > 1 && points.first() == points.last() {
                points.pop();
            }
            if points.len() < 2 {
                continue;
            }
            if style.dashes.is_empty() {
                add_line(&mut shape, &points, figure.closed, width, style, style.ends);
                continue;
            }
            for (piece, first, last) in dashed(&points, figure.closed, width, style) {
                let ends = [if first { style.ends[0] } else { style.dash_end }, if last { style.ends[1] } else { style.dash_end }];
                add_line(&mut shape, &piece, false, width, style, ends);
            }
        }
        shape
    }
    /// Kleinstes Rechteck darum: links, oben, rechts, unten
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut all = self.figures.iter().flat_map(Figure::points);
        let first = all.next()?;
        Some(all.fold([first.x, first.y, first.x, first.y], |[l, t, r, b], p| [l.min(p.x), t.min(p.y), r.max(p.x), b.max(p.y)]))
    }
}
/// Teilt eine Linie in Striche. Dazu, ob dort ihr Anfang oder ihr Ende liegt.
fn dashed(points: &[Point], closed: bool, width: f64, style: &Style) -> Vec<(Vec<Point>, bool, bool)> {
    const MOST: usize = 20_000;
    let lengths: Vec<f64> = style.dashes.iter().map(|part| (part * width).max(1e-3)).collect();
    let whole: f64 = lengths.iter().sum::<f64>() * if lengths.len() % 2 == 1 { 2.0 } else { 1.0 };
    let mut skip = style.offset * width;
    skip -= (skip / whole) as i64 as f64 * whole;
    if skip < 0.0 {
        skip += whole;
    }
    let mut index = 0;
    while skip >= lengths[index % lengths.len()] {
        skip -= lengths[index % lengths.len()];
        index += 1;
    }
    let mut left = lengths[index % lengths.len()] - skip;
    let mut way = points.to_vec();
    if closed {
        way.push(points[0]);
    }
    let (mut all, mut piece) = (Vec::new(), if index % 2 == 0 { vec![way[0]] } else { Vec::new() });
    let mut first = index % 2 == 0;
    for pair in way.windows(2) {
        let (mut from, to) = (pair[0], pair[1]);
        loop {
            let rest = length(to - from);
            if rest <= left {
                left -= rest;
                if !piece.is_empty() && rest > 0.0 {
                    piece.push(to);
                }
                break;
            }
            from = from + (to - from) * (left / rest);
            if piece.is_empty() {
                piece = vec![from];
            } else {
                piece.push(from);
                all.push((core::mem::take(&mut piece), core::mem::take(&mut first), false));
            }
            index += 1;
            left = lengths[index % lengths.len()];
            if all.len() > MOST {
                return all;
            }
        }
    }
    if piece.len() > 1 {
        all.push((piece, first, true));
    }
    all
}
fn add_line(shape: &mut Outline, points: &[Point], closed: bool, width: f64, style: &Style, ends: [End; 2]) {
    // Ein Pfeil endet spitz an der Stelle, an der die Linie endet, sie selbst hört also früher auf.
    let (mut own, mut tips) = (points.to_vec(), [points[0], points[points.len() - 1]]);
    for (i, _) in ends.iter().enumerate().filter(|(_, end)| !closed && **end == End::Arrow) {
        if i == 0 {
            own.reverse();
        }
        tips[i] = shorten(&mut own, width.max(2.0));
        if i == 0 {
            own.reverse();
        }
    }
    let points = &own[..];
    let (count, half) = (points.len(), width / 2.0);
    let lines = if closed { count } else { count - 1 };
    let side = |i: usize| {
        let way = points[(i + 1) % count] - points[i % count];
        at(-way.y, way.x) * (half / length(way).max(1e-9))
    };
    if !closed {
        add_end(shape, ends[0], tips[0], side(0) * -1.0);
        add_end(shape, ends[1], tips[1], side(lines - 1));
    }
    for i in 0..lines {
        let (from, to, out) = (points[i], points[(i + 1) % count], side(i));
        add_forward(shape, &[from + out, to + out, to - out, from - out]);
        if i + 1 < lines || closed {
            let next = side((i + 1) % count);
            let turn = out.x * next.y - out.y * next.x;
            let (a, b) = if turn > 0.0 { (out * -1.0, next * -1.0) } else { (out, next) };
            if style.joint == 2 {
                add_end(shape, End::Round, to, out);
                continue;
            }
            let both = a + b;
            let reach = both.x * both.x + both.y * both.y;
            // Die Spitze liegt auf der Mitte zwischen beiden Richtungen.
            let tip = both * (2.0 * half * half / reach.max(1e-9));
            if style.joint != 1 && length(tip) <= style.longest * half {
                add_forward(shape, &[to, to + a, to + tip, to + b]);
            } else {
                add_forward(shape, &[to, to + a, to + b]);
            }
        }
    }
}
/// Weiter draußen ist ohnehin nichts zu sehen.
fn fine(value: f64) -> i32 {
    const FAR: f64 = 8_000_000.0;
    let value = value * 256.0;
    (value + if value < 0.0 { -0.5 } else { 0.5 }).clamp(-FAR, FAR) as i32
}

/// Vielecke, die zusammen eine Fläche umschließen
#[derive(Default, Clone)]
pub struct Outline(pub Vec<Vec<Point>>);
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
/// Nimmt am Ende so viel weg und liefert, wo es war. Von einer zu kurzen Linie bleibt nur ein winziges Stück für die Richtung.
fn shorten(points: &mut Vec<Point>, by: f64) -> Point {
    let tip = points[points.len() - 1];
    let mut left = by;
    while points.len() > 1 {
        let (from, to) = (points[points.len() - 2], points[points.len() - 1]);
        let way = length(to - from);
        if way > left || points.len() == 2 {
            *points.last_mut().unwrap() = from + (to - from) * (1.0 - left / way.max(1e-9)).max(1e-3);
            break;
        }
        left -= way;
        points.pop();
    }
    tip
}
/// Was am Ende einer Linie noch dazukommt. `out` zeigt quer zu ihr und ist halb so lang, wie sie breit ist.
fn add_end(shape: &mut Outline, end: End, tip: Point, out: Point) {
    let on = at(out.y, -out.x); // weiter in Richtung der Linie
    // Anker sind doppelt so groß wie die Linie, aber nie kleiner als an einer von zwei Punkten. Gemessen an Windows
    let wide = 2.0 * (1.0 / length(out).max(1e-9)).max(1.0);
    let (far, ahead) = (out * wide, on * wide);
    match end {
        End::Flat => {}
        End::Square => add_forward(shape, &[tip + out, tip + out + on, tip - out + on, tip - out]),
        End::Pointed => add_forward(shape, &[tip + out, tip + on, tip - out]),
        End::SquareAnchor => {
            let (a, b) = (far * core::f64::consts::FRAC_1_SQRT_2, ahead * core::f64::consts::FRAC_1_SQRT_2);
            add_forward(shape, &[tip + a - b, tip + a + b, tip - a + b, tip - a - b]);
        }
        End::DiamondAnchor => add_forward(shape, &[tip + far, tip + ahead, tip - far, tip - ahead]),
        End::RoundAnchor => {
            add_end(shape, End::Round, tip, far);
            add_end(shape, End::Round, tip, far * -1.0);
        }
        End::Arrow => {
            let back = tip - ahead * 1.732_050_807_568_877_2;
            add_forward(shape, &[tip, back + far, back - far]);
        }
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

pub fn is_good(values: &[f32]) -> bool {
    values.iter().all(|value| value.is_finite())
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePath(mode: i32, path: *mut u64) -> Status {
    if ready() { give(path, Path { even: mode == 0, ..Path::default() }) } else { NOT_STARTED }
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
    *path = Path { even: true, ..Path::default() };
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
