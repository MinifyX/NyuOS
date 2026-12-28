// SPDX-License-Identifier: GPL-2.0-or-later
//! Linien, Kurven und Pfade. Alle bauen denselben Umriss aus Punkten und Arten, er wird gezeichnet oder kommt in den
//! offenen Pfad des DC.
use crate::{space::{abs, floor, round, sqrt, Change, Spot}, *};
use grafik::{Path, Point};

pub const MOVE: u8 = 6;
pub const LINE: u8 = 2;
pub const CURVE: u8 = 4;
/// Kommt zur Art des letzten Punkts dazu.
pub const CLOSE: u8 = 1;
/// Mehr Punkte hat kein vernünftiger Pfad.
const LIMIT: usize = 1 << 22;

/// Punkte in denen des Bilds, ohne die Ecke des Fensters. Kurven haben je drei.
#[derive(Clone, Default)]
pub struct Outline {
    pub points: Vec<Spot>,
    pub kinds: Vec<u8>,
    /// Von `Rectangle`: Auch alte Stifte zeichnen die Ecken spitz.
    sharp: bool,
}
impl Outline {
    pub fn add(&mut self, kind: u8, point: Spot) {
        if self.points.len() < LIMIT {
            self.points.push(point);
            self.kinds.push(kind);
        }
    }
    pub fn close(&mut self) {
        if let Some(kind) = self.kinds.last_mut() {
            *kind |= CLOSE;
        }
    }
    pub fn polygon(points: impl IntoIterator<Item = Spot>, closed: bool) -> Self {
        let mut outline = Outline::default();
        points.into_iter().for_each(|point| outline.add(if outline.points.is_empty() { MOVE } else { LINE }, point));
        if closed {
            outline.close();
        }
        outline
    }
    pub fn append(&mut self, other: Outline) {
        self.points.extend(other.points);
        self.kinds.extend(other.kinds);
    }
    fn mapped(mut self, change: &Change) -> Self {
        self.points.iter_mut().for_each(|point| *point = change.of(*point));
        self
    }
    /// Windows merkt sich Sechzehntel und schneidet den Rest ab.
    fn settled(mut self) -> Self {
        let near = |value: f64| f64::from(floor(value.clamp(-1e8, 1e8) * 16.0 + 1e-6)) / 16.0;
        self.points.iter_mut().for_each(|point| *point = (near(point.0), near(point.1)));
        self
    }
    /// Einzelne Figuren aus geraden Stücken, je mit der Angabe, ob sie geschlossen sind
    pub fn figures(&self) -> Vec<(Vec<Spot>, bool)> {
        let mut all: Vec<(Vec<Spot>, bool)> = Vec::new();
        let mut at = 0;
        while at < self.points.len() {
            let (kind, point) = (self.kinds[at] & !CLOSE, self.points[at]);
            if kind == MOVE || all.is_empty() {
                all.push((Vec::new(), false));
            }
            let Some((figure, closed)) = all.last_mut() else { break };
            if kind == CURVE && at + 2 < self.points.len() && !figure.is_empty() {
                bend(figure, point, self.points[at + 1], self.points[at + 2]);
                at += 2;
            } else {
                figure.push(point);
            }
            *closed = self.kinds[at] & CLOSE != 0;
            at += 1;
        }
        all
    }
    fn flat(&self) -> Self {
        let mut flat = Outline::default();
        for (points, closed) in self.figures() {
            let figure = Outline::polygon(points, closed);
            flat.append(figure);
        }
        flat
    }
    pub fn is_curved(&self) -> bool {
        self.kinds.iter().any(|kind| kind & !CLOSE == CURVE)
    }
    /// Der Bereich darin: Ein Punkt gehört dazu, wenn seine Mitte darin liegt, die Kante links und oben zählt mit.
    pub fn region(&self, even: bool) -> Vec<Rect> {
        const FAR: i32 = 1 << 15;
        let mut edges: Vec<(Spot, Spot, i32)> = Vec::new();
        for (points, _) in self.figures() {
            for (i, &from) in points.iter().enumerate() {
                let to = points[(i + 1) % points.len()];
                match from.1.total_cmp(&to.1) {
                    core::cmp::Ordering::Less => edges.push((from, to, 1)),
                    core::cmp::Ordering::Greater => edges.push((to, from, -1)),
                    _ => {}
                }
            }
        }
        edges.sort_unstable_by(|a, b| a.0.1.total_cmp(&b.0.1));
        let (mut rows, mut open, mut next, mut row): (_, Vec<usize>, _, _) = (region::Rows::default(), Vec::new(), 0, -FAR);
        let mut crossings: Vec<(f64, i32)> = Vec::new();
        while row < FAR && (next < edges.len() || !open.is_empty()) {
            if open.is_empty() {
                row = row.max(up(edges[next].0.1).min(FAR));
            }
            while next < edges.len() && up(edges[next].0.1) <= row {
                open.push(next);
                next += 1;
            }
            open.retain(|&i| up(edges[i].1.1) > row);
            crossings.clear();
            crossings.extend(open.iter().map(|&i| {
                let (from, to, way) = edges[i];
                (from.0 + (f64::from(row) - from.1) * (to.0 - from.0) / (to.1 - from.1), way)
            }));
            crossings.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let (start, mut depth) = (rows.all.len(), 0);
            for pair in crossings.windows(2) {
                depth += pair[0].1;
                let (left, right) = (up(pair[0].0), up(pair[1].0));
                if depth == 0 || even && depth % 2 == 0 || left >= right {
                    continue;
                }
                match rows.all[start..].last_mut() {
                    Some(last) if last.right == left => last.right = right,
                    _ => rows.all.push(Rect::new(left, row, right, row + 1)),
                }
            }
            rows.finish(start);
            row += 1;
        }
        rows.all
    }
    /// Zum Ausmalen, wie es ist
    pub fn smooth(&self) -> Path {
        let mut path = Path::default();
        let place = |value: f64| round(value.clamp(-4e6, 4e6) * 256.0);
        self.figures().into_iter().for_each(|(points, _)| path.polygon(points.into_iter().map(|(x, y)| (place(x), place(y)))));
        path
    }
    /// Zum Ausmalen in echten Punkten. Waagerechte und senkrechte Kanten liegen genau zwischen zwei Punkten, wie bei `region`.
    fn solid(&self, origin: (i32, i32), scale: Scale) -> Path {
        let mut path = Path::default();
        let origin = (f64::from(origin.0), f64::from(origin.1));
        let fine = f64::from(scale.percent()) * 2.56;
        let place = |value: f64, origin: f64, exact: bool| {
            let value = (value + origin).clamp(-4e6, 4e6);
            if exact { scale.to(up(value)).saturating_mul(256) } else { round((value + 0.5) * fine) }
        };
        for (points, _) in self.figures() {
            let count = points.len();
            path.polygon(points.iter().enumerate().map(|(i, &(x, y))| {
                let near = [points[(i + count - 1) % count], points[(i + 1) % count]];
                let same = |a: f64, b: f64| abs(a - b) < 1.0 / 64.0;
                let upright = near.iter().any(|p| same(p.0, x) && !same(p.1, y));
                let level = near.iter().any(|p| same(p.1, y) && !same(p.0, x));
                (place(x, origin.0, upright), place(y, origin.1, level))
            }));
        }
        path
    }
}
/// Erster ganzer Punkt ab hier, winzige Rechenfehler zählen nicht.
fn up(value: f64) -> i32 {
    -floor(1e-6 - value)
}
/// Kurve in gerade Stücke zerlegt, höchstens ein Zehntel Punkt daneben
fn bend(to: &mut Vec<Spot>, a: Spot, b: Spot, end: Spot) {
    let Some(&start) = to.last() else { return };
    let off = |p: Spot, q: Spot, r: Spot| abs(p.0 - 2.0 * q.0 + r.0) + abs(p.1 - 2.0 * q.1 + r.1);
    let parts = (floor(sqrt(off(start, a, b).max(off(a, b, end)) * 7.5)) + 1).clamp(1, 256);
    for i in 1..parts {
        let t = f64::from(i) / f64::from(parts);
        let u = 1.0 - t;
        let at = |p0: f64, p1: f64, p2: f64, p3: f64| u * u * u * p0 + 3.0 * u * u * t * p1 + 3.0 * u * t * t * p2 + t * t * t * p3;
        to.push((at(start.0, a.0, b.0, end.0), at(start.1, a.1, b.1, end.1)));
    }
    to.push(end);
}

