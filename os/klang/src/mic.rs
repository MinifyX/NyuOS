// SPDX-License-Identifier: GPL-2.0-or-later
//! Sound of the own microphone: less noise, a gate that closes while nobody speaks, an equalizer, softer S sounds, even loudness and a limiter.
//!
//! Nothing here looks further ahead than the piece it was handed, so the chain adds no delay. What is off does not touch a single bit.
use super::*;
use alloc::{format, string::String};

/// 1 for filters. They need more digits than a loudness does.
pub const UNIT: i64 = 1 << 24;
/// The same for everything that leads to them
const FINE: i64 = 1 << 30;
/// Additional digits of the sound inside the filters. Without them deep bands would leave a rest when it gets quiet.
const EXTRA: u32 = 12;
/// Nothing in the filters gets beyond this: 30 dB above the loudest, and three bits more for what resonates.
const MOST: i64 = 1 << 32;
const MOST_INSIDE: i64 = 1 << 35;
/// Longer pieces are worked on in parts of this size, the kernel hands over exactly one.
const PIECE: usize = 10 * STEP;
/// In so many steps something is switched on or off.
const FADE: i64 = 20;

/// A power series: Every term is the one before times `factor`, divided by the next number. With `by` 2 it is divided by the next two and the signs alternate.
fn series(first: i64, factor: i64, from: i64, by: i64) -> i64 {
    let (mut term, mut sum, mut at) = (first, first, from);
    while term != 0 {
        term = (term * factor >> 30) / if by == 1 { at } else { -at * (at + 1) };
        sum += term;
        at += by;
    }
    sum
}
/// Tangent of `part / whole` of half a turn, which has to stay below a quarter
fn tangent(part: i64, whole: i64) -> i64 {
    let angle = 3_373_259_426 * part / whole;
    let square = angle * angle >> 30;
    let (sine, cosine) = (series(angle, square, 2, 2), series(FINE, square, 1, 2));
    sine * UNIT / cosine
}
/// How many times as high something gets with a tenth of a decibel times `tenths / parts`
fn times(tenths: i32, parts: i64) -> i64 {
    let power = i64::from(tenths) * 17_834_466 / parts;
    let (whole, rest) = (power >> 30, power & (FINE - 1));
    let value = series(FINE, rest * 744_261_118 >> 30, 1, 1);
    if whole < 0 { value >> (6 - whole) } else { value << whole >> 6 }
}
fn mul(a: i64, b: i64) -> i64 {
    (a * b + UNIT / 2) >> 24
}
fn div(a: i64, b: i64) -> i64 {
    a * UNIT / b
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    /// Takes away everything below, `gain` does not matter. Off at 0 Hz
    Cut,
    /// Everything below
    Low,
    Bell,
    /// Everything above
    High,
}
/// One point of the curve
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Band {
    pub kind: Kind,
    pub hertz: i32,
    /// In tenths of a decibel
    pub gain: i32,
    /// How narrow a bell is, in hundredths. The others do not have a width.
    pub narrow: i32,
}
impl Band {
    pub const MOST_GAIN: i32 = 120;
    pub const HERTZ: [i32; 2] = [50, 16_000];
    pub const NARROW: [i32; 2] = [25, 500];
    const fn new(kind: Kind, hertz: i32, narrow: i32) -> Band {
        Band { kind, hertz, gain: 0, narrow }
    }
    fn limited(self) -> Band {
        let hertz = if self.kind == Kind::Cut && self.hertz <= 0 { 0 } else { self.hertz.clamp(Self::HERTZ[0], Self::HERTZ[1]) };
        Band { hertz, gain: self.gain.clamp(-Self::MOST_GAIN, Self::MOST_GAIN), narrow: self.narrow.clamp(Self::NARROW[0], Self::NARROW[1]), ..self }
    }
    /// A shelf reaches its full height only some way behind its corner. The point shall lie on the curve, so the corner moves.
    fn corner(self) -> i64 {
        let hertz = i64::from(self.hertz) * 10;
        match self.kind {
            Kind::Low => hertz * 11 / 5,
            Kind::High => hertz * 5 / 11,
            _ => hertz,
        }
    }
}

