// SPDX-License-Identifier: GPL-2.0-or-later
//! Gezogene Effekte: Prisma, Schein, Sterne, Blätter, Funken und Schnee entlang einer Linie oder auf einem Ding im Bild, dazu Wellen und Wind,
//! die das Bild selbst leicht bewegen. `Trail` ist das, was gespeichert wird, `Scenery` das, was sich daraus auf einem Bildschirm zeichnen lässt.
//!
//! Der Kernel und der Editor rechnen dasselbe, und zwar nur mit ganzen Zahlen.
use crate::{logo::{around, TURN}, mix, show::{ember, wave, Dice, Flake, Shape as Form}, Canvas, Color, Rect, Scale};
use alloc::{vec, vec::Vec};
use nt::lock::{MOST_TRAIL_BYTES, SHOW_SNOW, SHOW_SPARKS};

pub const PRISM: u8 = 1;
pub const WIND: u8 = 2;
pub const WAVES: u8 = 3;
pub const STARS: u8 = 4;
pub const LEAVES: u8 = 5;
pub const SPARKS: u8 = 6;
pub const SNOW: u8 = 7;
pub const GLOW: u8 = 8;
/// So viele auf allen drei Bildschirmen zusammen, und so viele Punkte in einem
pub const MOST: usize = 24;
pub const MOST_ANCHORS: usize = 160;
/// Ein erkanntes Ding ist ein Netz aus Bits, von links oben an.
pub const MASK_COLUMNS: usize = 256;
pub const MASK_ROWS: usize = 144;
pub const MASK_BYTES: usize = MASK_COLUMNS * MASK_ROWS / 8;
/// Weiter weg vom Bild liegt nichts, in Zehntausendsteln seiner Höhe.
const FAR: i32 = 30_000;

/// Ein Punkt der Linie. Alles zählt in Zehntausendsteln der Höhe des Bildschirms, waagerecht ab seiner Mitte. `into` und `out` sind die Griffe
/// davor und danach, als Abstand zum Punkt. (0, 0) ist keiner.
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Anchor {
    pub at: (i32, i32),
    pub into: (i32, i32),
    pub out: (i32, i32),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Shape {
    Path { anchors: Vec<Anchor>, closed: bool },
    /// `MASK_BYTES` lang
    Mask(Vec<u8>),
}
#[derive(Clone, PartialEq, Debug)]
pub struct Trail {
    /// Auf welchem der drei Bildschirme, `nt::lock::ON_…`
    pub on: u8,
    pub kind: u8,
    /// Links und rechts vertauscht noch einmal
    pub mirrored: bool,
    /// Von 0 bis 100
    pub strength: u8,
    /// So viel Prozent ihrer Länge gelten die Griffe, bis 150.
    pub bend: u8,
    /// In Tausendsteln der Höhe
    pub width: u16,
    /// Damit jede anders funkelt
    pub number: u16,
    pub shape: Shape,
}

// ---- Speichern ----------------------------------------------------------------------------------------------------------------------------

const VERSION: u8 = 1;
pub fn pack(all: &[Trail]) -> Vec<u8> {
    let mut out = vec![VERSION];
    for one in all {
        let (closed, mask, count) = match &one.shape {
            Shape::Path { anchors, closed } => (*closed, false, anchors.len()),
            Shape::Mask(bits) => (false, true, bits.len()),
        };
        out.extend([one.kind, one.on | u8::from(one.mirrored) << 2 | u8::from(closed) << 3 | u8::from(mask) << 4, one.strength, one.bend]);
        [one.width, one.number, count as u16].iter().for_each(|value| out.extend(value.to_le_bytes()));
        match &one.shape {
            Shape::Path { anchors, .. } => for part in anchors.iter().flat_map(|one| [one.at, one.into, one.out]).flat_map(|(x, y)| [x, y]) {
                out.extend((part as i16).to_le_bytes());
            },
            Shape::Mask(bits) => out.extend(bits),
        }
    }
    if out.len() == 1 { Vec::new() } else { out }
}
/// `None`: Das hat nicht `pack` geschrieben. Es kommt von einem Programm, also gilt nichts davon ungeprüft.
pub fn unpack(mut bytes: &[u8]) -> Option<Vec<Trail>> {
    fn take<'a>(bytes: &mut &'a [u8], count: usize) -> Option<&'a [u8]> {
        let (first, rest) = bytes.split_at_checked(count)?;
        *bytes = rest;
        Some(first)
    }
    let mut all = Vec::new();
    if bytes.is_empty() {
        return Some(all);
    }
    if bytes.len() > MOST_TRAIL_BYTES || take(&mut bytes, 1)? != [VERSION] {
        return None;
    }
    while !bytes.is_empty() {
        let head = take(&mut bytes, 10)?;
        let [kind, flags, strength, bend] = [head[0], head[1], head[2], head[3]];
        let [width, number, count] = [4, 6, 8].map(|at| u16::from_le_bytes([head[at], head[at + 1]]));
        let count = usize::from(count);
        if !(PRISM..=GLOW).contains(&kind) || flags >= 32 || flags & 3 == 3 || strength > 100 || bend > 150 || !(5..=500).contains(&width) || all.len() >= MOST {
            return None;
        }
        let shape = if flags & 16 != 0 {
            if count != MASK_BYTES || flags & 12 != 0 {
                return None;
            }
            Shape::Mask(take(&mut bytes, MASK_BYTES)?.to_vec())
        } else {
            if !(2..=MOST_ANCHORS).contains(&count) {
                return None;
            }
            let parts: Vec<i32> = take(&mut bytes, 12 * count)?.chunks_exact(2).map(|two| i32::from(i16::from_le_bytes([two[0], two[1]]))).collect();
            if parts.iter().any(|part| part.abs() > FAR) {
                return None;
            }
            Shape::Path { anchors: parts.chunks_exact(6).map(|one| Anchor { at: (one[0], one[1]), into: (one[2], one[3]), out: (one[4], one[5]) }).collect(), closed: flags & 8 != 0 }
        };
        all.try_reserve(1).ok()?;
        all.push(Trail { on: flags & 3, kind, mirrored: flags & 4 != 0, strength, bend, width, number, shape });
    }
    Some(all)
}
pub fn is_in(mask: &[u8], column: i32, row: i32) -> bool {
    let at = row.clamp(0, MASK_ROWS as i32 - 1) as usize * MASK_COLUMNS + column.clamp(0, MASK_COLUMNS as i32 - 1) as usize;
    mask.get(at / 8).is_some_and(|byte| byte >> (at % 8) & 1 != 0)
}

// ---- Die Linie ----------------------------------------------------------------------------------------------------------------------------