/// Ellipse in einem Rechteck. Richtungen haben die Länge 1 und zählen nach oben.
struct Round {
    middle: Spot,
    radius: Spot,
}
/// Richtungen nach rechts, oben, links, unten
const MAIN: [Spot; 4] = [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)];
/// Viertel, in dem eine Richtung liegt. Genau waagerechte gehören zu dem, das im Drehsinn danach kommt.
fn quarter((x, y): Spot, left: bool) -> i32 {
    match (x >= 0.0, if left { y >= 0.0 } else { y > 0.0 }) {
        (true, true) => 0,
        (false, true) => 1,
        (false, false) => 2,
        (true, false) => 3,
    }
}
impl Round {
    fn within(area: [f64; 4]) -> Self {
        Round { middle: ((area[0] + area[2]) / 2.0, (area[1] + area[3]) / 2.0), radius: ((area[2] - area[0]) / 2.0, (area[3] - area[1]) / 2.0) }
    }
    fn at(&self, (x, y): Spot) -> Spot {
        (self.middle.0 + self.radius.0 * x, self.middle.1 - self.radius.1 * y)
    }
    /// Richtung zu einem Punkt, auf den Kreis umgerechnet
    fn toward(&self, (x, y): Spot) -> Spot {
        let (x, y) = (x - f64::from(round(self.middle.0)), f64::from(round(self.middle.1)) - y);
        // Ohne Breite oder Höhe zählt nur noch, auf welcher Seite der Punkt liegt.
        let (x, y) = match (self.radius.0 == 0.0 && x != 0.0, self.radius.1 == 0.0 && y != 0.0) {
            (false, false) => (x / self.radius.0.max(1e-9), y / self.radius.1.max(1e-9)),
            (true, _) => (x, 0.0),
            _ => (0.0, y),
        };
        let length = sqrt(x * x + y * y);
        if length == 0.0 { MAIN[0] } else { (x / length, y / length) }
    }
    /// Höchstens ein Viertel
    fn piece(&self, to: &mut Outline, from: Spot, end: Spot, left: bool) {
        let (cos, sin) = (from.0 * end.0 + from.1 * end.1, abs(from.0 * end.1 - from.1 * end.0));
        let half = sin / (1.0 + cos.max(0.0));
        // Tangens des Viertels vom Winkel, mal vier Drittel
        let mut reach = half / (1.0 + sqrt(1.0 + half * half)) * 4.0 / 3.0;
        if !left {
            reach = -reach;
        }
        to.add(CURVE, self.at((from.0 - from.1 * reach, from.1 + from.0 * reach)));
        to.add(CURVE, self.at((end.0 + end.1 * reach, end.1 - end.0 * reach)));
        to.add(CURVE, self.at(end));
    }
    /// Von Viertel zu Viertel, auch wenn ein Stück leer bleibt
    fn arc(&self, to: &mut Outline, from: Spot, end: Spot, left: bool) {
        let (first, last) = (quarter(from, left), quarter(end, left));
        let turn = from.0 * end.1 - from.1 * end.0;
        let ahead = if left { (last - first).rem_euclid(4) } else { (first - last).rem_euclid(4) };
        let ahead = if ahead == 0 && (if left { turn <= 0.0 } else { turn >= 0.0 }) { 4 } else { ahead };
        let mut at = from;
        for i in 0..ahead {
            let next = if left { MAIN[(first + i + 1).rem_euclid(4) as usize] } else { MAIN[(first - i).rem_euclid(4) as usize] };
            self.piece(to, at, next, left);
            at = next;
        }
        self.piece(to, at, end, left);
    }
}
/// Richtung zu einem Winkel in Grad
pub fn direction(degrees: f64) -> Spot {
    let turns = floor(degrees / 90.0);
    let x = (degrees - f64::from(turns) * 90.0) * core::f64::consts::PI / 180.0;
    // Die Reihe reicht für ein Viertel auf zwölf Stellen.
    let series = |first: f64, from: u32| (0..9).fold((0.0, first), |(sum, part), i| {
        let n = f64::from(from + 2 * i);
        (sum + part, -part * x * x / (n * (n + 1.0)))
    }).0;
    let (sin, cos) = (series(x, 2), series(1.0, 1));
    match turns.rem_euclid(4) {
        0 => (cos, sin),
        1 => (-sin, cos),
        2 => (-cos, -sin),
        _ => (sin, -cos),
    }
}

/// Was `SaveDC` von einem Pfad sichert
#[derive(Clone, Default)]
pub struct Track {
    outline: Outline,
    open: bool,
    /// Die nächste Linie beginnt eine neue Figur.
    fresh: bool,
    /// Dort statt an der aktuellen Stelle: Nach einer geschlossenen Figur aus `PolyDraw` geht es an deren Anfang weiter.
    from: Option<Spot>,
}
/// Womit ein Rechteck gefüllt wird: `(0, 0)` eckig, sonst mit runden Ecken
type Corners = (f64, f64);

