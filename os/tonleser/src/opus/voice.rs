// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-3-Clause
//! SILK, der Teil von Opus für Sprache: Stöße gehen durch einen Filter, der wie ein Mund klingt. Gerechnet wird in ganzen Zahlen und genau
//! wie in libopus, sonst laufen Filter und Gedächtnis auseinander. Hinter den Namen steht, wie viele Bits hinter dem Komma liegen.
use super::range::Range;
use super::voice_tables::*;
use alloc::{vec, vec::Vec};

const VOICED: usize = 2;
/// `a` mal die unteren 16 Bits von `b`, durch 65536
fn low(a: i32, b: i32) -> i32 {
    (i64::from(a) * i64::from(b as i16) >> 16) as i32
}
fn full(a: i32, b: i32) -> i32 {
    (i64::from(a) * i64::from(b) >> 16) as i32
}
fn high(a: i32, b: i32) -> i32 {
    (i64::from(a) * i64::from(b) >> 32) as i32
}
fn near(a: i32, by: u32) -> i32 {
    if by == 1 { (a >> 1) + (a & 1) } else { ((a >> (by - 1)) + 1) >> 1 }
}
fn near_wide(a: i64, by: u32) -> i64 {
    ((a >> (by - 1)) + 1) >> 1
}
fn clip(a: i32) -> i16 {
    a.clamp(-32768, 32767) as i16
}
fn up(a: i32, by: u32) -> i32 {
    (i64::from(a) << by).clamp(i32::MIN.into(), i32::MAX.into()) as i32
}
fn shift(a: i32, by: i32) -> i32 {
    match by {
        ..=0 => up(a, by.unsigned_abs().min(31)),
        1..=31 => a >> by,
        _ => 0,
    }
}
/// Auf volle Länge gebracht und um wie viel
fn grown(a: i32) -> (i32, i32) {
    let by = a.wrapping_abs().leading_zeros() as i32 - 1;
    (if by >= 0 { a << by } else { a >> 1 }, by)
}
fn inverse(a: i32, bits: i32) -> i32 {
    let (norm, by) = grown(a);
    let guess = (i32::MAX >> 2) / (norm >> 16);
    let wrong = (1i32 << 29).wrapping_sub(low(norm, guess)) << 3;
    shift((guess << 16).wrapping_add(full(wrong, guess)), 61 - by - bits)
}
fn divided(a: i32, b: i32, bits: i32) -> i32 {
    let ((top, more), (norm, by)) = (if a == 0 { (0, 31) } else { grown(a) }, grown(b));
    let guess = (i32::MAX >> 2) / (norm >> 16);
    let first = low(top, guess);
    let rest = top.wrapping_sub(high(norm, first).wrapping_shl(3));
    shift(first.wrapping_add(low(rest, guess)), 29 + more - by - bits)
}
/// Zwei hoch `x` durch 128
fn power(x: i32) -> i32 {
    let (whole, part) = (1i32 << (x >> 7), x & 127);
    let more = part.wrapping_add(low(part * (128 - part), -174));
    if x < 2048 { whole + (whole * more >> 7) } else { whole + (whole >> 7) * more }
}
/// Rückt einen Filter von der Kante weg, an der er pfeift.
fn calmer(filter: &mut [i32], mut by: i32) {
    let less = by - 65536;
    let last = filter.len() - 1;
    for (i, value) in filter.iter_mut().enumerate() {
        *value = full(by, *value);
        if i < last {
            by += near(by.wrapping_mul(less), 16);
        }
    }
}
/// Bleibt der Filter ruhig, wenn nichts mehr kommt?
fn is_calm(filter: &[i16]) -> bool {
    const EDGE: i32 = 16_773_043;
    if filter.iter().map(|&value| i32::from(value)).sum::<i32>() >= 4096 {
        return false;
    }
    let mut all = [0i32; 16];
    all.iter_mut().zip(filter).for_each(|(to, &from)| *to = i32::from(from) << 12);
    let mut gain = 1i32 << 30;
    for k in (0..filter.len()).rev() {
        if all[k].abs() > EDGE {
            return false;
        }
        let turn = -(all[k] << 7);
        let left = (1 << 30) - high(turn, turn);
        gain = high(gain, left) << 2;
        if gain < (1 << 30) / 10000 {
            return false;
        }
        if k == 0 {
            break;
        }
        let bits = 32 - left.abs().leading_zeros();
        let grow = inverse(left, bits as i32 + 30);
        for n in 0..k.div_ceil(2) {
            let (a, b) = (all[n], all[k - n - 1]);
            let less = |a: i32, b: i32| near_wide(i64::from(a.wrapping_sub(near_wide(i64::from(b) * i64::from(turn), 31) as i32)) * i64::from(grow), bits);
            let (Ok(one), Ok(two)) = (i32::try_from(less(a, b)), i32::try_from(less(b, a))) else { return false };
            all[n] = one;
            all[k - n - 1] = two;
        }
    }
    true
}
/// Aus der Klangfarbe, 0 bis 32767 je Frequenz, wird ein Filter.
fn filter(shape: &[i16]) -> [i16; 16] {
    let (order, half) = (shape.len(), shape.len() / 2);
    let places: &[usize] = if order == 16 { &[0, 15, 8, 7, 4, 11, 12, 3, 2, 13, 10, 5, 6, 9, 14, 1] } else { &[0, 9, 6, 3, 4, 5, 8, 1, 2, 7] };
    let mut waves = [0i32; 16];
    for (&value, &place) in shape.iter().zip(places) {
        let (at, part) = ((value >> 8) as usize, i32::from(value & 255));
        let (here, next) = (i32::from(COSINE[at]), i32::from(COSINE[at + 1]));
        waves[place] = near((here << 8) + (next - here) * part, 4);
    }
    let poly = |from: usize| {
        let mut out = [0i32; 9];
        (out[0], out[1]) = (1 << 16, -waves[from]);
        for k in 1..half {
            let wave = i64::from(waves[from + 2 * k]);
            let part = |value: i32| near_wide(wave * i64::from(value), 16) as i32;
            out[k + 1] = (out[k - 1] << 1).wrapping_sub(part(out[k]));
            for n in (2..=k).rev() {
                out[n] = out[n].wrapping_add(out[n - 2]).wrapping_sub(part(out[n - 1]));
            }
            out[1] = out[1].wrapping_sub(wave as i32);
        }
        out
    };
    let (even, odd) = (poly(0), poly(1));
    let mut wide = [0i32; 16];
    for k in 0..half {
        let (sum, less) = (even[k + 1].wrapping_add(even[k]), odd[k + 1].wrapping_sub(odd[k]));
        wide[k] = less.wrapping_add(sum).wrapping_neg();
        wide[order - k - 1] = less.wrapping_sub(sum);
    }
    let wide = &mut wide[..order];
    // Zu große Werte erst schrumpfen, dann abschneiden
    let mut fits = false;
    for _ in 0..10 {
        let (mut at, mut most) = (0, 0);
        for (i, value) in wide.iter().enumerate() {
            if value.wrapping_abs() > most {
                (at, most) = (i, value.wrapping_abs());
            }
        }
        let most = near(most, 5);
        if most <= 32767 {
            fits = true;
            break;
        }
        let most = most.min(163_838);
        calmer(wide, 65470 - ((i64::from(most - 32767) << 14) / (i64::from(most) * (at as i64 + 1) >> 2)) as i32);
    }
    let mut out = [0i16; 16];
    for (to, from) in out.iter_mut().zip(&mut *wide) {
        *to = clip(near(*from, 5));
        if !fits {
            *from = i32::from(*to) << 5;
        }
    }
    for i in 0..16 {
        if is_calm(&out[..order]) {
            break;
        }
        calmer(wide, 65536 - (2 << i));
        out.iter_mut().zip(&*wide).for_each(|(to, &from)| *to = near(from, 5) as i16);
    }
    out
}
/// Hält die Frequenzen auf Abstand und in der richtigen Reihenfolge.
fn apart(shape: &mut [i16], least: &[i16]) {
    let last = shape.len();
    let least = |i: usize| i32::from(least[i]);
    for _ in 0..20 {
        let (mut at, mut worst) = (0, i32::from(shape[0]) - least(0));
        for i in 1..=last {
            let own = if i == last { 32768 } else { i32::from(shape[i]) };
            let gap = own - i32::from(shape[i - 1]) - least(i);
            if gap < worst {
                (at, worst) = (i, gap);
            }
        }
        if worst >= 0 {
            return;
        }
        if at == 0 {
            shape[0] = least(0) as i16;
        } else if at == last {
            shape[last - 1] = (32768 - least(last)) as i16;
        } else {
            let from = (0..at).map(least).sum::<i32>() + (least(at) >> 1);
            let to = 32768 - (at + 1..=last).map(least).sum::<i32>() - (least(at) >> 1);
            let middle = near(i32::from(shape[at - 1]) + i32::from(shape[at]), 1);
            let middle = middle.min(from.max(to)).max(from.min(to));
            shape[at - 1] = (middle - (least(at) >> 1)) as i16;
            shape[at] = (i32::from(shape[at - 1]) + least(at)) as i16;
        }
    }
    shape.sort_unstable();
    shape[0] = shape[0].max(least(0) as i16);
    for i in 1..last {
        shape[i] = shape[i].max(shape[i - 1].saturating_add(least(i) as i16));
    }
    shape[last - 1] = shape[last - 1].min((32768 - least(last)) as i16);
    for i in (0..last - 1).rev() {
        shape[i] = shape[i].min(shape[i + 1].saturating_sub(least(i + 1) as i16));
    }
}

