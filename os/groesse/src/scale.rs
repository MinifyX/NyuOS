// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Rechnung. Ein Bild lässt sich in Streifen rechnen, jeder für sich, so helfen alle Prozessoren mit.
//!
//! Kleiner wird ein Bild mit Lanczos über drei Punkte, und zwar in Licht statt in den gespeicherten Werten. Sonst würden feine helle Linien auf
//! dunklem Grund zu dunkel. Größer wird es „scharf“ mit einem Filter, der sich nach den Kanten im Bild dreht: Quer zur Kante bleibt er kurz, an ihr
//! entlang wird er lang. So entstehen keine Treppen. Die Idee steht in „Image interpolation by adaptive kernels“ und ähnlich in AMDs FSR 1.
use crate::plan::Plan;
use alloc::{vec, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Method {
    Sharp,
    /// Jeder Punkt bleibt ein Rechteck.
    Pixel,
}
/// Ein Bild, das eine andere Größe bekommt. Die Farben sind 0xAARRGGBB.
pub struct Work<'a> {
    pixels: &'a [u32],
    wide: usize,
    plan: Plan,
    method: Method,
    /// Für jede Spalte: wo sie im alten Bild anfängt und wie viel jeder Punkt dort zählt
    across: Vec<(usize, Vec<f32>)>,
    down: Vec<(usize, Vec<f32>)>,
    /// Zum Licht und zurück
    light: Vec<f32>,
    dark: Vec<u8>,
}
/// So fein ist der Weg zurück vom Licht.
const STEPS: usize = 4096;
/// So viele Zeilen hat ein Streifen sinnvoll.
pub const BAND: i32 = 64;

/// Wurzel ohne die Mathematik des Systems. Auf fünf Stellen genau, das reicht für Farben.
fn root(value: f32) -> f32 {
    if value <= 0.0 {
        return 0.0;
    }
    let mut now = f32::from_bits((value.to_bits() >> 1) + 0x1fc0_0000);
    for _ in 0..3 {
        now = 0.5 * (now + value / now);
    }
    now
}
/// sRGB-Wert von 0 bis 1 als Licht. x^2,4 sind x² mal die fünfte Wurzel aus x², die kommt aus Newton.
fn to_light(value: f32) -> f32 {
    if value <= 0.04045 {
        return value / 12.92;
    }
    let x = (value + 0.055) / 1.055;
    let square = x * x;
    let mut fifth = 1.0f32;
    for _ in 0..24 {
        let fourth = fifth * fifth * fifth * fifth;
        fifth = (4.0 * fifth + square / fourth) / 5.0;
    }
    square * fifth
}
/// Sinus für 0 bis π, als Reihe
fn sine(x: f32) -> f32 {
    let x = if x > core::f32::consts::FRAC_PI_2 { core::f32::consts::PI - x } else { x };
    let y = x * x;
    x * (1.0 - y / 6.0 * (1.0 - y / 20.0 * (1.0 - y / 42.0 * (1.0 - y / 72.0 * (1.0 - y / 110.0)))))
}
/// sin(πx) für jedes x ab 0
fn wave(x: f32) -> f32 {
    let whole = x as u32;
    let part = sine((x - whole as f32) * core::f32::consts::PI);
    if whole & 1 == 1 { -part } else { part }
}
fn lanczos(x: f32) -> f32 {
    let x = x.abs();
    if x < 0.0001 {
        1.0
    } else if x >= 3.0 {
        0.0
    } else {
        const PI: f32 = core::f32::consts::PI;
        3.0 * wave(x) * wave(x / 3.0) / (PI * PI * x * x)
    }
}
/// Je neuem Punkt sein Anfang und die Anteile, zusammen 1. `from` und `old` sind der Ausschnitt, darüber hinaus wird nicht gelesen.
fn weights(from: i32, old: i32, new: i32) -> Vec<(usize, Vec<f32>)> {
    let step = old as f32 / new as f32;
    let wide = step.max(1.0);
    (0..new).map(|at| {
        // Ganze Zahlen, damit auch weit rechts alles genau liegt: Die Mitte ist (2·at + 1)·old / (2·new).
        let top = (2 * i64::from(at) + 1) * i64::from(old);
        let middle = (top / (2 * i64::from(new))) as i32;
        let rest = (top - i64::from(middle) * 2 * i64::from(new)) as f32 / (2 * new) as f32;
        let reach = (3.0 * wide) as i32 + 1;
        let (first, last) = ((middle - reach).max(0), (middle + reach).min(old - 1));
        let mut parts: Vec<f32> = (first..=last).map(|x| lanczos(((x - middle) as f32 + 0.5 - rest) / wide)).collect();
        let sum: f32 = parts.iter().sum();
        parts.iter_mut().for_each(|part| *part /= sum);
        ((from + first) as usize, parts)
    }).collect()
}
/// Richtung und Stärke der Kante an einem Punkt: der Unterschied der Quadrate, das Doppelte des Produkts und die Summe
type Edge = [f32; 3];