impl Dc {
    /// Rechteck, in dem gezeichnet wird, und wie es von dort ins Bild kommt. Rechts und unten fehlt sonst ein Punkt.
    fn frame(&self, area: &Rect) -> ([f64; 4], Change) {
        let space = &self.state.space;
        let less = if space.is_advanced() { 0.0 } else { 1.0 };
        let sorted = |(a, b): Spot, (c, d): Spot| [a.min(c), b.min(d), a.max(c) - less, b.max(d) - less];
        if space.is_advanced() || !space.change().is_straight() {
            return (sorted((area.left.into(), area.top.into()), (area.right.into(), area.bottom.into())), *space.change());
        }
        let near = |(x, y): Spot| (f64::from(round(x)), f64::from(round(y)));
        let ([l, t, r, b], more) = (sorted(near(self.spot(area.left, area.top)), near(self.spot(area.right, area.bottom))), f64::from(space.beyond()));
        ([l + more, t, r + more, b], Change::NONE)
    }
    fn is_left(&self) -> bool {
        self.state.direction == 1
    }
    /// Bogen von einem Strahl zum anderen. `None`, wenn im Rechteck kein Platz ist.
    fn arc(&self, area: &Rect, from: Point, to: Point) -> Option<(Outline, Spot, Spot)> {
        let (inner, change) = self.frame(area);
        if inner[0] > inner[2] || inner[1] > inner[3] {
            return None;
        }
        let round = Round::within(inner);
        let place = |p: Point| if change == Change::NONE { let (x, y) = self.spot(p.x, p.y); (space::round(x).into(), space::round(y).into()) } else { (p.x.into(), p.y.into()) };
        let ends = [from, to].map(|p| round.toward(place(p)));
        let mut outline = Outline::default();
        outline.add(MOVE, round.at(ends[0]));
        round.arc(&mut outline, ends[0], ends[1], self.is_left());
        Some((outline.mapped(&change).settled(), change.of(round.at(ends[1])), change.of(round.middle)))
    }
    /// Rechteck, Ellipse oder dazwischen, in der eingestellten Richtung
    fn shape(&self, area: &Rect, corners: Corners) -> Option<Outline> {
        let ([l, t, r, b], change) = self.frame(area);
        if l > r || t > b {
            return None;
        }
        let left = self.is_left();
        let (x, y) = (corners.0.min((r - l) / 2.0), corners.1.min((b - t) / 2.0));
        let (x, y) = if self.state.space.is_advanced() && (x == 0.0 || y == 0.0) { (0.0, 0.0) } else { (x, y) };
        if corners.0 == 0.0 || corners.1 == 0.0 {
            let points = if left { [(r, t), (l, t), (l, b), (r, b)] } else { [(r, b), (l, b), (l, t), (r, t)] };
            return Some(Outline::polygon(points, true).mapped(&change).settled());
        }
        let mut outline = Outline::default();
        // Mitten der vier Ecken in der Reihenfolge der Richtungen: rechts oben, links oben, links unten, rechts unten
        let middles = [(r - x, t + y), (l + x, t + y), (l + x, b - y), (r - x, b - y)];
        for i in 0..4 {
            let quarter = if left { i } else { 3 - i };
            let round = Round { middle: middles[quarter], radius: (x, y) };
            let (from, to) = (MAIN[quarter], MAIN[(quarter + 1) % 4]);
            let (from, to) = if left { (from, to) } else { (to, from) };
            outline.add(if i == 0 { MOVE } else { LINE }, round.at(from));
            round.piece(&mut outline, from, to, left);
        }
        outline.close();
        Some(outline.mapped(&change).settled())
    }
    fn ellipse(&self, area: &Rect) -> Option<Outline> {
        let (inner, change) = self.frame(area);
        if inner[0] > inner[2] || inner[1] > inner[3] {
            return None;
        }
        let (round, mut outline) = (Round::within(inner), Outline::default());
        outline.add(MOVE, round.at(MAIN[0]));
        (1..=4).for_each(|i| {
            let (from, to) = if self.is_left() { (MAIN[i - 1], MAIN[i % 4]) } else { (MAIN[(5 - i) % 4], MAIN[4 - i]) };
            round.piece(&mut outline, from, to, self.is_left());
        });
        outline.close();
        Some(outline.mapped(&change).settled())
    }
    fn spots(&self, points: &[Point]) -> Vec<Spot> {
        points.iter().map(|p| self.spot(p.x, p.y)).collect()
    }
    fn position(&self) -> Spot {
        self.spot(self.state.position.0, self.state.position.1)
    }
    /// Offener Pfad, falls es gerade einen gibt
    fn track(&mut self) -> Option<&mut Track> {
        self.state.track.as_mut().filter(|track| track.open)
    }
    pub fn is_tracking(&mut self) -> bool {
        self.track().is_some()
    }
    /// Neue Stelle für die nächste Linie
    pub fn go(&mut self, position: (i32, i32)) -> (i32, i32) {
        if let Some(track) = self.track() {
            (track.fresh, track.from) = (true, None);
        }
        core::mem::replace(&mut self.state.position, position)
    }
}

/// Wie eine Form entsteht
#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Eigene Figuren, die Stelle für die nächste Linie bleibt.
    Apart,
    /// Hängt an der letzten Stelle.
    Onward,
}
impl Gdi {
    /// Zeichnet einen Umriss oder nimmt ihn in den offenen Pfad auf.
    fn show(&mut self, handle: u64, outline: Outline, way: Way, fill: bool) -> i32 {
        let Some(dc) = self.dc(handle) else { return 0 };
        let from = dc.track().and_then(|track| track.from);
        let start = from.unwrap_or(dc.position());
        if let Some(track) = dc.track() {
            let mut outline = outline;
            if way == Way::Onward && !track.fresh && !track.outline.points.is_empty() {
                // Die Stelle steht schon da.
                outline.points.remove(0);
                outline.kinds.remove(0);
            } else if way == Way::Onward {
                outline.points[0] = start;
            }
            if track.outline.points.len() + outline.points.len() > LIMIT {
                return 0;
            }
            let outline = outline.settled();
            track.outline.append(outline);
            track.fresh = way == Way::Apart;
            track.from = track.from.filter(|_| track.fresh);
            return 1;
        }
        self.draw(handle, &outline, fill, true);
        1
    }
    /// So weit reicht eine Linie für `GetBoundsRect`: Bei breiten Stiften schätzt Windows großzügig, bei spitzen Ecken noch mehr.
    fn touch_line(&mut self, handle: u64, outline: &Outline, pen: Option<&Pen>) {
        let Some(dc) = self.dc(handle).filter(|dc| dc.watch.0) else { return };
        let by = dc.stretch();
        let area = outline.points.iter().map(|&point| dc.at(point)).map(|(x, y)| Rect::sized(x, y, 1, 1)).reduce(|a, b| a.join(&b));
        let more = pen.filter(|pen| pen.is_wide(by)).map_or(0, |pen| {
            let more = round(f64::from(pen.width.max(1)) * by.0.max(by.1)) + 2;
            match (pen.style & 0xf000 == 0x2000, pen.style & 0xf00 == 0x100) {
                (true, true) => (more * 15 + 1) / 2,
                (true, false) => more * 5,
                (false, true) => more - more / 4,
                (false, false) => (more + 1) / 2,
            }
        });
        if let Some(area) = area {
            dc.touch(&area.grown(more));
        }
    }
    /// Nimmt fertige Figuren in den offenen Pfad auf.
    pub fn remember(&mut self, handle: u64, outline: Outline) -> i32 {
        self.show(handle, outline, Way::Apart, true)
    }
    pub fn draw(&mut self, handle: u64, outline: &Outline, fill: bool, edge: bool) {
        if self.is_flat(handle) {
            return self.flat(handle, outline, fill, edge);
        }
        let Some(dc) = self.dc(handle) else { return };
        let (origin, scale, even, by) = (dc.origin, dc.scale, dc.state.fill != 2, dc.stretch());
        let (change, limit) = (*dc.state.space.change(), dc.state.miter);
        if fill {
            let brush = self.inner_brush(handle);
            self.fill_shape(handle, outline.solid(origin, scale), &brush, even);
        }
        if !edge {
            return;
        }
        let found = self.pen_of(handle).map(|(pen, mode)| {
            let style = if outline.sharp && pen.extended.is_none() { pen.style | 0x2000 } else { pen.style };
            (Pen { style, ..pen }, mode)
        });
        self.touch_line(handle, outline, found.as_ref().map(|(pen, _)| pen));
        let Some((pen, mode)) = found else { return };
        if pen.is_wide(by) {
            if let Some(wide) = pen.widen(outline, &change, limit) {
                self.fill_shape(handle, wide.solid(origin, scale), &pen.brush, false);
            }
            return;
        }
        let smooth = mode == 13 && pen.style & 15 == 0 && (scale != Scale::ONE || outline.is_curved());
        for (points, closed) in outline.figures() {
            let Some(dc) = self.dc(handle) else { return };
            let mut places: Vec<(i32, i32)> = points.iter().map(|&point| dc.at(point)).collect();
            if closed {
                places.extend(places.first().copied());
            }
            let slanted = places.windows(2).any(|pair| pair[0].0 != pair[1].0 && pair[0].1 != pair[1].1);
            if smooth && slanted {
                // Auf feinen Bildschirmen ist Platz für glatte Kanten, Rundungen sind es immer.
                let line = Pen { style: 0x1_0000, width: 1, extended: Some((0, 0, 0)), ..pen.clone() };
                if let Some(wide) = line.widen(&Outline::polygon(points, closed), &Change::NONE, limit) {
                    self.fill_shape(handle, wide.solid(origin, scale), &pen.brush, false);
                }
                continue;
            }
            let mut step = 0;
            places.windows(2).for_each(|pair| self.thin(handle, &pen, mode, pair[0], pair[1], &mut step));
        }
    }
}

