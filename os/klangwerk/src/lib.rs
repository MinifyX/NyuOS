// SPDX-License-Identifier: GPL-2.0-or-later
//! Macht aus irgendeiner Aufnahme einen Klang fürs System: suchen, zuschneiden, Rauschen weg, so laut wie die anderen, weiches Ende.
//!
//! Läuft im Programm, nicht im Kernel, deshalb darf hier mit Kommazahlen gerechnet werden. Die Aufnahme selbst wird nie verändert.
#![cfg_attr(not(test), no_std)]
extern crate alloc;

mod clean;
pub mod flac;
pub mod voice;
mod wave;
#[cfg(test)]
mod tests;

use alloc::vec::Vec;
use core::ops::Range;
pub use wave::write;

pub const RATE: usize = 48_000;
/// Länger darf eine Aufnahme nicht sein, in Paaren. Drei Minuten brauchen 70 MB.
pub const LONGEST: usize = 180 * RATE;
/// Länger wird kein Klang. So steht es auch im Kernel.
pub const LONGEST_SOUND: usize = klang::wave::LONGEST;
pub type Pair = [f32; 2];

/// In so langen Stücken wird gesucht: 5 ms
const STEP: usize = RATE / 200;
/// Was näher zusammenliegt, ist ein Klang, etwa Druck und Loslassen beim Auslöser. In Stücken
const NEAR: usize = 70;
/// So viel bleibt davor und danach stehen.
const BEFORE: usize = 2;
const AFTER: usize = 14;
/// So laut sind die Klänge von NyuOS im Mittel und höchstens.
const LOUD: f32 = 0.085;
const TOP: f32 = 0.8;
/// Über diese Zeit wird es am Anfang laut, damit nichts knackt.
const RISES: usize = RATE / 500;

pub(crate) fn root(value: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
    #[cfg(target_arch = "x86")]
    use core::arch::x86::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
    // SAFETY: SSE hat jeder Prozessor, für den hier übersetzt wird.
    #[allow(unused_unsafe)]
    unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(value.max(0.0)))) }
}

