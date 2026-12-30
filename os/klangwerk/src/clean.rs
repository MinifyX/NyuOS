// SPDX-License-Identifier: GPL-2.0-or-later
//! Nimmt gleichmäßiges Rauschen weg. Der Ton wird in kurze Stücke zerlegt, jedes in seine Höhen. Was in einer Höhe nicht lauter ist als in
//! den stillen Stellen, wird leiser. Dazu fällt Brummen unter 60 Hz weg.
use crate::{root, Pair, RATE};
use alloc::{vec, vec::Vec};
use core::f64::consts::PI;

pub const WIDE: usize = 1024;
const STEP: usize = WIDE / 4;
const HALF: usize = WIDE / 2 + 1;

/// Sinus eines Winkels zwischen -π und π
fn sine(angle: f64) -> f64 {
    let angle = if angle > PI / 2.0 { PI - angle } else if angle < -PI / 2.0 { -PI - angle } else { angle };
    let square = angle * angle;
    angle * (1.0 - square / 6.0 * (1.0 - square / 20.0 * (1.0 - square / 42.0 * (1.0 - square / 72.0 * (1.0 - square / 110.0 * (1.0 - square / 156.0))))))
}
fn cosine(angle: f64) -> f64 {
    sine(if angle > PI / 2.0 { PI / 2.0 - angle } else { PI / 2.0 - angle.max(-PI / 2.0) })
}

/// Tabellen für die Zerlegung
struct Parts {
    /// Kosinus und Sinus für jeden Schritt einer Runde
    turns: Vec<[f32; 2]>,
    /// Weich an- und absteigendes Fenster. Hin und zurück mal genommen ergeben vier davon übereinander 1,5.
    window: Vec<f32>,
}
impl Parts {
    fn new() -> Self {
        let turns: Vec<[f32; 2]> = (0..WIDE / 2).map(|at| {
            let angle = PI * at as f64 / (WIDE / 2) as f64;
            [cosine(angle) as f32, -sine(angle) as f32]
        }).collect();
        let window = (0..WIDE).map(|at| {
            let turn = turns[at % (WIDE / 2)][0] * if at < WIDE / 2 { 1.0 } else { -1.0 };
            (1.0 - turn) / 2.0
        }).collect();
        Parts { turns, window }
    }
    /// Zerlegt an Ort und Stelle, mit `back` setzt es wieder zusammen. Links steht im einen, rechts im anderen Teil der Zahlen.
    fn turn(&self, values: &mut [Pair], back: bool) {
        let mut other = 0;
        for at in 1..WIDE {
            let mut bit = WIDE / 2;
            while other & bit != 0 {
                other ^= bit;
                bit /= 2;
            }
            other |= bit;
            if at < other {
                values.swap(at, other);
            }
        }
        let mut long = 2;
        while long <= WIDE {
            for block in values.chunks_mut(long) {
                let (first, second) = block.split_at_mut(long / 2);
                for (at, (one, two)) in first.iter_mut().zip(second).enumerate() {
                    let [cos, sin] = self.turns[at * WIDE / long];
                    let sin = if back { -sin } else { sin };
                    let turned = [two[0] * cos - two[1] * sin, two[0] * sin + two[1] * cos];
                    (*one, *two) = ([one[0] + turned[0], one[1] + turned[1]], [one[0] - turned[0], one[1] - turned[1]]);
                }
            }
            long *= 2;
        }
    }
}
/// Beide Seiten zusammen: wie stark diese Höhe ist
fn power(values: &[Pair], at: usize) -> f32 {
    let (one, two) = (values[at], values[(WIDE - at) % WIDE]);
    (one[0] * one[0] + one[1] * one[1] + two[0] * two[0] + two[1] * two[1]) / 2.0
}

pub struct Noise {
    parts: Parts,
    /// Stärke des Rauschens je Höhe
    usual: Vec<f32>,
}
impl Noise {
    /// Aus Stücken, in denen nur Rauschen ist
    pub fn learn(pairs: &[Pair], starts: impl Iterator<Item = usize>) -> Option<Noise> {
        let (parts, mut usual, mut count) = (Parts::new(), vec![0.0f32; HALF], 0);
        for start in starts.take(200) {
            let mut values: Vec<Pair> = pairs.get(start..start + WIDE)?.iter().zip(&parts.window).map(|(pair, part)| pair.map(|value| value * part)).collect();
            parts.turn(&mut values, false);
            usual.iter_mut().enumerate().for_each(|(at, usual)| *usual += power(&values, at));
            count += 1;
        }
        if count == 0 {
            return None;
        }
        usual.iter_mut().for_each(|usual| *usual /= count as f32);
        Some(Noise { parts, usual })
    }
    /// `strength` bis 1
    pub fn take_from(&self, pairs: &mut [Pair], strength: f32) {
        let mut long = vec![[0.0f32; 2]; pairs.len() + 2 * WIDE];
        long[WIDE..WIDE + pairs.len()].copy_from_slice(pairs);
        let (mut out, mut kept, mut values) = (vec![[0.0f32; 2]; long.len()], vec![1.0f32; HALF], vec![[0.0f32; 2]; WIDE]);
        // Einzelne Töne im Rauschen schwanken, deshalb zählt es erst deutlich darüber.
        let (over, least) = (2.0 + 5.0 * strength, 1.0 - 0.98 * strength);
        for start in (0..=long.len() - WIDE).step_by(STEP) {
            values.iter_mut().zip(&long[start..]).zip(&self.parts.window).for_each(|((value, pair), part)| *value = pair.map(|one| one * part));
            self.parts.turn(&mut values, false);
            let gains: Vec<f32> = (0..HALF).map(|at| {
                let own = power(&values, at);
                if own <= 0.0 { least } else { root((1.0 - over * self.usual[at] / own).max(0.0)).max(least) }
            }).collect();
            for at in 0..HALF {
                // Nachbarn mitteln, sonst klimpert der Rest. Aufmachen geht sofort, zumachen langsam.
                let near = &gains[at.saturating_sub(2)..(at + 3).min(HALF)];
                let gain = near.iter().sum::<f32>() / near.len() as f32;
                kept[at] = gain.max(kept[at] * 0.8);
                values[at] = values[at].map(|value| value * kept[at]);
                if at > 0 && at < WIDE / 2 {
                    values[WIDE - at] = values[WIDE - at].map(|value| value * kept[at]);
                }
            }
            self.parts.turn(&mut values, true);
            out[start..start + WIDE].iter_mut().zip(&values).zip(&self.parts.window).for_each(|((sum, value), part)| *sum = [0, 1].map(|side| sum[side] + value[side] * part / (WIDE as f32 * 1.5)));
        }
        pairs.copy_from_slice(&out[WIDE..WIDE + pairs.len()]);
    }
}
/// Alles unter etwa 60 Hz: Brummen vom Netz und Griffe ans Mikrofon
pub fn hum(pairs: &mut [Pair]) {
    let keep = 1.0 - (2.0 * PI * 60.0 / RATE as f64) as f32;
    for _ in 0..2 {
        let (mut last, mut out) = ([0.0f32; 2], [0.0f32; 2]);
        for pair in pairs.iter_mut() {
            out = [0, 1].map(|side| keep * (out[side] + pair[side] - last[side]));
            (last, *pair) = (*pair, out);
        }
    }
}
