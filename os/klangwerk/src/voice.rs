// SPDX-License-Identifier: GPL-2.0-or-later
//! What the page for the sound of the microphone has to know: which curve the filters make, how a voice is made up, and which curve would suit it.
//!
//! Everything that is heard is worked out in `klang::mic`. Here is only what is shown and proposed.
use alloc::{string::String, vec, vec::Vec};
use core::f64::consts::{LN_2, PI, TAU};
use klang::mic::{Band, GateSet, Shape, BANDS, UNIT};

/// So many places across the picture, from the deepest to the highest pitch
pub const PLACES: usize = 64;
pub const DEEPEST: f64 = 50.0;
pub const HIGHEST: f64 = 16_000.0;
const SECOND: f64 = super::RATE as f64;
/// Of this many values one measurement is made.
pub const WINDOW: usize = 4096;
/// Quieter than this below the loudest is not shown.
pub const LEAST: f64 = -50.0;

/// Logarithm to the base 2 of something above 0
fn log2(value: f64) -> f64 {
    let bits = value.to_bits();
    let whole = (bits >> 52 & 0x7ff) as f64 - 1023.0;
    let rest = f64::from_bits(bits & 0xf_ffff_ffff_ffff | 1023 << 52);
    let part = (rest - 1.0) / (rest + 1.0);
    let (square, mut power, mut sum) = (part * part, part, 0.0);
    for at in 0..14 {
        sum += power / f64::from(2 * at + 1);
        power *= square;
    }
    whole + 2.0 * sum / LN_2
}
fn exp2(value: f64) -> f64 {
    let value = value.clamp(-1000.0, 1000.0);
    let whole = value as i64 - i64::from(value < 0.0);
    let part = (value - whole as f64) * LN_2;
    let (mut term, mut sum) = (1.0, 1.0);
    for at in 1..20 {
        term *= part / f64::from(at);
        sum += term;
    }
    sum * f64::from_bits(((whole + 1023) as u64) << 52)
}
/// Sine and cosine up to half a turn
fn around(angle: f64) -> (f64, f64) {
    let (mut term, mut sine, mut cosine) = (1.0, 0.0, 1.0);
    for at in 1..30 {
        term *= angle / f64::from(at);
        let signed = if at / 2 % 2 == 0 { term } else { -term };
        if at % 2 == 0 { cosine += signed } else { sine += signed }
    }
    (sine, cosine)
}
/// How many decibels a power is
fn decibel(power: f64) -> f64 {
    10.0 * log2(power.max(1e-30)) / log2(10.0)
}
fn power(decibel: f64) -> f64 {
    exp2(decibel / 10.0 * log2(10.0))
}
/// Pitch at a part of the width of the picture, 0 to 1, and back
pub fn hertz(part: f64) -> f64 {
    DEEPEST * exp2(part * log2(HIGHEST / DEEPEST))
}
pub fn part(hertz: f64) -> f64 {
    log2(hertz.max(1.0) / DEEPEST) / log2(HIGHEST / DEEPEST)
}
fn place(at: usize) -> f64 {
    hertz(at as f64 / (PLACES - 1) as f64)
}

/// What the filters do to each of these pitches, in decibels. It is taken from the numbers the filters run with, so the picture cannot lie.
pub fn heights(bands: &[Band; BANDS], pitches: impl Iterator<Item = f64>) -> Vec<f64> {
    let unit = UNIT as f64;
    let shapes = bands.map(|band| {
        let Shape { turn, damp, parts } = Shape::of(band, super::RATE as u32);
        (turn as f64 / unit, damp as f64 / unit, parts.map(|part| part as f64 / unit))
    });
    pitches.map(|hertz| {
        let (sine, cosine) = around(PI * hertz / SECOND);
        decibel(shapes.iter().map(|&(turn, damp, [whole, middle, deep])| {
            let way = sine / cosine / turn;
            let (real, other) = (1.0 - way * way, damp * way);
            let (up, across) = (whole * real + deep, whole * other + middle * way);
            (up * up + across * across) / (real * real + other * other)
        }).product())
    }).collect()
}