impl Pen {
    /// Breiter als ein Punkt? Nur dann gibt es Enden und Ecken.
    pub fn is_wide(&self, by: Spot) -> bool {
        if self.extended.is_some() { self.style & 0x1_0000 != 0 } else { f64::from(self.width) * by.0.max(by.1) >= 1.5 }
    }
    /// Längen von Strichen und Lücken abwechselnd in Punkten, leer für eine durchgehende dünne Linie
    pub fn pattern(&self) -> Vec<i64> {
        match self.style & 15 {
            1 => vec![18, 6],
            2 => vec![3, 3],
            3 => vec![9, 6, 3, 6],
            4 => vec![9, 3, 3, 3, 3, 3],
            7 => self.user.iter().map(|&length| i64::from(length) * 3).collect(),
            8 => vec![1, 1],
            _ => Vec::new(),
        }
    }
    /// Dasselbe für breite. Mit dem alten `CreatePen` sind sie nie gestrichelt.
    fn dashes(&self) -> Vec<f64> {
        const PATTERNS: [&[f64]; 5] = [&[], &[3.0, 1.0], &[1.0, 1.0], &[3.0, 1.0, 1.0, 1.0], &[3.0, 1.0, 1.0, 1.0, 1.0, 1.0]];
        if self.extended.is_none() {
            return Vec::new();
        }
        if self.style & 15 == 7 {
            return self.user.iter().map(|&length| length.into()).collect();
        }
        let pattern = PATTERNS.get(self.style as usize & 15).copied().unwrap_or(&[]);
        // Runde und eckige Enden ragen in die Lücke, deshalb sind die Striche selbst kürzer.
        let shorter = if self.style & 0xf00 == 0x200 { 0.0 } else { 1.0 };
        pattern.iter().enumerate().map(|(i, part)| f64::from(self.width) * if i % 2 == 0 { part - shorter } else { part + shorter }).collect()
    }
    /// Umriss der Linie, wie sie dieser Stift zeichnet. `change` streckt auch seine Breite.
    pub fn widen(&self, outline: &Outline, change: &Change, limit: f32) -> Option<Outline> {
        let back = change.back()?;
        let (half, dashes) = (f64::from(self.width.max(1)) / 2.0, self.dashes());
        let mut line = Stroke { half, style: self.style, limit: limit.into(), to: Outline::default() };
        for (points, closed) in outline.figures() {
            let points: Vec<Spot> = points.into_iter().map(|point| back.of(point)).collect();
            if dashes.iter().sum::<f64>() <= 0.0 {
                line.figure(points, closed);
            } else {
                broken(points, closed, &dashes).into_iter().for_each(|part| line.figure(part, false));
            }
        }
        Some(line.to.mapped(change).settled())
    }
}
/// Zerlegt eine Figur in ihre Striche.
fn broken(mut points: Vec<Spot>, closed: bool, dashes: &[f64]) -> Vec<Vec<Spot>> {
    if closed {
        points.extend(points.first().copied());
    }
    let Some(&first) = points.first() else { return Vec::new() };
    let (mut all, mut part, mut left, mut index) = (Vec::new(), vec![first], dashes[0], 0);
    for pair in points.windows(2) {
        let (dx, dy) = (pair[1].0 - pair[0].0, pair[1].1 - pair[0].1);
        let length = sqrt(dx * dx + dy * dy);
        let mut done = 0.0;
        while length - done > left {
            done += left;
            let at = (pair[0].0 + dx * done / length, pair[0].1 + dy * done / length);
            if index % 2 == 0 {
                part.push(at);
                all.push(core::mem::take(&mut part));
            } else {
                part = vec![at];
            }
            index += 1;
            // Bei einer ungeraden Zahl werden beim nächsten Mal aus Strichen Lücken.
            left = dashes[index % dashes.len()];
            if all.len() > 1 << 16 {
                return all;
            }
        }
        left -= length - done;
        if index % 2 == 0 {
            part.push(pair[1]);
        }
    }
    if index % 2 == 0 {
        all.push(part);
    }
    all
}
/// Macht aus Linien Flächen.
struct Stroke {
    half: f64,
    /// 0xf00 Enden: rund, eckig, flach. 0xf000 Ecken: rund, abgeschnitten, spitz
    style: u32,
    limit: f64,
    to: Outline,
}
impl Stroke {
    /// Viertelkreise um `middle` von einem Rand zum anderen, im Bild im Uhrzeigersinn für `right`
    fn round(&self, points: &mut Vec<Spot>, middle: Spot, from: Spot, to: Spot, right: bool) {
        let (cos, sin) = (from.0 * to.0 + from.1 * to.1, from.0 * to.1 - from.1 * to.0);
        // Halbieren, bis die Stücke fein genug sind: höchstens ein Zehntel Punkt neben dem Kreis
        if cos > 1.0 - 0.2 / self.half.max(0.25) || cos >= 0.9999 {
            points.push(self.off(middle, to));
            return;
        }
        let half = if cos < -0.9999 || (sin > 0.0) != right {
            // Mehr als die Hälfte oder genau sie: erst eine Vierteldrehung
            if right { (-from.1, from.0) } else { (from.1, -from.0) }
        } else {
            let (x, y) = (from.0 + to.0, from.1 + to.1);
            let length = sqrt(x * x + y * y);
            (x / length, y / length)
        };
        self.round(points, middle, from, half, right);
        self.round(points, middle, half, to, right);
    }
    fn off(&self, point: Spot, side: Spot) -> Spot {
        (point.0 + side.0 * self.half, point.1 + side.1 * self.half)
    }
    /// Ecke auf der Seite `from`/`to` (Richtungen quer zu beiden Linien)
    fn corner(&self, points: &mut Vec<Spot>, at: Spot, from: Spot, to: Spot) {
        let (cos, sin) = (from.0 * to.0 + from.1 * to.1, from.0 * to.1 - from.1 * to.0);
        points.push(self.off(at, from));
        if abs(sin) < 1e-9 && cos > 0.0 {
            return;
        }
        if sin > 0.0 {
            // Innen: über die Ecke selbst, die Linien überdecken sich dort.
            points.push(at);
        } else if self.style & 0xf000 == 0 {
            self.round(points, at, from, to, false);
            return;
        } else if self.style & 0xf000 == 0x2000 {
            // Länge der Spitze im Verhältnis zur Breite: 1 / cos des halben Winkels zwischen den Richtungen
            let share = (1.0 + cos) / 2.0;
            if share * self.limit * self.limit >= 1.0 {
                points.push((at.0 + (from.0 + to.0) * self.half / (1.0 + cos), at.1 + (from.1 + to.1) * self.half / (1.0 + cos)));
            }
        }
        points.push(self.off(at, to));
    }
    fn cap(&self, points: &mut Vec<Spot>, at: Spot, side: Spot) {
        let other = (-side.0, -side.1);
        points.push(self.off(at, side));
        match self.style & 0xf00 {
            0 => {
                self.round(points, at, side, other, false);
                return;
            }
            0x100 => {
                let ahead = (side.1, -side.0);
                points.push(self.off(self.off(at, side), ahead));
                points.push(self.off(self.off(at, other), ahead));
            }
            _ => {}
        }
        points.push(self.off(at, other));
    }
    fn figure(&mut self, mut points: Vec<Spot>, closed: bool) {
        points.dedup_by(|a, b| abs(a.0 - b.0) + abs(a.1 - b.1) < 1e-6);
        if closed && points.len() > 1 && points[0] == points[points.len() - 1] {
            points.pop();
        }
        let count = points.len();
        if count < 2 {
            // Ein Punkt wird zu einem Kreis oder Quadrat, mit flachen Enden zu nichts.
            if let Some(&at) = points.first().filter(|_| self.style & 0xf00 != 0x200) {
                let mut all = Vec::new();
                self.cap(&mut all, at, (0.0, 1.0));
                self.cap(&mut all, at, (0.0, -1.0));
                self.add(all);
            }
            return;
        }
        // Quer zu jeder Linie, im Bild nach rechts von ihr aus gesehen
        let side = |i: usize| {
            let (from, to) = (points[i % count], points[(i + 1) % count]);
            let (x, y) = (to.0 - from.0, to.1 - from.1);
            let length = sqrt(x * x + y * y);
            (-y / length, x / length)
        };
        let turned = |(x, y): Spot| (-x, -y);
        let (mut there, mut again) = (Vec::new(), Vec::new());
        if closed && count > 2 {
            (0..count).for_each(|i| self.corner(&mut there, points[(i + 1) % count], side(i), side(i + 1)));
            (0..count).rev().for_each(|i| self.corner(&mut again, points[i], turned(side(i)), turned(side(i + count - 1))));
            self.add(there);
            self.add(again);
            return;
        }
        let last = count - 1;
        (1..last).for_each(|i| self.corner(&mut there, points[i], side(i - 1), side(i)));
        self.cap(&mut there, points[last], side(last - 1));
        (1..last).rev().for_each(|i| self.corner(&mut there, points[i], turned(side(i)), turned(side(i - 1))));
        self.cap(&mut there, points[0], turned(side(0)));
        self.add(there);
    }
    fn add(&mut self, points: Vec<Spot>) {
        let figure = Outline::polygon(points, true);
        self.to.append(figure);
    }
}

