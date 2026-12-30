// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus einer Linie wird eine Fläche: lauter kleine Vielecke mit demselben Umlaufsinn, die sich überdecken dürfen. Gefüllt wird überall, wo eins liegt.
use crate::{math::*, path::*, raster::Edge};
use alloc::vec::Vec;

pub const FLAT: u32 = 0;
const SQUARE: u32 = 1;
const HALF: u32 = 2;
const MITER: u32 = 0;
const BEVEL: u32 = 1;
const ROUNDED: u32 = 2;

/// Wie die Linie aussieht. Längen sind schon mit der Breite verrechnet.
#[derive(Clone)]
pub struct Pen {
    /// Halbe Breite
    pub half: f64,
    /// Anfang, Ende und Enden der Striche
    pub ends: [u32; 3],
    pub join: u32,
    pub limit: f64,
    pub dashes: Vec<f64>,
    pub offset: f64,
}

struct Ink<'a> {
    pen: &'a Pen,
    tolerance: f64,
    out: Vec<Edge>,
}
impl Ink<'_> {
    fn shape(&mut self, spots: &[V]) {
        let pairs = || spots.iter().zip(spots.iter().cycle().skip(1));
        let size: f64 = pairs().map(|(a, b)| (*a - spots[0]).cross(*b - spots[0])).sum();
        if size >= 0.0 {
            self.out.extend(pairs().map(|(&a, &b)| [a, b]));
        } else {
            self.out.extend(pairs().map(|(&a, &b)| [b, a]));
        }
    }
    fn body(&mut self, piece: &Piece) {
        let [one, other] = piece.ways.map(|way| way.turned() * self.pen.half);
        let (a, b, c, d) = (piece.from + one, piece.to + other, piece.to - other, piece.from - one);
        if piece.ways[0] == piece.ways[1] {
            return self.shape(&[a, b, c, d]);
        }
        // In engen Kurven überschlägt sich die Innenseite.
        self.shape(&[a, b, c]);
        self.shape(&[a, c, d]);
    }
    /// Kreisbogen um `middle` von `from` im Uhrzeigersinn oder dagegen, höchstens ein halber
    fn arc(&mut self, middle: V, from: V, angle: f64) {
        let count = if angle.abs() > PI / 2.0 + 1e-6 { 2 } else { 1 };
        let step = angle / f64::from(count);
        let (reach, sine, cosine) = unsafe { (4.0 / 3.0 * tan(step / 4.0), sin(step), cos(step)) };
        let (mut spots, mut start) = (Vec::from([middle, middle + from]), from);
        for _ in 0..count {
            let end = start * cosine + start.turned() * sine;
            cut(middle + start, [middle + start + start.turned() * reach, middle + end - end.turned() * reach, middle + end], self.tolerance, |_, spot| spots.push(spot));
            start = end;
        }
        self.shape(&spots);
    }
    fn join(&mut self, spot: V, into: V, out: V, round: bool) {
        let (turn, along, half) = (into.cross(out), into.dot(out), self.pen.half);
        if turn.abs() < 1e-9 && along > 0.0 {
            return;
        }
        let side = if turn > 0.0 { -half } else { half };
        let (a, b) = (into.turned() * side, out.turned() * side);
        let kind = if round { ROUNDED } else { self.pen.join };
        if kind == ROUNDED {
            return self.arc(spot, a, unsafe { atan2(turn, along) });
        }
        let limit = self.pen.limit.max(1.0);
        let fits = 2.0 <= limit * limit * (1.0 + along);
        if kind == BEVEL || kind != MITER && !fits {
            return self.shape(&[spot, spot + a, spot + b]);
        }
        if fits {
            return self.shape(&[spot, spot + a, spot + (a + b) * (1.0 / (1.0 + along)), spot + b]);
        }
        // Zu spitz: quer abgeschnitten, wo die Grenze liegt.
        let toward = (into - out).unit();
        let more = ((limit * half - a.dot(toward)) / into.dot(toward)).max(0.0);
        self.shape(&[spot, spot + a, spot + a + into * more, spot + b - out * more, spot + b]);
    }
    fn end(&mut self, spot: V, way: V, kind: u32) {
        let (ahead, beside) = (way * self.pen.half, way.turned() * self.pen.half);
        match kind {
            FLAT => {}
            SQUARE => self.shape(&[spot - beside, spot - beside + ahead, spot + beside + ahead, spot + beside]),
            HALF => self.arc(spot, -beside, PI),
            _ => self.shape(&[spot - beside, spot + ahead, spot + beside]),
        }
    }
    /// Ein Strich ohne Lücke. Ohne `ends` geht er ringsum.
    fn run(&mut self, pieces: &[Piece], ends: Option<[u32; 2]>) {
        let (Some(first), Some(last)) = (pieces.first(), pieces.last()) else { return };
        for (i, piece) in pieces.iter().enumerate() {
            if piece.from != piece.to {
                self.body(piece);
            }
            let next = match pieces.get(i + 1) {
                Some(next) if next.smooth => continue,
                Some(next) => next,
                None if ends.is_none() => first,
                None => break,
            };
            self.join(piece.to, piece.ways[1], next.ways[0], next.flags & ROUND != 0);
        }
        if let Some([start, end]) = ends {
            self.end(first.from, -first.ways[0], start);
            self.end(last.to, last.ways[1], end);
        }
    }
    fn dashed(&mut self, pieces: &[Piece], closed: bool) {
        let [start, end, middle] = self.pen.ends;
        let mut dashes = self.pen.dashes.clone();
        if dashes.len() % 2 == 1 {
            dashes.extend_from_within(..);
        }
        let all: f64 = dashes.iter().sum();
        let mut left = self.pen.offset - below(self.pen.offset / all) * all;
        let mut at = 0;
        while left >= dashes[at] && left > 0.0 {
            left -= dashes[at];
            at = (at + 1) % dashes.len();
        }
        let mut rest = dashes[at] - left;
        let mut run: Vec<Piece> = Vec::new();
        let mut is_first = true;
        for piece in pieces {
            let length = (piece.to - piece.from).length();
            let place = |far: f64| piece.from + (piece.to - piece.from) * (far / length);
            let way = |far: f64| if piece.ways[0] == piece.ways[1] { piece.ways[0] } else { (piece.ways[0] + (piece.ways[1] - piece.ways[0]) * (far / length)).unit() };
            let mut done = 0.0;
            loop {
                let till = (done + rest).min(length);
                if at % 2 == 0 && (till > done || rest == 0.0) {
                    run.push(Piece { from: place(done), to: place(till), ways: [way(done), way(till)], smooth: piece.smooth || done > 0.0, flags: piece.flags });
                }
                if done + rest > length {
                    rest -= length - done;
                    break;
                }
                done = till;
                if at % 2 == 0 {
                    self.run(&run, Some([if is_first && !closed { start } else { middle }, middle]));
                    run.clear();
                    is_first = false;
                }
                at = (at + 1) % dashes.len();
                rest = dashes[at];
            }
        }
        self.run(&run, Some([if is_first && !closed { start } else { middle }, if closed { middle } else { end }]));
    }
}