impl<'a> Work<'a> {
    /// `None`, wenn die Punkte nicht zur Größe passen.
    pub fn new(pixels: &'a [u32], old: (i32, i32), plan: Plan, method: Method) -> Option<Self> {
        let cut = plan.cut;
        let fits = old.0 > 0 && old.1 > 0 && pixels.len() as i64 == i64::from(old.0) * i64::from(old.1) && cut.left >= 0 && cut.top >= 0 && cut.right <= old.0 && cut.bottom <= old.1
            && cut.width() > 0 && cut.height() > 0 && plan.size.0 > 0 && plan.size.1 > 0;
        if !fits {
            return None;
        }
        let grows = plan.size.0 >= cut.width() && plan.size.1 >= cut.height();
        let mut work = Work { pixels, wide: old.0 as usize, plan, method, across: vec![], down: vec![], light: vec![], dark: vec![] };
        if method == Method::Sharp && !grows {
            work.across = weights(cut.left, cut.width(), plan.size.0);
            work.down = weights(cut.top, cut.height(), plan.size.1);
            work.light = (0..256).map(|value| to_light(value as f32 / 255.0)).collect();
            let mut value = 0;
            work.dark = (0..=STEPS * 16).map(|at| {
                let now = at as f32 / (STEPS * 16) as f32;
                while value < 255 && now > (work.light[value] + work.light[value + 1]) / 2.0 {
                    value += 1;
                }
                value as u8
            }).collect();
        }
        Some(work)
    }
    pub fn size(&self) -> (i32, i32) {
        self.plan.size
    }
    /// Die Zeilen von `from` bis vor `to`
    pub fn band(&self, from: i32, to: i32) -> Vec<u32> {
        let (from, to) = (from.clamp(0, self.plan.size.1), to.clamp(0, self.plan.size.1));
        if from >= to {
            return vec![];
        }
        if self.plan.size == (self.plan.cut.width(), self.plan.cut.height()) || self.method == Method::Pixel {
            return self.plain(from, to);
        }
        if self.across.is_empty() { self.grown(from, to) } else { self.shrunk(from, to) }
    }
    pub fn all(&self) -> Vec<u32> {
        self.band(0, self.plan.size.1)
    }
    fn plain(&self, from: i32, to: i32) -> Vec<u32> {
        let (cut, size) = (self.plan.cut, self.plan.size);
        let place = |at: i32, old: i32, new: i32| ((2 * i64::from(at) + 1) * i64::from(old) / (2 * i64::from(new))) as usize;
        let columns: Vec<usize> = (0..size.0).map(|x| cut.left as usize + place(x, cut.width(), size.0)).collect();
        let mut out = Vec::with_capacity(columns.len() * (to - from) as usize);
        for y in from..to {
            let line = &self.pixels[(cut.top as usize + place(y, cut.height(), size.1)) * self.wide..][..self.wide];
            out.extend(columns.iter().map(|&x| line[x]));
        }
        out
    }
    fn shrunk(&self, from: i32, to: i32) -> Vec<u32> {
        let rows = &self.down[from as usize..to as usize];
        let first = rows.iter().map(|row| row.0).min().unwrap_or(0);
        let last = rows.iter().map(|row| row.0 + row.1.len()).max().unwrap_or(0);
        let wide = self.across.len();
        // Erst quer, dann hoch. Durchsichtige Punkte zählen mit ihrer Farbe nur so viel, wie man von ihnen sieht.
        let mut middle: Vec<[f32; 4]> = Vec::with_capacity(wide * (last - first));
        let mut line: Vec<[f32; 4]> = Vec::with_capacity(self.wide);
        for y in first..last {
            line.clear();
            line.extend(self.pixels[y * self.wide..][..self.wide].iter().map(|&pixel| {
                let alpha = (pixel >> 24) as f32 / 255.0;
                let part = |shift: u32| self.light[(pixel >> shift & 255) as usize] * alpha;
                [part(16), part(8), part(0), alpha]
            }));
            middle.extend(self.across.iter().map(|(start, parts)| sum(line[*start..].iter().zip(parts))));
        }
        let mut out = Vec::with_capacity(wide * rows.len());
        let mut whole = vec![[0f32; 4]; wide];
        for (start, parts) in rows {
            whole.iter_mut().for_each(|one| *one = [0.0; 4]);
            for (line, &part) in middle[(start - first) * wide..].chunks_exact(wide).zip(parts) {
                for (to, from) in whole.iter_mut().zip(line) {
                    for at in 0..4 {
                        to[at] += from[at] * part;
                    }
                }
            }
            out.extend(whole.iter().map(|one| {
                let alpha = one[3].clamp(0.0, 1.0);
                if alpha < 0.002 {
                    return 0;
                }
                let color = |value: f32| u32::from(self.dark[((value / alpha).clamp(0.0, 1.0) * (STEPS * 16) as f32 + 0.5) as usize]);
                ((alpha * 255.0 + 0.5) as u32) << 24 | color(one[0]) << 16 | color(one[1]) << 8 | color(one[2])
            }));
        }
        out
    }
    /// Größer, den Kanten nach
    fn grown(&self, from: i32, to: i32) -> Vec<u32> {
        let (cut, size) = (self.plan.cut, self.plan.size);
        let (wide, high) = (cut.width(), cut.height());
        // Wo ein neuer Punkt im alten Bild liegt: der Punkt links oder oben davon und der Rest bis zu ihm
        let place = |at: i32, old: i32, new: i32| {
            let (top, of) = ((2 * i64::from(at) + 1) * i64::from(old) - i64::from(new), 2 * i64::from(new));
            let whole = top.div_euclid(of);
            (whole as i32, (top - whole * of) as f32 / of as f32)
        };
        // Diese alten Zeilen braucht der Streifen, dazu den Rand des Filters und einen für die Kanten.
        const REACH: i32 = 2;
        const RIM: i32 = REACH + 2;
        let (first, last) = (place(from, high, size.1).0 - RIM, place(to - 1, high, size.1).0 + RIM + 1);
        let line = (wide + 2 * RIM + 1) as usize;
        let mut old: Vec<[f32; 4]> = Vec::with_capacity(line * (last - first + 1) as usize);
        for y in first..=last {
            let row = &self.pixels[(cut.top + y.clamp(0, high - 1)) as usize * self.wide..][..self.wide];
            old.extend((-RIM..=wide + RIM).map(|x| {
                let pixel = row[(cut.left + x.clamp(0, wide - 1)) as usize];
                let alpha = (pixel >> 24) as f32 / 255.0;
                let part = |shift: u32| (pixel >> shift & 255) as f32 * alpha;
                [part(16), part(8), part(0), (pixel >> 24) as f32]
            }));
        }
        let edges = edges(&old, line);
        let at = |x: i32, y: i32| (y - first) as usize * line + (x + RIM) as usize;
        let columns: Vec<(i32, f32)> = (0..size.0).map(|x| place(x, wide, size.0)).collect();
        let mut out = Vec::with_capacity(columns.len() * (to - from) as usize);
        for y in from..to {
            let (row, down) = place(y, high, size.1);
            for &(column, right) in &columns {
                let near = [at(column, row), at(column + 1, row), at(column, row + 1), at(column + 1, row + 1)];
                // In einer gleichmäßigen Fläche gibt es nichts zu rechnen.
                if near[1..].iter().all(|&place| old[place] == old[near[0]]) {
                    out.push(self.pixels[(cut.top + row.clamp(0, high - 1)) as usize * self.wide + (cut.left + column.clamp(0, wide - 1)) as usize]);
                    continue;
                }
                let shares = [(1.0 - right) * (1.0 - down), right * (1.0 - down), (1.0 - right) * down, right * down];
                let mut edge = [0f32; 3];
                for (place, share) in near.into_iter().zip(shares) {
                    for (to, from) in edge.iter_mut().zip(edges[place]) {
                        *to += from * share;
                    }
                }
                // Wie eindeutig die Kante ist: 0 überall gleich, 1 eine gerade Linie
                let long = root(edge[0] * edge[0] + edge[1] * edge[1]);
                let clear = if edge[2] > 0.0 { long / (edge[2] + 6.0) } else { 0.0 };
                let (turn, cross) = if long > 0.0 { (edge[0] / long, edge[1] / long) } else { (0.0, 0.0) };
                // Quer zur Kante etwas enger, an ihr entlang bis doppelt so weit
                let (over, along) = (1.0 + 0.25 * clear, 1.0 - 0.72 * clear);
                let (mut all, mut whole) = ([0f32; 4], 0f32);
                for high in -REACH..=REACH + 1 {
                    let start = at(column - REACH, row + high);
                    let dy = high as f32 - down;
                    for (step, pixel) in old[start..start + 2 * REACH as usize + 2].iter().enumerate() {
                        let dx = (step as i32 - REACH) as f32 - right;
                        let far = dx * dx + dy * dy;
                        let across = (far + (dx * dx - dy * dy) * turn + 2.0 * dx * dy * cross) / 2.0;
                        let share = kernel(across * over + (far - across) * along);
                        whole += share;
                        for (to, from) in all.iter_mut().zip(pixel) {
                            *to += from * share;
                        }
                    }
                }
                // Heller oder dunkler als alles daneben wird nichts, sonst gäbe es Säume.
                let mut done = [0u32; 4];
                for (channel, to) in done.iter_mut().enumerate() {
                    let four = near.map(|place| old[place][channel]);
                    let (low, high) = four.iter().fold((four[0], four[0]), |(low, high), &one| (low.min(one), high.max(one)));
                    *to = ((all[channel] / whole).clamp(low, high) + 0.5) as u32;
                }
                let alpha = done[3];
                let plain = |value: u32| if alpha == 255 { value } else { ((value * 255 + alpha / 2) / alpha.max(1)).min(255) };
                out.push(if alpha == 0 { 0 } else { alpha << 24 | plain(done[0]) << 16 | plain(done[1]) << 8 | plain(done[2]) });
            }
        }
        out
    }
}
fn sum<'b>(parts: impl Iterator<Item = (&'b [f32; 4], &'b f32)>) -> [f32; 4] {
    parts.fold([0.0; 4], |mut all, (one, part)| {
        for at in 0..4 {
            all[at] += one[at] * part;
        }
        all
    })
}
/// Fast wie Lanczos über zwei Punkte, aber aus dem Quadrat des Abstands und ohne Winkel. Ab 4 ist es null.
fn kernel(square: f32) -> f32 {
    let square = square.min(4.0);
    let (one, two) = (0.4 * square - 1.0, 0.25 * square - 1.0);
    (25.0 / 16.0 * one * one - 9.0 / 16.0) * two * two
}
/// Die Kanten an jedem Punkt, geglättet über seine Nachbarn. Am äußersten Rand bleibt es leer.
fn edges(old: &[[f32; 4]], line: usize) -> Vec<Edge> {
    let bright: Vec<f32> = old.iter().map(|one| 0.299 * one[0] + 0.587 * one[1] + 0.114 * one[2] + 0.5 * one[3]).collect();
    let rows = old.len() / line;
    let mut raw = vec![[0f32; 3]; old.len()];
    for y in 1..rows - 1 {
        for x in 1..line - 1 {
            let at = y * line + x;
            let (up, down) = (at - line, at + line);
            // Scharr, damit schräge Kanten genauso stark zählen wie gerade
            let across = (3.0 * (bright[up + 1] - bright[up - 1] + bright[down + 1] - bright[down - 1]) + 10.0 * (bright[at + 1] - bright[at - 1])) / 32.0;
            let along = (3.0 * (bright[down - 1] - bright[up - 1] + bright[down + 1] - bright[up + 1]) + 10.0 * (bright[down] - bright[up])) / 32.0;
            raw[at] = [across * across - along * along, 2.0 * across * along, across * across + along * along];
        }
    }
    let mut out = vec![[0f32; 3]; old.len()];
    for y in 1..rows - 1 {
        for x in 1..line - 1 {
            let at = y * line + x;
            for part in 0..3 {
                let row = |at: usize| raw[at - 1][part] + 2.0 * raw[at][part] + raw[at + 1][part];
                out[at][part] = (row(at - line) + 2.0 * row(at) + row(at + line)) / 16.0;
            }
        }
    }
    out
}
