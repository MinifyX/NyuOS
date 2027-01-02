// SPDX-License-Identifier: GPL-2.0-or-later
//! Von jeder Form, die Programme liefern, zu Paaren mit 48000 Hertz und 16 Bit, und für das Mikrofon zurück
use super::math::sin;
use alloc::{vec, vec::Vec};
use core::f64::consts::PI;
use nt::sound::SOUND_RATE;

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Format {
    pub channels: u16,
    pub rate: u32,
    pub bits: u16,
    pub float: bool,
}
const PCM: u16 = 1;
const FLOAT: u16 = 3;
const EXTENSIBLE: u16 = 0xfffe;
/// Ende der Kennung einer Form in WAVEFORMATEXTENSIBLE, davor steht ihre Nummer
const KIND_END: [u8; 14] = [0, 0, 0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71];
impl Format {
    pub const MIX: Self = Format { channels: 2, rate: SOUND_RATE, bits: 32, float: true };
    /// WAVEFORMATEX, wie es ein Programm übergibt. `None`: damit kann hier niemand etwas anfangen.
    pub unsafe fn read(at: *const u8) -> Option<Self> {
        if at.is_null() {
            return None;
        }
        let half = |offset: usize| at.add(offset).cast::<u16>().read_unaligned();
        let (mut tag, channels, rate, align, bits) = (half(0), half(2), at.add(4).cast::<u32>().read_unaligned(), half(12), half(14));
        if tag == EXTENSIBLE {
            if half(16) < 22 || at.add(26).cast::<[u8; 14]>().read_unaligned() != KIND_END {
                return None;
            }
            tag = half(24);
        }
        let fits = match tag {
            PCM => matches!(bits, 8 | 16 | 24 | 32),
            FLOAT => matches!(bits, 32 | 64),
            _ => false,
        };
        let format = Format { channels, rate, bits, float: tag == FLOAT };
        (fits && (1..=8).contains(&channels) && (4000..=384_000).contains(&rate) && usize::from(align) == format.frame()).then_some(format)
    }
    /// WAVEFORMATEXTENSIBLE dazu
    pub fn write(self) -> [u8; 40] {
        let mut out = [0; 40];
        let align = self.frame() as u16;
        let mask = match self.channels {
            1 => 4u32,
            4 => 0x33,
            6 => 0x3f,
            8 => 0x63f,
            count => (1 << count) - 1,
        };
        let parts: [(usize, &[u8]); 11] = [(0, &EXTENSIBLE.to_le_bytes()), (2, &self.channels.to_le_bytes()), (4, &self.rate.to_le_bytes()),
            (8, &(self.rate * u32::from(align)).to_le_bytes()), (12, &align.to_le_bytes()), (14, &self.bits.to_le_bytes()), (16, &22u16.to_le_bytes()),
            (18, &self.bits.to_le_bytes()), (20, &mask.to_le_bytes()), (24, &if self.float { FLOAT } else { PCM }.to_le_bytes()), (26, &KIND_END)];
        for (at, bytes) in parts {
            out[at..at + bytes.len()].copy_from_slice(bytes);
        }
        out
    }
    /// Bytes je Bild
    pub fn frame(self) -> usize {
        usize::from(self.channels) * usize::from(self.bits / 8)
    }
    pub fn silence(self) -> u8 {
        if self.bits == 8 { 0x80 } else { 0 }
    }
}

