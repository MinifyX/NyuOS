// SPDX-License-Identifier: GPL-2.0-or-later
//! Formen werden Punkte: Flächen, Linien mit Ecken und Enden, Ausschnitte und das Mischen von Farben.
use crate::math::*;
use alloc::{rc::Rc, vec, vec::Vec};

pub type Point = (f32, f32);

/// Ein Umriss aus geraden Stücken, schon in Punkten des Bilds. `true`: Er ist geschlossen.
#[derive(Clone, Default, Debug)]
pub struct Path {
    pub lines: Vec<(Vec<Point>, bool)>,
}
impl Path {
    pub fn go(&mut self, to: Point) {
        self.lines.push((vec![to], false));
    }
    fn open(&mut self) -> &mut Vec<Point> {
        // Nach dem Schließen geht es am Anfang des letzten Stücks weiter.
        if self.lines.last().is_none_or(|last| last.1) {
            let start = self.lines.last().map_or((0.0, 0.0), |last| last.0[0]);
            self.lines.push((vec![start], false));
        }
        let last = self.lines.len() - 1;
        &mut self.lines[last].0
    }
    pub fn line(&mut self, to: Point) {
        self.open().push(to);
    }
    pub fn curve(&mut self, a: Point, b: Point, end: Point) {
        let points = self.open();
        let from = points[points.len() - 1];
        let bend = |p: Point, a: Point, end: Point| (p.0 - 2.0 * a.0 + end.0).abs().max((p.1 - 2.0 * a.1 + end.1).abs());
        let size = 12.0 * bend(from, a, b).max(bend(a, b, end));
        let count = (1..60u32).find(|&n| (n * n) as f32 >= size).unwrap_or(60);
        for i in 1..count {
            let t = i as f32 / count as f32;
            let s = 1.0 - t;
            let mix = |p: f32, a: f32, b: f32, end: f32| s * s * (s * p + 3.0 * t * a) + t * t * (3.0 * s * b + t * end);
            points.push((mix(from.0, a.0, b.0, end.0), mix(from.1, a.1, b.1, end.1)));
        }
        points.push(end);
    }
    pub fn close(&mut self) {
        if let Some(last) = self.lines.last_mut() {
            last.1 = true;
        }
    }
    pub fn polygon(&mut self, points: &[Point]) {
        self.lines.push((points.to_vec(), true));
    }
    pub fn is_empty(&self) -> bool {
        self.lines.iter().all(|line| line.0.len() < 2)
    }
    pub fn bounds(&self) -> [f32; 4] {
        self.lines.iter().map(|line| around(&line.0)).fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |all, one| [all[0].min(one[0]), all[1].min(one[1]), all[2].max(one[2]), all[3].max(one[3])])
    }
    /// Genau ein Rechteck mit geraden Seiten?
    fn rect(&self) -> Option<[f32; 4]> {
        let mut lines = self.lines.iter().filter(|line| line.0.len() > 1);
        let points = &lines.next()?.0;
        let points = if points.len() == 5 && points[0] == points[4] { &points[..4] } else { &points[..] };
        if lines.next().is_some() || points.len() != 4 {
            return None;
        }
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        let flat = |a: usize, b: usize| near(points[a].1, points[b].1);
        let tall = |a: usize, b: usize| near(points[a].0, points[b].0);
        (flat(0, 1) && tall(1, 2) && flat(2, 3) && tall(3, 0) || tall(0, 1) && flat(1, 2) && tall(2, 3) && flat(3, 0)).then(|| around(points))
    }
}
/// Ganze Punkte, rechts und unten gehören nicht mehr dazu
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Area {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}
impl Area {
    pub fn around(all: [f32; 4]) -> Area {
        let to = |value: f32| value.clamp(-1e6, 1e6);
        Area { left: floor(to(all[0])) as i32, top: floor(to(all[1])) as i32, right: ceil(to(all[2])) as i32, bottom: ceil(to(all[3])) as i32 }
    }
    pub fn meet(&self, other: &Area) -> Area {
        Area { left: self.left.max(other.left), top: self.top.max(other.top), right: self.right.min(other.right), bottom: self.bottom.min(other.bottom) }
    }
    pub fn is_empty(&self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }
    pub fn width(&self) -> usize {
        (self.right - self.left).max(0) as usize
    }
    pub fn height(&self) -> usize {
        (self.bottom - self.top).max(0) as usize
    }
}
/// Wie weit jeder Punkt bedeckt ist
#[derive(Clone, Debug, Default)]
pub struct Mask {
    pub area: Area,
    pub cover: Vec<u8>,
}
impl Mask {
    fn row(&self, y: i32) -> &[u8] {
        let wide = self.area.width();
        &self.cover[(y - self.area.top) as usize * wide..][..wide]
    }
    pub fn at(&self, x: i32, y: i32) -> u8 {
        let area = &self.area;
        if x < area.left || y < area.top || x >= area.right || y >= area.bottom { 0 } else { self.row(y)[(x - area.left) as usize] }
    }
}
struct Edge {
    top: f32,
    bottom: f32,
    x: f32,
    slope: f32,
    way: i32,
}
/// Füllt einen Umriss. `even`: Wo er sich überdeckt, ist abwechselnd ein Loch.
pub fn fill(path: &Path, even: bool, room: &Area) -> Mask {
    if path.is_empty() {
        return Mask::default();
    }
    let area = Area::around(path.bounds()).meet(room);
    if area.is_empty() {
        return Mask::default();
    }
    let (wide, high) = (area.width(), area.height());
    // Kleine Buchstaben brauchen mehr Zeilen je Punkt als große Flächen.
    let parts = if high < 48 { 8 } else { 4 };
    let share = 255.0 / parts as f32;
    let mut edges: Vec<Edge> = Vec::new();
    for (points, _) in &path.lines {
        for (i, &from) in points.iter().enumerate() {
            let to = points[(i + 1) % points.len()];
            if from.1 == to.1 || !(from.0 + from.1 + to.0 + to.1).is_finite() {
                continue;
            }
            let (way, a, b) = if from.1 < to.1 { (1, from, to) } else { (-1, to, from) };
            if b.1 > area.top as f32 && a.1 < area.bottom as f32 {
                edges.push(Edge { top: a.1, bottom: b.1, x: a.0, slope: (b.0 - a.0) / (b.1 - a.1), way });
            }
        }
    }
    edges.sort_unstable_by(|a, b| a.top.total_cmp(&b.top));
    let mut cover = vec![0u8; wide * high];
    let (mut next, mut live): (usize, Vec<usize>) = (0, Vec::new());
    let mut hits: Vec<(f32, i32)> = Vec::new();
    let mut sums = vec![0f32; wide + 2];
    for row in 0..high {
        let y = area.top as f32 + row as f32;
        while next < edges.len() && edges[next].top < y + 1.0 {
            live.push(next);
            next += 1;
        }
        live.retain(|&at| edges[at].bottom > y);
        if live.is_empty() {
            continue;
        }
        sums.fill(0.0);
        for part in 0..parts {
            let y = y + (part as f32 + 0.5) / parts as f32;
            hits.clear();
            hits.extend(live.iter().map(|&at| &edges[at]).filter(|edge| edge.top <= y && y < edge.bottom).map(|edge| (edge.x + (y - edge.top) * edge.slope - area.left as f32, edge.way)));
            hits.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let mut turns = 0;
            for pair in hits.windows(2) {
                turns += pair[0].1;
                if if even { turns & 1 != 0 } else { turns != 0 } {
                    span(&mut sums, pair[0].0.clamp(0.0, wide as f32), pair[1].0.clamp(0.0, wide as f32), share);
                }
            }
        }
        let mut all = 0.0;
        for (to, part) in cover[row * wide..][..wide].iter_mut().zip(&sums) {
            all += part;
            *to = (all + 0.5) as u8;
        }
    }
    Mask { area, cover }
}
/// Von `from` bis `to` kommt `share` dazu. Gezählt werden die Unterschiede zum Punkt davor.
fn span(sums: &mut [f32], from: f32, to: f32, share: f32) {
    if to <= from {
        return;
    }
    let mut edge = |x: f32, share: f32| {
        let at = x as usize;
        let part = x - at as f32;
        sums[at] += share * (1.0 - part);
        sums[at + 1] += share * part;
    };
    edge(from, share);
    edge(to, -share);
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Pen {
    pub wide: f32,
    /// 0 gerade, 1 rund, 2 eckig verlängert
    pub cap: u8,
    /// 0 spitz, 1 rund, 2 abgeschnitten
    pub join: u8,
    pub miter: f32,
}
/// Aus einer Linie wird eine Fläche. Alle Teile laufen in dieselbe Richtung, so darf sich alles überdecken.
pub fn stroke(path: &Path, pen: &Pen) -> Path {
    let half = pen.wide / 2.0;
    let mut out = Path::default();
    let mut add = |points: &[Point]| {
        let twice: f32 = points.iter().zip(points.iter().cycle().skip(1)).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum();
        if twice > 0.0 { out.polygon(points) } else { out.polygon(&points.iter().rev().copied().collect::<Vec<_>>()) }
    };
    let round = |at: Point| {
        let count = (sqrt(half) * 6.0).clamp(6.0, 60.0) as usize;
        (0..count).map(|i| i as f32 * 2.0 * PI / count as f32).map(|angle| (at.0 + half * cos(angle), at.1 + half * sin(angle))).collect::<Vec<_>>()
    };
    for (points, closed) in &path.lines {
        let mut points: Vec<Point> = points.clone();
        points.dedup_by(|a, b| (a.0 - b.0).abs() + (a.1 - b.1).abs() < 1e-4);
        if *closed && points.len() > 1 && points.first() == points.last() {
            points.pop();
        }
        let Some(&first) = points.first() else { continue };
        if points.len() == 1 {
            // Ein Punkt ist nur mit runden oder eckigen Enden zu sehen.
            match pen.cap {
                1 => add(&round(first)),
                2 => add(&[(first.0 - half, first.1 - half), (first.0 + half, first.1 - half), (first.0 + half, first.1 + half), (first.0 - half, first.1 + half)]),
                _ => {}
            }
            continue;
        }
        let closed = *closed && points.len() > 2;
        let count = points.len();
        let ways: Vec<Point> = (0..if closed { count } else { count - 1 }).map(|i| {
            let (a, b) = (points[i], points[(i + 1) % count]);
            let (x, y) = (b.0 - a.0, b.1 - a.1);
            let long = sqrt(x * x + y * y).max(1e-6);
            (x / long, y / long)
        }).collect();
        for (i, &(x, y)) in ways.iter().enumerate() {
            let (mut a, mut b) = (points[i], points[(i + 1) % count]);
            if pen.cap == 2 && !closed {
                if i == 0 {
                    a = (a.0 - x * half, a.1 - y * half);
                }
                if i + 1 == ways.len() {
                    b = (b.0 + x * half, b.1 + y * half);
                }
            }
            let (u, v) = (-y * half, x * half);
            add(&[(a.0 + u, a.1 + v), (b.0 + u, b.1 + v), (b.0 - u, b.1 - v), (a.0 - u, a.1 - v)]);
        }
        if pen.cap == 1 && !closed {
            add(&round(first));
            add(&round(points[count - 1]));
        }
        let corners = if closed { 0..count } else { 1..count - 1 };
        // Haarfeine Linien brauchen keine Ecken.
        for i in corners.filter(|_| half > 0.4) {
            let (before, after, at) = (ways[(i + ways.len() - 1) % ways.len()], ways[i % ways.len()], points[i]);
            let turn = before.0 * after.1 - before.1 * after.0;
            let along = before.0 * after.0 + before.1 * after.1;
            if turn.abs() < 1e-3 && along > 0.0 {
                continue;
            }
            if pen.join == 1 {
                add(&round(at));
                continue;
            }
            // Die Lücke liegt außen an der Kurve.
            let side = if turn > 0.0 { -half } else { half };
            let a = (at.0 - before.1 * side, at.1 + before.0 * side);
            let b = (at.0 - after.1 * side, at.1 + after.0 * side);
            // Länge der Spitze im Verhältnis zur Breite: 1 / sin(Winkel / 2)
            let sharp = sqrt(2.0 / (1.0 + along).max(1e-6));
            if pen.join == 0 && sharp <= pen.miter.max(1.0) {
                let middle = (a.0 + b.0 - 2.0 * at.0, a.1 + b.1 - 2.0 * at.1);
                let long = sqrt(middle.0 * middle.0 + middle.1 * middle.1).max(1e-6);
                let far = half * sharp / long;
                add(&[at, a, (at.0 + middle.0 * far, at.1 + middle.1 * far), b]);
            } else {
                add(&[at, a, b]);
            }
        }
    }
    out
}
/// Zerlegt Linien in Striche und Lücken.
pub fn dashed(path: &Path, parts: &[f32], start: f32) -> Path {
    let whole: f32 = parts.iter().sum();
    if parts.is_empty() || whole < 0.05 || parts.iter().any(|part| *part < 0.0) {
        return path.clone();
    }
    let mut out = Path::default();
    let mut left = 100_000;
    for (points, closed) in &path.lines {
        let mut points = points.clone();
        if *closed {
            points.extend(points.first().copied());
        }
        let (mut at, mut rest) = (0, crate::math::rest(start.max(0.0), whole * if parts.len() % 2 == 1 { 2.0 } else { 1.0 }));
        while rest >= parts[at % parts.len()] {
            rest -= parts[at % parts.len()];
            at += 1;
        }
        let mut room = parts[at % parts.len()] - rest;
        let mut drawing = false;
        for pair in points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let long = sqrt((b.0 - a.0) * (b.0 - a.0) + (b.1 - a.1) * (b.1 - a.1));
            let mut done = 0.0;
            while done < long && left > 0 {
                let step = room.min(long - done);
                let place = |along: f32| (a.0 + (b.0 - a.0) * along / long, a.1 + (b.1 - a.1) * along / long);
                if at % 2 == 0 {
                    if !drawing {
                        out.go(place(done));
                        drawing = true;
                    }
                    out.line(place(done + step));
                }
                done += step;
                room -= step;
                if room <= 1e-5 {
                    (at, drawing) = (at + 1, false);
                    room = parts[at % parts.len()].max(1e-4);
                    left -= 1;
                }
            }
        }
    }
    out
}