/// Wie ein Rahmen an den davor anschließt
#[derive(Clone, Copy, PartialEq)]
enum After {
    Nothing,
    /// Allein, aber die Stärke der Wiederholung steht nicht dabei.
    Gap,
    Before,
}
#[derive(Default)]
struct Signs {
    kind: usize,
    offset: usize,
    gains: [i32; 4],
    rough: usize,
    fine: [i32; 16],
    blend: i32,
    lag: i32,
    contour: usize,
    period: usize,
    long: [usize; 4],
    scale: usize,
    seed: i32,
}
/// Ein Kanal, bei Stereo die Mitte oder die Seite
struct Side {
    khz: usize,
    /// Teile von 5 ms je Rahmen
    parts: usize,
    first: bool,
    gain: i32,
    loudness: i32,
    shape: [i16; 16],
    filter: [i32; 16],
    /// Was in den letzten 20 ms herauskam
    past: [i16; 320],
    read_kind: usize,
    read_lag: i32,
}
impl Side {
    fn new() -> Side {
        Side { khz: 0, parts: 4, first: true, gain: 1 << 16, loudness: 10, shape: [0; 16], filter: [0; 16], past: [0; 320], read_kind: 0, read_lag: 0 }
    }
    fn calm(&mut self) {
        (self.first, self.loudness, self.past, self.filter) = (true, 10, [0; 320], [0; 16]);
    }
    fn set(&mut self, khz: usize, parts: usize) {
        if khz != self.khz {
            self.calm();
        }
        (self.khz, self.parts) = (khz, parts);
    }
    fn shapes(&self) -> &'static Shapes {
        if self.khz == 16 { &WIDE } else { &LOW }
    }
    /// Welcher Tabelle jeder Wert folgt und wie er vom nächsten abhängt
    fn habits(&self, rough: usize) -> [(usize, i32); 16] {
        let book = self.shapes();
        let mut all = [(0, 0); 16];
        for i in 0..book.order {
            let entry = book.which[(rough * book.order + i) / 2] >> (4 * (i % 2));
            all[i] = (usize::from(entry >> 1 & 7) * 9, i32::from(book.guess[i + usize::from(entry & 1) * (book.order - 1)]));
        }
        all
    }
    fn read(&mut self, range: &mut Range, loud: bool, after: After) -> (Signs, Vec<i16>) {
        let mut signs = Signs::default();
        let kind = if loud { range.symbol(&KIND_VOICE, 8) + 2 } else { range.symbol(&[230, 0], 8) } as usize;
        (signs.kind, signs.offset) = (kind >> 1, kind & 1);
        signs.gains[0] = if after == After::Before { range.symbol(&GAIN_STEP, 8) } else { range.symbol(&GAIN[signs.kind], 8) * 8 + range.symbol(&EVEN_8, 8) };
        for gain in &mut signs.gains[1..self.parts] {
            *gain = range.symbol(&GAIN_STEP, 8);
        }
        let book = self.shapes();
        signs.rough = range.symbol(&book.pick[signs.kind / 2 * 32..], 8) as usize;
        let habits = self.habits(signs.rough);
        for i in 0..book.order {
            let value = range.symbol(&book.fine[habits[i].0..], 8);
            signs.fine[i] = value - 4 + match value { 0 => -range.symbol(&FURTHER, 8), 8 => range.symbol(&FURTHER, 8), _ => 0 };
        }
        signs.blend = if self.parts == 4 { range.symbol(&BLEND, 8) } else { 4 };
        if signs.kind == VOICED {
            let step = if after == After::Before && self.read_kind == VOICED { range.symbol(&LAG_STEP, 8) } else { 0 };
            signs.lag = if step > 0 {
                self.read_lag + step - 9
            } else {
                range.symbol(&LAG, 8) * (self.khz as i32 / 2) + range.symbol(match self.khz { 8 => &EVEN_4[..], 12 => &EVEN_6, _ => &EVEN_8 }, 8)
            };
            self.read_lag = signs.lag;
            signs.contour = range.symbol(match (self.khz, self.parts) { (8, 4) => &CONTOUR_LOW[..], (8, _) => &CONTOUR_LOW_SHORT, (_, 4) => &CONTOUR, _ => &CONTOUR_SHORT }, 8) as usize;
            signs.period = range.symbol(&PERIOD, 8) as usize;
            for long in &mut signs.long[..self.parts] {
                *long = range.symbol(match signs.period { 0 => &LONG_GAIN_0[..], 1 => &LONG_GAIN_1, _ => &LONG_GAIN_2 }, 8) as usize;
            }
            if after == After::Nothing {
                signs.scale = range.symbol(&LONG_SCALE, 8) as usize;
            }
        }
        self.read_kind = signs.kind;
        signs.seed = range.symbol(&EVEN_4, 8);
        let pulses = self.pulses(range, &signs);
        (signs, pulses)
    }
    /// Die Stöße: erst, wie viele in je 16 Werten stecken, dann, wo sie liegen, dann feinere Bits und Vorzeichen.
    fn pulses(&self, range: &mut Range, signs: &Signs) -> Vec<i16> {
        let blocks = (self.parts * 5 * self.khz).div_ceil(16);
        let level = range.symbol(&LEVELS[signs.kind / 2], 8) as usize;
        let mut sums = [(0usize, 0u32); 20];
        for (sum, more) in &mut sums[..blocks] {
            *sum = range.symbol(&PULSES[level], 8) as usize;
            while *sum == 17 {
                *more += 1;
                *sum = range.symbol(&PULSES[9][usize::from(*more == 10)..], 8) as usize;
            }
        }
        let mut all = vec![0i16; 16 * blocks];
        for (block, &(sum, _)) in all.chunks_exact_mut(16).zip(&sums) {
            split(range, sum, block);
        }
        for (block, &(_, more)) in all.chunks_exact_mut(16).zip(&sums).filter(|(_, sum)| sum.1 > 0) {
            for value in block {
                for _ in 0..more {
                    *value = (i32::from(*value) << 1 | range.symbol(&[120, 0], 8)) as i16;
                }
            }
        }
        for (block, &(sum, more)) in all.chunks_exact_mut(16).zip(&sums).filter(|(_, sum)| sum.0 > 0 || sum.1 > 0) {
            let sign = SIGN[7 * (signs.offset + 2 * signs.kind) + if more > 0 && sum == 0 { 0 } else { sum.min(6) }];
            for value in block.iter_mut().filter(|value| **value > 0) {
                if range.symbol(&[sign, 0], 8) == 0 {
                    *value = -*value;
                }
            }
        }
        all
    }
    fn play(&mut self, signs: &Signs, pulses: &[i16], after: After, out: &mut [i16]) {
        let (book, long, keep) = (self.shapes(), 5 * self.khz, 20 * self.khz);
        let order = book.order;
        let mut gains = [0i32; 4];
        for k in 0..self.parts {
            let index = signs.gains[k];
            self.loudness = if k == 0 && after != After::Before {
                index.max(self.loudness - 16)
            } else {
                let (step, edge) = (index - 4, 8 + self.loudness);
                self.loudness + if step > edge { 2 * step - edge } else { step }
            }.clamp(0, 63);
            gains[k] = power((low(1_907_825, self.loudness) + 2090).min(3967));
        }
        // Klangfarbe
        let (habits, mut shape, mut last) = (self.habits(signs.rough), [0i16; 16], 0i32);
        for i in (0..order).rev() {
            let value = signs.fine[i] << 10;
            last = (last * habits[i].1 >> 8).wrapping_add(low(value - 102 * value.signum(), book.step));
            let at = signs.rough * order + i;
            shape[i] = (((last << 14) / i32::from(book.weights[at])).wrapping_add(i32::from(book.rough[at]) << 7)).clamp(0, 32767) as i16;
        }
        apart(&mut shape[..order], book.apart);
        let now = filter(&shape[..order]);
        let blend = if self.first { 4 } else { signs.blend };
        let filters = if blend < 4 {
            let mut between = self.shape;
            between.iter_mut().zip(&shape).for_each(|(old, &new)| *old = (i32::from(*old) + (blend * (i32::from(new) - i32::from(*old)) >> 2)) as i16);
            [filter(&between[..order]), now]
        } else {
            [now, now]
        };
        self.shape = shape;
        let voiced = signs.kind == VOICED;
        let lag = |k: usize| {
            let step = match (self.khz, self.parts) { (8, 4) => LAGS_LOW[k][signs.contour], (8, _) => LAGS_LOW_SHORT[k][signs.contour], (_, 4) => LAGS[k][signs.contour], _ => LAGS_SHORT[k][signs.contour] };
            (2 * self.khz as i32 + signs.lag + i32::from(step)).clamp(2 * self.khz as i32, 18 * self.khz as i32) as usize
        };
        // Die Anregung
        let offset = i32::from(OFFSETS[signs.kind / 2][signs.offset]) << 4;
        let mut seed = signs.seed;
        let mut push = [0i32; 320];
        for (to, &pulse) in push.iter_mut().zip(pulses).take(self.parts * long) {
            seed = seed.wrapping_mul(196_314_165).wrapping_add(907_633_515);
            let value = (i32::from(pulse) << 14) - 1280 * i32::from(pulse.signum()) + offset;
            *to = if seed < 0 { value.wrapping_neg() } else { value };
            seed = seed.wrapping_add(pulse.into());
        }
        // Hinter dem, was früher herauskam, entsteht das Neue.
        let mut past = [0i16; 640];
        past[..keep].copy_from_slice(&self.past[..keep]);
        let mut echo = [0i32; 640];
        for k in 0..self.parts {
            let (coefficients, gain, begin) = (&filters[k / 2], gains[k], keep + k * long);
            let mut less = inverse(gain, 47);
            let change = if gain == self.gain { 1 << 16 } else { divided(self.gain, gain, 16) };
            if gain != self.gain {
                self.filter.iter_mut().for_each(|value| *value = full(change, *value));
            }
            self.gain = gain;
            let mut own = [0i32; 80];
            own[..long].copy_from_slice(&push[k * long..(k + 1) * long]);
            if voiced {
                let lag = lag(k);
                if k == 0 || k == 2 && blend < 4 {
                    // Den Filter aus dem Alten wieder herausrechnen
                    if k == 0 {
                        less = low(less, LONG_SCALES[signs.scale].into()) << 2;
                    }
                    for at in begin - lag - 2..begin {
                        let guess = (0..order).fold(0i32, |sum, j| sum.wrapping_add(i32::from(coefficients[j]) * i32::from(past[at - 1 - j])));
                        echo[at] = low(less, clip(near((i32::from(past[at]) << 12).wrapping_sub(guess), 12)).into());
                    }
                } else if change != 1 << 16 {
                    echo[begin - lag - 2..begin].iter_mut().for_each(|value| *value = full(change, *value));
                }
                let taps = match signs.period { 0 => &LONG_0[signs.long[k]], 1 => &LONG_1[signs.long[k]], _ => &LONG_2[signs.long[k]] };
                for (i, value) in own[..long].iter_mut().enumerate() {
                    let guess = (0..5).fold(2i32, |sum, j| sum.wrapping_add(low(echo[begin + i - lag + 2 - j], i32::from(taps[j]) << 7)));
                    *value = value.wrapping_add(guess << 1);
                    echo[begin + i] = *value << 1;
                }
            }
            let mut state = [0i32; 96];
            state[..16].copy_from_slice(&self.filter);
            for i in 0..long {
                let guess = (0..order).fold(order as i32 / 2, |sum, j| sum.wrapping_add(low(state[15 + i - j], coefficients[j].into())));
                state[16 + i] = own[i].saturating_add(up(guess, 4));
                past[begin + i] = clip(near(full(state[16 + i], gain >> 6), 8));
            }
            self.filter.copy_from_slice(&state[long..long + 16]);
        }
        let count = self.parts * long;
        out[..count].copy_from_slice(&past[keep..keep + count]);
        self.past[..keep].copy_from_slice(&past[count..count + keep]);
        self.first = false;
    }
}
/// Verteilt eine Summe auf zwei Hälften und die wieder, bis zum einzelnen Wert.
fn split(range: &mut Range, sum: usize, to: &mut [i16]) {
    if sum == 0 {
        return;
    }
    let (table, half) = (match to.len() { 16 => &HALVES_16, 8 => &HALVES_8, 4 => &HALVES_4, 2 => &HALVES_2, _ => return to[0] = sum as i16 }, to.len() / 2);
    let left = (range.symbol(&table[usize::from(HALVES_AT[sum])..], 8) as usize).min(sum);
    let (a, b) = to.split_at_mut(half);
    if half == 1 {
        (a[0], b[0]) = (left as i16, (sum - left) as i16);
    } else {
        split(range, left, a);
        split(range, sum - left, b);
    }
}
/// Von 8, 12 oder 16 kHz auf 48: erst doppelt so viele Werte, dann dazwischen lesen.
#[derive(Clone, Default)]
struct Faster {
    khz: usize,
    state: [i32; 6],
    last: [i16; 8],
    late: Vec<i16>,
}
impl Faster {
    fn new(khz: usize) -> Faster {
        Faster { khz, late: vec![0; match khz { 8 => 0, 12 => 4, _ => 7 }], ..Faster::default() }
    }
    fn run(&mut self, from: &[i16], out: &mut Vec<f32>) {
        const HALF: [[i32; 4]; 12] = [[189, -600, 617, 30567], [117, -159, -1070, 29704], [52, 221, -2392, 28276], [-4, 529, -3350, 26341], [-48, 758, -3956, 23973],
            [-80, 905, -4235, 21254], [-99, 972, -4222, 18278], [-107, 967, -3957, 15143], [-103, 896, -3487, 11950], [-91, 773, -2865, 8798], [-71, 611, -2143, 5784], [-46, 425, -1375, 2996]];
        const PASS: [[i32; 3]; 2] = [[1746, 14986, 39083 - 65536], [6854, 25769, 55542 - 65536]];
        let mut all = self.late.clone();
        all.extend(from);
        self.late = all.split_off(from.len());
        let mut step = ((self.khz << 15) / 48 << 2) as i32;
        while full(step, 48_000) < self.khz as i32 * 2000 {
            step += 1;
        }
        let (first, rest) = all.split_at(self.khz);
        for block in core::iter::once(first).chain(rest.chunks(10 * self.khz)) {
            let mut twice = Vec::with_capacity(8 + 2 * block.len());
            twice.extend(self.last);
            for &value in block {
                let value = i32::from(value) << 10;
                for (state, pass) in self.state.chunks_exact_mut(3).zip(&PASS) {
                    let mut now = value;
                    for (i, (state, &pass)) in state.iter_mut().zip(pass).enumerate() {
                        let gap = now.wrapping_sub(*state);
                        let part = low(gap, pass).wrapping_add(if i == 2 { gap } else { 0 });
                        let next = state.wrapping_add(part);
                        *state = now.wrapping_add(part);
                        now = next;
                    }
                    twice.push(clip(near(now, 10)));
                }
            }
            let mut at = 0i32;
            while at < (block.len() as i32) << 17 {
                let (from, part) = (&twice[(at >> 16) as usize..], ((at & 0xffff) * 12 >> 16) as usize);
                let sum = (0..4).fold(0i32, |sum, j| sum.wrapping_add(i32::from(from[j]) * HALF[part][j]).wrapping_add(i32::from(from[7 - j]) * HALF[11 - part][j]));
                out.push(f32::from(clip(near(sum, 15))) / 32768.0);
                at += step;
            }
            self.last.copy_from_slice(&twice[2 * block.len()..]);
        }
    }
}
pub struct Voice {
    sides: [Side; 2],
    /// So viele Kanäle hatte das letzte Paket.
    count: usize,
    guess: [i32; 2],
    lead: [[i16; 2]; 2],
    only_middle: bool,
    faster: [Faster; 2],
}
impl Voice {
    pub fn new() -> Voice {
        Voice { sides: [Side::new(), Side::new()], count: 0, guess: [0; 2], lead: [[0; 2]; 2], only_middle: false, faster: [Faster::default(), Faster::default()] }
    }
    /// Vergisst die Stimme, aber nicht, wie weit das Umrechnen auf 48 kHz ist.
    pub fn forget(&mut self) {
        (self.sides, self.guess, self.lead, self.only_middle) = ([Side::new(), Side::new()], [0; 2], [[0; 2]; 2], false);
    }
    fn guess(range: &mut Range) -> [i32; 2] {
        let both = range.symbol(&STEREO_BOTH, 8) as usize;
        let one = |range: &mut Range, high: usize| {
            let (at, step) = (range.symbol(&EVEN_3, 8) as usize + 3 * high, range.symbol(&EVEN_5, 8));
            let (from, to) = (i32::from(STEREO[at]), i32::from(STEREO[at + 1]));
            from + low(to - from, 6554) * (2 * step + 1)
        };
        let (a, b) = (one(range, both / 5), one(range, both % 5));
        [a - b, b]
    }
    /// Ein Rahmen von 10, 20, 40 oder 60 ms, links und rechts mit 48 kHz
    pub fn frame(&mut self, range: &mut Range, khz: usize, count: usize, ms: usize, out: &mut [Vec<f32>; 2]) {
        let (frames, parts) = (ms.div_ceil(20), if ms == 10 { 2 } else { 4 });
        if count > self.count {
            self.sides[1] = Side::new();
        }
        if self.faster[0].khz != khz {
            self.faster = [Faster::new(khz), Faster::new(khz)];
        }
        if count == 2 && self.count == 1 {
            (self.guess, self.lead[1], self.faster[1]) = ([0; 2], [0; 2], self.faster[0].clone());
        }
        self.count = count;
        self.sides[..count].iter_mut().for_each(|side| side.set(khz, parts));
        let (mut loud, mut again) = ([[false; 3]; 2], [[false; 3]; 2]);
        let mut any = [false; 2];
        for n in 0..count {
            loud[n][..frames].iter_mut().for_each(|loud| *loud = range.flag(1));
            any[n] = range.flag(1);
        }
        for n in (0..count).filter(|&n| any[n]) {
            let bits = match frames { 1 => 1, 2 => range.symbol(&AGAIN_2, 8) + 1, _ => range.symbol(&AGAIN_3, 8) + 1 };
            (0..frames).for_each(|i| again[n][i] = bits >> i & 1 != 0);
        }
        // Das Paket davor noch einmal in schlechter, falls es verloren ging. Hier fehlt nie eines, also nur überlesen.
        for i in 0..frames {
            for n in (0..count).filter(|&n| again[n][i]) {
                if count == 2 && n == 0 {
                    Self::guess(range);
                    if !again[1][i] {
                        range.symbol(&[64, 0], 8);
                    }
                }
                self.sides[n].read(range, true, if i > 0 && again[n][i - 1] { After::Before } else { After::Nothing });
            }
        }
        let long = parts * 5 * khz;
        for i in 0..frames {
            let (mut guess, mut only) = ([0; 2], false);
            if count == 2 {
                guess = Self::guess(range);
                only = !loud[1][i] && range.symbol(&[64, 0], 8) != 0;
                if !only && self.only_middle {
                    self.sides[1].calm();
                }
            }
            // Zwei Werte vom letzten Rahmen stehen davor.
            let mut both = [[0i16; 322]; 2];
            for n in 0..if only { 1 } else { count } {
                let after = if i == 0 { After::Nothing } else if n == 1 && self.only_middle { After::Gap } else { After::Before };
                let (signs, pulses) = self.sides[n].read(range, loud[n][i], after);
                self.sides[n].play(&signs, &pulses, after, &mut both[n][2..]);
            }
            self.only_middle = only;
            for n in 0..count {
                both[n][..2].copy_from_slice(&self.lead[n]);
                self.lead[n].copy_from_slice(&both[n][long..long + 2]);
            }
            if count == 2 {
                self.sides_from_middle(&mut both, guess, long, khz);
                self.faster[0].run(&both[0][1..=long], &mut out[0]);
                self.faster[1].run(&both[1][1..=long], &mut out[1]);
            } else {
                let from = out[0].len();
                self.faster[0].run(&both[0][1..=long], &mut out[0]);
                let (left, right) = out.split_at_mut(1);
                right[0].extend(&left[0][from..]);
            }
        }
    }
    /// Aus Mitte und Seite werden links und rechts. Die Seite hat sich zum Teil aus der Mitte erraten lassen.
    fn sides_from_middle(&mut self, both: &mut [[i16; 322]; 2], goal: [i32; 2], long: usize, khz: usize) {
        let slow = 8 * khz;
        let step = [0, 1].map(|i| near(i32::from((goal[i] - self.guess[i]) as i16) * i32::from((65536 / slow as i32) as i16), 16));
        let mut now = self.guess;
        let [middle, side] = both;
        for n in 0..long {
            now = if n < slow { [now[0] + step[0], now[1] + step[1]] } else { goal };
            let sum = (i32::from(middle[n]) + i32::from(middle[n + 2]) + 2 * i32::from(middle[n + 1])) << 9;
            let value = (i32::from(side[n + 1]) << 8).wrapping_add(low(sum, now[0])).wrapping_add(low(i32::from(middle[n + 1]) << 11, now[1]));
            side[n + 1] = clip(near(value, 8));
        }
        self.guess = goal;
        for (left, right) in middle[1..=long].iter_mut().zip(&mut side[1..=long]) {
            let (a, b) = (i32::from(*left), i32::from(*right));
            (*left, *right) = (clip(a + b), clip(a - b));
        }
    }
}