type At = (i64, i64);
fn length((x, y): At) -> i64 {
    ((x * x + y * y) as u64).isqrt() as i64
}
fn less(one: At, other: At) -> At {
    (one.0 - other.0, one.1 - other.1)
}
fn between(one: At, other: At, part: i64) -> At {
    (one.0 + (other.0 - one.0) * part / 1024, one.1 + (other.1 - one.1) * part / 1024)
}
fn bezier(q: &[At; 4], part: i64) -> At {
    let rest = 1024 - part;
    let by = [rest * rest * rest, 3 * rest * rest * part, 3 * rest * part * part, part * part * part];
    let one = |of: fn(&At) -> i64| q.iter().zip(by).map(|(point, by)| of(point) * by).sum::<i64>() >> 30;
    (one(|point| point.0), one(|point| point.1))
}
/// Vom gespeicherten Maß in 1/256 Punkt
pub fn onto((x, y): (i32, i32), (width, height): (i32, i32)) -> At {
    let by = |value: i32| i64::from(value) * i64::from(height) * 256 / 10_000;
    (i64::from(width) * 128 + by(x), by(y))
}
/// Von einem Punkt des Bildschirms zum gespeicherten Maß
pub fn from((x, y): (i32, i32), (width, height): (i32, i32)) -> (i32, i32) {
    let by = |value: i32| (value * 10_000 / height.max(1)).clamp(-FAR, FAR);
    (by(x - width / 2), by(y))
}
/// Eine Stelle auf der fertigen Linie, Maße in 1/256 Punkt
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Node {
    pub at: At,
    /// Zur Seite, 1024 lang
    normal: At,
    /// Weg vom Anfang bis hier
    along: i64,
    /// Eins durch den Halbmesser der Kurve, je Punkt mal 2^20
    curve: i64,
    /// Zu welchem Stück es gehört und wie weit darin, bis 1024
    pub piece: (usize, i64),
}
impl Trail {
    pub fn anchors(&self) -> &[Anchor] {
        if let Shape::Path { anchors, .. } = &self.shape { anchors } else { &[] }
    }
    /// Die Linie so, wie sie gezogen ist, zum Bearbeiten. In 1/256 Punkt
    pub fn outline(&self, size: (i32, i32)) -> Vec<(i32, i32)> {
        self.rough(size).into_iter().map(|one| (one.0.0 as i32, one.0.1 as i32)).collect()
    }
    pub fn is_closed(&self) -> bool {
        matches!(self.shape, Shape::Path { closed: true, .. })
    }
    /// Wie viele Stücke zwischen den Punkten liegen
    fn pieces(&self) -> usize {
        (self.anchors().len() + usize::from(self.is_closed())).saturating_sub(1)
    }
    /// Das Stück ab diesem Punkt, in 1/256 Punkt
    fn piece(&self, at: usize, size: (i32, i32)) -> [At; 4] {
        let anchors = self.anchors();
        let (one, two) = (anchors[at], anchors[(at + 1) % anchors.len()]);
        let bent = |(x, y): (i32, i32), (dx, dy): (i32, i32)| onto((x + dx * i32::from(self.bend) / 100, y + dy * i32::from(self.bend) / 100), size);
        [onto(one.at, size), bent(one.at, one.out), bent(two.at, two.into), onto(two.at, size)]
    }
    fn wide(&self, size: (i32, i32)) -> i64 {
        (i64::from(self.width) * i64::from(size.1) * 256 / 1000).max(512)
    }
    /// Alle Stücke hintereinander, noch nicht gleichmäßig verteilt
    fn rough(&self, size: (i32, i32)) -> Vec<(At, (usize, i64))> {
        let (count, mut all) = (self.pieces(), Vec::new());
        for at in 0..count {
            let q = self.piece(at, size);
            let long: i64 = q.windows(2).map(|two| length(less(two[1], two[0]))).sum();
            let steps = (long / (5 * 256)).clamp(2, 160);
            all.extend((0..steps).map(|step| (bezier(&q, step * 1024 / steps), (at, step * 1024 / steps))));
            if at + 1 == count {
                all.push((q[3], (at, 1024)));
            }
        }
        if self.is_closed() && !all.is_empty() {
            // Sie fängt mitten in einem Stück an, damit auch die Ecke am Anfang rund wird.
            all.pop();
            let middle = all.iter().position(|one| one.1.1 >= 512).unwrap_or(0);
            all.rotate_left(middle);
            all.push(all[0]);
        }
        all
    }
    /// Gleichmäßig verteilt, und jede Kurve so rund, dass die Streifen darin Platz haben
    pub fn nodes(&self, size: (i32, i32)) -> Vec<Node> {
        let rough = self.rough(size);
        if rough.len() < 2 {
            return Vec::new();
        }
        let mut sums = vec![0];
        for two in rough.windows(2) {
            sums.push(sums[sums.len() - 1] + length(less(two[1].0, two[0].0)));
        }
        let whole = sums[sums.len() - 1];
        let last = (whole / (6 * 256)).clamp(2, 500) as usize;
        let mut at = 0;
        let mut nodes: Vec<Node> = (0..=last).map(|step| {
            let goal = whole * step as i64 / last as i64;
            while at + 2 < rough.len() && sums[at + 1] < goal {
                at += 1;
            }
            let part = ((goal - sums[at]) * 1024 / (sums[at + 1] - sums[at]).max(1)).clamp(0, 1024);
            Node { at: between(rough[at].0, rough[at + 1].0, part), normal: (0, 0), along: 0, curve: 0, piece: rough[at].1 }
        }).collect();
        let room = self.wide(size) * 11 / 10;
        for _ in 0..160 {
            let tight: Vec<i64> = (0..=last).map(|i| if i > 1 && i + 1 < last { ((bow(&nodes, i, 2).abs().saturating_mul(room) >> 18) - 1024).clamp(0, 1024) } else { 0 }).collect();
            if tight.iter().all(|&tight| tight <= 51) {
                break;
            }
            let near = |i: usize| (0..13).filter_map(|j| Some(tight.get((i + j).checked_sub(6)?)? * (7 - (j as i64 - 6).abs()) / 7)).max().unwrap_or(0);
            let new: Vec<At> = (0..=last).map(|i| {
                let reach = 5.min(i).min(last - i);
                if reach == 0 { nodes[i].at } else { between(nodes[i].at, between(nodes[i - reach].at, nodes[i + reach].at, 512), near(i) / 2) }
            }).collect();
            nodes.iter_mut().zip(new).for_each(|(node, new)| node.at = new);
        }
        let mut along = 0;
        for i in 0..=last {
            let way = less(nodes[(i + 2).min(last)].at, nodes[i.saturating_sub(2)].at);
            let long = length(way).max(1);
            along += if i > 0 { length(less(nodes[i].at, nodes[i - 1].at)) } else { 0 };
            (nodes[i].normal, nodes[i].along) = ((-way.1 * 1024 / long, way.0 * 1024 / long), along);
        }
        let bows: Vec<i64> = (0..=last).map(|i| bow(&nodes, i, 3)).collect();
        for (i, node) in nodes.iter_mut().enumerate() {
            let near = (0..11).map(|j| (6 - (j - 5i64).abs(), bows.get((i as i64 + j - 5) as usize).copied().unwrap_or(0)));
            node.curve = near.map(|(by, bow)| by * bow).sum::<i64>() / 36;
        }
        nodes
    }
    /// Der nächste Punkt der Linie. Wie weit er weg ist, in Punkten, und wo er liegt
    pub fn nearest(&self, at: (i32, i32), size: (i32, i32)) -> Option<(i32, (usize, i64))> {
        let at = (i64::from(at.0) * 256, i64::from(at.1) * 256);
        self.rough(size).into_iter().map(|(point, piece)| (length(less(point, at)) as i32 / 256, piece)).min_by_key(|one| one.0)
    }
    /// Ein neuer Punkt auf der Linie, ohne dass sich ihre Form ändert. Liefert seine Nummer.
    pub fn split(&mut self, (at, part): (usize, i64)) -> Option<usize> {
        let (bend, part) = (i64::from(self.bend.max(5)), part.clamp(20, 1004));
        let Shape::Path { anchors, .. } = &mut self.shape else { return None };
        if at >= anchors.len() || anchors.len() >= MOST_ANCHORS {
            return None;
        }
        let next = (at + 1) % anchors.len();
        let (one, two) = (anchors[at], anchors[next]);
        // Feiner gerechnet, damit beim Teilen nichts verrutscht
        let wide = |(x, y): (i32, i32), (dx, dy): (i32, i32)| ((i64::from(x) * 100 + i64::from(dx) * bend) * 64, (i64::from(y) * 100 + i64::from(dy) * bend) * 64);
        let q = [wide(one.at, (0, 0)), wide(one.at, one.out), wide(two.at, two.into), wide(two.at, (0, 0))];
        let [a, b, c] = [0, 1, 2].map(|i| between(q[i], q[i + 1], part));
        let (d, e) = (between(a, b, part), between(b, c, part));
        let middle = between(d, e, part);
        let handle = |to: At, from: At| (((to.0 - from.0) / (64 * bend)) as i32, ((to.1 - from.1) / (64 * bend)) as i32);
        if one.out != (0, 0) {
            anchors[at].out = handle(a, q[0]);
        }
        if two.into != (0, 0) {
            anchors[next].into = handle(c, q[3]);
        }
        let straight = one.out == (0, 0) && two.into == (0, 0);
        let new = Anchor { at: ((middle.0 / 6400) as i32, (middle.1 / 6400) as i32), into: if straight { (0, 0) } else { handle(d, middle) }, out: if straight { (0, 0) } else { handle(e, middle) } };
        anchors.insert(at + 1, new);
        Some(at + 1)
    }
    /// Aus einer Ecke wird eine Kurve und umgekehrt.
    pub fn turn(&mut self, at: usize) {
        let Shape::Path { anchors, closed } = &mut self.shape else { return };
        let count = anchors.len();
        let Some(&one) = anchors.get(at) else { return };
        if one.into != (0, 0) || one.out != (0, 0) {
            (anchors[at].into, anchors[at].out) = ((0, 0), (0, 0));
            return;
        }
        let before = anchors[if at > 0 { at - 1 } else if *closed { count - 1 } else { 0 }].at;
        let after = anchors[if at + 1 < count { at + 1 } else if *closed { 0 } else { at }].at;
        let far = |one: (i32, i32), two: (i32, i32)| length((i64::from(one.0 - two.0), i64::from(one.1 - two.1)));
        let (way, long) = ((i64::from(after.0 - before.0), i64::from(after.1 - before.1)), far(after, before).max(1));
        let along = |by: i64| ((way.0 * by / long) as i32, (way.1 * by / long) as i32);
        (anchors[at].into, anchors[at].out) = (along(-far(one.at, before) / 3), along(far(after, one.at) / 3));
    }
}
/// Aus einer frei gemalten Spur werden wenige Punkte mit Griffen, danach lässt sie sich wie jede andere bearbeiten.
pub fn smoothed(points: &[(i32, i32)]) -> Vec<Anchor> {
    let step = points.len().div_ceil(MOST_ANCHORS - 1).max(1);
    let mut some: Vec<(i32, i32)> = points.iter().copied().step_by(step).collect();
    if let Some(&last) = points.last().filter(|&&last| some.last() != Some(&last)) {
        some.push(last);
    }
    (0..some.len()).map(|i| {
        let (before, after) = (some[i.saturating_sub(1)], some[(i + 1).min(some.len() - 1)]);
        let way = ((after.0 - before.0) / 6, (after.1 - before.1) / 6);
        Anchor { at: some[i], into: if i == 0 { (0, 0) } else { (-way.0, -way.1) }, out: if i + 1 == some.len() { (0, 0) } else { way } }
    }).collect()
}
/// Krümmung aus drei Stellen, siehe `Node::curve`
fn bow(nodes: &[Node], i: usize, reach: usize) -> i64 {
    let (a, b, c) = (nodes[i.saturating_sub(reach)].at, nodes[i].at, nodes[(i + reach).min(nodes.len() - 1)].at);
    let (one, two) = (less(b, a), less(c, b));
    let cross = one.0 * two.1 - one.1 * two.0;
    let around = i128::from(length(one)) * i128::from(length(two)) * i128::from(length(less(c, a)));
    (i128::from(cross) * (1 << 29) / around.max(1)).clamp(-(1 << 24), 1 << 24) as i64
}
impl Node {
    /// So weit zur Seite. Innen in der Kurve rücken die Streifen zusammen, statt sich zu falten.
    fn beside(&self, far: i64) -> At {
        let bent = far * self.curve >> 18;
        let far = if bent <= 358 { far } else {
            let x = ((bent - 358) * 1024 / 614).min(3 * 1024);
            let square = x * x >> 10;
            let tanh = x * (27 * 1024 + square) / (27 * 1024 + 9 * square);
            ((358 + 614 * tanh / 1024) << 18) / self.curve
        };
        (self.at.0 + self.normal.0 * far / 1024, self.at.1 + self.normal.1 * far / 1024)
    }
    fn direction(&self) -> At {
        (self.normal.1, -self.normal.0)
    }
    fn mirrored(&self, width: i32) -> Node {
        // Die andere Seite ist dann innen.
        Node { at: (i64::from(width) * 256 - self.at.0, self.at.1), normal: (self.normal.0, -self.normal.1), curve: -self.curve, ..*self }
    }
}
/// An den Enden wird es weich, `part` bis 1024.
fn soft_end(part: i64, first: i64, last: i64) -> i64 {
    let step = |part: i64| {
        let part = part.clamp(0, 1024);
        part * part * (3 * 1024 - 2 * part) >> 20
    };
    step(part * 1024 / first) * step((1024 - part) * 1024 / last) >> 10
}
fn sine(angle: i64) -> i64 {
    around(angle, 1024).0
}

