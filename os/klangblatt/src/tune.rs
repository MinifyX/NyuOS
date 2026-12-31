// SPDX-License-Identifier: GPL-2.0-or-later
//! Was mit dem Ton geschieht, bevor er hinausgeht: Klangbild, Lautstärke und Tempo, ohne dass Stimmen höher oder tiefer werden
use alloc::{vec, vec::Vec};
use tonleser::{math, Pair};

/// Fertige Klangbilder: Name und sechs Regler von tief nach hoch, 5 lässt alles, wie es ist
pub const TONES: [(&str, [i32; 6]); 8] = [("Neutral", [5; 6]), ("Musik", [8, 6, 4, 5, 7, 8]), ("Stimmen", [2, 4, 8, 8, 5, 3]), ("Kino", [9, 7, 5, 4, 6, 7]), ("Nacht", [2, 4, 6, 6, 5, 3]),
    ("Bass", [10, 8, 5, 4, 4, 4]), ("Hell", [3, 4, 5, 6, 8, 9]), ("Kopfhörer", [6, 5, 5, 6, 6, 8])];
/// Die Höhen der Regler. Der erste und der letzte wirken auf alles darunter und darüber.
const PLACES: [f64; 6] = [80.0, 200.0, 500.0, 1500.0, 4000.0, 9000.0];
/// So viel Dezibel macht ein Schritt.
const STEP: f64 = 1.5;

/// Ein Filter zweiter Ordnung nach Robert Bristow-Johnson
#[derive(Clone, Copy)]
struct Filter {
    by: [f32; 5],
    kept: [[f32; 2]; 2],
}
impl Filter {
    fn new(at: usize, gain: f64, rate: f64) -> Filter {
        let a = math::exp(gain * core::f64::consts::LN_10 / 40.0);
        let turn = 2.0 * math::PI * (PLACES[at] / rate).min(0.45);
        let (c, s) = (math::cos(turn), math::sin(turn));
        let alpha = s / (2.0 * if at == 0 || at == 5 { 0.707 } else { 0.9 });
        let (b, d) = if at == 0 || at == 5 {
            // Tiefen und Höhen unterscheiden sich nur im Vorzeichen.
            let (c, side) = (if at == 0 { c } else { -c }, 2.0 * f64::from(math::root(a as f32)) * alpha);
            let turn = if at == 0 { 1.0 } else { -1.0 };
            ([a * (a + 1.0 - (a - 1.0) * c + side), turn * 2.0 * a * (a - 1.0 - (a + 1.0) * c), a * (a + 1.0 - (a - 1.0) * c - side)],
                [a + 1.0 + (a - 1.0) * c + side, turn * -2.0 * (a - 1.0 + (a + 1.0) * c), a + 1.0 + (a - 1.0) * c - side])
        } else {
            ([1.0 + alpha * a, -2.0 * c, 1.0 - alpha * a], [1.0 + alpha / a, -2.0 * c, 1.0 - alpha / a])
        };
        Filter { by: [b[0] / d[0], b[1] / d[0], b[2] / d[0], d[1] / d[0], d[2] / d[0]].map(|value| value as f32), kept: [[0.0; 2]; 2] }
    }
    fn pass(&mut self, side: usize, x: f32) -> f32 {
        let (by, kept) = (&self.by, &mut self.kept[side]);
        let y = by[0] * x + kept[0];
        (kept[0], kept[1]) = (by[1] * x - by[3] * y + kept[1], by[2] * x - by[4] * y);
        y
    }
}
pub struct Tune {
    filters: Vec<Filter>,
    /// Damit angehobene Töne nicht anstoßen
    room: f32,
    tone: (usize, u32),
    loud: f32,
}
impl Default for Tune {
    fn default() -> Self {
        Tune { filters: Vec::new(), room: 1.0, tone: (0, 0), loud: 0.0 }
    }
}
impl Tune {
    pub fn set(&mut self, tone: usize, rate: u32) {
        if self.tone == (tone, rate) {
            return;
        }
        self.tone = (tone, rate);
        let own = &TONES[tone.min(TONES.len() - 1)].1;
        self.filters = own.iter().enumerate().filter(|one| *one.1 != 5).map(|(at, &value)| Filter::new(at, f64::from(value - 5) * STEP, rate.into())).collect();
        let most = own.iter().max().map_or(0, |&most| (most - 5).max(0));
        self.room = math::exp(-f64::from(most) * STEP * 0.7 * core::f64::consts::LN_10 / 20.0) as f32;
    }
    /// `loud` gilt am Ende des Stücks, bis dahin gleitet es, sonst knackt es.
    pub fn pass(&mut self, sound: &mut [Pair], loud: f32) {
        let step = (loud - self.loud) / sound.len().max(1) as f32;
        for pair in sound {
            self.loud += step;
            for (side, value) in pair.iter_mut().enumerate() {
                let x = self.filters.iter_mut().fold(*value * self.room, |x, filter| filter.pass(side, x));
                *value = gentle(x * self.loud);
            }
        }
        self.loud = loud;
    }
}
/// Kurz vor ganz laut biegt es sanft ab, statt hart abzuschneiden.
fn gentle(x: f32) -> f32 {
    const FREE: f32 = 0.92;
    let over = x.abs() - FREE;
    if over <= 0.0 { x } else { (FREE + (1.0 - FREE) * over / (over + 1.0 - FREE)).copysign(x) }
}
/// Regler zu Lautstärke: Das Ohr hört jede Verdopplung als gleichen Schritt.
pub fn loudness(slider: f32) -> f32 {
    slider * slider * slider
}