/// So viele Werte zählen beim Ändern der Rate je Seite mit.
const HALF: usize = 16;
const TAPS: usize = 2 * HALF;
/// So viele Zwischenstellen sind vorberechnet, dazwischen zählt die gerade Linie.
const STEPS: usize = 256;
/// Ändert die Rate.
struct Turner {
    from: u32,
    to: u32,
    /// Gewichte je Zwischenstelle, leer bei gleicher Rate
    weights: Vec<[f32; TAPS]>,
    /// Was noch gebraucht wird, und wo dazwischen das nächste Paar liegt, in Teilen des Abstands, ein ganzer ist `to`
    old: Vec<[f32; 2]>,
    between: u32,
}
/// Vom Programm zum Kernel
pub struct Converter {
    format: Format,
    turner: Turner,
}
impl Converter {
    pub fn new(format: Format) -> Self {
        Converter { format, turner: Turner::new(format.rate, SOUND_RATE) }
    }
    pub fn convert(&mut self, bytes: &[u8]) -> Vec<[i16; 2]> {
        let format = self.format;
        self.turner.turn(bytes.chunks_exact(format.frame()).map(|frame| down(frame, format)), |pair| pair.map(short))
    }
    /// From now on the values come at another rate, without a gap in between.
    pub fn set_rate(&mut self, rate: u32) {
        self.format.rate = rate;
        self.turner.set_rate(rate);
    }
}
/// Vom Kernel zum Programm
pub struct Giver {
    format: Format,
    turner: Turner,
}
impl Giver {
    pub fn new(format: Format) -> Self {
        Giver { format, turner: Turner::new(SOUND_RATE, format.rate) }
    }
    /// Hängt die Paare in der Form des Programms an.
    pub fn convert(&mut self, pairs: &[[i16; 2]], out: &mut Vec<u8>) {
        let format = self.format;
        for pair in self.turner.turn(pairs.iter().map(|pair| pair.map(|side| f32::from(side) / 32768.0)), |pair| pair) {
            up(pair, format, out);
        }
    }
}
impl Turner {
    fn new(from: u32, to: u32) -> Self {
        let same = from == to;
        Turner { from, to, weights: if same { Vec::new() } else { weights(from, to) }, old: if same { Vec::new() } else { vec![[0.0; 2]; HALF] }, between: 0 }
    }
    fn set_rate(&mut self, from: u32) {
        if self.from == from {
            return;
        }
        if self.weights.is_empty() {
            self.old = vec![[0.0; 2]; HALF];
        }
        (self.from, self.weights) = (from, weights(from, self.to));
    }
    fn turn<T>(&mut self, pairs: impl Iterator<Item = [f32; 2]>, form: impl Fn([f32; 2]) -> T) -> Vec<T> {
        if self.weights.is_empty() {
            return pairs.map(form).collect();
        }
        self.old.extend(pairs);
        let (mut at, mut out) = (0, Vec::with_capacity(self.old.len() * self.to as usize / self.from as usize + 1));
        while at + TAPS <= self.old.len() {
            let place = self.between as f32 * STEPS as f32 / self.to as f32;
            let (step, rest) = (place as usize, place - place as usize as f32);
            let mut sum = [0f32; 2];
            for ((pair, one), next) in self.old[at..at + TAPS].iter().zip(&self.weights[step]).zip(&self.weights[step + 1]) {
                let weight = one + (next - one) * rest;
                sum[0] += pair[0] * weight;
                sum[1] += pair[1] * weight;
            }
            out.push(form(sum));
            self.between += self.from;
            at += (self.between / self.to) as usize;
            self.between %= self.to;
        }
        // Bei sehr hohen Raten kann der nächste Schritt schon hinter dem Vorhandenen liegen.
        let done = at.min(self.old.len());
        self.old.drain(..done);
        self.between += (at - done) as u32 * self.to;
        out
    }
}
fn weights(from: u32, to: u32) -> Vec<[f32; TAPS]> {
    // Was über der halben kleineren Rate liegt, muss weg, sonst klingt es falsch mit.
    let edge = f64::from(to.min(from)) / f64::from(from) * 0.94;
    (0..=STEPS).map(|step| {
        let shift = step as f64 / STEPS as f64;
        let all: [f64; TAPS] = core::array::from_fn(|at| {
            let x = at as f64 - (HALF - 1) as f64 - shift;
            let window = x / HALF as f64;
            if window.abs() >= 1.0 {
                return 0.0;
            }
            // Blackman: cos(x) = sin(x + π/2)
            let window = 0.42 + 0.5 * sin(PI * window + PI / 2.0) + 0.08 * sin(2.0 * PI * window + PI / 2.0);
            let wave = if x.abs() < 1e-9 { edge } else { sin(PI * x * edge) / (PI * x) };
            wave * window
        });
        let sum: f64 = all.iter().sum();
        all.map(|weight| (weight / sum) as f32)
    }).collect()
}
fn short(value: f32) -> i16 {
    let value = value * 32768.0;
    (value + if value < 0.0 { -0.5 } else { 0.5 }) as i16
}
/// Zwei Kanäle auf alle: Mit nur einem hört er beide Seiten, weitere bleiben still.
fn up(pair: [f32; 2], format: Format, out: &mut Vec<u8>) {
    for channel in 0..usize::from(format.channels) {
        let value = match (format.channels, channel) {
            (1, _) => (pair[0] + pair[1]) / 2.0,
            (_, 0 | 1) => pair[channel],
            _ => 0.0,
        };
        let whole = |full: f64| {
            let value = (f64::from(value) * full).clamp(-full, full - 1.0);
            (value + if value < 0.0 { -0.5 } else { 0.5 }) as i32
        };
        match (format.float, format.bits) {
            (true, 32) => out.extend(value.to_le_bytes()),
            (true, _) => out.extend(f64::from(value).to_le_bytes()),
            (_, 8) => out.push((whole(128.0) + 128) as u8),
            (_, 16) => out.extend((whole(32768.0) as i16).to_le_bytes()),
            (_, 24) => out.extend(&whole(8_388_608.0).to_le_bytes()[..3]),
            _ => out.extend(whole(2_147_483_648.0).to_le_bytes()),
        }
    }
}
/// Alle Kanäle auf zwei. Reihenfolge wie bei Windows: vorn links und rechts, Mitte, Tiefton, hinten, Seite
fn down(frame: &[u8], format: Format) -> [f32; 2] {
    const SIDE: f32 = 0.707;
    let value = |at: usize| {
        let size = usize::from(format.bits / 8);
        let bytes = &frame[at * size..(at + 1) * size];
        match (format.float, bytes) {
            (true, &[a, b, c, d]) => f32::from_le_bytes([a, b, c, d]),
            (true, &[a, b, c, d, e, f, g, h]) => f64::from_le_bytes([a, b, c, d, e, f, g, h]) as f32,
            (_, &[a]) => (f32::from(a) - 128.0) / 128.0,
            (_, &[a, b]) => f32::from(i16::from_le_bytes([a, b])) / 32768.0,
            (_, &[a, b, c]) => i32::from_le_bytes([0, a, b, c]) as f32 / 2_147_483_648.0,
            (_, &[a, b, c, d]) => i32::from_le_bytes([a, b, c, d]) as f32 / 2_147_483_648.0,
            _ => 0.0,
        }
    };
    let count = usize::from(format.channels);
    match count {
        1 => [value(0); 2],
        2 => [value(0), value(1)],
        _ => {
            let mut sum = [value(0), value(1)];
            for at in 2..count {
                let (value, left, right) = (value(at) * SIDE, matches!((count, at), (4, 2) | (5, 3) | (6.., 4 | 6)), matches!((count, at), (4, 3) | (5, 4) | (6.., 5 | 7)));
                // Tiefton lassen auch andere weg, kleine Lautsprecher können ihn ohnehin nicht.
                if count >= 6 && at == 3 {
                    continue;
                }
                sum[0] += if right { 0.0 } else { value };
                sum[1] += if left { 0.0 } else { value };
            }
            sum.map(|side| side * SIDE)
        }
    }
}
