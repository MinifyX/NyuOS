// SPDX-License-Identifier: GPL-2.0-or-later
//! Effekte aus Teilchen, die ohne Grafikkarte gehen: Schnee, Regen, Sterne, Glühwürmchen, Staub, Nebel, Blätter und Funken. Über das ganze
//! Bild (`Show`) oder nur dort, wo jemand sie hingemalt hat.
//!
//! Wo ein Teilchen ist, hängt nur von seiner Nummer und der Zeit ab, gemerkt wird nichts. Wer zeichnet, holt sich mit `flakes` einmal
//! alle für einen Augenblick und behält sie, bis der nächste kommt. So passen Teilbilder immer zusammen, und Kernel und Editor zeigen dasselbe.
use crate::{logo::{around, TURN}, mix, Canvas, Color, Path, Rect};
use alloc::vec::Vec;
use nt::lock::*;

/// Mehr gibt es auf einem Bildschirm nie, egal was gewählt ist.
pub const MOST: usize = 900;
/// So viele Millisekunden liegen zwischen zwei Bildern, Nebel braucht weniger.
const FAST: u64 = 33;
const SLOW: u64 = 80;

/// Maße in 1/256 Punkt
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Dot(i32),
    /// Zum Rand hin immer schwächer, Halbmesser waagerecht und senkrecht
    Soft(i32, i32),
    /// Vom Teilchen bis zum Ende, und wie breit. Der Schweif einer Sternschnuppe wird dorthin schwächer.
    Streak((i32, i32), i32, bool),
    /// Vier Zacken
    Star(i32),
    /// Länge und Drehung
    Leaf(i32, i64),
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Flake {
    /// Mitte in 1/256 Punkt
    pub at: (i32, i32),
    pub shape: Shape,
    pub color: Color,
    pub amount: u8,
}

/// Zufall, der zu einer Nummer immer gleich ausfällt
pub(crate) struct Dice(u32);
impl Dice {
    pub(crate) fn new(number: u32, salt: u32) -> Self {
        Dice(stir(number.wrapping_mul(0x9e37_79b1) ^ salt.wrapping_mul(0x85eb_ca6b)))
    }
    pub(crate) fn below(&mut self, below: i32) -> i32 {
        self.0 = stir(self.0.wrapping_add(0x6d2b_79f5));
        ((u64::from(self.0) * below.max(1) as u64) >> 32) as i32
    }
    pub(crate) fn between(&mut self, from: i32, to: i32) -> i32 {
        from + self.below(to - from + 1)
    }
}
fn stir(mut value: u32) -> u32 {
    value = (value ^ value >> 15).wrapping_mul(0x2c1b_3c6d);
    value = (value ^ value >> 12).wrapping_mul(0x297a_2d39);
    value ^ value >> 15
}
/// Schwingt zwischen -1024 und 1024, `long` in Millisekunden
pub(crate) fn wave(time: u64, long: i32, start: i32) -> i32 {
    let long = long.max(1) as u64;
    around((time % long * TURN as u64 / long) as i64 + i64::from(start), 1024).0 as i32
}
/// Von 0 über 1024 wieder zu 0, wenn `part` von 0 bis 1024 läuft. Am Anfang geht es schnell.
fn swell(part: i32) -> i32 {
    if part < 200 { part * 1024 / 200 } else { (1024 - part) * 1024 / 824 }
}
/// Läuft in `room` im Kreis. Alles in 1/256 Punkt, `speed` in Punkten je Sekunde
fn roll(start: i32, speed: i32, time: u64, room: i32) -> i32 {
    (i64::from(start) + i64::from(speed) * (time % (1 << 40)) as i64 * 256 / 1000).rem_euclid(i64::from(room.max(1))) as i32
}
/// Die wievielte Runde das Teilchen macht, und wie weit es darin ist, bis 1024
fn round(time: u64, long: i32, start: i32) -> (u32, i32) {
    let (long, time) = (long.max(1) as u64, time + start.max(0) as u64);
    ((time / long) as u32, (time % long * 1024 / long) as i32)
}
const LEAF: [Color; 5] = [0xd9822b, 0xc2452d, 0xe0b03a, 0x8a9a3b, 0xb5632a];
const MIST: Color = 0xe4e8ff;
const LIGHT: Color = 0xffe2b0;
const GLOW: Color = 0xffe27a;
const DROP: Color = 0xdfe8ff;

