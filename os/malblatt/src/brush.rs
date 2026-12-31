// SPDX-License-Identifier: GPL-2.0-or-later
//! Pinsel: Ein Strich besteht aus vielen Tupfen dicht hintereinander. Stellen zählen in 1/256 Punkten, Eigenschaften in Tausendsteln.
use crate::pixel::{faded, ink, over, Ink};
use alloc::{string::{String, ToString}, vec, vec::Vec};
use bildblatt::cover::Place;
use grafik::{plate::root, Color, Rect, TURN};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Form {
    Round,
    Flat,
    Nib,
    Bristles,
    Dots,
    Blocks,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Kind {
    pub name: String,
    pub form: Form,
    /// Bis hierhin deckt die Spitze ganz, danach läuft sie aus.
    pub hard: i32,
    pub grain: i32,
    /// Abstand der Tupfen, gemessen an der Größe
    pub gap: i32,
    pub spread: i32,
    pub size: i32,
    pub strong: i32,
    /// Wie sehr der Druck die Größe ändert
    pub press: i32,
    /// Dunkelt ab, statt zu decken.
    pub wet: bool,
}
/// Name, Form, hart, Körnung, Abstand, Streuung, Größe, Deckkraft, Druck, nass
type Line = (&'static str, Form, i32, i32, i32, i32, i32, i32, i32, bool);
const KINDS: [Line; 9] = [("Bleistift", Form::Round, 700, 850, 180, 0, 700, 850, 350, false), ("Tusche", Form::Round, 950, 0, 80, 0, 1500, 1000, 900, false), ("Marker", Form::Flat, 950, 0, 80, 0, 3200, 500, 0, true),
    ("Kreide", Form::Round, 600, 1000, 140, 120, 3000, 950, 300, false), ("Aquarell", Form::Round, 120, 300, 120, 0, 5000, 450, 500, true), ("Öl", Form::Bristles, 900, 120, 70, 0, 3600, 1000, 250, false),
    ("Sprühdose", Form::Dots, 500, 0, 220, 0, 5000, 800, 0, false), ("Kalligrafie", Form::Nib, 1000, 0, 50, 0, 2600, 1000, 150, false), ("Pixel", Form::Blocks, 1000, 0, 500, 0, 1000, 1000, 0, false)];
/// So viele sind immer dabei. Dahinter stehen eigene.
pub const BUILT_IN: usize = KINDS.len();
pub const INK: usize = 1;

pub fn kinds() -> Vec<Kind> {
    KINDS.iter().map(|&(name, form, hard, grain, gap, spread, size, strong, press, wet)| Kind { name: name.to_string(), form, hard, grain, gap, spread, size, strong, press, wet }).collect()
}
pub fn eraser() -> Kind {
    Kind { name: String::new(), form: Form::Round, hard: 900, grain: 0, gap: 100, spread: 0, size: 4000, strong: 1000, press: 0, wet: false }
}
pub fn next(seed: &mut u64) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 24) as u32
}
/// Drehen und Spiegeln: vier Werte in 1/4096, dann der Versatz in 1/256
#[derive(Clone, Copy)]
pub struct Turn(pub [i64; 4], pub [i64; 2]);
impl Turn {
    pub const NONE: Turn = Turn([4096, 0, 0, 4096], [0, 0]);
    pub fn place(&self, at: Place) -> Place {
        let (x, y) = (i64::from(at.0), i64::from(at.1));
        (((self.0[0] * x + self.0[2] * y >> 12) + self.1[0]) as i32, ((self.0[1] * x + self.0[3] * y >> 12) + self.1[1]) as i32)
    }
}
/// Seite der gemalten Spitze mit Borsten
const TIP: i64 = 64;
/// Körnung, die sich alle 256 Punkte wiederholt
pub struct Grain(Vec<u8>);
impl Default for Grain {
    fn default() -> Self {
        let mut seed = 0x9e37_79b9_7f4a_7c15;
        Grain((0..1 << 16).map(|_| {
            let (one, other) = ((next(&mut seed) & 255) as i32, (next(&mut seed) & 255) as i32);
            ((one * 158 + other * 97) * 430 / 65025 - 70).clamp(0, 255) as u8
        }).collect())
    }
}
impl Grain {
    /// Was davon beim Korn `amount` an dieser Stelle übrig bleibt, von 255
    pub fn left(&self, x: i32, y: i32, amount: i32) -> u32 {
        if amount == 0 { 255 } else { 255 - u32::from(self.0[((y & 255) << 8 | x & 255) as usize]) * amount as u32 / 1000 }
    }
}
/// Ein Pinsel mit Farbe
pub struct Tip {
    pub kind: Kind,
    pub color: Color,
    /// Dicke in 1/256 Punkten
    pub wide: i32,
    seed: u64,
    bristles: Vec<Ink>,
}
/// Fläche, auf der ein Strich entsteht
pub struct Pool<'a> {
    pub inks: &'a mut [Ink],
    pub size: (i32, i32),
}
fn lighter(color: Color, by: i32) -> Color {
    [16, 8, 0].iter().fold(0, |all, shift| all | (((color >> shift & 255) as i32 + by).clamp(0, 255) as u32) << shift)
}
impl Tip {
    pub fn new(kind: &Kind, color: Color, wide: i32, seed: u64) -> Self {
        let mut bristles = Vec::new();
        if kind.form == Form::Bristles {
            bristles = vec![0; (TIP * TIP) as usize];
            for at in 0..46i64 {
                // Wie die Kerne einer Sonnenblume, so liegen sie überall gleich dicht.
                let place = grafik::around(at * TURN * 24 / 63, root(at * 28 * 28 * 65536 / 46));
                let ink = ink(lighter(color, (at * 37 % 60) as i32 - 30), 191);
                for y in 0..TIP {
                    for x in 0..TIP {
                        let (dx, dy) = ((x - 32) * 256 + 128 - place.0, (y - 32) * 256 + 128 - place.1);
                        let cover = (922 + 128 - root(dx * dx + dy * dy)).clamp(0, 256) as u32;
                        let cell = &mut bristles[(y * TIP + x) as usize];
                        *cell = over(*cell, faded(ink, cover.min(255)));
                    }
                }
            }
        }
        Tip { kind: kind.clone(), color, wide, seed: seed | 1, bristles }
    }
    fn radius(&self, press: i32) -> i64 {
        let (wide, kind) = (i64::from(self.wide), &self.kind);
        (wide * i64::from(kind.size) * i64::from(1_000_000 - kind.press * 1000 + kind.press * press) / 2_000_000_000).max(154)
    }
    /// Abstand zwischen zwei Tupfern
    pub fn step(&self) -> i64 {
        (i64::from(self.wide) * i64::from(self.kind.size) * i64::from(self.kind.gap) / 1_000_000).max(180)
    }
    /// Zieht von einer Stelle zur nächsten und liefert, was sich dabei geändert hat. Der Druck geht bis 1000.
    pub fn line(&mut self, pool: &mut Pool, turn: &Turn, from: (Place, i32), to: (Place, i32)) -> Rect {
        let (dx, dy) = (i64::from(to.0.0 - from.0.0), i64::from(to.0.1 - from.0.1));
        let step = self.step();
        let count = ((root(dx * dx + dy * dy) + step - 1) / step).clamp(1, 20_000);
        let mut area = Rect::default();
        for at in 1..=count {
            let place = (from.0.0 + (dx * at / count) as i32, from.0.1 + (dy * at / count) as i32);
            let press = from.1 + (i64::from(to.1 - from.1) * at / count) as i32;
            area = area.join(&self.dab(pool, turn, place, press.clamp(0, 1000)));
        }
        area
    }
    fn dab(&mut self, pool: &mut Pool, turn: &Turn, at: Place, press: i32) -> Rect {
        let radius = self.radius(press);
        let mut at = turn.place(at);
        let bounds = Rect::new(0, 0, pool.size.0, pool.size.1);
        if self.kind.form == Form::Blocks {
            let side = (self.wide + 128 >> 8).max(1);
            let corner = |value: i32| (value >> 8).div_euclid(side) * side;
            let area = Rect::sized(corner(at.0), corner(at.1), side, side).meet(&bounds);
            let full = ink(self.color, 255);
            return each(pool, &area, |_, _, _| full);
        }
        if self.kind.form == Form::Dots {
            let mut area = Rect::default();
            for _ in 0..9 {
                let angle = i64::from(next(&mut self.seed) & 0xffff);
                let far = root(i64::from(next(&mut self.seed) & 0xffff) * radius * radius >> 16);
                let by = grafik::around(angle, far);
                let small = 154 + i64::from(next(&mut self.seed) % 333);
                let ink = ink(self.color, 64 + next(&mut self.seed) % 154);
                let place = (at.0 + by.0 as i32, at.1 + by.1 as i32);
                area = area.join(&each(pool, &around(place, small).meet(&bounds), |x, y, _| {
                    let (dx, dy) = (x - i64::from(place.0), y - i64::from(place.1));
                    faded(ink, (small + 128 - root(dx * dx + dy * dy)).clamp(0, 255) as u32)
                }));
            }
            return area;
        }
        if self.kind.spread > 0 {
            let most = (radius * i64::from(self.kind.spread) * 4 / 1000).max(1);
            let mut sway = || (i64::from(next(&mut self.seed) & 0xffff) * most / 0x1_0000 - most / 2) as i32;
            at = (at.0 + sway(), at.1 + sway());
        }
        let area = around(at, radius).meet(&bounds);
        let away = |x: i64, y: i64| (x - i64::from(at.0), y - i64::from(at.1));
        let full = ink(self.color, 255);
        match self.kind.form {
            Form::Flat | Form::Nib => {
                // Die Spitze ist schräg und dreht sich beim Spiegeln mit.
                let (angle, thin) = if self.kind.form == Form::Nib { ([3133, -2639], 160) } else { ([3848, -1404], 340) };
                let along = [turn.0[0] * angle[0] + turn.0[2] * angle[1] >> 12, turn.0[1] * angle[0] + turn.0[3] * angle[1] >> 12];
                let high = (radius * thin / 1000).max(100);
                each(pool, &area, |x, y, _| {
                    let (dx, dy) = away(x, y);
                    let long = (dx * along[0] + dy * along[1] >> 12).abs();
                    let wide = (dy * along[0] - dx * along[1] >> 12).abs();
                    let round = high * 3 / 5;
                    let (u, v) = ((long - radius + round).max(0), (wide - high + round).max(0));
                    faded(full, (round + 128 - root(u * u + v * v)).clamp(0, 255) as u32)
                })
            }
            Form::Bristles => each(pool, &area, |x, y, _| {
                let (dx, dy) = away(x, y);
                let side = |by: i64| (by + radius) * TIP / (2 * radius);
                let (u, v) = (side(dx), side(dy));
                if (0..TIP).contains(&u) && (0..TIP).contains(&v) { self.bristles[(v * TIP + u) as usize] } else { 0 }
            }),
            _ => {
                let edge = (radius * i64::from(1000 - self.kind.hard.min(960) * 31 / 32) / 1000).max(256);
                // Sehr feine Striche werden blasser statt dünner als ein Punkt.
                each(pool, &area, |x, y, _| {
                    let (dx, dy) = away(x, y);
                    faded(full, ((radius + 128 - root(dx * dx + dy * dy)) * 255 / edge).clamp(0, 255) as u32)
                })
            }
        }
    }
}
fn around(at: Place, radius: i64) -> Rect {
    let by = radius as i32 + 256;
    Rect::new(at.0 - by >> 8, at.1 - by >> 8, (at.0 + by >> 8) + 1, (at.1 + by >> 8) + 1)
}
/// Legt auf jeden Punkt der Fläche, was `work` für seine Mitte liefert.
fn each(pool: &mut Pool, area: &Rect, work: impl Fn(i64, i64, Ink) -> Ink) -> Rect {
    for y in area.top..area.bottom {
        let row = y as usize * pool.size.0 as usize;
        let line = &mut pool.inks[row + area.left as usize..row + area.right.max(area.left) as usize];
        for (x, cell) in (i64::from(area.left)..).zip(line) {
            *cell = over(*cell, work(x * 256 + 128, i64::from(y) * 256 + 128, *cell));
        }
    }
    *area
}