/// Worin gezeichnet werden darf
#[derive(Clone, Debug)]
pub struct Clip {
    pub area: Area,
    mask: Option<Rc<Mask>>,
}
impl Clip {
    pub fn new(area: Area) -> Clip {
        Clip { area, mask: None }
    }
    pub fn meet(&mut self, path: &Path, even: bool) {
        if let Some(rect) = path.rect() {
            let near = |value: f32| floor(value.clamp(-1e6, 1e6) + 0.5) as i32;
            let mut area = Area { left: near(rect[0]), top: near(rect[1]), right: near(rect[2]), bottom: near(rect[3]) };
            // Schmal, aber nicht leer: Eine Zeile bleibt.
            area.right += i32::from(area.right == area.left && rect[2] > rect[0]);
            area.bottom += i32::from(area.bottom == area.top && rect[3] > rect[1]);
            self.area = self.area.meet(&area);
        } else {
            self.meet_mask(fill(path, even, &self.area));
        }
        if self.area.is_empty() {
            self.area = Area::default();
        }
    }
    pub fn meet_mask(&mut self, mut mask: Mask) {
        self.area = self.area.meet(&mask.area);
        if self.area.is_empty() {
            (self.area, self.mask) = (Area::default(), None);
            return;
        }
        if let Some(old) = &self.mask {
            let area = mask.area;
            let wide = area.width();
            for y in area.top..area.bottom {
                for x in area.left..area.right {
                    let at = (y - area.top) as usize * wide + (x - area.left) as usize;
                    mask.cover[at] = times(mask.cover[at], old.at(x, y));
                }
            }
        }
        self.mask = Some(Rc::new(mask));
    }
    fn at(&self, x: i32, y: i32) -> u8 {
        self.mask.as_ref().map_or(255, |mask| mask.at(x, y))
    }
}
fn times(a: u8, b: u8) -> u8 {
    ((u32::from(a) * u32::from(b) + 127) / 255) as u8
}

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Blend {
    #[default]
    Normal,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Dodge,
    Burn,
    Hard,
    Soft,
    Difference,
    Exclusion,
}
impl Blend {
    pub fn named(name: &str) -> Blend {
        match name {
            "Multiply" => Blend::Multiply,
            "Screen" => Blend::Screen,
            "Overlay" => Blend::Overlay,
            "Darken" => Blend::Darken,
            "Lighten" => Blend::Lighten,
            "ColorDodge" => Blend::Dodge,
            "ColorBurn" => Blend::Burn,
            "HardLight" => Blend::Hard,
            "SoftLight" => Blend::Soft,
            "Difference" => Blend::Difference,
            "Exclusion" => Blend::Exclusion,
            _ => Blend::Normal,
        }
    }
    /// `under` liegt schon da.
    fn mix(self, under: f32, over: f32) -> f32 {
        match self {
            Blend::Normal => over,
            Blend::Multiply => under * over,
            Blend::Screen => under + over - under * over,
            Blend::Overlay => Blend::Hard.mix(over, under),
            Blend::Darken => under.min(over),
            Blend::Lighten => under.max(over),
            Blend::Dodge => if under == 0.0 { 0.0 } else if over >= 1.0 { 1.0 } else { (under / (1.0 - over)).min(1.0) },
            Blend::Burn => if under >= 1.0 { 1.0 } else if over <= 0.0 { 0.0 } else { 1.0 - ((1.0 - under) / over).min(1.0) },
            Blend::Hard => if over <= 0.5 { 2.0 * under * over } else { Blend::Screen.mix(under, 2.0 * over - 1.0) },
            Blend::Soft => if over <= 0.5 {
                under - (1.0 - 2.0 * over) * under * (1.0 - under)
            } else {
                let high = if under <= 0.25 { ((16.0 * under - 12.0) * under + 4.0) * under } else { sqrt(under) };
                under + (2.0 * over - 1.0) * (high - under)
            },
            Blend::Difference => (under - over).abs(),
            Blend::Exclusion => under + over - 2.0 * under * over,
        }
    }
}
/// Ein Blatt aus Punkten in 0xAARRGGBB, die Farben schon mit der Deckung malgenommen
pub struct Sheet {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}
impl Sheet {
    pub fn new(width: i32, height: i32, color: u32) -> Sheet {
        Sheet { width, height, pixels: vec![color; (width * height) as usize] }
    }
    pub fn area(&self) -> Area {
        Area { left: 0, top: 0, right: self.width, bottom: self.height }
    }
    /// Legt eine Farbe über einen Punkt. `alpha` geht bis 255.
    fn put(&mut self, at: usize, color: u32, alpha: u32, blend: Blend) {
        let under = self.pixels[at];
        if blend == Blend::Normal && alpha == 255 {
            self.pixels[at] = color | 0xff00_0000;
            return;
        }
        let mut color = color;
        if blend != Blend::Normal {
            let solid = under >> 24;
            if solid > 0 {
                let part = |shift: u32| {
                    let (below, above) = (((under >> shift & 255) as f32 / solid as f32).min(1.0), (color >> shift & 255) as f32 / 255.0);
                    let mixed = blend.mix(below, above) * 255.0;
                    let share = solid as f32 / 255.0;
                    ((mixed * share + (above * 255.0) * (1.0 - share) + 0.5) as u32).min(255) << shift
                };
                color = part(16) | part(8) | part(0);
            }
        }
        let rest = 255 - alpha;
        let part = |shift: u32, over: u32| (((under >> shift & 255) * rest + over * alpha + 127) / 255) << shift;
        self.pixels[at] = part(24, 255) | part(16, color >> 16 & 255) | part(8, color >> 8 & 255) | part(0, color & 255);
    }
    /// `color` gibt für jeden Punkt 0xAARRGGBB, nicht mit der Deckung malgenommen.
    pub fn paint(&mut self, mask: &Mask, clip: &Clip, soft: Option<&Mask>, alpha: f32, blend: Blend, mut color: impl FnMut(i32, i32) -> u32) {
        let area = mask.area.meet(&clip.area).meet(&self.area());
        if area.is_empty() || mask.cover.is_empty() {
            return;
        }
        let alpha = (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u32;
        for y in area.top..area.bottom {
            let row = mask.row(y);
            for x in area.left..area.right {
                let mut cover = row[(x - mask.area.left) as usize];
                if cover == 0 {
                    continue;
                }
                if clip.mask.is_some() {
                    cover = times(cover, clip.at(x, y));
                }
                if let Some(soft) = soft {
                    cover = times(cover, soft.at(x, y));
                }
                if cover == 0 {
                    continue;
                }
                let color = color(x, y);
                let solid = u32::from(cover) * alpha * (color >> 24);
                let solid = (solid + 32_512) / 65_025;
                if solid > 0 {
                    self.put((y * self.width + x) as usize, color & 0xff_ffff, solid, blend);
                }
            }
        }
    }
    /// Legt ein ganzes Blatt darüber.
    pub fn cover(&mut self, over: &Sheet, clip: &Clip, soft: Option<&Mask>, alpha: f32, blend: Blend) {
        let area = clip.area.meet(&self.area());
        if area.is_empty() {
            return;
        }
        let all = Mask { area, cover: vec![255; area.width() * area.height()] };
        self.paint(&all, clip, soft, alpha, blend, |x, y| {
            let pixel = over.pixels[(y * over.width + x) as usize];
            let solid = pixel >> 24;
            if solid == 0 || solid == 255 {
                return pixel;
            }
            let part = |shift: u32| ((pixel >> shift & 255) * 255 / solid).min(255) << shift;
            solid << 24 | part(16) | part(8) | part(0)
        });
    }
}