/// Wann das nächste Bild fällig ist, in Millisekunden. `None`: Es bewegt sich nichts.
pub fn pause(shows: &[Show], cells: &[u8]) -> Option<u64> {
    let kinds = shows.iter().filter(|show| show.kind != 0).map(|show| show.kind != SHOW_FOG);
    let painted = cells.iter().filter(|&&cell| cell >> 5 != 0 && cell & 31 != 0).map(|&cell| cell >> 5 != BRUSH_FOG);
    kinds.chain(painted).max().map(|fast| if fast { FAST } else { SLOW })
}
/// Legt alle Teilchen zu dieser Zeit in `out`. `time` in Millisekunden, `size` in Punkten, `strength` bis 255 blendet alles zusammen ein.
/// `cells` ist leer oder `CELLS` lang.
pub fn flakes(shows: &[Show], cells: &[u8], pace: u32, size: (i32, i32), time: u64, strength: u32, out: &mut Vec<Flake>) {
    let first = out.len();
    let _ = out.try_reserve(MOST);
    for (at, show) in shows.iter().enumerate() {
        whole(show, at as u32, size, time, &mut |flake| push(out, first, strength, flake));
    }
    if cells.len() == CELLS {
        for brush in BRUSH_FOG..=BRUSH_FIREFLIES {
            painted(brush, cells, pace, size, time, &mut |flake| push(out, first, strength, flake));
        }
    }
}
fn push(out: &mut Vec<Flake>, first: usize, strength: u32, flake: Flake) {
    let amount = (u32::from(flake.amount) * strength.min(255) / 255) as u8;
    // Reicht der Speicher nicht, sind es eben weniger.
    if amount > 0 && out.len() < first + MOST && out.len() < out.capacity() {
        out.push(Flake { amount, ..flake });
    }
}
fn byte(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}
/// Eigene Uhr eines Effekts, bei 50 läuft sie wie die echte.
fn hurry(time: u64, speed: u32) -> u64 {
    time * u64::from(30 + speed.min(100) * 14 / 10) / 100
}