fn point(x: i32, y: i32) -> Point {
    Point { x, y }
}
/// Diesen DC gibt es nicht.
pub fn missing() -> i32 {
    client::set_last_error(6);
    0
}
/// Falsche Angaben
pub fn wrong() -> i32 {
    client::set_last_error(87);
    0
}
pub unsafe fn list<'a, T>(from: *const T, count: usize) -> &'a [T] {
    if from.is_null() || count == 0 { &[] } else { core::slice::from_raw_parts(from, count) }
}
#[bridge::export]
pub unsafe extern "system" fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Point) -> i32 {
    let mut gdi = gdi();
    gdi.note(dc, 27, &[x, y]);
    gdi.dc(dc).map_or(0, |dc| {
        let before = dc.go((x, y));
        if !old.is_null() {
            old.write(before.into());
        }
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetCurrentPositionEx(dc: u64, point: *mut Point) -> i32 {
    gdi().dc(dc).map_or(0, |dc| {
        point.write(dc.state.position.into());
        1
    })
}
/// Linien oder Kurven ab der jetzigen Stelle, danach ist sie am Ende.
fn onward(handle: u64, kind: u8, points: &[Point], single: bool) -> i32 {
    let mut gdi = gdi();
    if gdi.dc(handle).is_none() {
        return 0;
    }
    let Some(last) = points.last() else { return 1 };
    let Some(from) = gdi.dc(handle).map(|dc| dc.state.position) else { return 0 };
    let noted = match kind {
        _ if single => gdi.note(handle, 54, &[last.x, last.y]),
        CURVE => gdi.note_points(handle, 88, &[], points, &[], Some(from)),
        _ => gdi.note_points(handle, 89, &[], points, &[], Some(from)),
    };
    if let Some(done) = noted {
        return done;
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let mut outline = Outline::default();
    outline.add(MOVE, dc.position());
    dc.spots(points).into_iter().for_each(|spot| outline.add(kind, spot));
    let done = gdi.show(handle, outline, Way::Onward, false);
    if let Some(dc) = gdi.dc(handle).filter(|_| done != 0) {
        dc.state.position = (last.x, last.y);
    }
    done
}
#[bridge::export]
pub extern "system" fn LineTo(dc: u64, x: i32, y: i32) -> i32 {
    onward(dc, LINE, &[point(x, y)], true)
}
#[bridge::export]
pub unsafe extern "system" fn PolylineTo(dc: u64, points: *const Point, count: u32) -> i32 {
    onward(dc, LINE, list(points, count as usize), false)
}
#[bridge::export]
pub unsafe extern "system" fn PolyBezierTo(dc: u64, points: *const Point, count: u32) -> i32 {
    if count == 0 || count % 3 != 0 {
        return wrong();
    }
    onward(dc, CURVE, list(points, count as usize), false)
}
/// Eigene Figur
fn apart(handle: u64, kind: u8, points: &[Point], closed: bool) -> i32 {
    let mut gdi = gdi();
    if let Some(done) = gdi.note_points(handle, if closed { 86 } else if kind == CURVE { 85 } else { 87 }, &[], points, &[], None) {
        return done;
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let mut outline = Outline::polygon(dc.spots(points), false);
    outline.kinds[1..].fill(kind);
    if closed {
        outline.close();
    }
    gdi.show(handle, outline, Way::Apart, closed)
}
#[bridge::export]
pub unsafe extern "system" fn Polyline(dc: u64, points: *const Point, count: i32) -> i32 {
    if count < 2 {
        return wrong();
    }
    apart(dc, LINE, list(points, count as usize), false)
}
#[bridge::export]
pub unsafe extern "system" fn Polygon(dc: u64, points: *const Point, count: i32) -> i32 {
    if count < 2 {
        return wrong();
    }
    apart(dc, LINE, list(points, count as usize), true)
}
#[bridge::export]
pub unsafe extern "system" fn PolyBezier(dc: u64, points: *const Point, count: u32) -> i32 {
    if count < 4 || count % 3 != 1 {
        return wrong();
    }
    apart(dc, CURVE, list(points, count as usize), false)
}
/// Mehrere Figuren auf einmal, bis zur ersten mit weniger als zwei Punkten
unsafe fn many(handle: u64, mut points: *const Point, counts: &[i32], closed: bool) -> i32 {
    let mut gdi = gdi();
    if counts.iter().all(|&count| count >= 2) && !counts.is_empty() {
        let all = counts.iter().fold(0usize, |sum, &count| sum.saturating_add(count as usize));
        if let Some(done) = gdi.note_points(handle, if closed { 91 } else { 90 }, counts, list(points, all), &[], None) {
            return done;
        }
    }
    let Some(dc) = gdi.dc(handle).filter(|_| !counts.is_empty()) else { return 0 };
    let (mut all, mut good) = (Outline::default(), true);
    for &count in counts {
        if count < 2 {
            good = false;
            break;
        }
        let figure = Outline::polygon(dc.spots(list(points, count as usize)), closed);
        all.append(figure);
        points = points.add(count as usize);
    }
    if !all.points.is_empty() && gdi.show(handle, all, Way::Apart, closed) == 0 {
        return 0;
    }
    if good { 1 } else { wrong() }
}
#[bridge::export]
pub unsafe extern "system" fn PolyPolyline(dc: u64, points: *const Point, counts: *const u32, count: u32) -> i32 {
    many(dc, points, list(counts.cast(), count as usize), false)
}
#[bridge::export]
pub unsafe extern "system" fn PolyPolygon(dc: u64, points: *const Point, counts: *const i32, count: i32) -> i32 {
    many(dc, points, list(counts, count.max(0) as usize), true)
}
/// Punkte mit eigenen Arten. Bis zu einem Fehler zählt alles, nur die Stelle bleibt dann, wo sie war.
#[bridge::export]
pub unsafe extern "system" fn PolyDraw(handle: u64, points: *const Point, kinds: *const u8, count: i32) -> i32 {
    let (points, kinds) = (list(points, count.max(0) as usize), list(kinds, count.max(0) as usize));
    let mut gdi = gdi();
    if let Some(done) = gdi.note_points(handle, 92, &[], points, kinds, None) {
        return done;
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let before = dc.state.position;
    let from = dc.track().and_then(|track| track.from);
    let (mut start, mut at) = (before, 0);
    let mut good = true;
    while let Some(&kind) = kinds.get(at) {
        let Some(dc) = gdi.dc(handle) else { return 0 };
        let count = match kind & !CLOSE {
            MOVE if kind == MOVE => {
                start = (points[at].x, points[at].y);
                dc.go(start);
                at += 1;
                continue;
            }
            LINE => 1,
            CURVE if kinds.get(at..at + 3).is_some_and(|next| next[0] == CURVE && next[1] == CURVE && next[2] & !CLOSE == CURVE) => 3,
            _ => {
                good = false;
                break;
            }
        };
        let mut outline = Outline::default();
        outline.add(MOVE, dc.position());
        dc.spots(&points[at..at + count]).into_iter().for_each(|spot| outline.add(kind & !CLOSE, spot));
        at += count;
        let last = &points[at - 1];
        let closed = kinds[at - 1] & CLOSE != 0;
        if closed && dc.track().is_none() {
            outline.add(LINE, dc.spot(start.0, start.1));
        } else if closed {
            outline.close();
        }
        gdi.show(handle, outline, Way::Onward, false);
        if let Some(dc) = gdi.dc(handle) {
            dc.state.position = if closed { start } else { (last.x, last.y) };
            if let Some(track) = dc.track().filter(|_| closed) {
                let first = track.outline.kinds.iter().rposition(|&kind| kind == MOVE);
                (track.fresh, track.from) = (true, first.map(|at| track.outline.points[at]));
            }
        }
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    if !good {
        dc.go(before);
        if let Some(track) = dc.track() {
            track.from = from;
        }
        return wrong();
    }
    if let Some(last) = points.last() {
        dc.state.position = (last.x, last.y);
    }
    1
}

#[bridge::export]
pub extern "system" fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    boxed(dc, Rect::new(left, top, right, bottom), Some((0, 0)), false)
}
#[bridge::export]
pub extern "system" fn RoundRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32 {
    boxed(dc, Rect::new(left, top, right, bottom), Some((width, height)), true)
}
#[bridge::export]
pub extern "system" fn Ellipse(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    boxed(dc, Rect::new(left, top, right, bottom), None, true)
}
/// `round`: nicht `Rectangle`. `corners`: Breite und Höhe der Ellipse in den Ecken, `None` ist selbst eine.
fn boxed(handle: u64, area: Rect, corners: Option<(i32, i32)>, round: bool) -> i32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else { return 0 };
    if !dc.state.space.is_advanced() && (area.left == area.right || area.top == area.bottom) {
        return 1;
    }
    let noted = match corners {
        None => gdi.note_box(handle, 42, &area, &[]),
        Some((0, 0)) if !round => gdi.note_box(handle, 43, &area, &[]),
        Some((x, y)) => gdi.note_box(handle, 44, &area, &[x, y]),
    };
    if let Some(done) = noted {
        return done;
    }
    let flat = gdi.is_flat(handle);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let by = dc.stretch();
    let size = |value: i32, by: f64| f64::from(value.saturating_abs()) * by / 2.0;
    let recording = dc.track().is_some();
    let straight = dc.state.space.change().is_straight();
    let wide = gdi.pen_of(handle).is_some_and(|(pen, _)| pen.is_wide(by));
    if !recording && !wide && straight && !flat {
        let radius = corners.map_or((1 << 20, 1 << 20), |(x, y)| (space::round(size(x, by.0)), space::round(size(y, by.1))));
        return gdi.framed(handle, area, radius);
    }
    let inside = gdi.pen_of(handle).filter(|(pen, _)| wide && pen.style & 15 == 6).map_or(0, |(pen, _)| pen.width);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let area = Rect::new(area.left.min(area.right), area.top.min(area.bottom), area.left.max(area.right), area.top.max(area.bottom));
    // PS_INSIDEFRAME: Der Rand ragt nicht hinaus.
    let area = if recording { area } else {
        Rect::new(area.left + inside / 2, area.top + inside / 2, area.right - (inside - 1).max(0) / 2, area.bottom - (inside - 1).max(0) / 2)
    };
    let unit = if dc.state.space.is_advanced() || !straight { (1.0, 1.0) } else { by };
    let outline = match corners {
        Some((x, y)) => dc.shape(&area, (size(x, unit.0), size(y, unit.1))),
        None => dc.ellipse(&area),
    };
    let sharp = corners == Some((0, 0)) && !round;
    outline.map_or(1, |outline| gdi.show(handle, Outline { sharp, ..outline }, Way::Apart, true))
}

/// Stelle nach einem Bogen: erst auf Sechzehntel genau, dann abgeschnitten
fn rounded((x, y): Spot) -> Spot {
    let near = |value: f64| f64::from(floor(f64::from(round(value * 16.0)) / 16.0));
    (near(x), near(y))
}
#[derive(Clone, Copy, PartialEq)]
enum Part {
    Arc,
    To,
    Chord,
    Pie,
}
fn arc(handle: u64, area: Rect, from: Point, to: Point, part: Part) -> i32 {
    let mut gdi = gdi();
    let kind = match part {
        Part::Arc => 45,
        Part::Chord => 46,
        Part::Pie => 47,
        Part::To => 55,
    };
    if let Some(done) = gdi.note_box(handle, kind, &area, &[from.x, from.y, to.x, to.y]) {
        return done;
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let Some((mut outline, end, middle)) = dc.arc(&area, from, to) else { return 1 };
    match part {
        Part::Arc => return gdi.show(handle, outline, Way::Apart, false),
        Part::To => {
            outline.kinds[0] = LINE;
            let start = dc.position();
            outline.points.insert(0, start);
            outline.kinds.insert(0, MOVE);
            let space = &dc.state.space;
            let end = space.back(rounded(end));
            let done = gdi.show(handle, outline, Way::Onward, false);
            if let Some(dc) = gdi.dc(handle) {
                dc.state.position = end;
            }
            return done;
        }
        Part::Chord => {}
        Part::Pie => outline.add(LINE, middle),
    }
    outline.close();
    gdi.show(handle, outline, Way::Apart, true)
}
macro_rules! arcs {
    ($($name:ident $part:ident;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(dc: u64, left: i32, top: i32, right: i32, bottom: i32, from_x: i32, from_y: i32, to_x: i32, to_y: i32) -> i32 {
            arc(dc, Rect::new(left, top, right, bottom), point(from_x, from_y), point(to_x, to_y), Part::$part)
        }
    )* };
}
arcs! {
    Arc Arc;
    ArcTo To;
    Chord Chord;
    Pie Pie;
}
/// Bogen um einen Mittelpunkt, Winkel in Grad gegen den Uhrzeigersinn
#[bridge::export]
pub extern "system" fn AngleArc(handle: u64, x: i32, y: i32, radius: u32, start: f32, sweep: f32) -> i32 {
    let mut gdi = gdi();
    if gdi.dc(handle).is_none() {
        return 0;
    }
    if radius > i32::MAX as u32 {
        return wrong();
    }
    if let Some(done) = gdi.note(handle, 41, &[x, y, radius as i32, start.to_bits() as i32, sweep.to_bits() as i32]) {
        return done;
    }
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let round = Round { middle: (x.into(), y.into()), radius: (radius.into(), radius.into()) };
    let (start, sweep) = (f64::from(start).clamp(-1e6, 1e6), f64::from(sweep).clamp(-36000.0, 36000.0));
    let (end, left) = (start + sweep, sweep >= 0.0);
    let mut outline = Outline::default();
    outline.add(MOVE, (0.0, 0.0));
    outline.add(LINE, round.at(direction(start)));
    let mut at = direction(start);
    let mut quarter = if left { floor(start / 90.0) + 1 } else { -floor(-start / 90.0) - 1 };
    while if left { f64::from(quarter) * 90.0 <= end } else { f64::from(quarter) * 90.0 >= end } {
        let next = MAIN[quarter.rem_euclid(4) as usize];
        round.piece(&mut outline, at, next, left);
        at = next;
        quarter += if left { 1 } else { -1 };
    }
    let last = direction(end);
    round.piece(&mut outline, at, last, left);
    let change = *dc.state.space.change();
    let mut outline = outline.mapped(&change).settled();
    outline.points[0] = dc.position();
    let place = change.of(round.at(last));
    let position = dc.state.space.back(rounded(place));
    let done = gdi.show(handle, outline, Way::Onward, false);
    if let Some(dc) = gdi.dc(handle) {
        dc.state.position = position;
    }
    done
}
#[bridge::export]
pub extern "system" fn SetArcDirection(dc: u64, direction: i32) -> i32 {
    let mut gdi = gdi();
    if matches!(direction, 1 | 2) {
        gdi.note(dc, 57, &[direction]);
    }
    match gdi.dc(dc) {
        Some(dc) if matches!(direction, 1 | 2) => core::mem::replace(&mut dc.state.direction, direction),
        _ => wrong(),
    }
}
#[bridge::export]
pub extern "system" fn GetArcDirection(dc: u64) -> i32 {
    gdi().dc(dc).map_or(0, |dc| dc.state.direction)
}
#[bridge::export]
pub extern "system" fn SetPolyFillMode(dc: u64, mode: i32) -> i32 {
    let mut gdi = gdi();
    gdi.note(dc, 19, &[mode]);
    gdi.dc(dc).map_or(0, |dc| core::mem::replace(&mut dc.state.fill, mode))
}
#[bridge::export]
pub extern "system" fn GetPolyFillMode(dc: u64) -> i32 {
    gdi().dc(dc).map_or(0, |dc| dc.state.fill)
}
#[bridge::export]
pub unsafe extern "system" fn SetMiterLimit(dc: u64, limit: f32, old: *mut f32) -> i32 {
    let mut gdi = gdi();
    if limit >= 1.0 {
        gdi.note(dc, 58, &[limit as i32]);
    }
    match gdi.dc(dc) {
        Some(dc) if limit >= 1.0 => {
            let before = core::mem::replace(&mut dc.state.miter, limit);
            if !old.is_null() {
                old.write(before);
            }
            1
        }
        _ => wrong(),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetMiterLimit(dc: u64, limit: *mut f32) -> i32 {
    match gdi().dc(dc) {
        Some(dc) if !limit.is_null() => {
            limit.write(dc.state.miter);
            1
        }
        _ => wrong(),
    }
}

/// Schreibt mit, was gelungen ist. Eine WMF kennt keine Pfade: Dort geschieht nichts, und es gilt als misslungen.
fn noted(handle: u64, kind: u32, v: &[i32], work: impl FnOnce(&mut Dc) -> Option<()>) -> i32 {
    let mut gdi = gdi();
    if gdi.is_flat(handle) || gdi.dc(handle).is_some_and(|dc| dc.record.as_ref().is_none_or(|record| !record.is_old())) {
        let done = gdi.dc(handle).and_then(work).is_some();
        if done {
            gdi.note(handle, kind, v);
        }
        return done.into();
    }
    if gdi.dc(handle).is_none() { missing() } else { 0 }
}
#[bridge::export]
pub extern "system" fn BeginPath(dc: u64) -> i32 {
    noted(dc, 59, &[], |dc| Some(dc.state.track = Some(Track { open: true, fresh: true, ..Track::default() })))
}
#[bridge::export]
pub extern "system" fn AbortPath(dc: u64) -> i32 {
    noted(dc, 68, &[], |dc| Some(dc.state.track = None))
}
/// Arbeitet mit dem Pfad. `open`: Muss er noch offen sein oder schon fertig?
fn with<T>(handle: u64, open: bool, none: T, work: impl FnOnce(&mut Gdi, &mut Option<Track>) -> T) -> T {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else {
        client::set_last_error(6);
        return none;
    };
    if dc.state.track.as_ref().is_none_or(|track| track.open != open) {
        client::set_last_error(1003);
        return none;
    }
    let mut track = dc.state.track.take();
    let result = work(&mut gdi, &mut track);
    if let Some(dc) = gdi.dc(handle) {
        dc.state.track = track;
    }
    result
}
#[bridge::export]
pub extern "system" fn EndPath(dc: u64) -> i32 {
    with(dc, true, 0, |gdi, track| {
        track.iter_mut().for_each(|track| track.open = false);
        gdi.note(dc, 60, &[]);
        1
    })
}
#[bridge::export]
pub extern "system" fn CloseFigure(dc: u64) -> i32 {
    with(dc, true, 0, |gdi, track| {
        gdi.note(dc, 61, &[]);
        if let Some(track) = track {
            track.outline.close();
            track.fresh = true;
        }
        1
    })
}
#[bridge::export]
pub extern "system" fn FlattenPath(dc: u64) -> i32 {
    with(dc, false, 0, |gdi, track| {
        gdi.note(dc, 65, &[]);
        track.iter_mut().for_each(|track| track.outline = track.outline.flat().settled());
        1
    })
}
/// Ersetzt den Pfad durch den Umriss der Linie, die der Stift daraus machen würde.
#[bridge::export]
pub extern "system" fn WidenPath(handle: u64) -> i32 {
    with(handle, false, 0, |gdi, track| {
        gdi.note(handle, 66, &[]);
        let Some((pen, _)) = gdi.pen_of(handle) else { return 1 };
        let Some(dc) = gdi.dc(handle) else { return 0 };
        let (change, limit) = (*dc.state.space.change(), dc.state.miter);
        if let Some(track) = track {
            if let Some(wide) = pen.widen(&track.outline, &change, limit) {
                track.outline = wide;
            }
        }
        1
    })
}
fn finish(handle: u64, fill: bool, edge: bool) -> i32 {
    with(handle, false, 0, |gdi, track| {
        if let Some(track) = track.take() {
            let kind = if !edge { 62 } else if fill { 63 } else { 64 };
            gdi.note_painted(handle, kind, |gdi| gdi.draw(handle, &track.outline, fill, edge));
        }
        1
    })
}
#[bridge::export]
pub extern "system" fn StrokePath(dc: u64) -> i32 {
    finish(dc, false, true)
}
#[bridge::export]
pub extern "system" fn FillPath(dc: u64) -> i32 {
    finish(dc, true, false)
}
#[bridge::export]
pub extern "system" fn StrokeAndFillPath(dc: u64) -> i32 {
    finish(dc, true, true)
}
/// Der Bereich zählt in den Punkten des Bilds, ein leerer Pfad ergibt keinen.
#[bridge::export]
pub extern "system" fn PathToRegion(handle: u64) -> u64 {
    with(handle, false, 0, |gdi, track| {
        let Some(track) = track.take().filter(|track| !track.outline.points.is_empty()) else { return 0 };
        let even = gdi.dc(handle).is_none_or(|dc| dc.state.fill != 2);
        gdi.add(Object::Region(track.outline.region(even)))
    })
}
#[bridge::export]
pub extern "system" fn SelectClipPath(dc: u64, mode: i32) -> i32 {
    if !(1..=5).contains(&mode) {
        return wrong();
    }
    let region = PathToRegion(dc);
    if region == 0 {
        return 0;
    }
    let done = meta::quietly(dc, || region::ExtSelectClipRgn(dc, region, mode));
    object::DeleteObject(region);
    if done != 0 {
        meta::note(dc, 67, &[mode]);
    }
    i32::from(done != 0)
}
/// Ohne Platz kommt nur die Zahl der Punkte.
#[bridge::export]
pub unsafe extern "system" fn GetPath(dc: u64, points: *mut Point, kinds: *mut u8, size: i32) -> i32 {
    with(dc, false, None, |_, track| track.as_ref().map(|track| track.outline.clone())).map_or(-1, |outline| {
        let count = outline.points.len() as i32;
        if size == 0 {
            return count;
        }
        if size < count {
            wrong();
            return -1;
        }
        let mut gdi = gdi();
        let Some(dc) = gdi.dc(dc) else { return -1 };
        for (i, (&spot, &kind)) in outline.points.iter().zip(&outline.kinds).enumerate() {
            points.add(i).write(dc.state.space.back(spot).into());
            kinds.add(i).write(kind);
        }
        count
    })
}
/// Ruft für jeden Punkt einer Linie `work` auf, der letzte gehört nicht dazu.
#[bridge::export]
pub unsafe extern "system" fn LineDDA(x: i32, y: i32, to_x: i32, to_y: i32, work: Option<unsafe extern "system" fn(i32, i32, nt::SignedWord)>, data: i64) -> i32 {
    let Some(work) = work else { return 1 };
    let (dx, dy) = (i64::from(to_x) - i64::from(x), i64::from(to_y) - i64::from(y));
    let steps = dx.abs().max(dy.abs());
    for i in 0..steps {
        let (x, y) = (x + along(dx, i, steps) as i32, y + along(dy, i, steps) as i32);
        work(x, y, data as nt::SignedWord);
    }
    1
}
/// So weit ist eine Linie nach `i` von `steps` Schritten in einer Richtung.
pub fn along(d: i64, i: i64, steps: i64) -> i64 {
    // Genau dazwischen gilt noch die vorige Zeile.
    (2 * d.abs() * i + steps - 1) / (2 * steps) * d.signum()
}