/// A filter with two memories, after Andrew Simper: Its values may change while it runs without a click, and it stays stable for every `turn` and `damp` above 0.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shape {
    /// Tangent of half the angle at its corner, and how much it is damped there, both times `UNIT`
    pub turn: i64,
    pub damp: i64,
    /// How much of the sound itself, of the middle and of the deep part comes out
    pub parts: [i64; 3],
}
impl Shape {
    pub fn of(band: Band, rate: u32) -> Shape {
        let band = band.limited();
        // Close to half the rate there is no tangent.
        let whole = i64::from(rate) * 10;
        let turn = tangent(band.corner().clamp(100, whole * 2 / 5), whole);
        let (root, full) = (times(band.gain, 2), times(band.gain, 1));
        // The square root of 2: as steep as possible without a bump
        let even = 23_726_566;
        match band.kind {
            Kind::Cut if band.hertz == 0 => Shape { turn, damp: even, parts: [UNIT, 0, 0] },
            Kind::Cut => Shape { turn, damp: even, parts: [UNIT, -even, -UNIT] },
            Kind::Low => Shape { turn: div(turn, times(band.gain, 4)), damp: even, parts: [UNIT, mul(even, root - UNIT), full - UNIT] },
            Kind::High => Shape { turn: mul(turn, times(band.gain, 4)), damp: even, parts: [full, mul(mul(even, UNIT - root), root), UNIT - full] },
            Kind::Bell => {
                let damp = div(100 * UNIT / i64::from(band.narrow), root);
                Shape { turn, damp, parts: [UNIT, mul(damp, full - UNIT), 0] }
            }
        }
    }
    /// One step towards `goal`
    fn go(&mut self, goal: Shape) {
        let near = |own: &mut i64, goal: i64| {
            let way = goal - *own;
            *own += if way.abs() < 16 { way } else { way / 16 };
        };
        near(&mut self.turn, goal.turn);
        near(&mut self.damp, goal.damp);
        self.parts.iter_mut().zip(goal.parts).for_each(|(own, goal)| near(own, goal));
    }
    fn open(&self) -> i64 {
        UNIT * UNIT / (UNIT + mul(self.turn, self.turn + self.damp))
    }
}
/// Middle and deep part of the next value. `open` is `Shape::open`.
fn next(past: &mut [i64; 2], value: i64, turn: i64, open: i64) -> [i64; 2] {
    let middle = mul(past[0] + mul(turn, value - past[1]), open).clamp(-MOST_INSIDE, MOST_INSIDE);
    let deep = (past[1] + mul(turn, middle)).clamp(-MOST_INSIDE, MOST_INSIDE);
    *past = [(2 * middle - past[0]).clamp(-MOST_INSIDE, MOST_INSIDE), (2 * deep - past[1]).clamp(-MOST_INSIDE, MOST_INSIDE)];
    [middle, deep]
}
fn finer(value: i32) -> i64 {
    (i64::from(value) << EXTRA).clamp(-MOST, MOST)
}
fn coarser(value: i64) -> i32 {
    ((value + (1 << (EXTRA - 1))) >> EXTRA) as i32
}

/// The curve
struct Curve {
    now: [Shape; BANDS],
    goal: [Shape; BANDS],
    past: [[[i64; 2]; 2]; BANDS],
}
impl Curve {
    fn new(goal: [Shape; BANDS]) -> Curve {
        Curve { now: goal, goal, past: [[[0; 2]; 2]; BANDS] }
    }
    fn run(&mut self, pairs: &mut [Pair]) {
        for step in pairs.chunks_mut(STEP) {
            let old = self.now;
            self.now.iter_mut().zip(self.goal).for_each(|(now, goal)| now.go(goal));
            let open: [_; BANDS] = core::array::from_fn(|band| (old[band].open(), self.now[band].open()));
            for (at, pair) in step.iter_mut().enumerate() {
                for (side, own) in pair.iter_mut().enumerate() {
                    let mut value = finer(*own);
                    for band in 0..BANDS {
                        let [middle, deep] = next(&mut self.past[band][side], value, between((old[band].turn, self.now[band].turn), at), between(open[band], at));
                        let [a, b, c] = [0, 1, 2].map(|part| between((old[band].parts[part], self.now[band].parts[part]), at));
                        value = ((a * value + b * middle + c * deep + UNIT / 2) >> 24).clamp(-MOST, MOST);
                    }
                    *own = coarser(value);
                }
            }
        }
    }
}