/// Ein Effekt auf dem ganzen Bild
fn whole(show: &Show, salt: u32, (width, height): (i32, i32), time: u64, out: &mut dyn FnMut(Flake)) {
    let (amount, wind, time) = (show.amount.min(100) as i32, show.wind.min(100) as i32, hurry(time, show.speed));
    if width < 16 || height < 16 {
        return;
    }
    // Auf einem größeren Bildschirm sind es mehr, damit es gleich dicht aussieht.
    let many = |count: i32| (i64::from(count) * i64::from(width) * i64::from(height) / (1920 * 1080)).clamp(1, 600) as u32;
    let (wide, high) = (width * 256, height * 256);
    let dice = |at: u32| Dice::new(at, 100 * show.kind + salt);
    match show.kind {
        SHOW_SNOW => for at in 0..many(10 + amount * 18 / 10) {
            let mut dice = dice(at);
            let near = dice.below(1024);
            let radius = 330 + 1500 * (near * near >> 10) / 1024;
            let speed = 26 + radius / 24;
            let edge = 24 * 256;
            let y = roll(dice.below(high), speed, time, high + 2 * edge) - edge;
            let sway = wave(time, dice.between(3000, 7000), dice.below(TURN as i32)) * 10 / 4;
            let x = roll(dice.below(wide) + sway, speed * wind / 60, time, wide + 2 * edge) - edge;
            let shape = if near > 950 { Shape::Soft(radius * 2, radius * 2) } else { Shape::Dot(radius) };
            out(Flake { at: (x, y), shape, color: 0xffffff, amount: byte(dice.between(95, 240)) });
        },
        SHOW_RAIN => for at in 0..many(20 + amount * 24 / 10) {
            let mut dice = dice(at);
            let (long, speed) = (dice.between(18, 44), dice.between(850, 1400));
            // So weit weht es je Punkt nach unten, von 256
            let slant = wind * 154 / 100;
            let room = height + 2 * long;
            let (turn, part) = round(time, room * 1000 / speed, dice.below(4000));
            let y = (part * room / 4 - long * 256).min(high + long * 256);
            let x = Dice::new(at, turn ^ 0x5a17).below(wide + high / 256 * slant) - (y / 256) * slant;
            out(Flake { at: (x, y), shape: Shape::Streak((long * slant, -long * 256), 330, false), color: DROP, amount: byte(dice.between(50, 165)) });
        },
        SHOW_STARS => {
            for at in 0..many(20 + amount * 16 / 10) {
                let mut dice = dice(at);
                let (x, y, side) = (dice.below(wide), dice.below(high / 5 * 4), dice.between(700, 3000));
                let bright = 1024 + wave(time, dice.between(2500, 7000), dice.below(TURN as i32));
                let shape = if side > 2300 { Shape::Star(side) } else { Shape::Dot(side / 4 + 60) };
                out(Flake { at: (x, y), shape, color: 0xffffff, amount: byte((70 + bright * 185 / 2048) * dice.between(110, 255) / 255) });
            }
            // Ab und zu eine Sternschnuppe
            let (turn, part) = round(time, 9000, salt as i32 * 3000);
            if part < 110 {
                let mut dice = Dice::new(turn, 77 + salt);
                let part = part * 1024 / 110;
                let (long, down) = (dice.between(260, 460), dice.between(30, 60));
                let start = (dice.between(width / 8, width * 7 / 8), dice.between(height / 20, height / 3));
                let side = if dice.below(2) == 0 { 1 } else { -1 };
                let x = start.0 * 256 + side * long * part / 4;
                let y = start.1 * 256 + long * down / 100 * part / 4;
                let tail = part.min(500);
                out(Flake { at: (x, y), shape: Shape::Streak((-side * long * tail / 5, -long * down / 100 * tail / 5), 560, true), color: 0xffffff, amount: byte(swell(part) / 4) });
            }
        }
        SHOW_FIREFLIES => for at in 0..many(6 + amount * 4 / 10) {
            let mut dice = dice(at);
            let home = (dice.below(wide), high / 4 + dice.below(high * 3 / 4));
            firefly(&mut dice, home, 1024, time, out);
        },
        SHOW_DUST => for at in 0..many(20 + amount * 16 / 10) {
            let mut dice = dice(at);
            let x = roll(dice.below(wide), dice.between(-6, 6) + wind / 3, time, wide);
            let y = roll(dice.below(high), dice.between(-7, 3), time, high);
            mote(&mut dice, (x, y), 1024, time, out);
        },
        SHOW_FOG => for at in 0..(5 + amount / 10) as u32 {
            let mut dice = dice(at);
            let across = wide / 100 * dice.between(15, 27);
            let tall = across * dice.between(26, 40) / 100;
            let x = roll(dice.below(wide + 2 * across), dice.between(5, 14) * (20 + wind) / 20, time, wide + 2 * across) - across;
            let y = high / 100 * dice.between(25, 100) + wave(time, dice.between(20_000, 40_000), dice.below(TURN as i32)) * height / 100;
            out(Flake { at: (x, y), shape: Shape::Soft(across, tall), color: MIST, amount: byte(dice.between(36, 60) + amount * 6 / 10) });
        },
        SHOW_LEAVES => for at in 0..many(4 + amount * 36 / 100) {
            let mut dice = dice(at);
            let (long, speed) = (dice.between(9, 17), dice.between(38, 85));
            let edge = 40 * 256;
            let sway = dice.between(2600, 5200);
            let start = dice.below(TURN as i32);
            let y = roll(dice.below(high), speed, time, high + 2 * edge) - edge;
            let x = roll(dice.below(wide) + wave(time, sway, start) * 12, 6 + speed * wind / 50, time, wide + 2 * edge) - edge;
            let turned = i64::from(start) + i64::from(wave(time, sway, start + TURN as i32 / 4)) * TURN / 5000 + (time % 1_000_000) as i64 * i64::from(dice.between(-12, 12));
            out(Flake { at: (x, y), shape: Shape::Leaf(long * 256, turned), color: LEAF[dice.below(LEAF.len() as i32) as usize], amount: 235 });
        },
        SHOW_SPARKS => for at in 0..many(14 + amount * 12 / 10) {
            let mut dice = dice(at);
            let (turn, part) = round(time, dice.between(2800, 6000), dice.below(6000));
            let mut dice = Dice::new(at, turn ^ 0x3c5);
            let rise = high / 100 * dice.between(18, 70);
            let x = dice.below(wide) + wave(time, dice.between(1500, 3500), dice.below(TURN as i32)) * 5 + wind * 256 * part / 1024 * 2;
            ember(&mut dice, (x, high + 1024 - rise / 1024 * part), part, 300, 255, out);
        },
        _ => {}
    }
}
/// `strong` bis 1024
fn mote(dice: &mut Dice, (x, y): (i32, i32), strong: i32, time: u64, out: &mut dyn FnMut(Flake)) {
    let sway = |dice: &mut Dice| wave(time, dice.between(6000, 14_000), dice.below(TURN as i32)) * 4;
    let at = (x + sway(dice), y + sway(dice));
    let bright = 1024 + wave(time, dice.between(3000, 9000), dice.below(TURN as i32));
    out(Flake { at, shape: Shape::Dot(dice.between(220, 640)), color: LIGHT, amount: byte((30 + bright * 190 / 2048) * strong / 1024) });
}
fn firefly(dice: &mut Dice, home: (i32, i32), strong: i32, time: u64, out: &mut dyn FnMut(Flake)) {
    let mut way = |far: i32| wave(time, dice.between(7000, 15_000), dice.below(TURN as i32)) * far / 4 + wave(time, dice.between(3000, 5500), dice.below(TURN as i32)) * far / 10;
    let at = (home.0 + way(60), home.1 + way(38));
    let glow = (wave(time, dice.between(2600, 6000), dice.below(TURN as i32)) + 500).max(0) * strong / 1524;
    let radius = dice.between(520, 860);
    out(Flake { at, shape: Shape::Soft(radius * 6, radius * 6), color: GLOW, amount: byte(glow * 110 / 1024) });
    out(Flake { at, shape: Shape::Dot(radius), color: GLOW, amount: byte(glow * 255 / 1024) });
}
/// Glut, die beim Steigen kleiner wird und von Gelb nach Rot geht
pub(crate) fn ember(dice: &mut Dice, at: (i32, i32), part: i32, least: i32, amount: i32, out: &mut dyn FnMut(Flake)) {
    let radius = dice.between(least, least * 5 / 2) * (1400 - part) / 1400;
    let color = mix(0xffd93b, 0xff4a20, (part / 4).clamp(0, 255) as u32);
    out(Flake { at, shape: Shape::Dot(radius), color, amount: byte(swell(part) * amount / 1024) });
}

