// SPDX-License-Identifier: GPL-2.0-or-later
//! Umrisse aus Geraden und Kurven: verzerren, in Geraden zerlegen, messen
use crate::math::*;
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy)]
pub enum Part {
    Line(V),
    Curve([V; 3]),
}
impl Part {
    pub fn end(&self) -> V {
        match self {
            Part::Line(end) | Part::Curve([_, _, end]) => *end,
        }
    }
}
/// D2D1_PATH_SEGMENT: ohne Strich, und Ecke davor immer rund
pub const BARE: u32 = 1;
pub const ROUND: u32 = 2;
#[derive(Clone)]
pub struct Figure {
    pub start: V,
    pub parts: Vec<(Part, u32)>,
    pub hollow: bool,
    pub closed: bool,
}
#[derive(Clone, Default)]
pub struct Path {
    pub figures: Vec<Figure>,
    pub winding: bool,
}

/// Ein gerades Stück. An Kurven kennt es deren Richtung am Anfang und am Ende.
#[derive(Clone, Copy)]
pub struct Piece {
    pub from: V,
    pub to: V,
    pub ways: [V; 2],
    /// Geht ohne Ecke aus dem vorigen hervor.
    pub smooth: bool,
    pub flags: u32,
}
pub struct Flat {
    pub start: V,
    pub pieces: Vec<Piece>,
    pub hollow: bool,
    pub closed: bool,
}

/// So viele Stücke hat eine Kurve höchstens.
const FINEST: u32 = 4096;
/// Teilt eine Kurve so, dass ihre Stücke höchstens um `tolerance` danebenliegen, und nennt jede Teilstelle. Schrittweiten halbieren und
/// verdoppeln sich, wie es Direct2D macht, damit auch die Zwischenpunkte stimmen.
pub fn cut(from: V, [a, b, to]: [V; 3], tolerance: f64, mut each: impl FnMut(f64, V)) {
    let (first, last) = ((from - a * 2.0 + b) * 6.0, (a - b * 2.0 + to) * 6.0);
    let bend = |at: u32| {
        let turn = first + (last - first) * (f64::from(at) / f64::from(FINEST));
        turn.x.abs().max(turn.y.abs())
    };
    let fine = |at: u32, step: u32| {
        let length = f64::from(step) / f64::from(FINEST);
        length * length * bend(at).max(bend(at + step)) <= tolerance * 6.0
    };
    let (mut at, mut step) = (0, FINEST);
    while at < FINEST {
        while step > 1 && !fine(at, step) {
            step /= 2;
        }
        at += step;
        let t = f64::from(at) / f64::from(FINEST);
        each(t, if at == FINEST { to } else { point(from, [a, b, to], t) });
        if at % (2 * step) == 0 && at + 2 * step <= FINEST && fine(at, 2 * step) {
            step *= 2;
        }
    }
}
/// Null und Unsinn hieße endlos teilen.
fn sane(tolerance: f64) -> f64 {
    if tolerance > 1e-6 { tolerance } else { 1e-6 }
}
fn point(from: V, [a, b, to]: [V; 3], t: f64) -> V {
    let u = 1.0 - t;
    from * (u * u * u) + a * (3.0 * u * u * t) + b * (3.0 * u * t * t) + to * (t * t * t)
}
/// Richtung einer Kurve. Fallen Punkte zusammen, zeigt der nächste andere, wohin es geht.
fn way(from: V, [a, b, to]: [V; 3], t: f64) -> V {
    let u = 1.0 - t;
    let way = (a - from) * (u * u) + (b - a) * (2.0 * u * t) + (to - b) * (t * t);
    if way.dot(way) > 1e-18 {
        return way.unit();
    }
    let all = [from, a, b, to];
    let found = if t < 0.5 { all[1..].iter().map(|&p| p - from).find(|way| way.dot(*way) > 1e-18) } else { all[..3].iter().rev().map(|&p| to - p).find(|way| way.dot(*way) > 1e-18) };
    found.unwrap_or_default().unit()
}