/// Takes steady noise such as a fan out of the sound. Each of eight bands knows how quiet it gets at its quietest, and is turned down while it holds little more than that.
struct Noise {
    past: [[[i64; 2]; 2]; 8],
    shapes: [(i64, i64); 8],
    /// Height right now, on average, and the quietest lately
    quick: [i64; 8],
    usual: [i64; 8],
    floor: [i64; 8],
    gains: [Gain; 8],
    /// So many steps it only listens.
    wait: u32,
}
impl Noise {
    /// The first takes everything below, the last everything above.
    const HERTZ: [i64; 8] = [150, 260, 500, 960, 1_900, 3_600, 6_000, 8_000];
    /// With this the middle part is as loud at its pitch as it came in. The first and the last have no bump at their corner.
    const DAMP: [i64; 2] = [UNIT, 23_726_566];
    /// 12 dB. More, and what remains would start to warble.
    const LEAST: i64 = ONE / 4;
    fn new(rate: u32) -> Noise {
        let shapes = core::array::from_fn(|band| {
            let turn = tangent(Self::HERTZ[band], rate.into());
            (turn, Shape { turn, damp: Self::DAMP[usize::from(matches!(band, 0 | 7))], parts: [0; 3] }.open())
        });
        Noise { past: [[[0; 2]; 2]; 8], shapes, quick: [0; 8], usual: [0; 8], floor: [0; 8], gains: [Gain(ONE); 8], wait: 200 }
    }
    fn run(&mut self, pairs: &mut [Pair]) {
        for step in pairs.chunks_mut(STEP) {
            self.wait = self.wait.saturating_sub(1);
            for band in 0..8 {
                let (floor, quick) = (self.floor[band].max(1), self.quick[band]);
                // Up to three times the noise is noise, from six times on it is a voice.
                let goal = (Self::LEAST + (ONE - Self::LEAST) * (quick - 3 * floor).max(0) / (3 * floor)).min(ONE);
                let (from, to) = self.gains[band].go(if self.wait > 0 { ONE } else { goal }, 80, 4);
                let (turn, open) = self.shapes[band];
                let mut sum = 0;
                for (at, pair) in step.iter_mut().enumerate() {
                    let less = ONE - between((from, to), at);
                    for (side, own) in pair.iter_mut().enumerate() {
                        let value = finer(*own);
                        let [middle, deep] = next(&mut self.past[band][side], value, turn, open);
                        // A part of the middle belongs to both ends, otherwise it would get louder at their corner.
                        let part = match band {
                            0 => deep + middle * 15 / 16,
                            7 => value - deep - middle * 15 / 32,
                            _ => middle,
                        };
                        sum += part.abs();
                        if less > 0 {
                            *own = coarser(value - (part * less >> 16));
                        }
                    }
                }
                let height = sum / (2 * step.len() as i64);
                self.quick[band] += (height - quick) / if height > quick { 4 } else { 30 };
                self.usual[band] += (height - self.usual[band]) / 60;
                // Noise that gets louder is known again after a few seconds, a long vowel is not taken for it.
                self.floor[band] = if self.wait > 0 { self.usual[band] } else { self.usual[band].min(self.floor[band] + self.floor[band] / 2048 + 1) };
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct GateSet {
    pub on: bool,
    /// From here on it opens, in tenths of a decibel below the loudest
    pub open: i32,
    /// So much lower it closes again. With a single line it would flutter.
    pub below: i32,
    /// In milliseconds: until it is open, how long it stays open after the last word, and until it is closed
    pub attack: i32,
    pub hold: i32,
    pub release: i32,
}
impl GateSet {
    pub const NEW: GateSet = GateSet { on: false, open: -450, below: 60, attack: 1, hold: 200, release: 200 };
    pub const OPEN: [i32; 2] = [-800, 0];
    pub const BELOW: [i32; 2] = [0, 240];
    pub const ATTACK: [i32; 2] = [1, 100];
    /// A deep voice swings only every 12 ms.
    pub const HOLD: [i32; 2] = [20, 2_000];
    pub const RELEASE: [i32; 2] = [10, 2_000];
    fn limited(self) -> GateSet {
        let within = |value: i32, [least, most]: [i32; 2]| value.clamp(least, most);
        GateSet { on: self.on, open: within(self.open, Self::OPEN), below: within(self.below, Self::BELOW), attack: within(self.attack, Self::ATTACK), hold: within(self.hold, Self::HOLD),
            release: within(self.release, Self::RELEASE) }
    }
}
/// Closes while nobody speaks.
struct Gate {
    open: bool,
    hold: i32,
    gain: Gain,
}
impl Gate {
    const NEW: Gate = Gate { open: false, hold: 0, gain: Gain(0) };
    fn run(&mut self, set: GateSet, pairs: &mut [Pair]) {
        let line = |tenths: i32| times(tenths, 1) >> 9;
        let (open, close) = (line(set.open), line(set.open - set.below));
        for at in 0..pairs.len().div_ceil(STEP) {
            let top = top(ahead(pairs, at));
            if top >= open.max(1) || self.open && top >= close.max(1) {
                (self.open, self.hold) = (true, set.hold);
            } else if self.hold > 0 {
                self.hold -= 1;
            } else {
                self.open = false;
            }
            // `release` is the time until only a thousandth is left.
            let gain = self.gain.go(if self.open { ONE } else { 0 }, i64::from(set.release / 7).max(1), i64::from(set.attack / 2).max(1));
            let end = ((at + 1) * STEP).min(pairs.len());
            apply(&mut pairs[at * STEP..end], gain);
        }
    }
}

/// Nothing comes out louder than this, however much was added.
struct Limit {
    gain: Gain,
    hold: u32,
    low: i64,
}
impl Limit {
    const NEW: Limit = Limit { gain: Gain(ONE), hold: 0, low: ONE };
    const MOST: i64 = 31_000;
    fn run(&mut self, pairs: &mut [Pair]) {
        for at in 0..pairs.len().div_ceil(STEP) {
            let goal = (Self::MOST * ONE / top(ahead(pairs, at)).max(1)).min(ONE);
            if goal <= self.low || self.hold == 0 {
                (self.low, self.hold) = (goal, 15);
            } else {
                self.hold -= 1;
            }
            let gain = self.gain.go(self.low, 1, 80);
            let end = ((at + 1) * STEP).min(pairs.len());
            apply(&mut pairs[at * STEP..end], gain);
            // Only the first thousandth of a second of a piece can come without a warning.
            pairs[at * STEP..end].iter_mut().flatten().for_each(|value| *value = (*value).clamp(-Self::MOST as i32, Self::MOST as i32));
        }
    }
}

/// A cut and the five points of the curve
pub const BANDS: usize = 6;
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub on: bool,
    pub noise: bool,
    pub gate: GateSet,
    pub bands: [Band; BANDS],
    pub soft: bool,
    pub even: bool,
}
impl Settings {
    pub const NEW: Settings = Settings { on: false, noise: false, gate: GateSet::NEW, soft: false, even: false,
        bands: [Band::new(Kind::Cut, 0, 100), Band::new(Kind::Low, 130, 100), Band::new(Kind::Bell, 320, 100), Band::new(Kind::Bell, 1_000, 100), Band::new(Kind::Bell, 3_000, 100), Band::new(Kind::High, 7_000, 100)] };
    /// Every value where it may be. The kinds of the bands are fixed.
    pub fn limited(mut self) -> Settings {
        self.gate = self.gate.limited();
        for (band, first) in self.bands.iter_mut().zip(Self::NEW.bands) {
            *band = Band { kind: first.kind, ..*band }.limited();
        }
        self
    }
    /// As one line of text: on, noise, S sounds, even loudness, then the gate, then every band, separated by `|`
    pub fn write(&self) -> String {
        let GateSet { on, open, below, attack, hold, release } = self.gate;
        let mut text = format!("{}|{}|{}|{}|{},{open},{below},{attack},{hold},{release}", u8::from(self.on), u8::from(self.noise), u8::from(self.soft), u8::from(self.even), u8::from(on));
        self.bands.iter().for_each(|band| text += &format!("|{},{},{}", band.hertz, band.gain, band.narrow));
        text
    }
    /// `None` for anything that is not such a line. Values beyond what is possible end up at the nearest that is.
    pub fn read(text: &str) -> Option<Settings> {
        fn numbers<const N: usize>(text: &str) -> Option<[i32; N]> {
            let mut all = [0; N];
            let mut parts = text.split(',');
            for own in &mut all {
                *own = parts.next()?.parse().ok()?;
            }
            parts.next().is_none().then_some(all)
        }
        let switch = |text: &str| match text { "0" => Some(false), "1" => Some(true), _ => None };
        let mut parts = text.split('|');
        let mut next = || parts.next();
        let mut set = Settings { on: switch(next()?)?, noise: switch(next()?)?, soft: switch(next()?)?, even: switch(next()?)?, ..Settings::NEW };
        let [on, open, below, attack, hold, release] = numbers(next()?)?;
        set.gate = GateSet { on: on == 1, open, below, attack, hold, release };
        for band in &mut set.bands {
            [band.hertz, band.gain, band.narrow] = numbers(next()?)?;
        }
        parts.next().is_none().then(|| set.limited())
    }
    fn is_curved(&self) -> bool {
        self.bands.iter().any(|band| if band.kind == Kind::Cut { band.hertz != 0 } else { band.gain != 0 })
    }
}

/// Runs something only while it is on, and crosses over when that changes. `false`: It is off and may forget everything.
fn faded(mix: &mut i64, on: bool, pairs: &mut [Pair], run: impl FnOnce(&mut [Pair])) -> bool {
    if *mix == if on { ONE } else { 0 } {
        if on {
            run(pairs);
        }
        return on;
    }
    let mut before = [[0; 2]; PIECE];
    let before = &mut before[..pairs.len()];
    before.copy_from_slice(pairs);
    run(pairs);
    for (step, before) in pairs.chunks_mut(STEP).zip(before.chunks(STEP)) {
        let old = *mix;
        *mix = (old + if on { ONE } else { -ONE } / FADE).clamp(0, ONE);
        for (at, (own, before)) in step.iter_mut().zip(before).enumerate() {
            let much = between((old, *mix), at);
            *own = [0, 1].map(|side| ((i64::from(own[side]) * much + i64::from(before[side]) * (ONE - much)) >> 16) as i32);
        }
    }
    true
}

/// Everything one after the other
pub struct Chain {
    rate: u32,
    set: Settings,
    /// How far each part is switched on, in the order they run
    mixes: [i64; 6],
    noise: Noise,
    gate: Gate,
    curve: Curve,
    soft: Soft,
    even: Even,
    limit: Limit,
    level: u32,
}
impl Chain {
    /// `rate`: so many pairs make up a second.
    pub fn new(rate: u32, set: Settings) -> Chain {
        let rate = rate.clamp(32_000, 192_000);
        let set = set.limited();
        let curve = Curve::new(set.bands.map(|band| Shape::of(band, rate)));
        Chain { rate, set, mixes: [0; 6], noise: Noise::new(rate), gate: Gate::NEW, curve, soft: Soft::NEW, even: Even::NEW, limit: Limit::NEW, level: 0 }
    }
    pub fn settings(&self) -> Settings {
        self.set
    }
    /// From now on this is where it goes, gliding.
    pub fn set(&mut self, set: Settings) {
        self.set = set.limited();
        self.curve.goal = self.set.bands.map(|band| Shape::of(band, self.rate));
    }
    /// Nothing would change, not even the last rest of something just switched off.
    pub fn is_idle(&self) -> bool {
        !self.set.on && self.mixes == [0; 6]
    }
    /// How loud the last piece was where the gate listens, 32768 is the loudest, and whether the gate lets it through
    pub fn level(&self) -> (u32, bool) {
        (self.level, !(self.set.on && self.set.gate.on) || self.gate.open)
    }
    pub fn run(&mut self, pairs: &mut [Pair]) {
        pairs.chunks_mut(PIECE).for_each(|piece| self.piece(piece));
    }
    fn piece(&mut self, pairs: &mut [Pair]) {
        let Chain { rate, set, mixes: [noise, gate, curve, soft, even, limit], .. } = self;
        let on = set.on;
        if !faded(noise, on && set.noise, pairs, |pairs| self.noise.run(pairs)) && self.noise.wait < 200 {
            self.noise = Noise::new(*rate);
        }
        self.level = top(pairs).min(1 << 15) as u32;
        if !faded(gate, on && set.gate.on, pairs, |pairs| self.gate.run(set.gate, pairs)) {
            self.gate = Gate::NEW;
        }
        if !faded(curve, on && set.is_curved(), pairs, |pairs| self.curve.run(pairs)) {
            self.curve = Curve::new(self.curve.goal);
        }
        if !faded(soft, on && set.soft, pairs, |pairs| self.soft.run(pairs)) {
            self.soft = Soft::NEW;
        }
        if !faded(even, on && set.even, pairs, |pairs| self.even.run(pairs)) {
            self.even = Even::NEW;
        }
        // The limiter goes last, otherwise a rest of the others could be too loud.
        let others = [*noise, *gate, *curve, *soft, *even] != [0; 5];
        // It has to be there from the first moment. That is not heard, as it starts out changing nothing.
        if others {
            *limit = ONE;
        }
        if !faded(limit, others, pairs, |pairs| self.limit.run(pairs)) {
            self.limit = Limit::NEW;
        }
    }
}

#[cfg(test)]
mod tests;