/// Eine Aufnahme, wie sie in der Datei steht
#[derive(Default)]
pub struct Take {
    pub pairs: Vec<Pair>,
    /// Hier ist etwas zu hören, von vorn nach hinten.
    pub found: Vec<Range<usize>>,
    /// Das deutlichste davon
    pub best: usize,
    /// Höhe je Stück
    heights: Vec<f32>,
    /// So laut ist es, wenn nichts ist.
    floor: f32,
}
impl Take {
    /// `None`: keine Art, die NyuOS lesen kann, oder leer
    pub fn read(bytes: &[u8]) -> Option<Take> {
        let pairs = match bytes.get(..4)? {
            b"fLaC" => flac::read(bytes, LONGEST)?,
            _ => klang::wave::read_up_to(bytes, LONGEST)?,
        };
        Take::new(pairs.iter().map(|pair| pair.map(|value| f32::from(value) / 32_768.0)).collect())
    }
    pub fn new(pairs: Vec<Pair>) -> Option<Take> {
        if pairs.is_empty() {
            return None;
        }
        let heights: Vec<f32> = pairs.chunks(STEP).map(|part| root(part.iter().flatten().map(|value| value * value).sum::<f32>() / (2 * part.len()) as f32)).collect();
        let mut take = Take { pairs, heights, ..Take::default() };
        take.search();
        Some(take)
    }
    pub fn len(&self) -> usize {
        self.pairs.len()
    }
    pub fn is_empty(&self) -> bool {
        self.pairs.is_empty()
    }
    /// Sucht alles, was sich vom Rauschen abhebt.
    fn search(&mut self) {
        let mut sorted = self.heights.clone();
        sorted.sort_unstable_by(f32::total_cmp);
        let top = sorted[sorted.len() - 1];
        self.floor = sorted[sorted.len() / 5];
        // Ist fast alles laut, gibt es keine Pause, aus der man das Rauschen lernt.
        if self.floor > top / 4.0 {
            self.floor = 0.0;
        }
        let (on, off) = ((self.floor * 4.0).max(top * 0.06).max(0.0005), (self.floor * 1.8).max(top * 0.012).max(0.0002));
        let (mut parts, mut open): (Vec<Range<usize>>, Option<Range<usize>>) = (Vec::new(), None);
        for (at, &height) in self.heights.iter().enumerate() {
            match &mut open {
                None if height >= on => {
                    // Ein weicher Anfang liegt unter der Schwelle.
                    let mut from = at;
                    while from > 0 && at - from < 40 && self.heights[from - 1] >= off {
                        from -= 1;
                    }
                    open = Some(from..at + 1);
                }
                Some(part) if height >= off => part.end = at + 1,
                Some(part) if at - part.end >= 6 => {
                    parts.push(part.clone());
                    open = None;
                }
                _ => {}
            }
        }
        parts.extend(open);
        let mut joined: Vec<Range<usize>> = Vec::new();
        for part in parts {
            match joined.last_mut() {
                Some(last) if part.start < last.end + NEAR => last.end = part.end.max(last.end),
                _ => joined.push(part),
            }
        }
        let all = self.pairs.len();
        let power = |part: &Range<usize>| self.heights[part.clone()].iter().map(|height| height * height).sum::<f32>();
        // Winziges Knacken ist kein Klang, wenn es auch richtige gibt.
        let most = joined.iter().map(power).fold(0.0, f32::max);
        joined.retain(|part| power(part) * 400.0 >= most);
        self.best = (0..joined.len()).max_by(|&one, &two| power(&joined[one]).total_cmp(&power(&joined[two]))).unwrap_or(0);
        self.found = joined.iter().map(|part| part.start.saturating_sub(BEFORE) * STEP..((part.end + AFTER) * STEP).min(all)).collect();
        if self.found.is_empty() {
            self.found.push(0..all);
        }
        for part in &mut self.found {
            part.end = part.end.min(part.start + LONGEST_SOUND);
        }
    }
    /// Höchster Ausschlag in jedem von `count` gleich langen Teilen von `part`, für das Bild der Welle
    pub fn bars(&self, part: Range<usize>, count: usize) -> Vec<f32> {
        bars(&self.pairs[part.start.min(self.len())..part.end.min(self.len())], count)
    }
    /// Der fertige Klang aus diesem Teil
    pub fn cut(&self, part: Range<usize>, set: &Set) -> Vec<Pair> {
        let part = part.start.min(self.len())..part.end.min(self.len()).min(part.start + LONGEST_SOUND);
        if part.is_empty() {
            return Vec::new();
        }
        // Mit etwas Luft außen herum, damit das Säubern am Rand schon eingeschwungen ist.
        let air = part.start.saturating_sub(RATE / 5)..(part.end + RATE / 5).min(self.len());
        let mut pairs = self.pairs[air.clone()].to_vec();
        if set.clean > 0.0 {
            clean::hum(&mut pairs);
            if let Some(noise) = self.noise() {
                noise.take_from(&mut pairs, set.clean);
            }
        }
        let mut pairs = pairs[part.start - air.start..part.end - air.start].to_vec();
        level(&mut pairs, set.loud);
        let (rises, ends) = (RISES.min(pairs.len() / 4), ((set.ends * RATE as f32) as usize).clamp(RISES, pairs.len().max(RISES)));
        for (at, pair) in pairs.iter_mut().take(rises).enumerate() {
            *pair = pair.map(|value| value * at as f32 / rises as f32);
        }
        let from = pairs.len().saturating_sub(ends);
        for (at, pair) in pairs[from..].iter_mut().enumerate() {
            let left = 1.0 - (at + 1) as f32 / ends as f32;
            *pair = pair.map(|value| value * left.max(0.0) * left.max(0.0));
        }
        pairs
    }
    /// Lernt das Rauschen aus den stillen Stellen.
    fn noise(&self) -> Option<clean::Noise> {
        if self.floor == 0.0 {
            return None;
        }
        let quiet = |at: usize| self.heights[at] <= self.floor * 1.6;
        let count = clean::WIDE.div_ceil(STEP) + 1;
        let starts = (0..self.heights.len().saturating_sub(count)).step_by(count / 2).filter(|&at| (at..at + count).all(quiet)).map(|at| at * STEP);
        clean::Noise::learn(&self.pairs, starts)
    }
}
pub fn bars(pairs: &[Pair], count: usize) -> Vec<f32> {
    (0..count).map(|at| {
        let (from, to) = (at * pairs.len() / count, (at + 1) * pairs.len() / count);
        pairs[from..to.max(from + 1).min(pairs.len())].iter().flatten().fold(0.0f32, |top, value| top.max(value.max(-value)))
    }).collect()
}
/// Was sich im Editor ziehen lässt
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Set {
    /// Rauschen weg: 0 = bleibt, 1 = ganz stark
    pub clean: f32,
    /// 0 = wie in der Datei, 1 = so laut wie die anderen, 2 = doppelt so laut
    pub loud: f32,
    /// So lange klingt es aus, in Sekunden.
    pub ends: f32,
}
impl Set {
    pub const FIRST: Set = Set { clean: 0.7, loud: 1.0, ends: 0.2 };
}
/// Bringt den Klang auf die Lautstärke der anderen. Gemessen wird nur dort, wo etwas zu hören ist.
fn level(pairs: &mut [Pair], loud: f32) {
    let top = pairs.iter().flatten().fold(0.0f32, |top, value| top.max(value.max(-value)));
    if top < 0.0001 {
        return;
    }
    let powers: Vec<f32> = pairs.chunks(STEP).map(|part| part.iter().flatten().map(|value| value * value).sum::<f32>() / (2 * part.len()) as f32).collect();
    let most = powers.iter().copied().fold(0.0, f32::max);
    let (sum, count) = powers.iter().filter(|&&power| power * 100.0 >= most).fold((0.0, 0), |(sum, count), power| (sum + power, count + 1));
    let even = (LOUD / root(sum / count as f32)).min(TOP / top);
    let gain = if loud <= 1.0 { 1.0 + (even - 1.0) * loud } else { even * loud };
    let gain = gain.min(0.98 / top);
    pairs.iter_mut().for_each(|pair| *pair = pair.map(|value| value * gain));
}