/// Was mit einem Pinsel gemalt ist. Jedes Teilchen gehört zu einem gemalten Feld des Netzes.
fn painted(brush: u8, cells: &[u8], pace: u32, (width, height): (i32, i32), time: u64, out: &mut dyn FnMut(Flake)) {
    let is_own = |cell: u8| cell >> 5 == brush && cell & 31 != 0;
    let count = cells.iter().filter(|&&cell| is_own(cell)).count();
    let mut own = Vec::new();
    if count == 0 || width < 16 || height < 16 || own.try_reserve_exact(count).is_err() {
        return;
    }
    own.extend(cells.iter().enumerate().filter(|(_, &cell)| is_own(cell)).map(|(at, &cell)| (at as u16, cell & 31)));
    let (time, count) = (hurry(time, pace), count as i32);
    // Irgendwo in einem der Felder, und wie stark dort gemalt ist, bis 1024
    let pick = |dice: &mut Dice| {
        let (at, strong) = own[dice.below(count) as usize];
        let place = |at: usize, whole: i32, of: usize, within: i32| ((at as i32 * 256 + within) as i64 * i64::from(whole) / of as i64) as i32;
        let x = place(at as usize % CELL_COLUMNS, width, CELL_COLUMNS, dice.below(256));
        let y = place(at as usize / CELL_COLUMNS, height, CELL_ROWS, dice.below(256));
        ((x, y), 160 + i32::from(strong) * 864 / 31)
    };
    let dice = |at: u32| Dice::new(at, 1000 * u32::from(brush));
    // Ein Netzfeld ist bei 1920 Punkten Breite 15 Punkte groß.
    match brush {
        BRUSH_FOG => for at in 0..(count / 12).clamp(2, 36) as u32 {
            let mut dice = dice(at);
            let ((x, y), strong) = pick(&mut dice);
            let across = width * 256 / 100 * dice.between(5, 9);
            let far = wave(time, dice.between(16_000, 34_000), dice.below(TURN as i32)) * width / 200;
            out(Flake { at: (x + far, y), shape: Shape::Soft(across, across * dice.between(26, 38) / 100), color: MIST, amount: byte(strong * dice.between(70, 120) / 1024) });
        },
        BRUSH_DUST => for at in 0..(count / 4).clamp(5, 160) as u32 {
            let mut dice = dice(at);
            let (place, strong) = pick(&mut dice);
            mote(&mut dice, place, strong, time, out);
        },
        BRUSH_GLITTER => for at in 0..(count / 8).clamp(3, 90) as u32 {
            let mut dice = dice(at);
            let (turn, part) = round(time, dice.between(1400, 3600), dice.below(3600));
            let mut dice = Dice::new(at, turn ^ 0x917);
            let (at, strong) = pick(&mut dice);
            let bright = swell(part) * strong / 1024;
            out(Flake { at, shape: Shape::Star(dice.between(900, 2600) * (600 + bright) / 1624), color: 0xffffff, amount: byte(bright / 4) });
        },
        BRUSH_FIRE => {
            for at in 0..(count / 14).clamp(1, 16) as u32 {
                let mut dice = dice(at);
                let ((x, y), strong) = pick(&mut dice);
                let flicker = 1400 + wave(time, dice.between(300, 900), dice.below(TURN as i32)) / 3;
                let radius = dice.between(38, 62) * 256;
                out(Flake { at: (x, y - radius / 3), shape: Shape::Soft(radius, radius * 5 / 4), color: 0xff7a1f, amount: byte(strong * flicker / 1024 * 62 / 1024) });
            }
            for at in 0..(count / 2).clamp(12, 200) as u32 {
                let mut dice = dice(at + 500);
                let (turn, part) = round(time, dice.between(600, 1500), dice.below(1500));
                let mut dice = Dice::new(at, turn ^ 0x2f1);
                let ((x, y), strong) = pick(&mut dice);
                let rise = dice.between(50, 130) * strong / 1024;
                let x = x + wave(time, dice.between(500, 1100), dice.below(TURN as i32)) * 2;
                ember(&mut dice, (x, y - rise * part / 4), part, 620, 70 + strong * 150 / 1024, out);
            }
        }
        BRUSH_SNOW => for at in 0..(count / 6).clamp(4, 140) as u32 {
            let mut dice = dice(at);
            let (turn, part) = round(time, dice.between(3200, 5600), dice.below(5600));
            let mut dice = Dice::new(at, turn ^ 0x6d3);
            let ((x, y), strong) = pick(&mut dice);
            let sway = wave(time, dice.between(2500, 5000), dice.below(TURN as i32)) * 2;
            out(Flake { at: (x + sway, y + dice.between(60, 130) * part / 4), shape: Shape::Dot(dice.between(330, 1000)), color: 0xffffff, amount: byte(swell(part) * strong / 4096) });
        },
        BRUSH_RAIN => for at in 0..(count / 5).clamp(4, 140) as u32 {
            let mut dice = dice(at);
            let (turn, part) = round(time, dice.between(260, 420), dice.below(420));
            let mut dice = Dice::new(at, turn ^ 0x1b9);
            let ((x, y), strong) = pick(&mut dice);
            let long = dice.between(16, 34);
            out(Flake { at: (x, y + 200 * part / 4), shape: Shape::Streak((long * 30, -long * 256), 330, false), color: DROP, amount: byte(swell(part) * strong / 1024 * 150 / 1024) });
        },
        BRUSH_FIREFLIES => for at in 0..(count / 24).clamp(2, 40) as u32 {
            let mut dice = dice(at);
            let (place, strong) = pick(&mut dice);
            firefly(&mut dice, place, strong, time, out);
        },
        _ => {}
    }
}

