// SPDX-License-Identifier: GPL-2.0-or-later
//! Von Tonhöhen zurück zur Zeit: die umgekehrte MDCT, mit der Vorbis und Opus arbeiten.
use crate::math;
use alloc::{vec, vec::Vec};

type Point = (f32, f32);
fn times(a: Point, b: Point) -> Point {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}
pub struct Turn {
    /// So viele Höhen, doppelt so viele Werte in der Zeit
    count: usize,
    /// Drehung davor und danach
    twist: Vec<Point>,
    circle: Vec<Point>,
    before: Vec<Point>,
    after: Vec<Point>,
}
impl Turn {
    /// `count` ist gerade und besteht sonst nur aus kleinen Teilern.
    pub fn new(count: usize) -> Turn {
        let half = count / 2;
        let point = |angle: f64| (math::cos(angle) as f32, -math::sin(angle) as f32);
        Turn { count, twist: (0..half).map(|i| point(math::PI * (8 * i + 1) as f64 / (8 * count) as f64)).collect(), circle: (0..half).map(|i| point(2.0 * math::PI * i as f64 / half as f64)).collect(),
            before: vec![(0.0, 0.0); half], after: vec![(0.0, 0.0); half] }
    }
    /// Die Mitte des Ergebnisses. `y[n]` ist die Summe über `lines[at + k * step] * cos(π / count * (n + ½) * (k + ½))`.
    pub fn half(&mut self, lines: &[f32], at: usize, step: usize, out: &mut [f32]) {
        let (count, half) = (self.count, self.count / 2);
        for (i, (own, &twist)) in self.before.iter_mut().zip(&self.twist).enumerate() {
            *own = times((lines[at + 2 * i * step], lines[at + (count - 1 - 2 * i) * step]), twist);
        }
        waves(&self.before, 0, 1, &mut self.after, &self.circle);
        for i in 0..half {
            let (a, b) = times(self.after[i], self.twist[i]);
            out[2 * i] = a;
            out[count - 1 - 2 * i] = -b;
        }
    }
}
/// Schnelle Fourier-Transformation für Längen aus 2, 3, 4 und 5
fn waves(from: &[Point], at: usize, step: usize, out: &mut [Point], circle: &[Point]) {
    let count = out.len();
    if count == 1 {
        out[0] = from[at];
        return;
    }
    let way = [4, 2, 3, 5].into_iter().find(|way| count % way == 0).unwrap_or(count);
    let own = count / way;
    for (i, part) in out.chunks_exact_mut(own).enumerate() {
        waves(from, at + i * step, step * way, part, circle);
    }
    let add = |a: Point, b: Point| (a.0 + b.0, a.1 + b.1);
    let less = |a: Point, b: Point| (a.0 - b.0, a.1 - b.1);
    for i in 0..own {
        let part = |k: usize| times(out[i + k * own], circle[i * k * step]);
        match way {
            2 => {
                let (a, b) = (out[i], part(1));
                (out[i], out[i + own]) = (add(a, b), less(a, b));
            }
            4 => {
                let (a, b, c, d) = (out[i], part(1), part(2), part(3));
                let (e, f, g, h) = (add(a, c), less(a, c), add(b, d), less(b, d));
                out[i] = add(e, g);
                out[i + own] = (f.0 + h.1, f.1 - h.0);
                out[i + 2 * own] = less(e, g);
                out[i + 3 * own] = (f.0 - h.1, f.1 + h.0);
            }
            _ => {
                let mut all = [(0.0, 0.0); 5];
                (0..way).for_each(|k| all[k] = part(k));
                for to in 0..way {
                    out[i + to * own] = (1..way).fold(all[0], |sum, k| add(sum, times(all[k], circle[k * to % way * own * step])));
                }
            }
        }
    }
}
#[cfg(test)]
#[test]
fn like_the_long_way() {
    for count in [2, 4, 32, 128, 120, 240, 480, 960, 1024] {
        let lines: Vec<f32> = (0..count).map(|i| ((i * 7919 + 13) % 101) as f32 / 50.0 - 1.0).collect();
        let mut fast = vec![0.0; count];
        Turn::new(count).half(&lines, 0, 1, &mut fast);
        for (n, fast) in fast.iter().enumerate().step_by(7) {
            let slow: f64 = lines.iter().enumerate().map(|(k, &line)| f64::from(line) * math::cos(math::PI / count as f64 * (n as f64 + 0.5) * (k as f64 + 0.5))).sum();
            assert!((slow - f64::from(*fast)).abs() < 1e-3, "{count} {n}: {slow} {fast}");
        }
    }
}