/// Average power around each place in up to `WINDOW` values, without a scale. With only the exact pitch, a voice would have holes between its overtones.
fn powers(sound: &[i16]) -> [f64; PLACES] {
    let sound = &sound[..sound.len().min(WINDOW)];
    let turns: Vec<(f64, f64)> = (0..WINDOW / 2).map(|at| around(TAU * at as f64 / WINDOW as f64)).collect();
    // It fades in and out, otherwise its ends would be heard at every pitch. Even numbers are in front of odd ones, and so on inside each half.
    let mut all = vec![(0.0, 0.0); WINDOW];
    for (at, &value) in sound.iter().enumerate() {
        let (half, place) = (WINDOW / 2, at * WINDOW / sound.len());
        let cosine = if place < half { turns[place].1 } else { -turns[place - half].1 };
        all[at.reverse_bits() >> (usize::BITS - WINDOW.trailing_zeros())].0 = f64::from(value) * (0.5 - 0.5 * cosine);
    }
    let mut long = 1;
    while long < WINDOW {
        for part in all.chunks_exact_mut(2 * long) {
            let (even, odd) = part.split_at_mut(long);
            for (at, (a, b)) in even.iter_mut().zip(odd).enumerate() {
                let (sine, cosine) = turns[at * (WINDOW / 2 / long)];
                let turned = (b.0 * cosine + b.1 * sine, b.1 * cosine - b.0 * sine);
                (*a, *b) = ((a.0 + turned.0, a.1 + turned.1), (a.0 - turned.0, a.1 - turned.1));
            }
        }
        long *= 2;
    }
    core::array::from_fn(|at| {
        let middle = place(at) * WINDOW as f64 / SECOND;
        // An eighth of an octave to both sides
        let (from, to) = ((middle / 1.0905) as usize, (middle * 1.0905) as usize + 1);
        let near = &all[from..=to.min(WINDOW / 2)];
        near.iter().map(|own| own.0 * own.0 + own.1 * own.1).sum::<f64>() / near.len() as f64
    })
}
fn smooth(powers: [f64; PLACES]) -> [f64; PLACES] {
    let raw = powers.map(|own| decibel(own + 1.0));
    core::array::from_fn(|at| {
        let near = &raw[at.saturating_sub(1)..(at + 2).min(PLACES)];
        near.iter().sum::<f64>() / near.len() as f64
    })
}
/// How a voice is made up
#[derive(Clone, PartialEq, Debug)]
pub struct Picture {
    /// Decibels below the top of the picture, at least `LEAST`
    pub heights: [f64; PLACES],
    /// The same without a limit, and where the top is
    raw: [f64; PLACES],
    top: f64,
}
impl Picture {
    /// `None`: too short or too quiet to say anything
    pub fn of(sound: &[i16]) -> Option<Picture> {
        let loudest = sound.iter().map(|value| value.unsigned_abs()).max().unwrap_or(0);
        if sound.len() < 4 * WINDOW || loudest < 100 {
            return None;
        }
        let (mut sum, mut from) = ([0.0; PLACES], 0);
        while from + WINDOW <= sound.len() {
            sum.iter_mut().zip(powers(&sound[from..])).for_each(|(sum, own)| *sum += own);
            from += 6_000;
        }
        let raw = smooth(sum);
        let top = raw.iter().copied().fold(f64::MIN, f64::max) + 4.0;
        // `now` compares a single measurement with the average of all.
        let count = decibel((from / 6_000) as f64);
        Some(Picture { heights: raw.map(|own| (own - top).max(LEAST)), raw: raw.map(|own| own - top), top: top - count })
    }
    /// The same scale for what is heard right now
    pub fn now(&self, sound: &[i16]) -> [f64; PLACES] {
        smooth(powers(sound)).map(|own| (own - self.top).clamp(LEAST, 0.0))
    }
    /// By how much the voice has to be turned down after this curve to be as loud as before. Otherwise the louder one would always seem the better one.
    pub fn balance(&self, bands: &[Band; BANDS]) -> f64 {
        let heights = heights(bands, (0..PLACES).map(place));
        // The places are as far apart as they look, so the higher ones stand for more.
        let (before, after) = self.raw.iter().zip(&heights).enumerate().fold((0.0, 0.0), |sum, (at, (own, height))| (sum.0 + place(at) * power(*own), sum.1 + place(at) * power(own + height)));
        exp2(log2(before / after) / 2.0).min(3.0)
    }
    /// A curve that brings this voice closer to what voices usually are, and what stood out, the most striking first
    pub fn suggest(&self) -> ([(i32, i32); 5], Vec<&'static str>) {
        let share = PITCHES.map(|pitch| {
            let near = (0..PLACES).filter(|&at| log2(place(at) / f64::from(pitch)).abs() < 0.5);
            let (sum, count) = near.fold((0.0, 0.0), |sum, at| (sum.0 + self.heights[at], sum.1 + 1.0));
            sum / f64::max(count, 1.0)
        });
        let off: [f64; 5] = core::array::from_fn(|at| USUAL[at] - share[at]);
        let middle = (off[1] + off[2] + off[3]) / 3.0;
        // Two thirds of the difference, in steps of half a decibel. At the ends there is often only noise left to raise.
        let gains: [i32; 5] = core::array::from_fn(|at| {
            let most = if at % 4 == 0 { 7.0 } else { 9.0 };
            let half = ((off[at] - middle) * 0.67).clamp(-most, most) * 2.0;
            (half + if half < 0.0 { -0.5 } else { 0.5 }) as i32 * 5
        });
        let mut found: Vec<(i32, &str)> = gains.iter().zip(FOUND).filter(|(gain, _)| gain.abs() >= 25).map(|(&gain, (little, much))| (gain.abs(), if gain > 0 { little } else { much })).collect();
        found.sort_by_key(|one| -one.0);
        (core::array::from_fn(|at| (PITCHES[at], gains[at])), found.into_iter().take(3).map(|one| one.1).collect())
    }
}
/// Where `suggest` puts the five points
const PITCHES: [i32; 5] = [130, 320, 720, 3_000, 7_500];
/// How strong a voice usually is there, in decibels. A rule of thumb: equally strong up to 500 Hz, then 9 dB less with every octave.
/// Around the first there is less, because below its own pitch a voice has nothing.
const USUAL: [f64; 5] = [-4.0, 0.0, -4.7, -23.3, -35.2];
/// What it is called when there is too little or too much
const FOUND: [(&str, &str); 5] = [("wenig Bass", "viel Bass"), ("dünn", "dröhnt"), ("hohl", "dumpf um 700 Hz"), ("undeutlich", "spitz"), ("wenig Höhen", "viel Zischen")];