// ---- Licht, das still auf dem Bild liegt ----------------------------------------------------------------------------------------------------

/// So viele Punkte des Bildschirms ist einer im Licht breit. Es hat keine Kanten, und so braucht es auch auf großen wenig Speicher.
fn coarse(size: (i32, i32)) -> i32 {
    (size.1.max(size.0 * 9 / 16) / 540 + 1).max(2)
}
/// Wird zum Bild dazugegeben, ohne es zu überstrahlen.
struct Glaze {
    area: Rect,
    size: (i32, i32),
    coarse: i32,
    pixels: Vec<Color>,
}
const RAINBOW: [Color; 9] = [0xff3d6e, 0xff7a42, 0xffbe3c, 0xffe864, 0x60de7a, 0x38c8d2, 0x38a0ff, 0x7864ff, 0x9650ff];
fn rainbow(part: i64) -> Color {
    let at = part.clamp(0, 1023) * 8;
    mix(RAINBOW[(at / 1024) as usize], RAINBOW[(at / 1024 + 1) as usize], (at % 1024 / 4) as u32)
}
fn channels(color: Color) -> [i32; 3] {
    [16, 8, 0].map(|shift| (color >> shift & 255) as i32)
}
type Light = [i32; 3];
/// Mittelt zweimal über `2 * reach + 1`, waagerecht und senkrecht.
fn blur(all: &mut [Light], (width, height): (i32, i32), reach: i32) {
    let (width, height) = (width as usize, height as usize);
    let mut line = vec![[0; 3]; width.max(height)];
    let mut run = |all: &mut [Light], first: usize, step: usize, count: usize| {
        let (reach, by) = (reach as usize, 2 * reach + 1);
        let mut sum = [0i32; 3];
        (0..count.min(reach)).for_each(|i| (0..3).for_each(|c| sum[c] += all[first + i * step][c]));
        for i in 0..count {
            (0..3).for_each(|c| {
                sum[c] += if i + reach < count { all[first + (i + reach) * step][c] } else { 0 };
                line[i][c] = sum[c] / by;
                sum[c] -= if i >= reach { all[first + (i - reach) * step][c] } else { 0 };
            });
        }
        (0..count).for_each(|i| all[first + i * step] = line[i]);
    };
    for _ in 0..2 {
        (0..height).for_each(|y| run(all, y * width, 1, width));
        (0..width).for_each(|x| run(all, x, width, height));
    }
}
fn over(one: i32, two: i32) -> i32 {
    let (one, two) = (one.clamp(0, 255), two.clamp(0, 255));
    one + two - one * two / 255
}
/// Licht quer zur Linie, `profile` sagt es für jeden Punkt ab `first`. An einem Ende ohne `fades` wird es rund.
struct Cross {
    first: i64,
    profile: Vec<Light>,
    fades: bool,
}
impl Glaze {
    fn new(area: Rect, size: (i32, i32)) -> Option<(Glaze, Vec<Light>)> {
        let (area, coarse) = (area.meet(&Rect::new(0, 0, size.0, size.1)), coarse(size));
        // Alle liegen im selben Netz, damit sie sich zusammenlegen lassen.
        let area = Rect { left: area.left / coarse * coarse, top: area.top / coarse * coarse, ..area };
        let size = ((area.width() + coarse - 1) / coarse, (area.height() + coarse - 1) / coarse);
        let (mut light, count) = (Vec::new(), (size.0.max(0) * size.1.max(0)) as usize);
        light.try_reserve_exact(count).ok()?;
        light.resize(count, [0; 3]);
        (count > 0).then_some((Glaze { area, size, coarse, pixels: Vec::new() }, light))
    }
    fn finish(mut self, light: &[Light], strength: i32) -> Option<Glaze> {
        self.pixels.try_reserve_exact(light.len()).ok()?;
        self.pixels.extend(light.iter().map(|light| light.iter().fold(0, |all, &part| all << 8 | (part * strength / 50).clamp(0, 255) as u32)));
        Some(self)
    }
    /// Beide übereinander sind wieder eins. Reicht der Speicher nicht, bleibt das erste.
    fn over(self, other: Glaze) -> Glaze {
        let coarse = self.coarse;
        let area = self.area.join(&other.area);
        let size = ((area.width() + coarse - 1) / coarse, (area.height() + coarse - 1) / coarse);
        let mut pixels = Vec::new();
        if pixels.try_reserve_exact((size.0 * size.1) as usize).is_err() {
            return self;
        }
        pixels.resize((size.0 * size.1) as usize, 0);
        for one in [&self, &other] {
            let (left, top) = ((one.area.left - area.left) / coarse, (one.area.top - area.top) / coarse);
            for (y, row) in one.pixels.chunks_exact(one.size.0 as usize).enumerate() {
                let to = &mut pixels[((top + y as i32) * size.0 + left) as usize..][..row.len()];
                to.iter_mut().zip(row).filter(|one| *one.1 != 0).for_each(|(pixel, &light)| *pixel = screened(*pixel, light, 255));
            }
        }
        Glaze { area, size, coarse, pixels }
    }
    fn along(ways: &[Vec<Node>], cross: &Cross, wide: i64, closed: bool, size: (i32, i32), pad: i32) -> Option<(Glaze, Vec<Light>)> {
        let far = (wide / 256) as i32 * 6 / 5 + pad;
        let whole = ways.iter().flatten().map(|node| Rect::sized((node.at.0 / 256) as i32, (node.at.1 / 256) as i32, 1, 1)).reduce(|one, two| one.join(&two))?;
        let (glaze, mut light) = Glaze::new(whole.grown(far), size)?;
        let mut count = vec![0; light.len()];
        let mut put = |(x, y): At, value: Light, by: i64| {
            let (x, y) = ((x.div_euclid(256) as i32 - glaze.area.left).div_euclid(glaze.coarse), (y.div_euclid(256) as i32 - glaze.area.top).div_euclid(glaze.coarse));
            if (0..glaze.size.0).contains(&x) && (0..glaze.size.1).contains(&y) {
                let at = (y * glaze.size.0 + x) as usize;
                (0..3).for_each(|c| light[at][c] += (i64::from(value[c]) * by / 64) as i32);
                count[at] += 16;
            }
        };
        for nodes in ways {
            let long = nodes.last()?.along.max(1);
            for two in nodes.windows(2) {
                let steps = ((two[1].along - two[0].along) / 256).max(1);
                for step in 0..steps {
                    let part = step * 1024 / steps;
                    let node = Node { at: between(two[0].at, two[1].at, part), normal: between(two[0].normal, two[1].normal, part), curve: two[0].curve + (two[1].curve - two[0].curve) * part / 1024, ..two[0] };
                    let by = if closed || !cross.fades { 1024 } else { soft_end((two[0].along + step * 256) * 1024 / long, 164, 307) };
                    for (i, &value) in cross.profile.iter().enumerate() {
                        put(node.beside(cross.first + i as i64 * 256), value, by);
                    }
                }
            }
            if !cross.fades && !closed {
                // Runde Enden, der Mittelpunkt des Profils liegt auf der Linie.
                let middle = cross.profile.len() / 2;
                for (node, side) in [(nodes[0], -1), (nodes[nodes.len() - 1], 1)] {
                    for radius in 1..(cross.profile.len() - middle) as i64 {
                        let steps = radius * 4;
                        for step in 1..steps {
                            let (x, y) = around(TURN / 2 * step / steps - TURN / 4, 1024);
                            let (normal, way) = (node.normal, node.direction());
                            let to = |normal: i64, way: i64| (normal * x - way * y * side) / 1024 * radius / 4;
                            put((node.at.0 + to(normal.0, way.0), node.at.1 + to(normal.1, way.1)), cross.profile[middle + radius as usize], 1024);
                        }
                    }
                }
            }
        }
        light.iter_mut().zip(count).filter(|one| one.1 > 0).for_each(|(light, count)| light.iter_mut().for_each(|part| *part /= count));
        Some((glaze, light))
    }
    /// Ein Feld aus der Maske eines Dings, 0 bis 255
    fn cover(mask: &[u8], (wide, high): (i32, i32)) -> Option<Vec<Light>> {
        let mut all = Vec::new();
        all.try_reserve_exact((wide * high) as usize).ok()?;
        for y in 0..high {
            all.extend((0..wide).map(|x| [covered(mask, (x, y), (wide, high)); 3]));
        }
        Some(all)
    }
    fn into_canvas(&self, canvas: &mut Canvas, strength: u32) {
        let scale = canvas.scale();
        canvas.real().rows(&scale.rect(&self.area), |y, first, row| self.onto_row(scale, y, first, row, strength));
    }
    /// Auf eine Zeile in echten Punkten, ab der Ecke des Bildschirms gezählt
    fn onto_row(&self, scale: Scale, y: i32, first: i32, row: &mut [Color], strength: u32) {
        let area = scale.rect(&self.area);
        let (from, to) = (area.left.max(first), area.right.min(first + row.len() as i32));
        if y < area.top || y >= area.bottom || from >= to {
            return;
        }
        let step = i64::from(scale.percent()) * i64::from(self.coarse);
        // Vom Bildschirm aus gerechnet, sonst rückte es mit seiner Ecke um einen Bruchteil
        let place = |at: i32, start: i32, most: i32| {
            let at = ((i64::from(at) * 2 + 1) * 12_800 / step - 128 - i64::from(start / self.coarse * 256)).max(0) as i32;
            ((at >> 8).min(most - 1), ((at >> 8) + 1).min(most - 1), at & 255)
        };
        let (top, low, down) = place(y, self.area.top, self.size.1);
        let line = |y: i32| &self.pixels[(y * self.size.0) as usize..][..self.size.0 as usize];
        let (top, low) = (line(top), line(low));
        for (x, pixel) in (from..).zip(&mut row[(from - first) as usize..(to - first) as usize]) {
            let (left, right, across) = place(x, self.area.left, self.size.0);
            let mixed = |line: &[Color]| if line[left as usize] == line[right as usize] { line[left as usize] } else { mix(line[left as usize], line[right as usize], across as u32) };
            let (one, two) = (mixed(top), mixed(low));
            let light = if one == two { one } else { mix(one, two, down as u32) };
            if light != 0 {
                *pixel = screened(*pixel, light, strength);
            }
        }
    }
}
/// Wie sehr eine Maske dieses Feld eines so großen Bilds deckt, bis 255
fn covered(mask: &[u8], (x, y): (i32, i32), (wide, high): (i32, i32)) -> i32 {
    let at = |x: i32, y: i32| i32::from(is_in(mask, x, y)) * 255;
    let (across, down) = ((2 * x + 1) * MASK_COLUMNS as i32 * 8 / wide, (2 * y + 1) * MASK_ROWS as i32 * 8 / high);
    // Das Netz ist grob. Über drei Felder verteilt wird aus Treppen eine Kurve (B-Spline), jede Gewichtung hat zusammen 512.
    let shares = |part: i32| [(16 - part) * (16 - part), 512 - (16 - part) * (16 - part) - part * part, part * part];
    let (columns, rows) = (shares(across.rem_euclid(16)), shares(down.rem_euclid(16)));
    let sum: i32 = (-1..).zip(rows).map(|(dy, low)| low * (-1..).zip(columns).map(|(dx, right)| right * at(across.div_euclid(16) + dx, down.div_euclid(16) + dy)).sum::<i32>()).sum();
    // Steiler sieht der Rand nicht unscharf aus.
    (((sum >> 18) - 128) * 2 + 128).clamp(0, 255)
}
/// Färbt, was die Maske auf einem so großen Bild deckt. `size` und alles andere zählt in echten Punkten.
pub fn wash(canvas: &mut Canvas, mask: &[u8], size: (i32, i32), color: Color, amount: i32) {
    canvas.real().rows(&Rect::new(0, 0, size.0, size.1), |y, first, row| {
        for (x, pixel) in (first..).zip(row) {
            let cover = covered(mask, (x, y), size);
            if cover > 0 {
                *pixel = mix(*pixel, color, (cover * amount / 255) as u32);
            }
        }
    });
}
/// Licht darüber. Es wird nie heller als Weiß.
fn screened(own: Color, light: Color, strength: u32) -> Color {
    [16, 8, 0].iter().fold(0, |all, &shift| {
        let (own, light) = (own >> shift & 255, (light >> shift & 255) * strength / 255);
        all | (own + light - own * light / 255) << shift
    })
}
fn copied(light: &[Light]) -> Option<Vec<Light>> {
    let mut new = Vec::new();
    new.try_reserve_exact(light.len()).ok()?;
    new.extend_from_slice(light);
    Some(new)
}
fn prism(piece: &Piece, mask: Option<&[u8]>, size: (i32, i32), strength: i32) -> Option<Glaze> {
    // Mitte, Breite und Helligkeit der Streifen
    let bands = |bands: [(i64, i64, i64); 4], at: i64| bands.iter().fold([0; 3], |sum: Light, &(middle, wide, bright)| {
        let part = (at - middle) * 1024 / wide + 512;
        if !(0..1024).contains(&part) {
            return sum;
        }
        let round = sine(part * TURN / 2048).max(0);
        // Zwischen Wurzel und gerade, so ist die Mitte breit und der Rand weich.
        let by = ((round + ((round * 1024) as u64).isqrt() as i64) / 2 * bright) >> 10;
        let color = channels(rainbow(part));
        core::array::from_fn(|c| over(sum[c], (i64::from(color[c]) * by >> 10) as i32))
    });
    let (glaze, mut light) = if let Some(mask) = mask {
        let (glaze, mut light) = Glaze::new(Rect::new(0, 0, size.0, size.1), size)?;
        let cover = Glaze::cover(mask, glaze.size)?;
        for (at, (light, cover)) in light.iter_mut().zip(cover).enumerate() {
            let (x, y) = (at as i32 % glaze.size.0 * 2 - glaze.size.0, at as i32 / glaze.size.0 * 2 - glaze.size.1);
            // Schräg darüber, in Tausendsteln der Höhe
            let across = i64::from(x * 408 + y * 913) / i64::from(glaze.size.1.max(1)) / 2 * 1024 / 1000;
            let own = bands([(-233, 102, 512), (62, 262, 820), (197, 52, 717), (364, 136, 460)], across);
            *light = core::array::from_fn(|c| own[c] * cover[c] / 255);
        }
        (glaze, light)
    } else {
        let wide = piece.wide;
        let first = -wide * 95 / 100;
        let profile = (0..(wide * 21 / 10 / 256)).map(|i| bands([(0, 1024, 973), (-799, 266, 819), (881, 430, 512), (758, 102, 973)], (first + i * 256) * 1024 / wide)).collect();
        Glaze::along(&piece.ways, &Cross { first, profile, fades: true }, wide, piece.closed, size, 24)?
    };
    blur(&mut light, glaze.size, 1);
    let mut wide = copied(&light)?;
    blur(&mut wide, glaze.size, (8 / glaze.coarse).max(1));
    light.iter_mut().zip(wide).for_each(|(light, wide)| *light = core::array::from_fn(|c| over(light[c] * 9 / 10, wide[c] * 6 / 10)));
    glaze.finish(&light, strength)
}
fn glow(piece: &Piece, mask: Option<&[u8]>, size: (i32, i32), strength: i32) -> Option<Glaze> {
    const LAYERS: [Color; 3] = [0x7d9bff, 0xa9bcff, 0xffffff];
    if let Some(mask) = mask {
        let (glaze, mut light) = Glaze::new(Rect::new(0, 0, size.0, size.1), size)?;
        let cover = Glaze::cover(mask, glaze.size)?;
        for ((color, share), bright) in LAYERS.iter().zip([13, 26, 75]).zip([15, 11, 8]) {
            let mut soft = copied(&cover)?;
            blur(&mut soft, glaze.size, (glaze.size.1 / share).max(1));
            let color = channels(*color);
            light.iter_mut().zip(soft).for_each(|(light, soft)| *light = core::array::from_fn(|c| over(light[c], color[c] * soft[c] / 255 * bright / 10)));
        }
        // Er leuchtet dahinter, das Ding selbst bleibt, wie es ist.
        light.iter_mut().zip(cover).for_each(|(light, cover)| (0..3).for_each(|c| light[c] = light[c] * (255 - cover[c]) / 255));
        return glaze.finish(&light, strength);
    }
    let half = (piece.wide / 256 * 6 / 10).max(3);
    let profile = (-half..=half).map(|at| {
        let far = at.abs() * 1024 / half;
        let falls = |to: i64, power: u32| (1024 - (far * 1024 / to).min(1024)).pow(power) >> (10 * (power - 1));
        LAYERS.iter().zip([falls(1024, 2) * 7 / 10, falls(480, 2), falls(150, 1)]).fold([0; 3], |sum: Light, (color, by)| {
            let color = channels(*color);
            core::array::from_fn(|c| over(sum[c], (i64::from(color[c]) * by >> 10) as i32))
        })
    }).collect();
    let (glaze, mut light) = Glaze::along(&piece.ways, &Cross { first: -half * 256, profile, fades: false }, piece.wide, piece.closed, size, 8)?;
    blur(&mut light, glaze.size, 1);
    glaze.finish(&light, strength)
}

