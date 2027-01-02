// SPDX-License-Identifier: GPL-2.0-or-later
//! Klang für die Kanäle des Mixers: gleich laute Stimmen, weniger scharfe S-Laute, hörbare Schritte und abgefangene Knalle.
//!
//! Gerechnet wird mit ganzen Zahlen, im Kernel gibt es keine anderen. Ein Stück sind Paare aus links und rechts bei 48000 in der Sekunde,
//! voll ausgesteuert ist 32768. Beide Seiten werden immer gleich verändert, sonst wanderte der Ton.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

pub mod mic;
pub mod wave;

pub type Pair = [i32; 2];
/// So viele Paare sind eine Millisekunde. In diesen Schritten ändert sich die Verstärkung, dazwischen gleitet sie.
pub const STEP: usize = 48;
/// Verstärkung 1
const ONE: i64 = 1 << 16;

/// Höhe des lautesten Werts, fällt danach langsam ab. Sonst folgte die Verstärkung jeder einzelnen Schwingung.
#[derive(Clone, Copy, Default)]
struct Height(i64);
impl Height {
    /// `fall`: in so vielen Schritten fällt sie auf gut ein Drittel.
    fn follow(&mut self, pairs: &[Pair], fall: i64) -> i64 {
        self.0 = (top(pairs) << 8).max(self.0 - self.0 / fall);
        self.0 >> 8
    }
}
/// Verstärkung, die sich ihrem Ziel nähert
#[derive(Clone, Copy)]
struct Gain(i64);
impl Gain {
    /// `down` und `up`: in so vielen Schritten kommt sie dem Ziel auf gut ein Drittel nahe. Liefert die vor und die nach diesem Schritt.
    fn go(&mut self, goal: i64, down: i64, up: i64) -> (i64, i64) {
        let (old, way) = (self.0, goal - self.0);
        let part = way / if way < 0 { down } else { up };
        // Das letzte Stück ginge beim Teilen verloren.
        self.0 = if part == 0 { old + way.signum() } else { old + part };
        (old, self.0)
    }
}
/// Schritt `at` und der danach, soweit er im selben Stück liegt. So ist die Verstärkung schon unten, wenn etwas Lautes kommt.
fn ahead(pairs: &[Pair], at: usize) -> &[Pair] {
    &pairs[at * STEP..((at + 2) * STEP).min(pairs.len())]
}
fn top(pairs: &[Pair]) -> i64 {
    pairs.iter().flatten().map(|value| i64::from(value.unsigned_abs())).max().unwrap_or(0)
}
fn between((from, to): (i64, i64), at: usize) -> i64 {
    from + (to - from) * (at as i64 + 1) / STEP as i64
}
fn scaled(value: i32, gain: i64) -> i32 {
    (i64::from(value) * gain >> 16).clamp(-(1 << 24), 1 << 24) as i32
}
fn apply(pairs: &mut [Pair], gain: (i64, i64)) {
    for (at, pair) in pairs.iter_mut().enumerate() {
        *pair = pair.map(|value| scaled(value, between(gain, at)));
    }
}

/// Leise Stimmen werden lauter und laute leiser, bis alle etwa gleich laut sind.
pub struct Even {
    height: Height,
    gain: Gain,
}
impl Even {
    pub const NEW: Even = Even { height: Height(0), gain: Gain(ONE) };
    /// Dahin sollen alle, und darunter ist es nur Rauschen. In Pausen bleibt die Verstärkung stehen, sonst würde es hochgezogen.
    const GOAL: i64 = 11_000;
    const QUIET: i64 = 250;
    /// Lauter kommt nichts heraus, auch nicht im ersten Augenblick, wenn nach leisem Reden jemand laut wird.
    const MOST: i64 = 15_000;
    pub fn run(&mut self, pairs: &mut [Pair]) {
        for at in 0..pairs.len().div_ceil(STEP) {
            let (now, soon) = (top(&pairs[at * STEP..((at + 1) * STEP).min(pairs.len())]), top(ahead(pairs, at)));
            let step = &mut pairs[at * STEP..];
            let count = step.len().min(STEP);
            let step = &mut step[..count];
            let height = self.height.follow(step, 60);
            let goal = (Self::GOAL * ONE / height.max(1)).clamp(ONE / 8, 6 * ONE);
            // Klingt die Höhe nur noch aus, spricht gerade niemand.
            let still = height < Self::QUIET || goal > self.gain.0 && now * 4 < height;
            let goal = if still { self.gain.0 } else { goal };
            let (mut from, mut to) = self.gain.go(goal, 8, 250);
            to = to.min(Self::MOST * ONE / soon.max(1));
            if now * from >> 16 > Self::MOST {
                from = to;
            }
            self.gain.0 = to;
            apply(step, (from, to));
        }
    }
}