/// Name and the five points of the curve in tenths of a decibel
pub const PRESETS: [(&str, [i32; 5]); 6] = [("Natürlich", [0; 5]), ("Warm", [50, 25, -10, 0, -15]), ("Klar", [-20, -30, 0, 40, 35]), ("Radio", [60, -20, -25, 45, 20]), ("Weniger Dröhnen", [-30, -60, -40, 10, 0]),
    ("Weniger Zischen", [0, 0, 0, -20, -80])];

/// How loud each of `count` equal parts of a recording is, the loudest is 1
pub fn waves(sound: &[i16], count: usize) -> Vec<f64> {
    let long = (sound.len() / count.max(1)).max(1);
    let mut all: Vec<f64> = sound.chunks(long).take(count).map(|part| super::root((part.iter().map(|&value| f64::from(value) * f64::from(value)).sum::<f64>() / part.len() as f64) as f32).into()).collect();
    all.resize(count, 0.0);
    let most = all.iter().copied().fold(1.0, f64::max);
    all.iter_mut().for_each(|own| *own /= most);
    all
}
/// From where a gate should open, after listening to the quiet room: 8 dB above what is there nearly all the time. A single knock does not count.
pub fn gate_above(quiet: &[i16]) -> i32 {
    let mut tops: Vec<u16> = quiet.chunks(480).map(|part| part.iter().map(|value| value.unsigned_abs()).max().unwrap_or(0)).collect();
    tops.sort_unstable();
    let usual = tops.get(tops.len() * 9 / 10).copied().unwrap_or(0).max(1);
    let height = 2.0 * decibel(f64::from(usual) / 32_768.0) + 8.0;
    ((height * 10.0) as i32).clamp(GateSet::OPEN[0], -100)
}
/// "+5 dB", "−1,5 dB" from tenths
pub fn gain_text(tenths: i32) -> String {
    let (whole, rest) = (tenths.abs() / 10, tenths.abs() % 10);
    let sign = if tenths > 0 { "+" } else if tenths < 0 { "−" } else { "" };
    if rest == 0 { alloc::format!("{sign}{whole} dB") } else { alloc::format!("{sign}{whole},{rest} dB") }
}
pub fn hertz_text(hertz: i32) -> String {
    match (hertz, (hertz + 50) / 100) {
        (..1_000, _) => alloc::format!("{hertz} Hz"),
        (..9_950, tenths) if tenths % 10 != 0 => alloc::format!("{},{} kHz", tenths / 10, tenths % 10),
        _ => alloc::format!("{} kHz", (hertz + 500) / 1_000),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use klang::mic::{Chain, Settings};

    fn voice(set: &Settings) -> Vec<i16> {
        // A hum with all its overtones, as strong as in a usual voice, and sent through a curve
        let mut pairs: Vec<[i32; 2]> = (0..96_000).map(|at| {
            let value: f64 = (1..100).map(|over| {
                let pitch = 120.0 * f64::from(over);
                (TAU * pitch * f64::from(at) / SECOND + f64::from(over * over)).sin() * (500.0 / pitch).min(1.0).powf(1.5)
            }).sum();
            [(value * 1_500.0) as i32; 2]
        }).collect();
        pairs.chunks_mut(480).scan(Chain::new(48_000, *set), |chain, piece| { chain.run(piece); Some(()) }).count();
        pairs.iter().map(|pair| pair[0].clamp(-32_768, 32_767) as i16).collect()
    }
    fn curve(gains: [i32; 5]) -> Settings {
        let mut set = Settings { on: true, ..Settings::NEW };
        set.bands[1..].iter_mut().zip(gains).for_each(|(band, gain)| band.gain = gain);
        set
    }
    fn strength(sound: &[i16]) -> f64 {
        sound[24_000..].iter().map(|&value| f64::from(value).powi(2)).sum::<f64>()
    }
    #[test]
    fn numbers_are_right() {
        for value in [1e-9, 0.3, 1.0, 1.999, 2.0, 1e12] {
            assert!((log2(value) - value.log2()).abs() < 1e-9 && (exp2(log2(value)) / value - 1.0).abs() < 1e-9, "{value}");
        }
        for angle in [0.0, 0.1, 1.5, PI, TAU / 2.5] {
            let (sine, cosine) = around(angle);
            assert!((sine - angle.sin()).abs() < 1e-9 && (cosine - angle.cos()).abs() < 1e-9);
        }
        assert!((hertz(1.0) - HIGHEST).abs() < 1e-6 && (part(hertz(0.37)) - 0.37).abs() < 1e-9 && part(DEEPEST).abs() < 1e-9);
    }
    /// What is drawn is what a tone really gains.
    #[test]
    fn the_drawn_curve_is_the_heard_one() {
        let mut set = curve([60, -20, -75, 45, 20]);
        (set.bands[0].hertz, set.bands[3].narrow) = (90, 300);
        for pitch in [60.0, 130.0, 500.0, 1_000.0, 3_000.0, 9_000.0, 15_000.0] {
            let mut pairs: Vec<[i32; 2]> = (0..48_000).map(|at| [(3_000.0 * (TAU * pitch * f64::from(at) / SECOND).sin()).round() as i32; 2]).collect();
            Chain::new(48_000, set).run(&mut pairs);
            let heard = 10.0 * (pairs[24_000..].iter().map(|pair| f64::from(pair[0]).powi(2)).sum::<f64>() / 24_000.0 / 4_500_000.0).log10();
            let drawn = heights(&set.bands, [pitch].into_iter())[0];
            assert!((heard - drawn).abs() < 0.1, "{pitch}: {heard} {drawn}");
        }
        assert!(heights(&Settings::NEW.bands, (0..PLACES).map(place)).iter().all(|height| height.abs() < 1e-6));
    }
    #[test]
    fn both_versions_are_equally_loud() {
        let plain = voice(&Settings::NEW);
        let picture = Picture::of(&plain).unwrap();
        for (name, gains) in PRESETS {
            let set = curve(gains);
            let less = picture.balance(&set.bands);
            let loud = 10.0 * (strength(&voice(&set)) * less * less / strength(&plain)).log10();
            assert!(loud.abs() < 1.5, "{name}: {loud}");
        }
    }
    #[test]
    fn suggests_the_opposite_of_what_is_wrong() {
        let fine = Picture::of(&voice(&Settings::NEW)).unwrap().suggest();
        assert!(fine.1.is_empty(), "{fine:?}");
        let (points, found) = Picture::of(&voice(&curve([-80, 0, 60, 0, -60]))).unwrap().suggest();
        assert!(points[0].1 > 20 && points[2].1 < -20 && points[4].1 > 15, "{points:?}");
        assert!(found.contains(&"wenig Bass") && found.contains(&"dumpf um 700 Hz"), "{found:?}");
        assert!(points.iter().all(|point| point.1 % 5 == 0));
        // From silence or a single click nothing can be told.
        assert!(Picture::of(&vec![0; 96_000]).is_none() && Picture::of(&vec![9_000; 100]).is_none() && Picture::of(&[]).is_none());
    }
    #[test]
    fn the_live_picture_fits_the_average() {
        let sound = voice(&Settings::NEW);
        let picture = Picture::of(&sound).unwrap();
        let now = picture.now(&sound[40_000..]);
        assert!(now.iter().zip(&picture.heights).all(|(a, b)| (a - b).abs() < 3.0), "{now:?}");
        assert!(picture.now(&[0; 4096]).iter().all(|&own| own == LEAST) && picture.now(&[]).iter().all(|&own| own == LEAST));
    }
    #[test]
    fn the_gate_lies_above_the_room() {
        let mut room: Vec<i16> = (0..48_000).map(|at| if at % 2 == 0 { 50 } else { -50 }).collect();
        // -56.3 dB, and 8 above that
        assert_eq!(gate_above(&room), -483);
        room[300] = 20_000;
        assert_eq!(gate_above(&room), -483);
        assert_eq!((gate_above(&[]), gate_above(&[i16::MIN; 4_800])), (-800, -100));
    }
    #[test]
    fn words_and_waves() {
        assert_eq!([50, -15, 0, 3].map(gain_text), ["+5 dB", "−1,5 dB", "0 dB", "+0,3 dB"]);
        assert_eq!([130, 999, 1_000, 3_460, 9_960, 15_400].map(hertz_text), ["130 Hz", "999 Hz", "1 kHz", "3,5 kHz", "10 kHz", "15 kHz"]);
        let all = waves(&[vec![0; 100], vec![10_000; 100], vec![-5_000; 100]].concat(), 3);
        assert!(all[0] == 0.0 && (all[1] - 1.0).abs() < 1e-6 && (all[2] - 0.5).abs() < 1e-6);
        assert_eq!(waves(&[], 4), [0.0; 4]);
    }
}