// ---- Wellen und Wind --------------------------------------------------------------------------------------------------------------------------

/// Alle so viele Punkte wird gerechnet, dazwischen gemittelt.
const NET: i32 = 8;
/// Weiter bewegt sich nichts, in Punkten. So viel vom Bild rundherum braucht `Drift::draw`.
const REACH: i32 = 14;
struct Field {
    columns: i32,
    rows: i32,
    area: Rect,
    /// Stärke von Wellen und Wind bis 1024, Richtung, und wie nah es ist
    cells: Vec<([i16; 2], [i16; 2], i16)>,
}
/// Wie weit sich das Bild in einem Augenblick verschiebt
pub struct Drift {
    pub area: Rect,
    columns: i32,
    /// Waagerecht und senkrecht in 1/256 Punkt, dazu um wie viel heller, in 1/1024
    moves: Vec<[i32; 3]>,
}
impl Field {
    fn new(trails: &[&Trail], pieces: &[Piece], size: (i32, i32)) -> Option<Field> {
        let (columns, rows) = (size.0 / NET + 2, size.1 / NET + 2);
        let mut cells = Vec::new();
        for (trail, piece) in trails.iter().zip(pieces).filter(|one| matches!(one.0.kind, WAVES | WIND)) {
            if cells.is_empty() {
                cells.try_reserve_exact((columns * rows) as usize).ok()?;
                cells.resize((columns * rows) as usize, ([0; 2], [1024, 0], 614));
            }
            let (which, strong) = (usize::from(trail.kind == WIND), i64::from(trail.strength) * 1024 / 100);
            let mut set = |x: i64, y: i64, by: i64, way: Option<At>, near: i64| if (0..i64::from(columns)).contains(&x) && (0..i64::from(rows)).contains(&y) {
                let cell = &mut cells[(y * i64::from(columns) + x) as usize];
                let new = (strong * by.clamp(0, 1024) / 1024) as i16;
                if new > cell.0[which] {
                    cell.0[which] = new;
                    (cell.1, cell.2) = (way.map_or(cell.1, |way| [way.0 as i16, way.1 as i16]), near as i16);
                }
            };
            if let Shape::Mask(mask) = &trail.shape {
                let filled: Vec<i32> = (0..MASK_ROWS as i32).map(|row| (0..MASK_COLUMNS as i32).filter(|&column| is_in(mask, column, row)).count() as i32).collect();
                let (Some(top), Some(low)) = (filled.iter().position(|&count| count > 0), filled.iter().rposition(|&count| count > 0)) else { continue };
                let (top, low) = (top as i64, low as i64 + 1);
                // Ein Himmel geht oben über das ganze Bild, dort weht es überall. Sonst steht das Ding unten fest.
                let hangs = filled[0] > MASK_COLUMNS as i32 * 6 / 10;
                for y in 0..i64::from(rows) {
                    for x in 0..i64::from(columns) {
                        let (column, row) = ((x * i64::from(NET) * MASK_COLUMNS as i64 / i64::from(size.0)) as i32, (y * i64::from(NET) * MASK_ROWS as i64 / i64::from(size.1)) as i32);
                        // Am Rand steht es still, sonst zöge es das Ding davor mit.
                        let edge = if which == 0 { 2 } else { 1 };
                        let inside = (-edge..=edge).flat_map(|dy| (-edge..=edge).map(move |dx| (dx, dy))).filter(|&(dx, dy)| is_in(mask, column + dx, row + dy)).count() as i64;
                        let all = i64::from((2 * edge + 1).pow(2));
                        let down = ((i64::from(row) - top) * 1024 / (low - top)).clamp(0, 1024);
                        let by = if which == 0 { (inside * 1024 / all - 512).max(0) * 2 } else if hangs { inside * 1024 / all } else { inside * (1024 - down) / all };
                        set(x, y, by, None, down.max(300));
                    }
                }
                continue;
            }
            for nodes in &piece.ways {
                for node in nodes.iter().step_by(2) {
                    let half = piece.wide * 62 / 100;
                    let steps = (2 * half / (256 * i64::from(NET) / 2)).max(2);
                    for step in 0..=steps {
                        let far = -half + 2 * half * step / steps;
                        let (x, y) = node.beside(far);
                        let part = (half - far.abs()) * 1024 / (half * 2 / 3);
                        let near = (piece.wide * 1024 / (i64::from(size.1) * 256 / 5)).clamp(300, 1024);
                        set((x / 256 + i64::from(NET) / 2) / i64::from(NET), (y / 256 + i64::from(NET) / 2) / i64::from(NET), soft_end(part.min(1024) / 2, 512, 1), Some(node.direction()), near);
                    }
                }
            }
        }
        let used = cells.iter().enumerate().filter(|(_, cell)| cell.0 != [0; 2]).map(|(at, _)| Rect::sized((at as i32 % columns - 1) * NET, (at as i32 / columns - 1) * NET, 2 * NET, 2 * NET)).reduce(|one, two| one.join(&two))?;
        Some(Field { columns, rows, area: used.meet(&Rect::new(0, 0, size.0, size.1)), cells })
    }
    fn at(&self, time: u64, size: (i32, i32), strength: i32) -> Option<Drift> {
        let mut moves = Vec::new();
        moves.try_reserve_exact(self.cells.len()).ok()?;
        // Alles gilt für ein Bild von 900 Punkten Höhe. Winkel zählen in 1/1024.
        let (time, high) = ((time % (1 << 40)) as i64 * 1024 / 1000, i64::from(size.1.max(1)));
        let sin = |angle: i64| sine(angle * 10_430 / 1024);
        for (at, &([waves, wind], [dx, dy], near)) in self.cells.iter().enumerate() {
            if waves == 0 && wind == 0 {
                moves.push([0; 3]);
                continue;
            }
            let [waves, wind, dx, dy, near] = [waves, wind, dx, dy, near].map(i64::from);
            let (x, y) = (i64::from(at as i32 % self.columns * NET) * 900 / high, i64::from(at as i32 / self.columns * NET) * 900 / high);
            // Längs und quer
            let (along, across) = (x * dx + y * dy, y * dx - x * dy);
            let (mut to_along, mut to_across, mut light) = (0, 0, 0);
            if waves > 0 {
                let by = |value: i64, long: i64| value * 1024 / (long * near).max(1);
                let a = sin(by(across, 26) + time * 115 / 100 + sin(along * 1024 / (170 * near + 30 * 1024) + time * 31 / 100) * 16 / 10);
                let b = sin(by(across, 11) - time * 17 / 10 + by(along, 120) + sin(along / 61) * 12 / 10);
                let c = sin(by(along, 90) + by(across, 34) - time * 9 / 10);
                let strong = near * waves / 1024;
                to_along += (a * 52 + b * 22) / 10 * strong / 1024;
                to_across += (c * 20 + b * 9) / 10 * strong / 1024;
                let shine = (512 + a / 2) * (512 + b / 2) >> 10;
                light = ((shine * shine >> 10) * shine >> 10) * 38 / 100 - (512 - c / 2) * 7 / 100;
                light = light * waves / 1024;
            }
            if wind > 0 {
                let gust = 563 + (461 * sin(time * 43 / 100 + x * 1024 / 520) >> 10) * sin(time * 19 / 100 + 1024) / 1024;
                let sway = sin(time * 125 / 100 - along / 210 + across / 160) * 7 + (sin(time * 27 / 10 - along / 64 + across / 47) * 26 / 10 + 3584) * gust / 1024;
                to_along += sway * wind / 1024;
                to_across += sin(time * 19 / 10 - along / 90) * 22 / 10 * wind / 1024;
            }
            // Von 1/1024 auf 1/256, und auf die Höhe dieses Bildschirms
            let turned = |one: i64, two: i64| ((one * to_along + two * to_across) / 4096 * high / 900).clamp(-i64::from(REACH - 2) * 256, i64::from(REACH - 2) * 256) as i32;
            moves.push([turned(dx, -dy), turned(dy, dx), light as i32].map(|part| part * strength / 255));
        }
        debug_assert_eq!(moves.len(), (self.columns * self.rows) as usize);
        Some(Drift { area: self.area, columns: self.columns, moves })
    }
}
impl Drift {
    /// Zeichnet das Bild darunter verschoben neu. `row` liefert eine Zeile davon in echten Punkten, dieselben wie `Canvas::rows` am echten `canvas`.
    pub fn draw(&self, canvas: &mut Canvas, row: &dyn Fn(i32, i32, &mut [Color])) {
        let scale = canvas.scale();
        let whole = scale.rect(&self.area);
        let part = whole.meet(&canvas.real().visible());
        if part.is_empty() {
            return;
        }
        let reach = scale.size(REACH) + 2;
        let from = part.grown(reach).meet(&whole);
        let (wide, mut kept) = (from.width() as usize, Vec::new());
        if kept.try_reserve_exact(wide * from.height() as usize).is_err() {
            return;
        }
        kept.resize(wide * from.height() as usize, 0);
        kept.chunks_exact_mut(wide).zip(from.top..).for_each(|(line, y)| row(y, from.left, line));
        let percent = scale.percent();
        // Von echten Punkten ins Netz, in 1/256
        let net = |at: i32| (at * 25_600 + 12_800) / (percent * NET);
        let moves = |column: i32, row: i32| self.moves.get((row * self.columns + column) as usize).copied().unwrap_or_default();
        canvas.real().rows(&part, |y, first, out| {
            let (row, down) = (net(y) >> 8, net(y) & 255);
            let side = |column: i32| {
                let (one, two) = (moves(column, row), moves(column, row + 1));
                core::array::from_fn::<i32, 3, _>(|i| one[i] * (256 - down) + two[i] * down >> 8)
            };
            let (mut column, mut left, mut right) = (-1, [0; 3], [0; 3]);
            for (x, pixel) in (first..).zip(out) {
                let place = net(x);
                if place >> 8 != column {
                    column = place >> 8;
                    (left, right) = (side(column), side(column + 1));
                }
                if left == [0; 3] && right == [0; 3] {
                    continue;
                }
                let part = place & 255;
                let [dx, dy, light] = core::array::from_fn(|i| left[i] * (256 - part) + right[i] * part >> 8);
                let at_x = ((x - from.left) * 256 - dx * percent / 100).clamp(0, (from.width() - 1) * 256);
                let at_y = ((y - from.top) * 256 - dy * percent / 100).clamp(0, (from.height() - 1) * 256);
                let (column, line) = ((at_x >> 8) as usize, (at_y >> 8) as usize * wide);
                let (next, below) = (usize::from(column + 1 < wide), if line + wide < kept.len() { wide } else { 0 });
                let (part_x, part_y) = ((at_x & 255) as u32, (at_y & 255) as u32);
                let blend = |one: Color, two: Color, part: u32| {
                    let (red, green) = ((one & 0xff_00ff) * (256 - part) + (two & 0xff_00ff) * part, (one & 0xff00) * (256 - part) + (two & 0xff00) * part);
                    red >> 8 & 0xff_00ff | green >> 8 & 0xff00
                };
                let at = line + column;
                let color = blend(blend(kept[at], kept[at + next], part_x), blend(kept[at + below], kept[at + below + next], part_x), part_y);
                *pixel = if light == 0 { color } else { [16, 8, 0].iter().fold(0, |all, &shift| all | (((color >> shift & 255) as i32 * (1024 + light) / 1024).clamp(0, 255) as u32) << shift) };
            }
        });
    }
}