/// Schneller oder langsamer: Stücke von einigen Hundertsteln werden dort aneinandergesetzt, wo sie am besten zusammenpassen.
pub struct Stretch {
    hop: usize,
    sound: Vec<Pair>,
    /// Hier geht es in `sound` weiter.
    at: f64,
    /// Wie es hinter dem letzten Stück weiterging
    tail: Vec<Pair>,
}
impl Stretch {
    pub fn new(rate: u32) -> Stretch {
        Stretch { hop: rate as usize / 50, sound: Vec::new(), at: 0.0, tail: Vec::new() }
    }
    fn mono(pair: &Pair) -> f32 {
        pair[0] + pair[1]
    }
    /// So weit neben der Stelle passt es am besten zu `tail`.
    fn best(&self, from: usize) -> usize {
        const SKIP: usize = 4;
        let reach = self.hop / 2;
        let score = |at: usize, skip: usize| {
            let (mut both, mut own) = (0.0f32, 1e-6f32);
            for i in (0..self.hop).step_by(skip) {
                let x = Self::mono(&self.sound[at + i]);
                both += x * Self::mono(&self.tail[i]);
                own += x * x;
            }
            both / math::root(own)
        };
        let find = |from: usize, to: usize, step: usize, skip: usize| (from..=to).step_by(step).map(|at| (score(at, skip), at)).fold((f32::MIN, from), |a, b| if b.0 > a.0 { b } else { a }).1;
        let rough = find(from.saturating_sub(reach), from + reach, SKIP, SKIP);
        find(rough.saturating_sub(SKIP), rough + SKIP, 1, 2)
    }
    /// Hängt an `out` an, was sich aus `new` ergibt. Ein kleiner Rest wartet auf das nächste Stück.
    pub fn pass(&mut self, new: &[Pair], speed: f32, out: &mut Vec<Pair>) {
        self.sound.extend(new);
        let hop = self.hop;
        while self.at as usize + 3 * hop < self.sound.len() {
            let from = self.at as usize;
            let start = if self.tail.is_empty() { from } else { self.best(from) };
            for i in 0..hop {
                let (new, part) = (self.sound[start + i], i as f32 / hop as f32);
                let old = self.tail.get(i).copied().unwrap_or(new);
                out.push([0, 1].map(|side| old[side] + (new[side] - old[side]) * part));
            }
            self.tail.clear();
            self.tail.extend(&self.sound[start + hop..start + 2 * hop]);
            self.at += hop as f64 * f64::from(speed);
        }
        let done = (self.at as usize).saturating_sub(hop).min(self.sound.len());
        self.sound.drain(..done);
        self.at -= done as f64;
    }
    /// So viele Paare sind hereingekommen, aber noch nicht zu hören.
    pub fn waiting(&self) -> f64 {
        self.sound.len() as f64 - self.at
    }
    /// Was zum Schluss noch übrig ist
    pub fn end(&mut self, speed: f32, out: &mut Vec<Pair>) {
        let still = vec![[0.0; 2]; 3 * self.hop + 2];
        self.pass(&still, speed, out);
        *self = Stretch { hop: self.hop, sound: Vec::new(), at: 0.0, tail: Vec::new() };
    }
}
