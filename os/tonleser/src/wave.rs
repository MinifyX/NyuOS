// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest WAV: ganze Zahlen mit 8 bis 32 Bit, Kommazahlen mit 32 und 64.
use crate::{Pair, Reading, Source};
use alloc::vec::Vec;

pub struct Wave<'a> {
    data: &'a [u8],
    about: Reading,
    wide: usize,
    /// Kommazahlen
    real: bool,
    at: u64,
}
fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
/// Die Teile einer RIFF-Datei mit ihrem Namen
pub(crate) fn parts(data: &[u8]) -> impl Iterator<Item = (&[u8], &[u8])> {
    let mut at = 12usize;
    core::iter::from_fn(move || {
        let (name, long) = (data.get(at..at + 4)?, number(data, at + 4)? as usize);
        let from = at + 8;
        let body = &data[from..from.saturating_add(long).min(data.len())];
        at = from.checked_add(long)?.checked_add(long & 1)?;
        Some((name, body))
    })
}
impl<'a> Wave<'a> {
    pub fn open(data: &'a [u8]) -> Option<Self> {
        if data.get(8..12)? != b"WAVE" {
            return None;
        }
        let format = parts(data).find(|one| one.0 == b"fmt ")?.1;
        let sound = parts(data).find(|one| one.0 == b"data")?.1;
        let short = |at: usize| Some(usize::from(u16::from_le_bytes(format.get(at..at + 2)?.try_into().ok()?)));
        let (mut kind, channels, rate, wide) = (short(0)?, short(2)?, number(format, 4)?, short(14)?);
        if kind == 0xfffe {
            kind = short(24)?;
        }
        let real = match (kind, wide) { (1, 8 | 16 | 24 | 32) => false, (3, 32 | 64) => true, _ => return None };
        if !(1..=8).contains(&channels) || !(4000..=768_000).contains(&rate) {
            return None;
        }
        let wide = wide / 8;
        Some(Wave { data: sound, about: Reading { rate, channels, length: (sound.len() / (wide * channels)) as u64 }, wide, real, at: 0 })
    }
}
impl Source for Wave<'_> {
    fn about(&self) -> Reading {
        self.about
    }
    fn more(&mut self, out: &mut Vec<Pair>) -> bool {
        let count = (self.about.length - self.at).min(4096) as usize;
        let step = self.wide * self.about.channels;
        let from = self.at as usize * step;
        out.extend(self.data[from..from + count * step].chunks_exact(step).map(|all| {
            let mut values = [0.0; 8];
            for (value, one) in values.iter_mut().zip(all.chunks_exact(self.wide)) {
                *value = match *one {
                    [a] => (f32::from(a) - 128.0) / 128.0,
                    [a, b] => f32::from(i16::from_le_bytes([a, b])) / 32_768.0,
                    [a, b, c] => i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0,
                    [a, b, c, d] if self.real => sane(f32::from_le_bytes([a, b, c, d])),
                    [a, b, c, d] => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
                    [a, b, c, d, e, f, g, h] => sane(f64::from_le_bytes([a, b, c, d, e, f, g, h]) as f32),
                    _ => 0.0,
                };
            }
            crate::mixed(&values[..self.about.channels])
        }));
        self.at += count as u64;
        count > 0
    }
    fn seek(&mut self, to: u64) {
        self.at = to.min(self.about.length);
    }
}
fn sane(value: f32) -> f32 {
    if value.is_finite() { value.clamp(-4.0, 4.0) } else { 0.0 }
}
