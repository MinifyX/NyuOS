// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-3-Clause
//! CELT, der Teil von Opus für Musik: Je Band steht genau da, wie laut es ist, und nur ungefähr, wie es darin aussieht. Fehlende Bits
//! füllt es mit Ähnlichem aus tieferen Bändern. Gebaut nach RFC 6716 und libopus.
use super::music_tables::*;
use super::range::Range;
use crate::{math, turn::Turn};
use alloc::{boxed::Box, vec, vec::Vec};

/// So weit greifen zwei Blöcke ineinander.
const OVER: usize = 120;
/// So viel Vergangenes braucht der Nachfilter.
const OLD: usize = 1026;
const QUIET: f32 = -28.0;

#[derive(Clone, Copy, Default)]
struct Echo {
    lag: usize,
    gain: f32,
    kind: usize,
}
struct Lane {
    /// Vergangenes, dann der Rahmen
    sound: Vec<f32>,
    tail: [f32; OVER],
    last: f32,
}
pub struct Music {
    lanes: [Lane; 2],
    loud: [[f32; 21]; 2],
    before: [[[f32; 21]; 2]; 2],
    echo: [Echo; 2],
    seed: u32,
    turns: [Turn; 4],
    window: Box<[f32; OVER]>,
}
fn chance(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
    *seed
}
fn power(x: f32) -> f32 {
    math::exp(f64::from(x) * core::f64::consts::LN_2) as f32
}
impl Music {
    pub fn new() -> Music {
        let mut window = Box::new([0.0; OVER]);
        for (i, value) in window.iter_mut().enumerate() {
            let inner = math::sin(math::PI * (i as f64 + 0.5) / 240.0);
            *value = math::sin(math::PI / 2.0 * inner * inner) as f32;
        }
        let lane = || Lane { sound: vec![0.0; OLD + 960], tail: [0.0; OVER], last: 0.0 };
        let mut own = Music { lanes: [lane(), lane()], loud: [[0.0; 21]; 2], before: [[[0.0; 21]; 2]; 2], echo: [Echo::default(); 2], seed: 0, turns: [120, 240, 480, 960].map(Turn::new), window };
        own.forget();
        own
    }
    pub fn forget(&mut self) {
        for lane in &mut self.lanes {
            lane.sound.fill(0.0);
            (lane.tail, lane.last) = ([0.0; OVER], 0.0);
        }
        (self.loud, self.before, self.echo, self.seed) = ([[0.0; 21]; 2], [[[QUIET; 21]; 2]; 2], [Echo::default(); 2], 0);
    }
    /// Ein Rahmen von 2,5 bis 20 ms. Die Bänder unter `first` macht die Stimme, `out` bekommt links und rechts dazu.
    pub fn frame(&mut self, range: &mut Range, size: usize, first: usize, last: usize, stereo: bool, out: &mut [[f32; 2]]) {
        let (power_of_blocks, channels) = ((size / 120).trailing_zeros() as usize, 1 + usize::from(stereo));
        let (lm, bits) = (power_of_blocks as i32, range.bits());
        if !stereo {
            for i in 0..21 {
                self.loud[0][i] = self.loud[0][i].max(self.loud[1][i]);
            }
        }
        let silence = range.used() >= bits || range.used() == 1 && range.flag(15);
        if silence {
            range.finish();
        }
        let mut echo = Echo { lag: 15, gain: 0.0, kind: 0 };
        if first == 0 && !silence && range.used() + 16 <= bits && range.flag(1) {
            let octave = range.even(6);
            echo.lag = ((16 << octave) + range.raw(4 + octave)) as usize - 1;
            echo.gain = 0.09375 * (range.raw(3) + 1) as f32;
            if range.used() + 2 <= bits {
                echo.kind = range.symbol(&[2, 1, 0], 2) as usize;
            }
        }
        let short = lm > 0 && range.used() + 3 <= bits && range.flag(3);
        let alone = range.used() + 3 <= bits && range.flag(3);
        self.rough(range, first, last, channels, power_of_blocks, alone);
        let changes = changes(range, first, last, lm as usize, short);
        let spread = if range.used() + 4 <= bits { range.symbol(&SPREAD, 5) } else { 2 };
        let shares = Shares::read(range, first, last, channels, lm, short);
        for i in first..last {
            for channel in 0..channels {
                if shares.fine[i] > 0 {
                    self.loud[channel][i] += (range.raw(shares.fine[i] as u32) as f32 + 0.5) / (1 << shares.fine[i]) as f32 - 0.5;
                }
            }
        }
        let mut lines = [[0.0f32; 960]; 2];
        let blocks = if short { 1 << lm } else { 1 };
        let masks = {
            let mut bands = Bands { range, band: 0, lm, blocks, spread, change: 0, left: 0, seed: self.seed, both: shares.both, second: shares.second };
            let masks = bands.all(&mut lines, first, last, channels, &shares, &changes);
            self.seed = bands.seed;
            masks
        };
        let fill = shares.reserve > 0 && range.raw(1) != 0;
        let mut left = bits - range.used();
        for turn in [false, true] {
            for i in (first..last).filter(|&i| shares.fine[i] < 8 && shares.late[i] == turn) {
                if left < channels as i32 {
                    break;
                }
                for channel in 0..channels {
                    self.loud[channel][i] += (range.raw(1) as f32 - 0.5) / (2 << shares.fine[i]) as f32;
                    left -= 1;
                }
            }
        }
        if fill {
            self.refill(&mut lines, &masks, power_of_blocks, channels, first, last, &shares.pulses);
        }
        if silence {
            self.loud[..channels].iter_mut().for_each(|loud| loud.fill(QUIET));
            lines = [[0.0; 960]; 2];
        }
        for (channel, lines) in lines.iter_mut().enumerate().take(channels) {
            for i in first..last {
                let gain = power((self.loud[channel][i] + MEANS[i]).min(32.0));
                lines[BANDS[i] << lm..BANDS[i + 1] << lm].iter_mut().for_each(|line| *line *= gain);
            }
        }
        if !stereo {
            lines[1] = lines[0];
        }
        for (side, (lane, lines)) in self.lanes.iter_mut().zip(&lines).enumerate() {
            lane.sound.copy_within(size.., 0);
            let to = OLD + 960 - size;
            let (turn, long) = if short { (&mut self.turns[0], 120) } else { (&mut self.turns[power_of_blocks], size) };
            for block in 0..blocks {
                let mut middle = [0.0f32; 960];
                turn.half(lines, block, blocks, &mut middle[..long]);
                let half = long / 2;
                let part = |i: usize| match i {
                    i if i < half => middle[half + i],
                    i if i < long => -middle[long + half - 1 - i],
                    i if i < long + half => -middle[long + half - 1 - i],
                    i => -middle[i - long - half],
                };
                let skip = (long - OVER) / 2;
                let sound = &mut lane.sound[to + block * long..][..long];
                for (i, value) in sound.iter_mut().enumerate() {
                    *value = part(skip + i);
                    if i < OVER {
                        *value = *value * self.window[i] + lane.tail[i] * self.window[OVER - 1 - i];
                    }
                }
                lane.tail = core::array::from_fn(|i| part(skip + long + i));
            }
            let window = &self.window;
            echoes(&mut lane.sound, to, 120, self.echo[0], self.echo[1], window);
            if size > 120 {
                echoes(&mut lane.sound, to + 120, size - 120, self.echo[1], echo, window);
            }
            for (out, &value) in out.iter_mut().zip(&lane.sound[to..]) {
                let value = value + lane.last;
                lane.last = value * 0.850_006_1;
                out[side] += value / 32768.0;
            }
        }
        self.echo = if size > 120 { [echo; 2] } else { [self.echo[1], echo] };
        if !stereo {
            self.loud[1] = self.loud[0];
        }
        if short {
            for (before, &loud) in self.before[0].as_flattened_mut().iter_mut().zip(self.loud.as_flattened()) {
                *before = before.min(loud);
            }
        } else {
            self.before = [self.loud, self.before[0]];
        }
        for side in 0..2 {
            for i in (0..first).chain(last..21) {
                (self.loud[side][i], self.before[0][side][i], self.before[1][side][i]) = (0.0, QUIET, QUIET);
            }
        }
        self.seed = range.wide;
    }
    /// Wie laut jedes Band ist, in ganzen Schritten von 6 dB. Geraten wird nach dem Rahmen davor und dem Band darunter.
    fn rough(&mut self, range: &mut Range, first: usize, last: usize, channels: usize, lm: usize, alone: bool) {
        const SAME: [f32; 4] = [29440.0 / 32768.0, 26112.0 / 32768.0, 21248.0 / 32768.0, 16384.0 / 32768.0];
        const NEXT: [f32; 4] = [30147.0 / 32768.0, 22282.0 / 32768.0, 12124.0 / 32768.0, 6554.0 / 32768.0];
        let (same, next) = if alone { (0.0, 4915.0 / 32768.0) } else { (SAME[lm], NEXT[lm]) };
        let mut below = [0.0f32; 2];
        for i in first..last {
            for channel in 0..channels {
                let left = range.bits() - range.used();
                let habit = &LOUD[lm][usize::from(alone)][2 * i.min(20)..];
                let step = match left {
                    15.. => range.around(u32::from(habit[0]) << 7, i32::from(habit[1]) << 6),
                    2.. => {
                        let found = range.symbol(&[2, 1, 0], 2);
                        found >> 1 ^ -(found & 1)
                    }
                    1 => -i32::from(range.flag(1)),
                    _ => -1,
                } as f32;
                let loud = &mut self.loud[channel][i];
                *loud = same * loud.max(-9.0) + below[channel] + step;
                below[channel] += step - next * step;
            }
        }
    }
    /// Kurze Blöcke, die leer blieben, bekommen leises Rauschen, sonst klingt es nach Löchern.
    fn refill(&mut self, lines: &mut [[f32; 960]; 2], masks: &[[u32; 2]; 21], lm: usize, channels: usize, first: usize, last: usize, pulses: &[i32; 21]) {
        for i in first..last {
            let wide = BANDS[i + 1] - BANDS[i];
            let deep = (1 + pulses[i]) / wide as i32 >> lm;
            let most = 0.5 * power(-0.125 * deep as f32);
            for channel in 0..channels {
                let old = |channel: usize| self.before[0][channel][i].min(self.before[1][channel][i]);
                let old = if channels == 1 {
                    self.before[0][0][i].max(self.before[0][1][i]).min(self.before[1][0][i].max(self.before[1][1][i]))
                } else {
                    old(channel)
                };
                let loud = 2.0 * power(-(self.loud[channel][i] - old).max(0.0)) * if lm == 3 { core::f32::consts::SQRT_2 } else { 1.0 };
                let loud = loud.min(most) / math::root((wide << lm) as f32);
                let band = &mut lines[channel][BANDS[i] << lm..BANDS[i + 1] << lm];
                let mut any = false;
                for block in (0..1 << lm).filter(|block| masks[i][channel] >> block & 1 == 0) {
                    any = true;
                    for line in band.iter_mut().skip(block).step_by(1 << lm) {
                        *line = if chance(&mut self.seed) & 0x8000 != 0 { loud } else { -loud };
                    }
                }
                if any {
                    level(band, 1.0);
                }
            }
        }
    }
}
/// Bringt ein Band auf genau diese Länge.
fn level(band: &mut [f32], gain: f32) {
    let sum = band.iter().map(|value| value * value).sum::<f32>() + 1e-15;
    let by = gain / math::root(sum);
    band.iter_mut().for_each(|value| *value *= by);
}
/// Der Nachfilter hebt hervor, was sich wiederholt. Am Anfang geht er vom alten in den neuen über.
fn echoes(sound: &mut [f32], from: usize, count: usize, old: Echo, new: Echo, window: &[f32; OVER]) {
    const TAPS: [[f32; 3]; 3] = [[0.306_640_6, 0.217_041, 0.129_638_7], [0.463_867_2, 0.268_066_4, 0.0], [0.799_804_7, 0.100_097_7, 0.0]];
    if old.gain == 0.0 && new.gain == 0.0 {
        return;
    }
    let same = old.gain == new.gain && old.lag == new.lag && old.kind == new.kind;
    let one = |sound: &[f32], at: usize, echo: Echo| {
        let (taps, at) = (&TAPS[echo.kind], at - echo.lag.max(15));
        echo.gain * (taps[0] * sound[at] + taps[1] * (sound[at + 1] + sound[at - 1]) + taps[2] * (sound[at + 2] + sound[at - 2]))
    };
    for i in 0..count {
        let share = if same || i >= OVER { 1.0 } else { window[i] * window[i] };
        let mut more = if new.gain > 0.0 { share * one(sound, from + i, new) } else { 0.0 };
        if share < 1.0 && old.gain > 0.0 {
            more += (1.0 - share) * one(sound, from + i, old);
        }
        sound[from + i] += more;
    }
}
fn changes(range: &mut Range, first: usize, last: usize, lm: usize, short: bool) -> [i32; 21] {
    let (mut now, mut any, mut all) = (0usize, 0usize, [0usize; 21]);
    let mut cost = if short { 2 } else { 4 };
    let choice = lm > 0 && range.used() + cost < range.bits();
    let bits = range.bits() - i32::from(choice);
    for own in &mut all[first..last] {
        if range.used() + cost <= bits {
            now ^= usize::from(range.flag(cost as u32));
            any |= now;
        }
        *own = now;
        cost = if short { 4 } else { 5 };
    }
    let row = &CHANGES[lm][4 * usize::from(short)..][..4];
    let second = 2 * usize::from(choice && row[any] != row[2 + any] && range.flag(1));
    all.map(|own| row[second + own])
}
/// Wer wie viele Bits bekommt. Beide Seiten rechnen dasselbe aus, darum steht fast nichts davon in der Datei.
struct Shares {
    /// In Achteln eines Bits
    pulses: [i32; 21],
    fine: [i32; 21],
    /// Wer bei den übrigen Bits erst danach drankommt
    late: [bool; 21],
    coded: usize,
    rest: i32,
    total: i32,
    /// Ab diesem Band sind beide Kanäle gleich.
    both: usize,
    /// Links und rechts einzeln
    second: bool,
    reserve: i32,
}
impl Shares {
    fn read(range: &mut Range, first: usize, last: usize, channels: usize, lm: i32, short: bool) -> Shares {
        let count = channels as i32;
        let wide = |i: usize| (BANDS[i + 1] - BANDS[i]) as i32;
        let cap: [i32; 21] = core::array::from_fn(|i| (i32::from(MOST[21 * (2 * lm as usize + channels - 1) + i]) + 64) * count * (wide(i) << lm) >> 2);
        let mut boosts = [0i32; 21];
        let (mut cost, mut total) = (6, range.bits() << 3);
        for i in first..last {
            let own = count * wide(i) << lm;
            let step = (own << 3).min(own.max(48));
            let mut now = cost;
            while range.used_fine() + (now << 3) < total && boosts[i] < cap[i] && range.flag(now as u32) {
                boosts[i] += step;
                total -= step;
                now = 1;
            }
            if boosts[i] > 0 {
                cost = (cost - 1).max(2);
            }
        }
        let trim = if range.used_fine() + 48 <= total { range.symbol(&TRIM, 7) } else { 5 };
        let mut left = (range.bits() << 3) - range.used_fine() - 1;
        let reserve = if short && lm >= 2 && left >= (lm + 2) << 3 { 8 } else { 0 };
        left = (left - reserve).max(0);
        let mut own = Shares { pulses: [0; 21], fine: [0; 21], late: [false; 21], coded: last, rest: 0, total: (range.bits() << 3) - reserve, both: 0, second: false, reserve };
        let keep = |left: &mut i32| {
            let own = if *left >= 8 { 8 } else { 0 };
            *left -= own;
            own
        };
        let skip = keep(&mut left);
        let (mut both, mut second) = (0, 0);
        if channels == 2 && RSV[last - first] <= left {
            both = RSV[last - first];
            left -= both;
            second = keep(&mut left);
        }
        let floor = count << 3;
        let least: [i32; 21] = core::array::from_fn(|i| floor.max(3 * wide(i) << (lm + 3) >> 4));
        let tilt: [i32; 21] = core::array::from_fn(|i| {
            if i >= last {
                return 0;
            }
            (count * wide(i) * (trim - 5 - lm) * (last - i - 1) as i32 * (1 << (lm + 3)) >> 6) - if wide(i) << lm == 1 { floor } else { 0 }
        });
        let row = |row: usize, i: usize| {
            let bits = count * wide(i) * i32::from(SHARES[row][i]) << lm >> 2;
            if bits > 0 { (bits + tilt[i]).max(0) } else { 0 }
        };
        // Von oben her: Ab dem ersten Band, das genug hat, zählt jedes ganz.
        let sum = |bits: &dyn Fn(usize) -> i32| {
            let mut done = false;
            (first..last).rev().map(|i| {
                let own = bits(i);
                done |= own >= least[i];
                if done { own.min(cap[i]) } else if own >= floor { floor } else { 0 }
            }).sum::<i32>()
        };
        let (mut low, mut high) = (1, 10);
        while low <= high {
            let middle = (low + high) / 2;
            if sum(&|i| row(middle, i) + boosts[i]) > left { high = middle - 1 } else { low = middle + 1 }
        }
        let under: [i32; 21] = core::array::from_fn(|i| if i < first || i >= last { 0 } else { row(low - 1, i) + if low > 1 { boosts[i] } else { 0 } });
        let over: [i32; 21] = core::array::from_fn(|i| {
            if i < first || i >= last {
                return 0;
            }
            let bits = if low > 10 { cap[i] } else { count * wide(i) * i32::from(SHARES[low][i]) << lm >> 2 };
            let bits = if bits > 0 { (bits + tilt[i]).max(0) } else { 0 };
            (bits + boosts[i] - under[i]).max(0)
        });
        let start = (first..last).rev().find(|&i| boosts[i] > 0).unwrap_or(first);
        let (mut low, mut high) = (0, 64);
        for _ in 0..6 {
            let middle = (low + high) / 2;
            if sum(&|i| under[i] + (middle * over[i] >> 6)) > left { high = middle } else { low = middle }
        }
        let mut bits = [0i32; 21];
        let (mut done, mut used) = (false, 0);
        for i in (first..last).rev() {
            let own = under[i] + (low * over[i] >> 6);
            done |= own >= least[i];
            bits[i] = if done { own } else if own >= floor { floor } else { 0 }.min(cap[i]);
            used += bits[i];
        }
        // Die obersten Bänder fallen weg, bis eines sich lohnt.
        while own.coded > first {
            let i = own.coded - 1;
            if i <= start {
                left += skip;
                break;
            }
            let (over, lines) = (left - used, (BANDS[own.coded] - BANDS[first]) as i32);
            let each = over / lines;
            let more = (over - lines * each - (BANDS[i] - BANDS[first]) as i32).max(0);
            let mut now = bits[i] + each * wide(i) + more;
            if now >= least[i].max(floor + 8) {
                if range.flag(1) {
                    break;
                }
                used += 8;
                now -= 8;
            }
            used -= bits[i] + both;
            if both > 0 {
                both = RSV[i - first];
            }
            used += both;
            bits[i] = if now >= floor { floor } else { 0 };
            used += bits[i];
            own.coded -= 1;
        }
        if both > 0 {
            own.both = first + range.even((own.coded + 1 - first) as u32) as usize;
        }
        if own.both <= first {
            left += second;
        } else if second > 0 {
            own.second = range.flag(1);
        }
        let over = left - used;
        let lines = (BANDS[own.coded] - BANDS[first]) as i32;
        let (each, mut over) = if lines > 0 { (over / lines, over % lines) } else { (0, 0) };
        for i in first..own.coded {
            let more = over.min(wide(i));
            bits[i] += each * wide(i) + more;
            over -= more;
        }
        // Teilen: ein Teil dafür, wie laut das Band genau ist, der Rest für das, was darin steckt
        let both = i32::from(channels == 2);
        let mut rest = 0;
        for i in first..own.coded {
            let size = wide(i) << lm;
            let all = bits[i] + rest;
            let mut extra;
            if size > 1 {
                extra = (all - cap[i]).max(0);
                bits[i] = all - extra;
                let den = count * size + i32::from(channels == 2 && size > 2 && !own.second && i < own.both);
                let cost = den * (WIDTHS[i] + (lm << 3));
                let mut offset = (cost >> 1) - den * 21;
                if size == 2 {
                    offset += den << 1;
                }
                if bits[i] + offset < den * 2 << 3 {
                    offset += cost >> 2;
                } else if bits[i] + offset < den * 3 << 3 {
                    offset += cost >> 3;
                }
                let mut fine = (bits[i] + offset + (den << 2)).max(0) / den >> 3;
                if count * fine > bits[i] >> 3 {
                    fine = bits[i] >> both >> 3;
                }
                own.fine[i] = fine.min(8);
                own.late[i] = own.fine[i] * (den << 3) >= bits[i] + offset;
                bits[i] -= count * own.fine[i] << 3;
            } else {
                extra = (all - floor).max(0);
                bits[i] = all - extra;
                own.late[i] = true;
            }
            if extra > 0 {
                let more = (extra >> (both + 3)).min(8 - own.fine[i]);
                own.fine[i] += more;
                let more = more * count << 3;
                own.late[i] = more >= extra - rest;
                extra -= more;
            }
            rest = extra;
            own.pulses[i] = bits[i];
        }
        own.rest = rest;
        for i in own.coded..last {
            own.fine[i] = bits[i] >> both >> 3;
            own.late[i] = own.fine[i] < 1;
        }
        own
    }
}
/// Wie sich ein Band auf zwei Teile verteilt: Winkel, beide Längen, und um wie viel mehr Bits der eine bekommt
struct Angle {
    turned: bool,
    angle: i32,
    first: i32,
    second: i32,
    more: i32,
    cost: i32,
}
/// Kosinus in ganzen Zahlen, auf allen Rechnern gleich
fn cosine(x: i32) -> i32 {
    let part = |a: i32, b: i32| (16384 + a * b) >> 15;
    let x = (4096 + x * x) >> 13;
    1 + 32767 - x + part(x, -7651 + part(x, 8277 + part(-626, x)))
}
/// Zweierlogarithmus von `a` durch `b`, mal 2048
fn ratio(a: i32, b: i32) -> i32 {
    let long = |x: i32| 32 - x.leading_zeros() as i32;
    let part = |x: i32, y: i32| (x * y + 16384) >> 15;
    let bend = |x: i32| {
        let x = x << (15 - long(x));
        part(x, part(x, -2597) + 7932)
    };
    (long(a) - long(b)) * 2048 + bend(a) - bend(b)
}
/// Was so viele Bits kaufen können, als Stelle in der Tabelle
fn costs(band: usize, lm: i32) -> Option<&'static [u8]> {
    let at = usize::try_from(COSTS_AT[21 * (lm + 1) as usize + band]).ok()?;
    Some(&COSTS[at..=at + usize::from(COSTS[at])])
}
struct Bands<'a, 'b> {
    range: &'a mut Range<'b>,
    band: usize,
    lm: i32,
    blocks: usize,
    spread: i32,
    change: i32,
    /// Achtel eines Bits, die noch da sind
    left: i32,
    seed: u32,
    both: usize,
    second: bool,
}
impl Bands<'_, '_> {
    /// Liefert, in welchen kurzen Blöcken etwas steht.
    fn all(&mut self, lines: &mut [[f32; 960]; 2], first: usize, last: usize, channels: usize, shares: &Shares, changes: &[i32; 21]) -> [[u32; 2]; 21] {
        let lm = self.lm;
        let scale = |i: usize| BANDS[i] << lm;
        let start = scale(first);
        let mut masks = [[0u32; 2]; 21];
        let mut normal = [[0.0f32; 960]; 2];
        let (mut rest, mut source, mut fresh) = (shares.rest, 0usize, true);
        let full = (1u32 << self.blocks) - 1;
        for i in first..last {
            let (from, size) = (scale(i), scale(i + 1) - scale(i));
            let used = self.range.used_fine();
            if i != first {
                rest -= used;
            }
            self.left = shares.total - used - 1;
            let bits = if i < shares.coded { (shares.pulses[i] + rest / (shares.coded - i).min(3) as i32).min(self.left + 1).clamp(0, 16383) } else { 0 };
            if (from >= start + size || i == first + 1) && (fresh || source == 0) {
                source = i;
            }
            if i == first + 1 && last > first + 1 {
                let (one, two) = (scale(first + 1) - start, scale(first + 2) - scale(first + 1));
                if two > one && 2 * one >= two {
                    let count = if self.second { 2 } else { 1 };
                    normal[..count].iter_mut().for_each(|normal| normal.copy_within(2 * one - two..one, one));
                }
            }
            (self.band, self.change) = (i, changes[i]);
            // Womit sich Lücken füllen lassen
            let mut low = None;
            let mut fill = [full; 2];
            if source != 0 && (self.spread != 3 || self.blocks > 1 || self.change < 0) {
                let at = (scale(source) - start).saturating_sub(size);
                low = Some(at);
                let begin = (0..source).rev().find(|&k| scale(k) <= at + start).unwrap_or(0);
                let end = (source..i).find(|&k| scale(k) >= at + start + size).unwrap_or(i);
                fill = [0; 2];
                for mask in &masks[begin..end.max(begin + 1)] {
                    (fill[0], fill[1]) = (fill[0] | mask[0], fill[1] | mask[channels - 1]);
                }
            }
            if self.second && i == self.both {
                self.second = false;
                let [one, two] = &mut normal;
                one[..from - start].iter_mut().zip(&*two).for_each(|(one, &two)| *one = 0.5 * (*one + two));
            }
            let lower = |normal: &[f32; 960]| low.map(|at| {
                let mut own = [0.0f32; 176];
                own[..size].copy_from_slice(&normal[at..at + size]);
                own
            });
            let [left, right] = lines;
            let (left, right) = (&mut left[from..from + size], &mut right[from..from + size]);
            let keep = |normal: &mut [f32; 960], band: &[f32]| {
                let gain = if size > 1 { math::root(size as f32) } else { 1.0 };
                normal[from - start..][..size].iter_mut().zip(band).for_each(|(to, &from)| *to = gain * from);
            };
            if self.second {
                let one = self.band(left, bits / 2, lower(&normal[0]), 1.0, fill[0]);
                let two = self.band(right, bits / 2, lower(&normal[1]), 1.0, fill[1]);
                keep(&mut normal[0], left);
                keep(&mut normal[1], right);
                masks[i] = [one & 255, two & 255];
            } else if channels == 2 {
                let mask = self.pair(left, right, bits, lower(&normal[0]), fill[0] | fill[1], |band| keep(&mut normal[0], band));
                masks[i] = [mask & 255; 2];
            } else {
                let mask = self.band(left, bits, lower(&normal[0]), 1.0, fill[0]);
                keep(&mut normal[0], left);
                masks[i] = [mask & 255; 2];
            }
            rest += shares.pulses[i] + used;
            fresh = bits > (size as i32) << 3;
        }
        masks
    }
    fn single(&mut self) -> f32 {
        if self.left < 8 {
            return 1.0;
        }
        self.left -= 8;
        if self.range.raw(1) != 0 { -1.0 } else { 1.0 }
    }
    /// Mitte und Seite. `keep` bekommt das Band, bevor daraus links und rechts werden.
    fn pair(&mut self, x: &mut [f32], y: &mut [f32], bits: i32, low: Option<[f32; 176]>, fill: u32, mut keep: impl FnMut(&[f32])) -> u32 {
        let size = x.len();
        if size == 1 {
            (x[0], y[0]) = (self.single(), self.single());
            keep(x);
            return 1;
        }
        let (mut bits, mut parts) = (bits, fill);
        let angle = self.angle(size, &mut bits, self.blocks, self.blocks, self.lm, true, &mut parts);
        let (middle, side) = (angle.first as f32 / 32768.0, angle.second as f32 / 32768.0);
        self.left -= angle.cost;
        let mask;
        if size == 2 {
            let sign = if angle.angle != 0 && angle.angle != 16384 { 8 } else { 0 };
            self.left -= sign;
            let sign_of = if sign > 0 && self.range.raw(1) != 0 { -1.0 } else { 1.0 };
            let (one, two) = if angle.angle > 8192 { (&mut *y, &mut *x) } else { (&mut *x, &mut *y) };
            mask = self.band(one, bits - sign, low, 1.0, fill);
            keep(one);
            (two[0], two[1]) = (-sign_of * one[1], sign_of * one[0]);
            for (x, y) in x.iter_mut().zip(&mut *y) {
                let (a, b) = (middle * *x, side * *y);
                (*x, *y) = (a - b, a + b);
            }
        } else {
            let first = ((bits - angle.more) / 2).min(bits).max(0);
            let second = bits - first;
            let had = self.left;
            let spare = |now: i32, own: i32, empty: bool| if !empty && own - (had - now) > 24 { own - (had - now) - 24 } else { 0 };
            if first >= second {
                let one = self.band(x, first, low, 1.0, parts);
                keep(x);
                let more = spare(self.left, first, angle.angle == 0);
                mask = one | self.band(y, second + more, None, side, parts >> self.blocks);
            } else {
                let two = self.band(y, second, None, side, parts >> self.blocks);
                let more = spare(self.left, second, angle.angle == 16384);
                mask = two | self.band(x, first + more, low, 1.0, parts);
                keep(x);
            }
            let (mut both, mut own) = (0.0f32, 0.0f32);
            for (x, y) in x.iter().zip(&*y) {
                both += x * y;
                own += y * y;
            }
            let all = middle * middle + own;
            let (left, right) = (all - 2.0 * both * middle, all + 2.0 * both * middle);
            if left < 6e-4 || right < 6e-4 {
                y.copy_from_slice(x);
            } else {
                let (left, right) = (1.0 / math::root(left), 1.0 / math::root(right));
                for (x, y) in x.iter_mut().zip(&mut *y) {
                    let (a, b) = (middle * *x, *y);
                    (*x, *y) = (left * (a - b), right * (a + b));
                }
            }
        }
        if angle.turned {
            y.iter_mut().for_each(|y| *y = -*y);
        }
        mask
    }
    fn angle(&mut self, size: usize, bits: &mut i32, blocks: usize, before: usize, lm: i32, stereo: bool, fill: &mut u32) -> Angle {
        const STEPS: [i32; 8] = [16384, 17866, 19483, 21247, 23170, 25267, 27554, 30048];
        let cap = WIDTHS[self.band] + (lm << 3);
        let offset = (cap >> 1) - if stereo && size == 2 { 16 } else { 4 };
        let lines = 2 * size as i32 - 1 - i32::from(stereo && size == 2);
        let fine = ((*bits + lines * offset) / lines).min(*bits - cap - 32).min(64);
        let mut steps = if fine < 4 { 1 } else { ((STEPS[(fine & 7) as usize] >> (14 - (fine >> 3))) + 1 >> 1 << 1).min(256) };
        if stereo && self.band >= self.both {
            steps = 1;
        }
        let begin = self.range.used_fine();
        let (mut angle, mut turned) = (0, false);
        if steps != 1 {
            let half = steps / 2;
            let of;
            if stereo && size > 2 {
                of = 3 * (half + 1) + half;
                let found = self.range.pick(of as u32) as i32;
                angle = if found < 3 * (half + 1) { found / 3 } else { found - 2 * (half + 1) };
                let from = |angle: i32| if angle <= half { 3 * angle } else { angle - 1 - half + 3 * (half + 1) };
                self.range.take(from(angle) as u32, from(angle) as u32 + if angle <= half { 3 } else { 1 }, of as u32);
            } else if before > 1 || stereo {
                angle = self.range.even(steps as u32 + 1) as i32;
            } else {
                of = (half + 1) * (half + 1);
                let found = self.range.pick(of as u32) as i32;
                let (from, wide);
                if found < half * (half + 1) / 2 {
                    angle = ((8 * found + 1).isqrt() - 1) / 2;
                    (from, wide) = (angle * (angle + 1) / 2, angle + 1);
                } else {
                    angle = (2 * (steps + 1) - (8 * (of - found - 1) + 1).isqrt()) / 2;
                    (from, wide) = (of - (steps + 1 - angle) * (steps + 2 - angle) / 2, steps + 1 - angle);
                }
                self.range.take(from as u32, (from + wide) as u32, of as u32);
            }
            angle = angle * 16384 / steps;
        } else if stereo {
            turned = *bits > 16 && self.left > 16 && self.range.flag(2);
        }
        let cost = self.range.used_fine() - begin;
        *bits -= cost;
        let mask = (1u32 << blocks) - 1;
        let (first, second, more) = match angle {
            0 => {
                *fill &= mask;
                (32767, 0, -16384)
            }
            16384 => {
                *fill &= mask << blocks;
                (0, 32767, 16384)
            }
            _ => {
                let (first, second) = (cosine(angle), cosine(16384 - angle));
                (first, second, ((size as i32 - 1 << 7) * ratio(second, first) + 16384) >> 15)
            }
        };
        Angle { turned, angle, first, second, more, cost }
    }
    /// Ein Band eines Kanals. Mal ist es feiner in der Zeit, mal in der Höhe, dafür wird es umsortiert und danach zurück.
    fn band(&mut self, x: &mut [f32], bits: i32, mut low: Option<[f32; 176]>, gain: f32, mut fill: u32) -> u32 {
        const APART: [u32; 16] = [0, 1, 1, 1, 2, 3, 3, 3, 2, 3, 3, 3, 2, 3, 3, 3];
        let size = x.len();
        if size == 1 {
            x[0] = self.single();
            return 1;
        }
        let long = self.blocks == 1;
        let (mut blocks, mut each) = (self.blocks, size / self.blocks);
        let joined = self.change.max(0) as usize;
        for k in 0..joined {
            if let Some(low) = &mut low {
                mix(&mut low[..size], 1 << k);
            }
            fill = APART[(fill & 15) as usize] | APART[(fill >> 4 & 15) as usize] << 2;
        }
        blocks >>= joined;
        each <<= joined;
        let mut cut = 0;
        while each & 1 == 0 && self.change + cut < 0 {
            if let Some(low) = &mut low {
                mix(&mut low[..size], blocks);
            }
            fill |= fill << blocks;
            blocks <<= 1;
            each >>= 1;
            cut += 1;
        }
        let rows = blocks << joined;
        if let Some(low) = low.as_mut().filter(|_| blocks > 1) {
            sort(&mut low[..size], rows, long, true);
        }
        let mut mask = self.part(x, bits, blocks, low.as_ref().map(|low| &low[..size]), self.lm, gain, fill);
        if blocks > 1 {
            sort(x, rows, long, false);
        }
        for _ in 0..cut {
            blocks >>= 1;
            mask |= mask >> blocks;
            mix(x, blocks);
        }
        for k in 0..joined {
            mask = (0..4).filter(|bit| mask >> bit & 1 != 0).map(|bit| 3 << (2 * bit)).sum();
            mix(x, 1 << k);
        }
        mask & (1 << (blocks << joined)) - 1
    }
    /// Zu viele Bits für eine Tabelle: halbieren. Sonst die Stöße lesen oder die Lücke füllen.
    fn part(&mut self, x: &mut [f32], mut bits: i32, blocks: usize, low: Option<&[f32]>, lm: i32, gain: f32, mut fill: u32) -> u32 {
        let size = x.len();
        let table = costs(self.band, lm);
        if lm >= 0 && size > 2 && table.is_some_and(|table| bits > i32::from(table[table.len() - 1]) + 12) {
            let (half, lm, before) = (size / 2, lm - 1, blocks);
            if before == 1 {
                fill = fill & 1 | fill << 1;
            }
            let blocks = blocks.div_ceil(2);
            let angle = self.angle(half, &mut bits, blocks, before, lm, false, &mut fill);
            self.left -= angle.cost;
            let mut more = angle.more;
            if before > 1 && angle.angle & 0x3fff != 0 {
                more = if angle.angle > 8192 { more - (more >> (4 - lm)) } else { (more + ((half as i32) << 3 >> (5 - lm))).min(0) };
            }
            let first = ((bits - more) / 2).min(bits).max(0);
            let second = bits - first;
            let had = self.left;
            let spare = |now: i32, own: i32, empty: bool| if !empty && own - (had - now) > 24 { own - (had - now) - 24 } else { 0 };
            let (x, y) = x.split_at_mut(half);
            let (one, two) = low.map(|low| low.split_at(half)).unzip();
            let (big, small) = (gain * angle.first as f32 / 32768.0, gain * angle.second as f32 / 32768.0);
            return if first >= second {
                let mask = self.part(x, first, blocks, one, lm, big, fill);
                let more = spare(self.left, first, angle.angle == 0);
                mask | self.part(y, second + more, blocks, two, lm, small, fill >> blocks) << (before >> 1)
            } else {
                let mask = self.part(y, second, blocks, two, lm, small, fill >> blocks) << (before >> 1);
                let more = spare(self.left, second, angle.angle == 16384);
                mask | self.part(x, first + more, blocks, one, lm, big, fill)
            };
        }
        let cost = |step: usize| table.filter(|_| step > 0).map_or(0, |table| i32::from(table[step]) + 1);
        let mut step = table.map_or(0, |table| {
            let (mut low, mut high) = (0, table.len() - 1);
            for _ in 0..6 {
                let middle = (low + high + 1) / 2;
                if i32::from(table[middle]) >= bits - 1 { high = middle } else { low = middle }
            }
            let under = if low == 0 { -1 } else { i32::from(table[low]) };
            if bits - 1 - under <= i32::from(table[high]) - (bits - 1) { low } else { high }
        });
        self.left -= cost(step);
        while self.left < 0 && step > 0 {
            self.left += cost(step);
            step -= 1;
            self.left -= cost(step);
        }
        if step > 0 {
            let count = if step < 8 { step } else { (8 + (step & 7)) << ((step >> 3) - 1) };
            return self.pulses(x, count, blocks, gain);
        }
        let full = (1u32 << blocks) - 1;
        fill &= full;
        if fill == 0 {
            x.fill(0.0);
            return 0;
        }
        let mask = if let Some(low) = low {
            for (x, low) in x.iter_mut().zip(low) {
                *x = low + if chance(&mut self.seed) & 0x8000 != 0 { 1.0 / 256.0 } else { -1.0 / 256.0 };
            }
            fill
        } else {
            x.iter_mut().for_each(|x| *x = (chance(&mut self.seed) as i32 >> 20) as f32);
            full
        };
        level(x, gain);
        mask
    }
    /// Eine Zahl sagt, wie sich `count` Stöße mit Vorzeichen auf das Band verteilen.
    fn pulses(&mut self, x: &mut [f32], count: usize, blocks: usize, gain: f32) -> u32 {
        let size = x.len();
        // `ways[k]`: so viele Möglichkeiten gibt es für die Stellen danach
        let mut ways = [0u32; 258];
        let ways = &mut ways[..count + 2];
        ways[1] = 1;
        (2..count + 2).for_each(|k| ways[k] = 2 * k as u32 - 1);
        for _ in 2..size {
            let mut before = 1u32;
            for k in 2..count + 2 {
                let next = ways[k].wrapping_add(ways[k - 1]).wrapping_add(before);
                ways[k - 1] = before;
                before = next;
            }
            ways[count + 1] = before;
        }
        let mut rest = self.range.even(ways[count].wrapping_add(ways[count + 1]));
        let (mut left, mut sum) = (count, 0u32);
        for x in x.iter_mut() {
            let minus = rest >= ways[left + 1];
            if minus {
                rest -= ways[left + 1];
            }
            let had = left;
            while ways[left] > rest && left > 0 {
                left -= 1;
            }
            rest -= ways[left].min(rest);
            let own = (had - left) as u32;
            sum += own * own;
            *x = if minus { -(own as f32) } else { own as f32 };
            let mut before = 0u32;
            for k in 1..had + 2 {
                let next = ways[k].wrapping_sub(ways[k - 1]).wrapping_sub(before);
                ways[k - 1] = before;
                before = next;
            }
            ways[had + 1] = before;
        }
        let mask = if blocks < 2 { 1 } else { x.chunks_exact(size / blocks).enumerate().map(|(i, part)| u32::from(part.iter().any(|&x| x != 0.0)) << i).sum() };
        let by = gain / math::root(sum.max(1) as f32);
        x.iter_mut().for_each(|x| *x *= by);
        self.smear(x, count, blocks);
        mask
    }
    /// Wenige Stöße klängen nach einzelnen Tönen, darum werden sie verwischt.
    fn smear(&self, x: &mut [f32], count: usize, blocks: usize) {
        let size = x.len();
        if 2 * count >= size || self.spread == 0 {
            return;
        }
        let part = size as f64 / (size + [15, 10, 5][self.spread as usize - 1] * count) as f64;
        let angle = math::PI / 4.0 * part * part;
        let (cos, sin) = (math::cos(angle) as f32, math::sin(angle) as f32);
        let mut wide = 0;
        if size >= 8 * blocks {
            wide = 1;
            while (wide * wide + wide) * blocks + (blocks >> 2) < size {
                wide += 1;
            }
        }
        let turn = |x: &mut [f32], step: usize, cos: f32, sin: f32| {
            let mut one = |i: usize| (x[i], x[i + step]) = (cos * x[i] - sin * x[i + step], cos * x[i + step] + sin * x[i]);
            (0..size / blocks - step).for_each(&mut one);
            (0..(size / blocks).saturating_sub(2 * step)).rev().for_each(one);
        };
        for x in x.chunks_exact_mut(size / blocks) {
            if wide > 0 {
                turn(x, wide, sin, cos);
            }
            turn(x, 1, cos, sin);
        }
    }
}
/// Summe und Unterschied von Nachbarn
fn mix(x: &mut [f32], step: usize) {
    for group in x.chunks_exact_mut(2 * step) {
        let (a, b) = group.split_at_mut(step);
        for (a, b) in a.iter_mut().zip(b) {
            (*a, *b) = ((*a + *b) * core::f32::consts::FRAC_1_SQRT_2, (*a - *b) * core::f32::consts::FRAC_1_SQRT_2);
        }
    }
}
/// Verschränkte Blöcke hintereinander legen oder zurück
fn sort(x: &mut [f32], blocks: usize, long: bool, apart: bool) {
    let mut all = [0.0f32; 176];
    let size = x.len();
    all[..size].copy_from_slice(x);
    let each = size / blocks;
    for i in 0..blocks {
        let row = if long { usize::from(ORDER[blocks - 2 + i]) } else { i };
        for j in 0..each {
            let (mixed, sorted) = (j * blocks + i, row * each + j);
            if apart { x[sorted] = all[mixed] } else { x[mixed] = all[sorted] }
        }
    }
}