impl Flake {
    /// Alles, was es bedeckt, in Punkten
    pub fn area(&self) -> Rect {
        let (x, y) = self.at;
        let [left, top, right, bottom] = match self.shape {
            Shape::Dot(radius) | Shape::Star(radius) => [-radius, -radius, radius, radius],
            Shape::Soft(across, tall) => [-across, -tall, across, tall],
            Shape::Streak((dx, dy), wide, _) => [dx.min(0) - wide, dy.min(0) - wide, dx.max(0) + wide, dy.max(0) + wide],
            Shape::Leaf(long, _) => [-long, -long, long, long],
        };
        // Ein Punkt mehr für die weichen Kanten, und einer fürs Runden auf feinen Bildschirmen
        Rect::new((x + left).div_euclid(256) - 2, (y + top).div_euclid(256) - 2, (x + right).div_euclid(256) + 3, (y + bottom).div_euclid(256) + 3)
    }
    pub fn draw(&self, canvas: &mut Canvas) {
        let area = self.area();
        if area.meet(&canvas.visible()).is_empty() {
            return;
        }
        let (scale, color, amount) = (canvas.scale(), self.color, u32::from(self.amount));
        let to = |value: i32| (i64::from(value) * i64::from(scale.percent()) / 100) as i32;
        let (x, y) = (to(self.at.0), to(self.at.1));
        let away = |at: i32, middle: i32| at * 256 + 128 - middle;
        let paint = |pixel: &mut Color, cover: i32| *pixel = mix(*pixel, color, cover.clamp(0, 255) as u32 * amount / 255);
        match self.shape {
            Shape::Dot(radius) => canvas.dot(self.at, radius, color, amount),
            Shape::Soft(across, tall) => {
                // Der Abstand zum Quadrat in 1024steln, ohne in jedem Punkt zu teilen
                let [across, tall] = [across, tall].map(|value| (1i64 << 26) / i64::from(to(value).max(64)));
                let far = |at: i32, middle: i32, by: i64| ((i64::from(away(at, middle)) * by) >> 16) as i32;
                canvas.rows(&area, |row_y, first, row| {
                    let down = far(row_y, y, tall);
                    let left = (1 << 20) - down.saturating_mul(down);
                    if down.abs() >= 1024 {
                        return;
                    }
                    for (at, pixel) in (first..).zip(row) {
                        let side = far(at, x, across);
                        if side.abs() < 1024 {
                            let rest = (left - side * side) >> 10;
                            if rest > 0 {
                                *pixel = mix(*pixel, color, (rest * rest >> 10) as u32 * amount >> 10);
                            }
                        }
                    }
                });
            }
            Shape::Star(radius) => {
                let radius = to(radius).max(1);
                let waist = to(330).min(radius);
                canvas.rows(&area, |row_y, first, row| {
                    let down = away(row_y, y).abs();
                    for (at, pixel) in (first..).zip(row) {
                        let side = away(at, x).abs();
                        let (long, short) = (side.max(down), side.min(down));
                        if long < radius + 128 {
                            let half = waist * (radius - long).max(0) / radius;
                            paint(pixel, (half + 128 - short).min(radius + 128 - long));
                        }
                    }
                });
            }
            Shape::Streak((dx, dy), wide, fades) => {
                let (dx, dy, half) = (i64::from(to(dx)), i64::from(to(dy)), to(wide) / 2);
                let long = (dx * dx + dy * dy).max(1);
                let length = (long as u64).isqrt().max(1) as i64;
                canvas.rows(&area, |row_y, first, row| {
                    let down = i64::from(away(row_y, y));
                    for (at, pixel) in (first..).zip(row) {
                        let side = i64::from(away(at, x));
                        let beside = ((side * dy - down * dx) / length).unsigned_abs() as i32;
                        let along = ((side * dx + down * dy) * 1024 / long) as i32;
                        if beside < half + 128 && (0..=1024).contains(&along) {
                            let cover = (half + 128 - beside).min(255).min(if half < 128 { 2 * half } else { 255 });
                            paint(pixel, if fades { cover * (1024 - along) / 1024 } else { cover });
                        }
                    }
                });
            }
            Shape::Leaf(long, turned) => {
                let turn = |(x, y): (i32, i32)| {
                    let (a, b) = (around(turned, i64::from(x)), around(turned + TURN / 4, i64::from(y)));
                    ((a.0 + b.0) as i32 + self.at.0, (a.1 + b.1) as i32 + self.at.1)
                };
                let mut path = Path::default();
                path.go(-long * 9 / 10, 0);
                path.quad((-long / 10, -long * 7 / 10), (long * 9 / 10, 0));
                path.quad((-long / 10, long * 7 / 10), (-long * 9 / 10, 0));
                path.close();
                let mut path = path.mapped(turn);
                path.stretch(scale);
                let mut real = canvas.real();
                let mask = path.fill(&real.visible());
                real.rows(&mask.bounds, |y, first, row| {
                    let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
                    row.iter_mut().zip(cover).for_each(|(pixel, &cover)| paint(pixel, cover.into()));
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Pixels, Scale, Surface};

    fn all(kind: u32) -> [Show; 1] {
        [Show { kind, amount: 100, wind: 60, speed: 50 }]
    }
    /// Außerhalb seiner Fläche malt kein Teilchen, sonst bliebe auf dem Schreibtisch etwas stehen.
    #[test]
    fn stays_in_its_area() {
        let cells: Vec<u8> = (0..CELLS).map(|at| ((at / 40 % 8) << 5 | at % 32) as u8).collect();
        for percent in [55, 100, 125, 200] {
            let scale = Scale::small(percent);
            for kind in 0..=SHOW_SPARKS + 1 {
                let mut found = Vec::new();
                for time in [0, 777, 123_456, u64::from(u32::MAX) * 1000] {
                    flakes(&all(kind), if kind == 0 { &cells } else { &[] }, 50, (640, 400), time, 255, &mut found);
                }
                assert!(found.len() > 8 || kind > SHOW_SPARKS, "{kind}");
                for flake in found.iter().step_by(1 + found.len() / 60) {
                    let mut image = Surface::scaled(640, 400, scale, 0x203040).unwrap();
                    flake.draw(&mut Canvas::new(&mut image));
                    let area = scale.rect(&flake.area());
                    for y in 0..image.bounds().bottom {
                        let outside = image.read(y).iter().zip(0..).any(|(&pixel, x)| pixel != 0x203040 && !area.contains(x, y));
                        assert!(!outside, "{percent} {flake:?} malt in Zeile {y} neben {area:?}");
                    }
                }
            }
        }
    }
    /// In Teilen gezeichnet ist es dasselbe Bild.
    #[test]
    fn parts_make_the_whole() {
        for kind in 1..=SHOW_SPARKS {
            let mut found = Vec::new();
            flakes(&all(kind), &[], 50, (640, 400), 4321, 255, &mut found);
            let show = |parts: &[Rect]| {
                let mut image = Surface::new(640, 400, 0x203040).unwrap();
                for part in parts {
                    found.iter().for_each(|flake| flake.draw(&mut Canvas::new(&mut image).clipped(part)));
                }
                (0..400).flat_map(|y| image.row(y).to_vec()).collect::<Vec<_>>()
            };
            let whole = show(&[Rect::new(0, 0, 640, 400)]);
            assert!(whole == show(&[Rect::new(0, 0, 333, 400), Rect::new(333, 0, 640, 171), Rect::new(333, 171, 640, 400)]), "{kind}");
            assert!(whole.iter().any(|&pixel| pixel != 0x203040), "{kind}: nichts zu sehen");
        }
    }
    /// Zahlen am Rand des Erlaubten und darüber, sehr kleine und sehr große Bildschirme: Nichts läuft über, und es bleiben wenige.
    #[test]
    fn never_overflows() {
        let mut found = Vec::new();
        for (round, &size) in [(0, 0), (1, 1), (17, 9000), (1280, 800), (7680, 4320), (16384, 16384)].iter().enumerate() {
            for kind in 0..12 {
                for value in [0, 1, 50, 100, u32::MAX] {
                    for time in [0, 1, 86_400_000 * 365, u64::MAX / 100_000] {
                        found.clear();
                        let show = Show { kind, amount: value, wind: value, speed: value };
                        let cells = [(round * 47 + kind as usize) as u8; CELLS];
                        flakes(&[show; 3], &cells, value, size, time, 255, &mut found);
                        assert!(found.len() <= MOST);
                        found.iter().step_by(50).for_each(|flake| assert!(flake.area().width() > 0));
                    }
                }
            }
        }
        flakes(&[], &[0xff; 7], 0, (800, 600), 0, 255, &mut found); // falsche Länge: nichts gemalt
    }
    #[test]
    fn rests_when_nothing_shows() {
        assert_eq!(pause(&[Show::default(); 3], &[]), None);
        assert_eq!(pause(&[Show::default(); 3], &[0x20, 0x1f, 0]), None);
        assert_eq!(pause(&all(SHOW_FOG), &[BRUSH_FOG << 5 | 3]), Some(SLOW));
        assert_eq!(pause(&all(SHOW_FOG), &[BRUSH_DUST << 5 | 3]), Some(FAST));
        assert_eq!(pause(&all(SHOW_SNOW), &[]), Some(FAST));
    }
}