/// Alle Kanten des Strichs. Gefüllt wird, wo sie sich nicht aufheben.
pub fn stroke(flat: &[Flat], pen: &Pen, tolerance: f64) -> Vec<Edge> {
    let mut ink = Ink { pen, tolerance, out: Vec::new() };
    if pen.half <= 0.0 {
        return ink.out;
    }
    for figure in flat {
        // Stücke ohne Länge haben keine Richtung.
        let mut pieces: Vec<Piece> = Vec::with_capacity(figure.pieces.len());
        for piece in figure.pieces.iter().filter(|piece| piece.from != piece.to) {
            // Fällt dazwischen etwas weg, bleibt die Ecke eine Ecke.
            pieces.push(*piece);
        }
        if pieces.is_empty() {
            if !figure.pieces.is_empty() && pen.ends[0] != FLAT {
                let way = v(1.0, 0.0);
                ink.run(&[Piece { from: figure.start, to: figure.start, ways: [way; 2], smooth: false, flags: 0 }], Some([pen.ends[0], pen.ends[1]]));
            }
            continue;
        }
        let is_dashed = pen.dashes.iter().sum::<f64>() > 0.0;
        // Wo nichts zu zeichnen ist, hört der Strich auf.
        let whole = pieces.iter().all(|piece| piece.flags & BARE == 0);
        for (i, part) in pieces.split(|piece| piece.flags & BARE != 0).enumerate() {
            match (is_dashed, figure.closed && whole) {
                (true, closed) => ink.dashed(part, closed),
                (false, true) => ink.run(part, None),
                (false, false) => {
                    let ends = [if i == 0 && !figure.closed { pen.ends[0] } else { FLAT }, if pieces.last().is_some_and(|last| last.flags & BARE == 0) { pen.ends[1] } else { FLAT }];
                    ink.run(part, Some(if whole { [pen.ends[0], pen.ends[1]] } else { ends }));
                }
            }
        }
    }
    ink.out
}