// ---- Alles zusammen -----------------------------------------------------------------------------------------------------------------------------

struct Piece {
    kind: u8,
    number: u16,
    strength: i32,
    closed: bool,
    wide: i64,
    /// Die Linie, und wenn sie gespiegelt ist, noch einmal
    ways: Vec<Vec<Node>>,
    /// Felder eines Dings
    spots: Vec<(u8, u8)>,
}
/// Was auf einem Bildschirm dieser Größe zu zeichnen ist
pub struct Scenery {
    size: (i32, i32),
    pieces: Vec<Piece>,
    /// Alles, was still leuchtet, in einem
    light: Option<Glaze>,
    field: Option<Field>,
}
impl Scenery {
    pub fn new(all: &[Trail], on: usize, size: (i32, i32)) -> Scenery {
        let trails: Vec<&Trail> = all.iter().filter(|one| usize::from(one.on) == on && size.0 >= 16 && size.1 >= 16).collect();
        let mut light: Option<Glaze> = None;
        let pieces: Vec<Piece> = trails.iter().map(|trail| {
            let nodes = trail.nodes(size);
            let mirrored = trail.mirrored.then(|| nodes.iter().map(|node| node.mirrored(size.0)).collect());
            let ways = Some(nodes).into_iter().chain(mirrored).filter(|way: &Vec<Node>| way.len() > 1).collect();
            let mask = if let Shape::Mask(mask) = &trail.shape { Some(&mask[..]) } else { None };
            let spots = mask.map_or(Vec::new(), |mask| (0..MASK_ROWS as i32).flat_map(|row| (0..MASK_COLUMNS as i32).map(move |column| (column, row))).filter(|&(column, row)| is_in(mask, column, row)).map(|(column, row)| (column as u8, row as u8)).collect());
            let piece = Piece { kind: trail.kind, number: trail.number, strength: trail.strength.into(), closed: trail.is_closed(), wide: trail.wide(size), ways, spots };
            let new = match trail.kind {
                PRISM => prism(&piece, mask, size, piece.strength),
                GLOW => glow(&piece, mask, size, piece.strength),
                _ => None,
            };
            light = match (light.take(), new) {
                (Some(old), Some(new)) => Some(old.over(new)),
                (old, new) => old.or(new),
            };
            piece
        }).collect();
        let field = Field::new(&trails, &pieces, size);
        Scenery { size, pieces, light, field }
    }
    pub fn is_for(&self, size: (i32, i32)) -> bool {
        self.size == size
    }
    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
    /// Wann das nächste Bild fällig ist, in Millisekunden. `None`: Es bewegt sich nichts.
    pub fn pause(&self) -> Option<u64> {
        let flies = self.pieces.iter().any(|piece| (STARS..=SNOW).contains(&piece.kind)).then_some(33);
        flies.or(self.field.as_ref().map(|_| 50))
    }
    /// `strength` bis 255
    pub fn drift(&self, time: u64, strength: u32) -> Option<Drift> {
        self.field.as_ref()?.at(time, self.size, strength.min(255) as i32)
    }
    /// Die Fläche, auf der Licht liegt
    pub fn light(&self) -> Option<Rect> {
        self.light.as_ref().map(|light| light.area)
    }
    /// Auf eine Zeile des Hintergrunds, in echten Punkten ab der Ecke des Bildschirms
    pub fn light_row(&self, scale: Scale, y: i32, first: i32, row: &mut [Color]) {
        self.light.iter().for_each(|light| light.onto_row(scale, y, first, row, 255));
    }
    /// `strength` bis 255
    pub fn light_into(&self, canvas: &mut Canvas, strength: u32) {
        self.light.iter().filter(|_| strength > 0).for_each(|light| light.into_canvas(canvas, strength));
    }
    /// Legt alle Teilchen zu dieser Zeit in `out`, höchstens `most`.
    pub fn flakes(&self, time: u64, strength: u32, most: usize, out: &mut Vec<Flake>) {
        let last = out.len() + most;
        for piece in &self.pieces {
            piece.flakes(time, self.size, &mut |flake| {
                let amount = (u32::from(flake.amount) * strength.min(255) / 255) as u8;
                if amount > 0 && out.len() < last && out.try_reserve(1).is_ok() {
                    out.push(Flake { amount, ..flake });
                }
            });
        }
    }
}
const LEAF: [Color; 4] = [0xffb37a, 0xffd08a, 0xe8875a, 0xd96f4e];
impl Piece {
    fn flakes(&self, time: u64, size: (i32, i32), out: &mut dyn FnMut(Flake)) {
        let long: i64 = self.ways.first().and_then(|way| way.last()).map_or(0, |node| node.along);
        let dense = |count: i64, most: i64| (count * i64::from(10 + self.strength) / 60).clamp(2, most) as u32;
        let spots = self.spots.len() as i64;
        let count = match self.kind {
            STARS => if long > 0 { dense(long / (5 * 256), 260) } else { dense(spots / 60 + 12, 240) },
            LEAVES => if long > 0 { dense(long / (22 * 256), 60) } else { dense(spots / 400 + 6, 40) },
            SPARKS | SNOW => if long > 0 { dense(long / (5 * 256), 220) } else { dense(spots / 60 + 12, 220) },
            _ => return,
        };
        if long == 0 && spots == 0 {
            return;
        }
        // Eine Stelle auf der Linie, und so weit daneben, wie sie breit ist
        let on_way = |way: &[Node], along: i64, far: i64| {
            let at = way.partition_point(|node| node.along < along).min(way.len() - 1);
            let (x, y) = way[at].beside(far);
            ((x as i32, y as i32), way[at])
        };
        let ways = self.ways.len().max(1);
        for (at, which) in (0..count).flat_map(|at| (0..ways).map(move |which| (at, which))) {
            let mut dice = Dice::new(at, 7000 + u32::from(self.number) * 16 + u32::from(self.kind));
            let way = self.ways.get(which);
            let side = if which == 1 { -1 } else { 1 };
            let pick = |dice: &mut Dice| match way {
                Some(way) => {
                    let along = i64::from(dice.below(1 << 16)) * long >> 16;
                    let far = i64::from(dice.below(1024) + dice.below(1024) - 1024) * self.wide * 8 / 10 / 1024;
                    on_way(way, along, far * side).0
                }
                None => {
                    let (column, row) = self.spots[dice.below(self.spots.len() as i32) as usize];
                    let to = |cell: u8, whole: i32, of: usize, within: i32| ((i64::from(cell) * 256 + i64::from(within)) * i64::from(whole) / of as i64) as i32;
                    (to(column, size.0, MASK_COLUMNS, dice.below(256)), to(row, size.1, MASK_ROWS, dice.below(256)))
                }
            };
            match self.kind {
                STARS => {
                    let (place, large) = (pick(&mut dice), dice.below(1024));
                    let bright = 512 + wave(time, dice.between(1900, 4200), dice.below(TURN as i32)) / 2;
                    let radius = 330 + (large * large >> 10) * 2100 / 1024;
                    let shape = if radius > 700 { Form::Star(radius * (820 + bright / 5) / 1024) } else { Form::Dot(radius / 2 + 60) };
                    out(Flake { at: place, shape, color: if large > 614 { 0xffecbe } else { 0xebf2ff }, amount: (90 + bright * 165 / 1024).clamp(0, 255) as u8 });
                }
                LEAVES => {
                    let length = dice.between(9, 17) * 256;
                    let turned = i64::from(dice.below(TURN as i32)) + i64::from(wave(time, dice.between(2600, 5200), dice.below(TURN as i32))) * TURN / 5000;
                    let color = LEAF[dice.below(4) as usize];
                    let (start, speed) = (i64::from(dice.below(1024)), i64::from(dice.between(24, 70)));
                    if let Some(way) = way {
                        // Sie treiben an der Linie entlang.
                        let along = (start * long / 1024 + (time % (1 << 36)) as i64 * speed * 256 / 1000) % long.max(1);
                        let far = i64::from(dice.between(-660, 660)) * self.wide / 1024 + i64::from(wave(time, 4700, dice.below(TURN as i32))) * 5 / 2;
                        let seen = if self.closed { 1024 } else { soft_end(along * 1024 / long.max(1), 100, 100) };
                        out(Flake { at: on_way(way, along, far * side).0, shape: Form::Leaf(length, turned), color, amount: (seen * 240 / 1024) as u8 });
                    } else {
                        let (round, part) = turns(time, 9000, dice.below(9000));
                        let mut dice = Dice::new(at, round ^ 0x4e1);
                        let (x, y) = pick(&mut dice);
                        let sway = wave(time, 6000, dice.below(TURN as i32)) * 5;
                        out(Flake { at: (x + sway, y + (part - 512) * 28), shape: Form::Leaf(length, turned), color, amount: (wave_in(part) * 240 / 1024) as u8 });
                    }
                }
                SNOW => {
                    let (round, part) = turns(time, dice.between(5200, 8600), dice.below(8600));
                    let mut dice = Dice::new(at, round ^ 0x6d3);
                    let (x, y) = pick(&mut dice);
                    let sway = wave(time, dice.between(4000, 7000), dice.below(TURN as i32)) * 9 / 4;
                    out(Flake { at: (x + sway, y + (part - 512) * 18), shape: Form::Dot(dice.between(256, 1024)), color: 0xffffff, amount: (wave_in(part) * 230 / 1024) as u8 });
                }
                _ => {
                    let (round, part) = turns(time, dice.between(1400, 3300), dice.below(3300));
                    let mut dice = Dice::new(at, round ^ 0x3c5);
                    let (x, y) = pick(&mut dice);
                    let (dx, dy) = (dice.between(-35, 35), dice.between(-35, 20) - 26);
                    ember(&mut dice, (x + dx * part / 4, y + dy * part / 4), part, 330, 255, out);
                }
            }
        }
    }
}
/// Die wievielte Runde, und wie weit darin, bis 1024
fn turns(time: u64, long: i32, start: i32) -> (u32, i32) {
    let (long, time) = (long.max(1) as u64, time + start.max(0) as u64);
    ((time / long) as u32, (time % long * 1024 / long) as i32)
}
/// Weich herein und wieder weg
fn wave_in(part: i32) -> i32 {
    sine(i64::from(part) * TURN / 2048).max(0) as i32
}
const _: () = assert!(SHOW_SNOW == 1 && SHOW_SPARKS == 8 && 2 * MOST_TRAIL_BYTES > MOST * MASK_BYTES);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pixels, Surface};

    fn path(kind: u8, anchors: &[((i32, i32), (i32, i32), (i32, i32))], closed: bool) -> Trail {
        let anchors = anchors.iter().map(|&(at, into, out)| Anchor { at, into, out }).collect();
        Trail { on: 1, kind, mirrored: false, strength: 50, bend: 100, width: 100, number: 5, shape: Shape::Path { anchors, closed } }
    }
    const S: [((i32, i32), (i32, i32), (i32, i32)); 3] = [((-6000, 3000), (0, 0), (2000, -2500)), ((0, 5000), (-2000, -1500), (2000, 1500)), ((6000, 6500), (-1800, 1600), (0, 0))];
    fn blob() -> Trail {
        let mut mask = vec![0; MASK_BYTES];
        for (row, column) in (30..100).flat_map(|row| (60..150).map(move |column| (row, column))) {
            mask[(row * MASK_COLUMNS + column) / 8] |= 1 << (column % 8);
        }
        Trail { shape: Shape::Mask(mask), ..path(WAVES, &S, false) }
    }
    #[test]
    fn keeps_what_it_packs() {
        let all = vec![path(PRISM, &S, false), Trail { mirrored: true, on: 0, ..path(LEAVES, &S, true) }, blob()];
        let bytes = pack(&all);
        assert_eq!(unpack(&bytes).unwrap(), all);
        assert_eq!(unpack(&[]), Some(Vec::new()));
        // Abgeschnitten oder verändert gibt es nichts oder etwas Erlaubtes, aber nie einen Absturz.
        for cut in 1..bytes.len().min(400) {
            let _ = unpack(&bytes[..cut]);
        }
        let mut dice = Dice::new(3, 4);
        for _ in 0..3000 {
            let mut other = bytes[..100].to_vec();
            (0..3).for_each(|_| { let at = dice.below(100) as usize; other[at] = dice.below(256) as u8; });
            if let Some(found) = unpack(&other) {
                Scenery::new(&found, 1, (320, 200));
            }
        }
    }
    /// Eine viel zu enge Kurve wird so rund, dass die Streifen darin Platz haben.
    #[test]
    fn tight_turns_become_round() {
        let tight = Trail { width: 200, ..path(PRISM, &[((-3000, 3000), (0, 0), (0, 0)), ((3000, 3200), (0, 0), (0, 0)), ((-3000, 3400), (0, 0), (0, 0))], false) };
        let nodes = tight.nodes((1600, 900));
        assert!(nodes.len() > 20);
        for two in nodes.windows(2) {
            // Kein Streifen läuft rückwärts.
            for far in [-90, -40, 0, 40, 90] {
                let (one, other) = (two[0].beside(far * 256), two[1].beside(far * 256));
                let (way, moved) = (two[0].direction(), less(other, one));
                assert!(way.0 * moved.0 + way.1 * moved.1 > -200 * 1024, "{far} {two:?}");
            }
        }
    }
    #[test]
    fn splits_without_changing() {
        let (old, size) = (path(STARS, &S, false), (1600, 900));
        let mut new = old.clone();
        assert_eq!(new.split((0, 400)), Some(1));
        assert_eq!(new.anchors().len(), 4);
        for node in new.nodes(size).iter().step_by(7) {
            let far = old.nearest(((node.at.0 / 256) as i32, (node.at.1 / 256) as i32), size).unwrap().0;
            assert!(far <= 4, "{far}");
        }
        new.turn(1);
        assert_eq!(new.anchors()[1].into, (0, 0));
        new.turn(1);
        assert_ne!(new.anchors()[1].out, (0, 0));
    }
    /// Ein fertiges Bild, dazu jede Fläche, die sich dabei ändern darf
    fn drawn(trail: &Trail, percent: i32, parts: &[Rect], time: u64) -> Vec<Color> {
        let (size, scale) = ((640, 360), Scale::small(percent));
        let scenery = Scenery::new(core::slice::from_ref(trail), 1, size);
        let ground = |y: i32, first: i32, row: &mut [Color]| row.iter_mut().zip(first..).for_each(|(pixel, x)| *pixel = (x * 2 & 255 | (y * 3 & 255) << 8 | 0x40_0000) as u32);
        let mut image = Surface::scaled(size.0, size.1, scale, 0).unwrap();
        let bounds = image.bounds();
        (0..bounds.bottom).for_each(|y| ground(y, 0, image.row(y)));
        let mut flakes = Vec::new();
        scenery.flakes(time, 255, 900, &mut flakes);
        let drift = scenery.drift(time, 255);
        for part in parts {
            let canvas = &mut Canvas::new(&mut image);
            let canvas = &mut canvas.clipped(part);
            drift.iter().for_each(|drift| drift.draw(canvas, &ground));
            scenery.light_into(canvas, 255);
            flakes.iter().for_each(|flake| flake.draw(canvas));
        }
        (0..bounds.bottom).flat_map(|y| image.read(y)[..bounds.right as usize].to_vec()).collect()
    }
    /// In Teilen gezeichnet ist es dasselbe Bild, sonst blieben auf dem Schreibtisch Kanten stehen.
    #[test]
    fn parts_make_the_whole() {
        let whole = [Rect::new(0, 0, 640, 360)];
        let parts = [Rect::new(0, 0, 333, 360), Rect::new(333, 0, 640, 171), Rect::new(333, 171, 640, 360)];
        for kind in PRISM..=GLOW {
            for trail in [path(kind, &S, false), Trail { kind, ..blob() }, Trail { mirrored: true, ..path(kind, &S, true) }] {
                for percent in [55, 100, 150] {
                    let all = drawn(&trail, percent, &whole, 5000);
                    assert!(all == drawn(&trail, percent, &parts, 5000), "{kind} {percent}");
                    let empty = drawn(&Trail { on: 2, ..trail.clone() }, percent, &whole, 5000);
                    assert!(all.iter().zip(&empty).filter(|one| one.0 != one.1).count() > 100, "{kind} {percent}: nichts zu sehen");
                }
            }
        }
    }
    /// Das Licht liegt auf dem Hintergrund genauso wie einzeln gezeichnet, und zwei übereinander sind dasselbe wie nacheinander.
    #[test]
    fn light_is_the_same_by_row() {
        let two = [path(PRISM, &S, false), Trail { kind: GLOW, ..blob() }];
        for scale in [55, 100, 175].map(Scale::small) {
            let draw = |trails: &[&[Trail]], by_row: bool| {
                let mut image = Surface::scaled(640, 360, scale, 0x304050).unwrap();
                let bounds = image.bounds();
                for scenery in trails.iter().map(|trails| Scenery::new(trails, 1, (640, 360))) {
                    if by_row {
                        (0..bounds.bottom).for_each(|y| scenery.light_row(scale, y, 7, &mut image.row(y)[7..bounds.right as usize]));
                    } else {
                        scenery.light_into(&mut Canvas::new(&mut image), 255);
                    }
                }
                (0..bounds.bottom).flat_map(|y| image.read(y)[8..bounds.right as usize].to_vec()).collect::<Vec<Color>>()
            };
            assert!(draw(&[&two], false) == draw(&[&two], true));
            let far = draw(&[&two], false).iter().zip(draw(&[&two[..1], &two[1..]], false)).map(|(&one, other)| [16, 8, 0].map(|shift| (one >> shift & 255).abs_diff(other >> shift & 255)).into_iter().max().unwrap()).collect::<Vec<u32>>();
            // An harten Kanten ist erst Mischen und dann Vergrößern etwas anderes als umgekehrt, aber nur dort und nur wenig.
            let rough = far.iter().filter(|&&far| far > 4).count();
            assert!(rough * 200 < far.len() && far.iter().all(|&far| far <= 24), "{rough} von {}", far.len());
        }
    }
    #[test]
    fn only_moving_ones_need_time() {
        let pause = |kind| Scenery::new(&[path(kind, &S, false)], 1, (640, 360)).pause();
        assert_eq!([PRISM, GLOW, WAVES, SNOW].map(pause), [None, None, Some(50), Some(33)]);
        // Auf einem anderen Bildschirm ist nichts davon.
        assert!(Scenery::new(&[path(SNOW, &S, false)], 0, (640, 360)).is_empty());
    }
    /// Riesige und winzige Bildschirme, späte Zeiten: Nichts läuft über.
    #[test]
    fn never_overflows() {
        let far = path(PRISM, &[((-30_000, -30_000), (30_000, 0), (-30_000, 30_000)), ((30_000, 30_000), (-30_000, 30_000), (30_000, 30_000)), ((0, 0), (0, 0), (0, 0))], true);
        for size in [(0, 0), (1, 1), (16, 16), (320, 200), (7680, 4320)] {
            for kind in PRISM..=GLOW {
                let scenery = Scenery::new(&[Trail { kind, width: 500, strength: 100, bend: 150, mirrored: true, ..far.clone() }, Trail { kind, strength: 100, ..blob() }], 1, size);
                let mut flakes = Vec::new();
                for time in [0, 86_400_000 * 365, u64::MAX / 100_000] {
                    scenery.flakes(time, 255, 900, &mut flakes);
                    scenery.drift(time, 255);
                }
            }
        }
    }
    /// Zum Ansehen: `cargo test -- --ignored picture_of_trails`, danach liegt `trail-*.ppm` in `target`.
    #[test]
    #[ignore]
    fn picture_of_trails() {
        extern crate std;
        for kind in PRISM..=GLOW {
            for (name, trail) in [("linie", path(kind, &S, false)), ("ding", Trail { kind, ..blob() })] {
                let mut bytes = std::format!("P6 640 360 255\n").into_bytes();
                bytes.extend(drawn(&trail, 100, &[Rect::new(0, 0, 640, 360)], 5000).iter().flat_map(|pixel| [(pixel >> 16) as u8, (pixel >> 8) as u8, *pixel as u8]));
                std::fs::write(std::format!("../target/trail-{kind}-{name}.ppm"), bytes).unwrap();
            }
        }
    }
}
