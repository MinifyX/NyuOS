// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-2-Clause
//! How RAR 5 and 7 pack. Here are also the parts that the older RAR needs too: bits, codes and filters.
//! After the reader of libarchive, see `rar.rs` for its license.
use super::*;
use alloc::collections::VecDeque;

/// Bits from the highest on. Behind the end come zeros, to take them is an error.
pub struct Bits<'a> {
    input: Input<'a>,
    store: u64,
    count: u32,
    made_up: u32,
}
impl<'a> Bits<'a> {
    pub fn new(input: Input<'a>) -> Self {
        Bits { input, store: 0, count: 0, made_up: 0 }
    }
    /// Up to 32, without taking them
    #[inline]
    pub fn see(&mut self, count: u32) -> Got<u32> {
        while self.count < count {
            let byte = if self.input.is_empty()? {
                self.made_up += 8;
                0
            } else {
                self.input.byte()?
            };
            self.store = self.store << 8 | u64::from(byte);
            self.count += 8;
        }
        Ok((self.store >> (self.count - count) & ((1 << count) - 1)) as u32)
    }
    #[inline]
    pub fn skip(&mut self, count: u32) -> Got {
        self.count -= count;
        if self.made_up > self.count { Err(Fault::Broken) } else { Ok(()) }
    }
    #[inline]
    pub fn take(&mut self, count: u32) -> Got<u32> {
        let value = self.see(count)?;
        self.skip(count)?;
        Ok(value)
    }
    pub fn byte(&mut self) -> Got<u8> {
        Ok(self.take(8)? as u8)
    }
    /// To the next whole byte
    pub fn align(&mut self) -> Got {
        self.skip(self.count % 8)
    }
    /// How many bits were taken so far
    pub fn place(&self) -> u64 {
        8 * self.input.count + u64::from(self.made_up) - u64::from(self.count)
    }
    /// Is there not even one whole byte left?
    pub fn is_over(&mut self) -> Got<bool> {
        Ok(self.count - self.made_up.min(self.count) < 8 && self.input.is_empty()?)
    }
}
const LONGEST: usize = 15;
const QUICK: u32 = 10;
/// A code from its lengths. Short ones are found at once.
pub struct Code {
    quick: Vec<u16>,
    ends: [u32; LONGEST + 1],
    starts: [u32; LONGEST + 1],
    symbols: Vec<u16>,
}
impl Code {
    pub fn new(lengths: &[u8]) -> Got<Self> {
        let mut code = Code { quick: alloc::vec![0; 1 << QUICK], ends: [0; LONGEST + 1], starts: [0; LONGEST + 1], symbols: Vec::new() };
        let mut next = 0u32;
        for length in 1..=LONGEST {
            code.starts[length] = (code.symbols.len() as u32).wrapping_sub(next);
            for (symbol, _) in lengths.iter().enumerate().filter(|one| usize::from(*one.1) == length) {
                if let Some(free) = QUICK.checked_sub(length as u32) {
                    let from = (next as usize) << free;
                    code.quick.get_mut(from..from + (1 << free)).ok_or(Fault::Broken)?.fill((symbol as u16) << 4 | length as u16);
                }
                code.symbols.push(symbol as u16);
                next += 1;
            }
            if next > 1 << length {
                return Err(Fault::Broken);
            }
            code.ends[length] = next;
            next <<= 1;
        }
        Ok(code)
    }
    #[inline]
    pub fn read(&self, bits: &mut Bits) -> Got<usize> {
        let all = bits.see(LONGEST as u32)?;
        let quick = self.quick[(all >> (LONGEST as u32 - QUICK)) as usize];
        if quick != 0 {
            bits.skip(u32::from(quick & 15))?;
            return Ok(usize::from(quick >> 4));
        }
        for length in QUICK as usize + 1..=LONGEST {
            let code = all >> (LONGEST - length);
            if code < self.ends[length] {
                bits.skip(length as u32)?;
                return self.symbols.get(self.starts[length].wrapping_add(code) as usize).map(|&symbol| symbol.into()).ok_or(Fault::Broken);
            }
        }
        Err(Fault::Broken)
    }
}
/// The lengths of all codes, packed with a small code themselves. With `add` they count from the ones before.
pub fn lengths(bits: &mut Bits, all: &mut [u8], add: bool) -> Got {
    let (mut small, mut at) = ([0u8; 20], 0);
    while at < small.len() {
        let length = bits.take(4)? as u8;
        let zeros = if length == 15 { bits.take(4)? as usize } else { 0 };
        if zeros == 0 {
            small[at] = length;
            at += 1;
        } else {
            at += zeros + 2;
        }
    }
    let (code, mut at) = (Code::new(&small)?, 0);
    while at < all.len() {
        let symbol = code.read(bits)?;
        if symbol < 16 {
            all[at] = symbol as u8 + if add { all[at] } else { 0 } & 15;
            at += 1;
            continue;
        }
        let count = if symbol & 1 == 0 { 3 + bits.take(3)? } else { 11 + bits.take(7)? } as usize;
        let value = if symbol >= 18 { 0 } else { *at.checked_sub(1).and_then(|before| all.get(before)).ok_or(Fault::Broken)? };
        let end = (at + count).min(all.len());
        all[at..end].fill(value);
        at = end;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum How {
    /// The difference to the same channel before, all channels one after the other
    Delta(usize),
    /// Calls in programs, and with `true` jumps too
    Calls(bool),
    Arm,
    /// Pictures: bytes per line, and where red is
    Picture(usize, usize),
    Sound(usize),
}
pub struct Filter {
    pub start: u64,
    pub size: usize,
    pub how: How,
}
/// Pieces that are changed once they are complete
#[derive(Default)]
pub struct Filters {
    queue: VecDeque<Filter>,
    /// What waits here, and the place of its first byte
    held: Vec<u8>,
    at: u64,
}
impl Filters {
    pub fn add(&mut self, filter: Filter) -> Got {
        let last = self.queue.back().map_or(self.at, |last| last.start);
        if filter.start < last || self.queue.len() >= 1 << 13 {
            return Err(Fault::Broken);
        }
        self.queue.push_back(filter);
        Ok(())
    }
    /// Takes what is new in the window and hands over what is finished. `start` is where the file begins.
    fn pass(&mut self, window: &mut Window, start: u64, out: &mut Vec<u8>) -> Got {
        window.take(&mut self.held);
        loop {
            let Some(first) = self.queue.front() else {
                self.at += self.held.len() as u64;
                out.append(&mut self.held);
                return Ok(());
            };
            let gap = first.start.checked_sub(self.at).ok_or(Fault::Broken)?.min(self.held.len() as u64);
            out.extend(self.held.drain(..gap as usize));
            self.at += gap;
            let (place, size) = (first.start, first.size);
            if place != self.at || self.held.len() < size {
                return Ok(());
            }
            while let Some(next) = self.queue.pop_front_if(|next| next.start == place && next.size == size) {
                next.how.apply(&mut self.held[..size], place - start)?;
            }
            out.extend(self.held.drain(..size));
            self.at += size as u64;
        }
    }
    fn is_empty(&self) -> bool {
        self.queue.is_empty() && self.held.is_empty()
    }
    pub fn clear(&mut self, at: u64) {
        self.queue.clear();
        self.held.clear();
        self.at = at;
    }
}
impl How {
    /// `place` is where the piece lies in the file.
    fn apply(self, data: &mut [u8], place: u64) -> Got {
        match self {
            How::Calls(jumps) => {
                let mut at = 0;
                while at + 4 < data.len() {
                    at += 1;
                    if data[at - 1] != 0xe8 && !(jumps && data[at - 1] == 0xe9) {
                        continue;
                    }
                    let here = (place.wrapping_add(at as u64) & 0xff_ffff) as u32;
                    let to = long(data, at)?;
                    let new = if to < 1 << 24 { to.wrapping_sub(here) } else if to >> 31 != 0 && to.wrapping_add(here) >> 31 == 0 { to.wrapping_add(1 << 24) } else { to };
                    data[at..at + 4].copy_from_slice(&new.to_le_bytes());
                    at += 4;
                }
            }
            How::Arm => for (at, four) in (0u64..).zip(data.as_chunks_mut::<4>().0) {
                if four[3] == 0xeb {
                    let to = u32::from_le_bytes([four[0], four[1], four[2], 0]).wrapping_sub((place / 4).wrapping_add(at) as u32);
                    four[..3].copy_from_slice(&to.to_le_bytes()[..3]);
                }
            },
            How::Delta(channels) => {
                let (from, mut bytes) = (data.to_vec(), 0);
                for channel in 0..channels {
                    let mut last = 0u8;
                    for to in data.iter_mut().skip(channel).step_by(channels) {
                        last = last.wrapping_sub(from[bytes]);
                        *to = last;
                        bytes += 1;
                    }
                }
            }
            How::Picture(line, red) => {
                let mut from = data.to_vec().into_iter();
                for channel in 0..3 {
                    let mut last = 0u8;
                    for at in (channel..data.len()).step_by(3) {
                        let mut guess = last;
                        if let Some(before) = at.checked_sub(line) {
                            let (corner, above) = (data[before], data[before + 3]);
                            let far = |from: u8| (i32::from(last) + i32::from(above) - i32::from(corner) - i32::from(from)).abs();
                            guess = if far(last) <= far(above) && far(last) <= far(corner) { last } else if far(above) <= far(corner) { above } else { corner };
                        }
                        last = guess.wrapping_sub(from.next().unwrap_or(0));
                        data[at] = last;
                    }
                }
                for at in (red..data.len().saturating_sub(2)).step_by(3) {
                    let green = data[at + 1];
                    data[at] = data[at].wrapping_add(green);
                    data[at + 2] = data[at + 2].wrapping_add(green);
                }
            }
            How::Sound(channels) => {
                let mut from = data.to_vec().into_iter();
                for channel in 0..channels {
                    let (mut weights, mut steps, mut errors) = ([0i32; 3], [0i32; 3], [0i32; 7]);
                    let (mut last, mut change) = (0u8, 0i32);
                    for (round, to) in data.iter_mut().skip(channel).step_by(channels).enumerate() {
                        steps = [change, change - steps[0], steps[1]];
                        let guess = 8 * i32::from(last) + weights.iter().zip(steps).map(|(weight, step)| weight * step).sum::<i32>();
                        let value = from.next().unwrap_or(0);
                        let now = ((guess >> 3) as u8).wrapping_sub(value);
                        let miss = i32::from(value as i8) << 3;
                        errors[0] += miss.abs();
                        for (two, step) in errors[1..].as_chunks_mut::<2>().0.iter_mut().zip(steps) {
                            two[0] += (miss - step).abs();
                            two[1] += (miss + step).abs();
                        }
                        change = i32::from(now.wrapping_sub(last) as i8);
                        (last, *to) = (now, now);
                        if round % 32 == 0 {
                            let best = (0..7).min_by_key(|&at| errors[at]).unwrap_or(0);
                            errors = [0; 7];
                            if best > 0 {
                                let weight = &mut weights[(best - 1) / 2];
                                if best & 1 == 1 { if *weight >= -16 { *weight -= 1 } } else if *weight < 16 { *weight += 1 }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// Everything that stays from one file to the next in a solid archive, for both kinds of packing
pub struct Common {
    pub window: Window,
    pub filters: Filters,
    /// Where the current file begins
    pub start: u64,
    /// The last four distances and the last length
    pub old: [usize; 4],
    pub length: usize,
}
impl Common {
    pub fn new(reach: u64) -> Got<Self> {
        Ok(Common { window: Window::new(reach)?, filters: Filters::default(), start: 0, old: [0; 4], length: 0 })
    }
    pub fn begin(&mut self, solid: bool) {
        if !solid {
            self.window.reset();
            (self.old, self.length) = ([0; 4], 0);
        }
        self.start = self.window.all;
        self.filters.clear(self.start);
    }
    pub fn flush(&mut self, out: &mut Vec<u8>) -> Got {
        self.filters.pass(&mut self.window, self.start, out)
    }
    pub fn finish(&self) -> Got {
        if self.filters.is_empty() { Ok(()) } else { Err(Fault::Broken) }
    }
    pub fn copy(&mut self, distance: usize, length: usize) -> Got {
        self.length = length;
        self.window.copy(distance, length)
    }
    /// A new distance moves to the front.
    pub fn remember(&mut self, distance: usize) {
        self.old.rotate_right(1);
        self.old[0] = distance;
    }
    /// An old one is used again and moves to the front.
    pub fn again(&mut self, which: usize) -> usize {
        self.old[..=which].rotate_right(1);
        self.old[0]
    }
}

pub struct New {
    pub common: Common,
    codes: Option<[Code; 4]>,
    /// RAR 7 knows more distances.
    wide: bool,
}
impl New {
    pub fn new(reach: u64, wide: bool) -> Got<Self> {
        Ok(New { common: Common::new(reach)?, codes: None, wide })
    }
    pub fn begin(&mut self, solid: bool) {
        self.common.begin(solid);
        if !solid {
            self.codes = None;
        }
    }
}
pub struct Unpacked<'x, 'a> {
    pub state: &'x mut New,
    bits: Bits<'a>,
    /// Where the current block ends, in bits
    end: u64,
    last: bool,
    done: bool,
}
impl<'x, 'a> Unpacked<'x, 'a> {
    pub fn new(input: Input<'a>, state: &'x mut New) -> Self {
        Unpacked { state, bits: Bits::new(input), end: 0, last: false, done: false }
    }
    fn head(&mut self) -> Got {
        self.bits.align()?;
        let (flags, sum) = (self.bits.byte()?, self.bits.byte()?);
        let (mut size, mut check) = (0u64, 0x5a ^ flags ^ sum);
        for at in 0..=u32::from(flags >> 3 & 7) {
            let byte = self.bits.byte()?;
            check ^= byte;
            size |= u64::from(byte) << (8 * at);
        }
        if check != 0 || flags >> 3 & 7 > 2 {
            return Err(Fault::Broken);
        }
        self.end = (self.bits.place() + 8 * size + u64::from(flags & 7) + 1).saturating_sub(8);
        self.last = flags & 0x40 != 0;
        if flags & 0x80 != 0 {
            let (mut all, far) = ([0; 306 + 80 + 16 + 44], if self.state.wide { 80 } else { 64 });
            let all = &mut all[..306 + far + 16 + 44];
            lengths(&mut self.bits, all, false)?;
            let (main, rest) = all.split_at(306);
            self.state.codes = Some([Code::new(main)?, Code::new(&rest[..far])?, Code::new(&rest[far..far + 16])?, Code::new(&rest[far + 16..])?]);
        }
        Ok(())
    }
    fn filter(&mut self) -> Got {
        let mut number = || {
            let count = self.bits.take(2)?;
            (0..=count).try_fold(0, |all, at| Ok(all | u64::from(self.bits.byte()?) << (8 * at)))
        };
        let (start, size) = (number()?, number()? as usize);
        let how = match self.bits.take(3)? {
            0 => How::Delta(self.bits.take(5)? as usize + 1),
            kind @ (1 | 2) => How::Calls(kind == 2),
            3 => How::Arm,
            _ => return Err(Fault::Method),
        };
        if size > 1 << 22 {
            return Err(Fault::Broken);
        }
        let common = &mut self.state.common;
        common.filters.add(Filter { start: common.window.all + start, size, how })
    }
    fn length(bits: &mut Bits, slot: usize) -> Got<usize> {
        if slot < 8 {
            return Ok(slot + 2);
        }
        let more = slot as u32 / 4 - 1;
        Ok(2 + ((4 | slot & 3) << more) + bits.take(more)? as usize)
    }
    fn distance(bits: &mut Bits, slot: usize, low: &Code) -> Got<usize> {
        if slot < 4 {
            return Ok(slot + 1);
        }
        let more = slot as u32 / 2 - 1;
        let mut distance = (2 | slot as u64 & 1) << more;
        if more < 4 {
            distance += u64::from(bits.take(more)?);
        } else {
            let high = (more - 4).saturating_sub(16);
            distance += u64::from(bits.take(high)?) << (more - high);
            distance += u64::from(bits.take(more - 4 - high)?) << 4;
            distance += low.read(bits)? as u64;
        }
        usize::try_from(distance + 1).map_err(|_| Fault::Broken)
    }
}
impl Stream for Unpacked<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let from = out.len();
        while out.len() == from && !self.done {
            self.state.common.window.prepare()?;
            while self.state.common.window.pending() < PIECE {
                let place = self.bits.place();
                if place >= self.end {
                    if place > self.end {
                        return Err(Fault::Broken);
                    }
                    if self.last {
                        self.done = true;
                        break;
                    }
                    self.head()?;
                    continue;
                }
                let state = &mut *self.state;
                let [main, far, low, again] = state.codes.as_ref().ok_or(Fault::Broken)?;
                let common = &mut state.common;
                match main.read(&mut self.bits)? {
                    byte @ 0..=255 => common.window.push(byte as u8),
                    256 => self.filter()?,
                    257 => if common.length > 0 {
                        common.copy(common.old[0], common.length)?;
                    },
                    which @ 258..=261 => {
                        let distance = common.again(which - 258);
                        let slot = again.read(&mut self.bits)?;
                        common.copy(distance, Self::length(&mut self.bits, slot)?)?;
                    }
                    slot => {
                        let length = Self::length(&mut self.bits, slot - 262)?;
                        let slot = far.read(&mut self.bits)?;
                        let distance = Self::distance(&mut self.bits, slot, low)?;
                        common.remember(distance);
                        let more = [0x100, 0x2000, 0x4_0000].iter().filter(|&&from| distance > from).count();
                        common.copy(distance, length + more)?;
                    }
                }
            }
            self.state.common.flush(out)?;
            if self.done {
                self.state.common.finish()?;
            }
        }
        Ok(())
    }
}