impl Path {
    pub fn rectangle([left, top, right, bottom]: [f64; 4]) -> Path {
        let lines = [v(right, top), v(right, bottom), v(left, bottom)].map(|spot| (Part::Line(spot), 0));
        Path { figures: vec![Figure { start: v(left, top), parts: lines.into(), hollow: false, closed: true }], winding: false }
    }
    /// Rechteck mit runden Ecken. Eine Ellipse ist eins, dessen Seiten keine Länge haben.
    pub fn rounded([left, top, right, bottom]: [f64; 4], x: f64, y: f64) -> Path {
        let (x, y) = (x.abs().min((right - left).abs() / 2.0), y.abs().min((bottom - top).abs() / 2.0));
        const NEAR: f64 = 0.447_715_25;
        let corner = |corner: V, from: V, to: V| {
            let toward = |spot: V| corner + (spot - corner) * NEAR;
            (Part::Curve([toward(from), toward(to), to]), ROUND)
        };
        let line = |spot: V| (Part::Line(spot), ROUND);
        let start = v(left, top + y);
        let parts = vec![corner(v(left, top), start, v(left + x, top)), line(v(right - x, top)), corner(v(right, top), v(right - x, top), v(right, top + y)),
            line(v(right, bottom - y)), corner(v(right, bottom), v(right, bottom - y), v(right - x, bottom)), line(v(left + x, bottom)),
            corner(v(left, bottom), v(left + x, bottom), v(left, bottom - y))];
        Path { figures: vec![Figure { start, parts, hollow: false, closed: true }], winding: false }
    }
    pub fn ellipse([x, y, wide, high]: [f64; 4]) -> Path {
        let (wide, high) = (wide.abs(), high.abs());
        Path::rounded([x - wide, y - high, x + wide, y + high], wide, high)
    }
    pub fn moved(&self, matrix: &M) -> Path {
        if *matrix == M::SAME { self.clone() } else { self.each(|spot| matrix.apply(spot)) }
    }
    /// Legt die Punkte einer Schrift auf Vierundsechzigstel, so wie Windows. TrueType kennt nur einen Punkt neben der Kurve, wir schreiben sie mit zweien.
    /// Gerundet wird darum der eine, aus dem die beiden entstanden sind.
    pub fn snapped(&self) -> Path {
        let near = |spot: V| v(below(spot.x * 64.0 + 0.5) / 64.0, below(spot.y * 64.0 + 0.5) / 64.0);
        let mut new = self.clone();
        for figure in &mut new.figures {
            let mut from = figure.start;
            figure.start = near(from);
            let mut start = figure.start;
            for (part, _) in &mut figure.parts {
                let end = match *part { Part::Line(end) | Part::Curve([_, _, end]) => end };
                let to = near(end);
                *part = match *part {
                    Part::Line(_) => Part::Line(to),
                    Part::Curve([a, b, _]) => {
                        let (one, other) = (a * 1.5 - from * 0.5, b * 1.5 - end * 0.5);
                        // So genau stimmen die beiden überein, wenn sie aus einem entstanden sind.
                        const SAME: f64 = 1e-2;
                        if (one.x - other.x).abs() < SAME && (one.y - other.y).abs() < SAME {
                            let side = near((one + other) * 0.5) * (2.0 / 3.0);
                            Part::Curve([start * (1.0 / 3.0) + side, to * (1.0 / 3.0) + side, to])
                        } else {
                            Part::Curve([near(a), near(b), to])
                        }
                    }
                };
                (from, start) = (end, to);
            }
        }
        new
    }
    /// Jeder Punkt läuft einmal durch `change`.
    pub fn each(&self, change: impl Fn(V) -> V) -> Path {
        let mut new = self.clone();
        for figure in &mut new.figures {
            figure.start = change(figure.start);
            for (part, _) in &mut figure.parts {
                *part = match *part {
                    Part::Line(end) => Part::Line(change(end)),
                    Part::Curve(spots) => Part::Curve(spots.map(|spot| change(spot))),
                };
            }
        }
        new
    }
    /// Das Rechteck um alles, was sich füllen lässt
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        for figure in self.figures.iter().filter(|figure| !figure.hollow) {
            widen(&mut area, figure.start);
            let mut from = figure.start;
            for (part, _) in &figure.parts {
                if let Part::Curve(spots @ [a, b, to]) = *part {
                    for axis in [|p: V| p.x, |p: V| p.y] {
                        // Nullstellen der Ableitung
                        let (p, q, r) = (axis(a) - axis(from), axis(b) - axis(a), axis(to) - axis(b));
                        let (square, line) = (p - 2.0 * q + r, 2.0 * (q - p));
                        let inside = line * line - 4.0 * square * p;
                        let turns = if square.abs() < 1e-12 { [-p / line, f64::NAN] } else { [(-line - root(inside)) / (2.0 * square), (-line + root(inside)) / (2.0 * square)] };
                        turns.into_iter().filter(|t| inside >= 0.0 && *t > 0.0 && *t < 1.0).for_each(|t| widen(&mut area, point(from, spots, t)));
                    }
                }
                from = part.end();
                widen(&mut area, from);
            }
        }
        (area[0] <= area[2]).then_some(area)
    }
    /// Derselbe Umriss nur aus Geraden
    pub fn straight(&self, tolerance: f64) -> Path {
        let mut new = self.clone();
        for figure in &mut new.figures {
            let (mut from, mut parts) = (figure.start, Vec::with_capacity(figure.parts.len()));
            for &(part, flags) in &figure.parts {
                match part {
                    Part::Line(_) => parts.push((part, flags)),
                    Part::Curve(spots) => cut(from, spots, sane(tolerance), |_, to| parts.push((Part::Line(to), flags))),
                }
                from = part.end();
            }
            figure.parts = parts;
        }
        new
    }
    pub fn flat(&self, tolerance: f64) -> Vec<Flat> {
        let tolerance = sane(tolerance);
        self.figures.iter().map(|figure| {
            let (mut from, mut pieces) = (figure.start, Vec::with_capacity(figure.parts.len() + 1));
            for &(part, flags) in &figure.parts {
                match part {
                    Part::Line(to) => pieces.push(Piece { from, to, ways: [(to - from).unit(); 2], smooth: false, flags }),
                    Part::Curve(spots) => {
                        let (mut last, mut before) = (from, way(from, spots, 0.0));
                        let mut smooth = false;
                        cut(from, spots, tolerance, |t, to| {
                            let after = way(from, spots, t);
                            pieces.push(Piece { from: last, to, ways: [before, after], smooth, flags });
                            (last, before, smooth) = (to, after, true);
                        });
                    }
                }
                from = part.end();
            }
            if figure.closed && from != figure.start {
                pieces.push(Piece { from, to: figure.start, ways: [(figure.start - from).unit(); 2], smooth: false, flags: figure.parts.last().map_or(0, |part| part.1) });
            }
            Flat { start: figure.start, pieces, hollow: figure.hollow, closed: figure.closed }
        }).collect()
    }
}
/// Länge aller Striche
pub fn length(flat: &[Flat]) -> f64 {
    flat.iter().flat_map(|figure| &figure.pieces).fold(0.0, |sum, piece| sum + (piece.to - piece.from).length())
}
/// Stelle und Richtung nach `far`. Vor dem Anfang gilt der Anfang, hinter dem Ende das Ende.
pub fn at_length(flat: &[Flat], far: f64) -> Option<(V, V)> {
    let (mut left, mut last) = (far.max(0.0), None);
    let toward = |piece: &Piece, share: f64| (piece.ways[0] + (piece.ways[1] - piece.ways[0]) * share).unit();
    for piece in flat.iter().flat_map(|figure| &figure.pieces) {
        let length = (piece.to - piece.from).length();
        if length == 0.0 {
            continue;
        }
        let way = (piece.to - piece.from) * (1.0 / length);
        if left <= length {
            return Some((piece.from + way * left, toward(piece, left / length)));
        }
        left -= length;
        last = Some((piece.to, piece.ways[1]));
    }
    last
}

