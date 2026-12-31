// SPDX-License-Identifier: GPL-2.0-or-later
//! Hört mit, was gerade aus den Boxen kommt: wie laut jede Höhe ist und wann der Bass schlägt. Davon leben die Bilder zur Musik.
use alloc::{vec, vec::Vec};
use tonleser::{math, Pair};

/// So viele Paare hört es auf einmal.
pub const LISTEN: usize = 2048;
const BANDS: usize = 64;
const LOWEST: f64 = 40.0;
const HIGHEST: f64 = 14_000.0;

pub struct Ear {
    circle: Vec<(f32, f32)>,
    window: Vec<f32>,
    levels: [f32; BANDS],
    slow: f32,
    beat: f32,
}
impl Default for Ear {
    fn default() -> Self {
        let turn = |i: usize, of: usize| 2.0 * math::PI * i as f64 / of as f64;
        Ear { circle: (0..LISTEN / 2).map(|i| (math::cos(turn(i, LISTEN)) as f32, -math::sin(turn(i, LISTEN)) as f32)).collect(),
            window: (0..LISTEN).map(|i| (0.5 - 0.5 * math::cos(turn(i, LISTEN))) as f32).collect(), levels: [0.0; BANDS], slow: 0.0, beat: 0.0 }
    }
}
impl Ear {
    /// Hört nichts, sieht aber nach Musik aus.
    pub fn still() -> Ear {
        let mut ear = Ear::default();
        for (i, level) in ear.levels.iter_mut().enumerate() {
            let at = i as f64 / BANDS as f64;
            *level = (0.45 + 0.3 * math::sin(at * 19.0) * math::cos(at * 7.0) - 0.2 * at).clamp(0.1, 1.0) as f32;
        }
        ear
    }
    /// Lautstärke jeder Frequenz, eine Schwingung bei voller Lautstärke ergibt 1
    fn strengths(&self, sound: &[Pair]) -> Vec<f32> {
        let mut now = vec![(0.0f32, 0.0f32); LISTEN];
        for (i, pair) in sound.iter().take(LISTEN).enumerate() {
            now[i.reverse_bits() >> (usize::BITS - LISTEN.trailing_zeros())].0 = (pair[0] + pair[1]) * 0.5 * self.window[i];
        }
        let mut half = 1;
        while half < LISTEN {
            let step = LISTEN / 2 / half;
            for block in now.chunks_exact_mut(2 * half) {
                let (low, high) = block.split_at_mut(half);
                for (i, (a, b)) in low.iter_mut().zip(high).enumerate() {
                    let (c, s) = self.circle[i * step];
                    let turned = (b.0 * c - b.1 * s, b.0 * s + b.1 * c);
                    *b = (a.0 - turned.0, a.1 - turned.1);
                    *a = (a.0 + turned.0, a.1 + turned.1);
                }
            }
            half *= 2;
        }
        // Das Fenster nimmt die Hälfte weg, die andere Hälfte liegt bei den negativen Frequenzen.
        now[..LISTEN / 2].iter().map(|one| math::root(one.0 * one.0 + one.1 * one.1) * 4.0 / LISTEN as f32).collect()
    }
    /// `soft` von 0 bis 1: wie träge alles folgt. `gone` = so viele Millisekunden seit dem letzten Mal. Ohne Ton sinkt alles.
    pub fn hear(&mut self, sound: &[Pair], rate: u32, soft: f32, gone: u64) {
        let strengths = if sound.len() < LISTEN { Vec::new() } else { self.strengths(sound) };
        let part = |millis: f32| 1.0 - math::exp(f64::from(-(gone.min(200) as f32) / millis)) as f32;
        let (up, down) = (part(8.0 + 40.0 * soft), part(60.0 + 300.0 * soft));
        let wide = f64::from(rate.max(1)) / LISTEN as f64;
        let octaves = math::ln(HIGHEST / LOWEST) / core::f64::consts::LN_2;
        let at = |band: usize| LOWEST * math::exp(math::ln(HIGHEST / LOWEST) * band as f64 / BANDS as f64) / wide;
        for (i, level) in self.levels.iter_mut().enumerate() {
            let mut new = 0.0;
            if !strengths.is_empty() {
                let (from, to) = (at(i), at(i + 1));
                let (first, last) = (from as usize, (to as usize).min(strengths.len() - 2));
                let most = if last > first + 1 { strengths[first + 1..=last].iter().fold(0.0f32, |a, &b| a.max(b)) } else {
                    let rest = (from - first as f64) as f32;
                    strengths.get(first..first + 2).map_or(0.0, |two| two[0] * (1.0 - rest) + two[1] * rest)
                };
                // Hohe Töne sind in Musik viel leiser, wirken aber genauso laut.
                let loud = 20.0 * math::ln(f64::from(most) + 1e-7) / core::f64::consts::LN_10 + 2.8 * octaves * i as f64 / BANDS as f64;
                new = ((loud + 52.0) / 46.0).clamp(0.0, 1.0) as f32;
            }
            *level += (new - *level) * if new > *level { up } else { down };
        }
        let bass = self.levels[..9].iter().sum::<f32>() / 9.0;
        self.beat = (self.beat * (1.0 - part(170.0))).max(((bass - self.slow) * 4.5).clamp(0.0, 1.0));
        self.slow += (bass - self.slow) * part(260.0);
    }
    /// Lautstärke bei dieser Höhe, 0 ganz tief, 1 ganz hoch
    pub fn at(&self, place: f32) -> f32 {
        let place = place.clamp(0.0, 1.0) * (BANDS - 1) as f32;
        let (low, rest) = (place as usize, place - place as usize as f32);
        // Etwas nach den Seiten verteilt, sonst zittern einzelne Zacken.
        let near = |at: usize| (self.levels[at.saturating_sub(1)] + 2.0 * self.levels[at] + self.levels[(at + 1).min(BANDS - 1)]) / 4.0;
        near(low) * (1.0 - rest) + near((low + 1).min(BANDS - 1)) * rest
    }
    /// 1 beim Schlag, danach schnell weniger
    pub fn beat(&self) -> f32 {
        self.beat
    }
    pub fn is_calm(&self) -> bool {
        self.beat < 0.004 && self.levels.iter().all(|&level| level < 0.004)
    }
}