/// Dämpft Zischen, wenn es deutlich lauter ist als das, was sonst gesprochen wird.
///
/// Dazu wird der Ton in tief und hoch geteilt, nach Linkwitz und Riley: Beide Teile laufen im Gleichtakt und ergeben zusammen wieder dieselbe Lautstärke.
pub struct Soft {
    /// Je Seite erst zweimal tief, dann zweimal hoch, je die letzten zwei Ein- und Ausgaben
    past: [[[i64; 4]; 4]; 2],
    high: Height,
    voice: Height,
    /// Mittlere Höhe der Stimme
    usual: i64,
    gain: Gain,
}
impl Soft {
    pub const NEW: Soft = Soft { past: [[[0; 4]; 4]; 2], high: Height(0), voice: Height(0), usual: 0, gain: Gain(ONE) };
    /// Tiefpass und Hochpass bei 5500 Hz nach Butterworth, zweiter Ordnung, mal 2^24. Erst die Eingaben, dann für beide gleich die Ausgaben
    const LOW: [i64; 3] = [1_419_778, 2_839_556, 1_419_778];
    const HIGH: [i64; 3] = [10_022_656, -20_045_312, 10_022_656];
    const BACK: [i64; 2] = [-17_205_755, 6_107_652];
    /// Tiefer und hoher Teil eines Werts
    fn split(&mut self, side: usize, value: i32) -> [i32; 2] {
        // Acht Stellen mehr, sonst bliebe bei leisem Ton ein Rest stehen.
        let start = i64::from(value) << 8;
        let mut parts = [start; 2];
        for (at, past) in self.past[side].iter_mut().enumerate() {
            let (x, [b0, b1, b2], [a1, a2]) = (parts[at / 2], if at < 2 { Self::LOW } else { Self::HIGH }, Self::BACK);
            let [x1, x2, y1, y2] = *past;
            let y = (b0 * x + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2 + (1 << 23)) >> 24;
            *past = [x, x1, y, y1];
            parts[at / 2] = y;
        }
        parts.map(|part| ((part + 128) >> 8) as i32)
    }
    pub fn run(&mut self, pairs: &mut [Pair]) {
        for step in pairs.chunks_mut(STEP) {
            let mut highs = [[0; 2]; STEP];
            let voice = self.voice.follow(step, 60);
            for (high, pair) in highs.iter_mut().zip(step.iter_mut()) {
                let [left, right] = [self.split(0, pair[0]), self.split(1, pair[1])];
                (*pair, *high) = ([left[0], right[0]], [left[1], right[1]]);
            }
            let highs = &highs[..step.len()];
            let high = self.high.follow(highs, 15);
            // Das Zischen selbst soll nicht bestimmen, was üblich ist.
            if high * 3 < voice {
                self.usual += (voice - self.usual) / 100;
            }
            let most = (self.usual / 4).max(300);
            let goal = if high > most { (most * ONE / high).max(ONE / 5) } else { ONE };
            let gain = self.gain.go(goal, 2, 25);
            for (at, (pair, high)) in step.iter_mut().zip(highs).enumerate() {
                *pair = [0, 1].map(|side| pair[side] + scaled(high[side], between(gain, at)));
            }
        }
    }
}

/// Hebt Leises an, damit Schritte zu hören sind. Alles Lautere bleibt, wie es ist.
pub struct Steps {
    height: Height,
    gain: Gain,
}
impl Steps {
    pub const NEW: Steps = Steps { height: Height(0), gain: Gain(ONE) };
    const QUIET: i64 = 60;
    const LOUD: i64 = 4000;
    pub fn run(&mut self, pairs: &mut [Pair]) {
        for at in 0..pairs.len().div_ceil(STEP) {
            let height = self.height.follow(ahead(pairs, at), 60);
            let end = ((at + 1) * STEP).min(pairs.len());
            // Ganz leise doppelt so laut, bis LOUD gleitend weniger
            let goal = if height < Self::QUIET { ONE } else { ONE + (Self::LOUD - height).max(0) * ONE / Self::LOUD };
            let step = &mut pairs[at * STEP..end];
            let (from, to) = self.gain.go(goal, 1, 40);
            // Kommt etwas Lautes ohne Vorwarnung, wird davon nichts angehoben.
            apply(step, (if top(step) > Self::LOUD { to } else { from }, to));
        }
    }
}

/// Nimmt lauten Knallen die Spitze. Ein Stück lang sieht es voraus, so ist die Verstärkung schon unten, bevor der Knall kommt.
pub struct Bangs {
    gain: Gain,
    /// So viele Schritte bleibt sie noch unten.
    hold: u32,
    low: i64,
}
impl Bangs {
    pub const NEW: Bangs = Bangs { gain: Gain(ONE), hold: 0, low: ONE };
    /// Darüber bleibt vom Mehr nur ein Viertel.
    const MOST: i64 = 12_000;
    pub fn run(&mut self, pairs: &mut [Pair]) {
        let count = pairs.len().div_ceil(STEP);
        for at in 0..count {
            let top = top(ahead(pairs, at));
            let goal = if top > Self::MOST { (Self::MOST + (top - Self::MOST) / 4) * ONE / top } else { ONE };
            if goal <= self.low || self.hold == 0 {
                (self.low, self.hold) = (goal, 30);
            } else {
                self.hold -= 1;
            }
            let gain = self.gain.go(self.low, 1, 120);
            let end = ((at + 1) * STEP).min(pairs.len());
            apply(&mut pairs[at * STEP..end], gain);
        }
    }
}

#[cfg(test)]
mod tests;
