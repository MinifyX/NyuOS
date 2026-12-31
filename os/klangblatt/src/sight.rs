// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder zur Musik: acht Arten, alle aus dem echten Ton. Gerechnet wird in echten Punkten.
use crate::{art::{bar, Art}, ear::Ear};
use alloc::vec::Vec;
use grafik::{mix, Canvas, Color, Path, Rect};
use tonleser::math;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Style {
    Cover,
    Ring,
    Rays,
    Ball,
    Bars,
    Waves,
    Tunnel,
    Stars,
}
pub const STYLES: [(Style, &str); 8] = [(Style::Cover, "Cover"), (Style::Ring, "Ring"), (Style::Rays, "Strahlen"), (Style::Ball, "Kugel"), (Style::Bars, "Balken"), (Style::Waves, "Wellen"),
    (Style::Tunnel, "Tunnel"), (Style::Stars, "Sterne")];
/// Was in der Mitte steht
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Middle {
    Cover,
    Own,
    Nyu,
    Nothing,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Paint {
    Cover,
    Accent,
    White,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ground {
    Color,
    Black,
    Picture,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Wish {
    pub style: Style,
    pub middle: Middle,
    pub paint: Paint,
    pub ground: Ground,
    /// Alle vier in Hundertsteln
    pub strong: i32,
    pub soft: i32,
    pub glow: i32,
    pub pulse: bool,
    pub title: bool,
    /// Der Hintergrund blitzt nicht.
    pub calm: bool,
}
impl Default for Wish {
    fn default() -> Self {
        Wish { style: Style::Ring, middle: Middle::Cover, paint: Paint::Cover, ground: Ground::Color, strong: 60, soft: 65, glow: 50, pulse: true, title: true, calm: true }
    }
}
pub struct Scene<'a> {
    pub wish: &'a Wish,
    pub art: &'a Art,
    /// Bild des Benutzers für die Mitte und für dahinter
    pub logo: Option<&'a Art>,
    pub back: Option<&'a Art>,
    pub accent: Color,
    pub ear: &'a Ear,
    /// In Millisekunden, läuft nur mit der Musik
    pub time: u64,
    /// Klein zum Auswählen: weniger Einzelheiten
    pub mini: bool,
}
/// Aus einer Tabelle, für Bewegung genau genug
struct Waves([f32; 257]);
static WAVES: Waves = Waves::new();
impl Waves {
    const fn new() -> Self {
        let mut own = [0.0; 257];
        let mut i = 0;
        while i <= 256 {
            // Taylor um null, dafür nur ein Viertel genau und der Rest gespiegelt
            let quarter = i % 128;
            let x = (if quarter > 64 { 128 - quarter } else { quarter }) as f64 * core::f64::consts::PI / 128.0;
            let q = x * x;
            let value = x * (1.0 - q / 6.0 * (1.0 - q / 20.0 * (1.0 - q / 42.0 * (1.0 - q / 72.0))));
            own[i] = if i > 128 { -value } else { value } as f32;
            i += 1;
        }
        Waves(own)
    }
}
fn sin(x: f32) -> f32 {
    let turns = x * core::f32::consts::FRAC_1_PI * 0.5;
    let whole = turns as i32 as f32;
    let part = (turns - whole + if turns < whole { 1.0 } else { 0.0 }) * 256.0;
    let at = (part as usize).min(255);
    WAVES.0[at] + (WAVES.0[at + 1] - WAVES.0[at]) * (part - at as f32)
}
fn cos(x: f32) -> f32 {
    sin(x + core::f32::consts::FRAC_PI_2)
}
/// Was hinter dem Komma steht
fn rest(x: f32) -> f32 {
    let part = x - x as i32 as f32;
    if part < 0.0 { part + 1.0 } else { part }
}
/// Zufällig, aber jedes Mal gleich
fn dice(seed: u32) -> f32 {
    let x = seed.wrapping_mul(0x9e37_79b9) ^ 0x5bd1_e995;
    let x = (x ^ x >> 15).wrapping_mul(0x2c1b_3c6d);
    ((x ^ x >> 13) & 0xffff) as f32 / 65536.0
}
fn blend(under: Color, over: Color, part: f32) -> Color {
    mix(under, over, (part.clamp(0.0, 1.0) * 255.0) as u32)
}
/// Heller machen, wo schon etwas leuchtet
fn spark(canvas: &mut Canvas, x: f32, y: f32, size: f32, color: Color, amount: f32) {
    let (right, bottom) = (x + size, y + size);
    canvas.rows(&Rect::new(x as i32, y as i32, right as i32 + 1, bottom as i32 + 1), |row, first, pixels| {
        let down = (bottom.min(row as f32 + 1.0) - y.max(row as f32)).max(0.0);
        for (at, pixel) in (first..).zip(pixels) {
            let part = (down * (right.min(at as f32 + 1.0) - x.max(at as f32)).max(0.0) * amount * 256.0) as u32;
            *pixel = [16, 8, 0].iter().fold(0, |all, &shift| all | ((*pixel >> shift & 255) + ((color >> shift & 255) * part >> 8)).min(255) << shift);
        }
    });
}
/// Wo man gerade etwas zeichnet, liegt schon diese Farbe.
fn under(canvas: &mut Canvas, x: f32, y: f32) -> Color {
    let mut color = 0;
    canvas.rows(&Rect::sized(x as i32, y as i32, 1, 1), |_, _, row| color = row[0]);
    color
}
/// Das Zeichen von NyuOS auf Weiß
fn nyu(canvas: &mut Canvas, x: f32, y: f32, radius: f32) {
    bar(canvas, (x, y), (x, y), radius, 0xffffff);
    let size = (radius * 1.36) as i32;
    grafik::logo(canvas, x as i32 - size / 2, y as i32 - size / 2, size, 0x15151c);
}
fn shade(canvas: &mut Canvas, x: f32, y: f32, radius: f32) {
    let far = radius * 1.32;
    canvas.rows(&Rect::new((x - far) as i32, (y - far) as i32, (x + far) as i32 + 1, (y + far) as i32 + 1), |row, first, pixels| {
        let down = row as f32 - y - radius * 0.05;
        for (at, pixel) in (first..).zip(pixels) {
            let across = at as f32 - x;
            let away = across * across + down * down;
            if away > radius * radius * 0.8 && away < far * far {
                let part = (far - math::root(away)) / (far - radius);
                *pixel = blend(*pixel, 0, part.min(1.0) * part.min(1.0) * 0.4);
            }
        }
    });
}
impl Scene<'_> {
    pub fn colors(&self) -> [Color; 3] {
        match self.wish.paint {
            Paint::Cover => self.art.colors,
            Paint::Accent => [mix(self.accent, 0x0a0a18, 205), self.accent, mix(self.accent, 0xffffff, 140)],
            Paint::White => [0x16162a, 0xf2f2f8, 0xb9b9c8],
        }
    }
    fn at(&self, place: f32) -> f32 {
        self.ear.at(place) * self.wish.strong as f32 / 60.0
    }
    pub fn draw(&self, canvas: &mut Canvas, area: &Rect) {
        let mut part = canvas.part(area);
        let size = (part.scale().to(area.width()), part.scale().to(area.height()));
        let canvas = &mut part.real();
        let (wide, high) = (size.0 as f32, size.1 as f32);
        let (x, y, unit) = (wide / 2.0, high / 2.0, wide.min(high));
        let (colors, wish) = (self.colors(), self.wish);
        let pulse = if wish.pulse { self.ear.beat() } else { 0.0 };
        let time = self.time as f32 / 1000.0;
        self.ground(canvas, size, colors, pulse);
        let (mut radius, mut middle) = (unit * 0.19 * (1.0 + pulse * 0.055), y);
        match wish.style {
            Style::Cover => {}
            Style::Ring => {
                self.glow(canvas, (x, y), radius, unit, 0.26, 0.05, colors[1]);
                for (color, shift, strong) in [(colors[0], 0.05, 1.3), (colors[1], 0.028, 1.15), (colors[2], 0.012, 1.0), (0xffffff, 0.0, 0.84)] {
                    self.ring(canvas, (x, y), radius, unit * 0.2 * strong, shift, color);
                }
            }
            Style::Rays => {
                let count = if self.mini { 60 } else { 150 };
                for i in 0..count {
                    let part = i as f32 / count as f32;
                    let loud = self.at(1.0 - (part * 2.0 - 1.0).abs());
                    let angle = part * 6.2832 + 1.571 + time * 0.06;
                    let (c, s, near) = (cos(angle), sin(angle), radius * 1.12);
                    let far = near + unit * (0.27 * loud + 0.008);
                    bar(canvas, (x + c * near, y + s * near), (x + c * far, y + s * far), (radius * 6.283 / count as f32 * 0.25).max(0.6), blend(colors[1], colors[2], loud * 1.3));
                }
            }
            Style::Ball => {
                self.ball(canvas, (x, y), unit, time, colors);
                radius *= 0.8;
            }
            Style::Bars => {
                (middle, radius) = (high * 0.36, radius * 0.9);
                self.bars(canvas, wide, high, colors);
            }
            Style::Waves => {
                let count = if self.mini { 5 } else { 13 };
                for j in 0..count {
                    let share = j as f32 / count as f32;
                    let color = blend(colors[1], colors[2], share);
                    let half = unit * if j == count - 1 { 0.003 } else { 0.0014 };
                    let steps = if self.mini { 40 } else { 120 };
                    let point = |i: i32| {
                        let f = i as f32 / steps as f32;
                        let (bow, loud) = (sin(f * core::f32::consts::PI), self.at(0.03 + (f - 0.5).abs() * 0.9));
                        (f * wide, y + sin(f * (9.0 + j as f32 * 0.5) + time * 1.5 + j as f32 * 0.36) * unit * 0.2 * bow * (0.3 + loud) * (1.0 - j as f32 * 0.045)
                            + sin(f * 31.0 + time * 4.0) * unit * 0.022 * loud * bow)
                    };
                    let mut last = point(0);
                    for next in (1..=steps).map(point) {
                        let color = blend(under(canvas, last.0, last.1.clamp(0.0, high - 1.0)), color, 0.25 + 0.75 * share);
                        bar(canvas, last, next, half, color);
                        last = next;
                    }
                }
            }
            Style::Tunnel => {
                self.tunnel(canvas, (x, y), unit, time, colors);
                radius *= 0.82;
            }
            Style::Stars => {
                let count = if self.mini { 70 } else { 420 };
                for i in 0..count {
                    let angle = dice(i * 3) * 6.283;
                    let near = 1.0 - rest(dice(i * 3 + 1) + time * 0.13);
                    let from = unit * 0.09 / (near + 0.06);
                    let far = from * (1.03 + pulse * 0.06);
                    let (c, s) = (cos(angle), sin(angle));
                    let place = (x + c * from, y + s * from);
                    if place.0 < 0.0 || place.1 < 0.0 || place.0 >= wide || place.1 >= high {
                        continue;
                    }
                    let color = blend(under(canvas, place.0, place.1), if i & 3 != 0 { 0xffffff } else { colors[2] }, (1.0 - near) * 1.4);
                    bar(canvas, place, (x + c * far, y + s * far), unit * 0.0021 * (1.0 - near) + 0.2, color);
                }
                self.glow(canvas, (x, y), radius, unit, 0.11, 0.0, colors[1]);
                self.ring(canvas, (x, y), radius, unit * 0.11, 0.0, blend(colors[0], colors[1], 0.8));
            }
        }
        if wish.style == Style::Cover {
            let half = if self.mini { unit * 0.3 } else { (unit * 0.3).min(canvas.scale().percent() as f32 * 2.6) * (1.0 + pulse * 0.012) };
            let top = y - half - if self.mini { 0.0 } else { unit * 0.06 };
            self.art.draw(canvas, (x - half, top, 2.0 * half, 2.0 * half), half * 0.12);
        } else if wish.middle != Middle::Nothing && !(self.mini && wish.style == Style::Waves) {
            if !self.mini {
                shade(canvas, x, middle, radius);
            }
            match (wish.middle, self.logo) {
                (Middle::Nyu, _) => nyu(canvas, x, middle, radius),
                (Middle::Own, Some(logo)) => logo.draw(canvas, (x - radius, middle - radius, 2.0 * radius, 2.0 * radius), radius),
                _ => self.art.draw(canvas, (x - radius, middle - radius, 2.0 * radius, 2.0 * radius), radius),
            }
        }
    }
    /// Verlauf von oben links nach unten rechts mit einem Schein in der Mitte
    fn ground(&self, canvas: &mut Canvas, (width, height): (i32, i32), colors: [Color; 3], pulse: f32) {
        let wish = self.wish;
        let picture = wish.ground == Ground::Picture && self.back.is_some();
        if let Some(back) = self.back.filter(|_| picture) {
            back.draw(canvas, (0.0, 0.0, width as f32, height as f32), 0.0);
        }
        let (from, to) = match wish.ground {
            Ground::Black => (0x050508, 0x050508),
            _ => (mix(0x06060f, colors[0], 158), mix(mix(0x06060f, colors[0], 184), colors[1], 36)),
        };
        let far = width.min(height) as f32 * (0.75 + pulse * 0.08);
        let most = 0.2 + wish.glow as f32 * 0.0024 + pulse * if wish.calm { 0.05 } else { 0.26 };
        // Der Schein hängt nur vom Abstand ab, im Quadrat gemessen spart das die Wurzel.
        const STEPS: usize = 1024;
        let glow: Vec<u32> = (0..=STEPS).map(|i| ((1.0 - math::root(i as f32 / STEPS as f32)) * most * 255.0) as u32).collect();
        let shrink = STEPS as f32 / (far * far);
        let line: Vec<Color> = (0..=256).map(|i| mix(from, to, i.min(255))).collect();
        let around = 256.0 / (width + height).max(1) as f32;
        canvas.rows(&Rect::sized(0, 0, width, height), |y, first, row| {
            let down = (y - height / 2) as f32;
            for (x, pixel) in (first..).zip(row) {
                let across = (x - width / 2) as f32;
                let base = if picture { mix(*pixel, 0x080812, 90) } else { line[((x + y) as f32 * around) as usize & 0xff] };
                let part = glow[((across * across + down * down) * shrink).min(STEPS as f32) as usize];
                *pixel = if part == 0 { base } else { mix(base, colors[1], if picture { part / 2 } else { part }) };
            }
        });
    }
    /// Eine Scheibe, deren Rand mit der Musik ausschlägt, links und rechts gleich
    fn ring(&self, canvas: &mut Canvas, place: (f32, f32), radius: f32, strong: f32, shift: f32, color: Color) {
        canvas.path(self.edge(place, radius, strong, shift), color);
    }
    /// Der weiche Schein um den Ring: dieselbe Form immer größer und schwächer
    fn glow(&self, canvas: &mut Canvas, (x, y): (f32, f32), radius: f32, unit: f32, strong: f32, shift: f32, color: Color) {
        let steps = if self.mini { 0 } else { 7 };
        for i in (1..=steps).rev() {
            let mut mask = self.edge((x, y), radius + unit * 0.0065 * i as f32, unit * strong, shift).fill(&canvas.visible());
            let part = self.wish.glow as u32 * (steps + 1 - i) as u32 / 8;
            mask.cover.iter_mut().for_each(|cover| *cover = (u32::from(*cover) * part / 255).min(255) as u8);
            canvas.mask(&mask, 0, 0, color);
        }
    }
    fn edge(&self, (x, y): (f32, f32), radius: f32, strong: f32, shift: f32) -> Path {
        let count = 128;
        let point = |i: i32| {
            let part = i as f32 / count as f32;
            let loud = self.at((1.0 - (part * 2.0 - 1.0).abs()) * 0.62 + shift);
            let (away, angle) = (radius * 1.03 + strong * loud, part * 6.2832 + 1.5708);
            (((x + cos(angle) * away) * 256.0) as i32, ((y + sin(angle) * away) * 256.0) as i32)
        };
        let half = |a: (i32, i32), b: (i32, i32)| ((a.0 + b.0) / 2, (a.1 + b.1) / 2);
        let points: Vec<_> = (0..count).map(point).collect();
        let mut path = Path::default();
        let first = half(points[count as usize - 1], points[0]);
        path.go(first.0, first.1);
        for (i, &now) in points.iter().enumerate() {
            path.quad(now, half(now, points[(i + 1) % points.len()]));
        }
        path
    }
    fn ball(&self, canvas: &mut Canvas, (x, y): (f32, f32), unit: f32, time: f32, colors: [Color; 3]) {
        let count = if self.mini { 340 } else { 1500 };
        for i in 0..count {
            let up = 1.0 - i as f32 / count as f32 * 2.0;
            let round = math::root(1.0 - up * up);
            let angle = rest(i as f32 * 0.381_966) * 6.2832 + time * 0.22;
            let (across, deep) = (cos(angle) * round, sin(angle) * round);
            let loud = self.at(up.abs() * 0.55 + 0.05 + 0.05 * sin(angle * 3.0));
            let far = unit * 0.3 * (1.0 + loud * 0.42 * (0.6 + 0.4 * sin(angle * 4.0 + up * 7.0 + time * 1.3)));
            let near = (deep + 1.6) / 2.6;
            let (far, size) = (far * (0.82 + near * 0.2), unit * if self.mini { 0.008 } else { 0.0034 } * (0.5 + near));
            spark(canvas, (x + across * far).max(0.0), (y + up * far).max(0.0), size, if i % 3 != 0 { colors[1] } else { colors[2] }, 0.16 + near * 0.7);
        }
    }
    fn bars(&self, canvas: &mut Canvas, wide: f32, high: f32, colors: [Color; 3]) {
        let count = if self.mini { 22 } else { 72 };
        let (each, bottom, top) = (wide * 0.8 / count as f32, high * 0.8, high * 0.34);
        for i in 0..count {
            let tall = high * 0.4 * self.at(i as f32 / count as f32).min(1.4) + 2.0;
            let (left, right) = (wide * 0.1 + (i as f32 + 0.16) * each, wide * 0.1 + (i as f32 + 0.84) * each);
            let radius = (each * 0.3).min(tall);
            canvas.rows(&Rect::new(left as i32, (bottom - tall) as i32, right as i32 + 1, (bottom + 3.0 + tall * 0.3) as i32), |y, first, row| {
                let at = y as f32 + 0.5;
                if at > bottom && at < bottom + 3.0 {
                    return;
                }
                let (color, strong) = (blend(colors[1], colors[2], (bottom - at) / top), if at > bottom { 0.2 } else { 1.0 });
                let down = (bottom - tall + radius - at).max(0.0);
                for (x, pixel) in (first..).zip(row) {
                    let x = x as f32 + 0.5;
                    let across = (left + radius - x).max(x - right + radius).max(0.0);
                    let away = if down > 0.0 && across > 0.0 { math::root(down * down + across * across) } else { down.max(across) };
                    *pixel = blend(*pixel, color, (radius + 0.5 - away).clamp(0.0, 1.0) * strong);
                }
            });
        }
    }
    fn tunnel(&self, canvas: &mut Canvas, (x, y): (f32, f32), unit: f32, time: f32, colors: [Color; 3]) {
        let count = if self.mini { 9 } else { 20 };
        let size = (2.0 * x, 2.0 * y);
        let louds: Vec<f32> = (0..=72).map(|i| self.at((i as f32 / 36.0 - 1.0).abs() * 0.6)).collect();
        for j in 0..count {
            // Von hinten nach vorn, damit nahe Ringe über fernen liegen
            let slot = rest((j as f32 - time * 1.6) / count as f32);
            let radius = unit * 0.12 / (slot + 0.13);
            let (color, half) = (blend(colors[1], colors[2], slot), unit * 0.002 / (slot + 0.18));
            let turn = slot * 2.4 + time * 0.25;
            let point = |i: usize| {
                let angle = i as f32 / 72.0 * 6.2832;
                let away = radius * (1.0 + 0.28 * louds[i] * cos(angle * 6.0));
                (x + cos(angle + turn) * away, y + sin(angle + turn) * away)
            };
            let mut last = point(0);
            for next in (1..=72).map(point) {
                let inside = |p: (f32, f32)| p.0 > -half && p.1 > -half && p.0 < size.0 + half && p.1 < size.1 + half;
                if inside(last) || inside(next) {
                    let back = under(canvas, last.0.clamp(0.0, size.0 - 1.0), last.1.clamp(0.0, size.1 - 1.0));
                    bar(canvas, last, next, half, blend(back, color, (1.0 - slot) * 1.3));
                }
                last = next;
            }
        }
    }
}