/// D2D1_ARC_SEGMENT
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Arc {
    pub end: Spot,
    pub size: Spot,
    pub turn: f32,
    pub clockwise: u32,
    pub large: u32,
}
/// Ein Bogen als Kurven. Passt die Ellipse nicht zwischen beide Punkte, wächst sie.
pub fn arc(from: V, arc: &Arc) -> Vec<Part> {
    let (to, wide, high) = (V::from(arc.end), f64::from(arc.size.x).abs(), f64::from(arc.size.y).abs());
    if from == to {
        return Vec::new();
    }
    if wide < 1e-9 || high < 1e-9 || !(wide * high).is_finite() {
        return vec![Part::Line(to)];
    }
    let angle = f64::from(arc.turn) * PI / 180.0;
    let (sine, cosine) = unsafe { (sin(angle), cos(angle)) };
    // Im Raum des Einheitskreises
    let round = M([wide * cosine, wide * sine, -high * sine, high * cosine, 0.0, 0.0]);
    let Some(back) = round.inverse() else { return vec![Part::Line(to)] };
    let (a, b) = (back.apply(from), back.apply(to));
    let (half, middle) = ((b - a) * 0.5, (a + b) * 0.5);
    let far = half.dot(half);
    let grow = root(far).max(1.0);
    let away = root(grow * grow / far - 1.0);
    let side = if (arc.large != 0) == (arc.clockwise != 0) { -1.0 } else { 1.0 };
    let center = middle + half.turned() * (away * side);
    let (one, other) = ((a - center) * (1.0 / grow), (b - center) * (1.0 / grow));
    let mut sweep = unsafe { atan2(one.cross(other), one.dot(other)) };
    if arc.clockwise != 0 && sweep < 0.0 {
        sweep += 2.0 * PI;
    } else if arc.clockwise == 0 && sweep > 0.0 {
        sweep -= 2.0 * PI;
    }
    let count = up(sweep.abs() / (PI / 2.0) - 1e-6).max(1);
    let step = sweep / f64::from(count);
    let reach = 4.0 / 3.0 * unsafe { tan(step / 4.0) };
    let start = unsafe { atan2(one.y, one.x) };
    let spot = |i: i32| {
        let angle = start + step * f64::from(i);
        let (sine, cosine) = unsafe { (sin(angle), cos(angle)) };
        (v(cosine, sine), v(-sine, cosine))
    };
    let place = |p: V| round.apply(center + p * grow);
    (0..count).map(|i| {
        let ((from, out), (end, into)) = (spot(i), spot(i + 1));
        Part::Curve([place(from + out * reach), place(end - into * reach), if i + 1 == count { to } else { place(end) }])
    }).collect()
}
