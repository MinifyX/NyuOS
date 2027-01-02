// SPDX-License-Identifier: GPL-2.0-or-later
//! LZMA and LZMA2, after the description in the LZMA SDK by Igor Pavlov, which is in the public domain.
use super::*;
use alloc::vec;

const TOP: u32 = 1 << 24;
/// Every probability starts in the middle.
const HALF: u16 = 1 << 10;

struct Range {
    range: u32,
    code: u32,
}
impl Range {
    fn start(&mut self, input: &mut Input) -> Got {
        let [zero, code @ ..] = input.take::<5>()?;
        (self.range, self.code) = (u32::MAX, u32::from_be_bytes(code));
        if zero == 0 { Ok(()) } else { Err(Fault::Broken) }
    }
    #[inline(always)]
    fn refill(&mut self, input: &mut Input) -> Got {
        if self.range < TOP {
            self.range <<= 8;
            self.code = self.code << 8 | u32::from(input.byte()?);
        }
        Ok(())
    }
    #[inline(always)]
    fn bit(&mut self, input: &mut Input, chance: &mut u16) -> Got<usize> {
        self.refill(input)?;
        let bound = (self.range >> 11) * u32::from(*chance);
        if self.code < bound {
            self.range = bound;
            *chance += (2048 - *chance) >> 5;
            Ok(0)
        } else {
            self.range -= bound;
            self.code -= bound;
            *chance -= *chance >> 5;
            Ok(1)
        }
    }
    /// Bits that are all equally likely
    fn plain(&mut self, input: &mut Input, count: u32) -> Got<u32> {
        let mut value = 0;
        for _ in 0..count {
            self.refill(input)?;
            self.range >>= 1;
            let one = self.code >= self.range;
            if one {
                self.code -= self.range;
            }
            value = value << 1 | u32::from(one);
        }
        Ok(value)
    }
    /// A number with so many bits, from the highest on
    #[inline(always)]
    fn tree(&mut self, input: &mut Input, chances: &mut [u16], count: u32) -> Got<usize> {
        let mut at = 1;
        for _ in 0..count {
            at = at << 1 | self.bit(input, &mut chances[at])?;
        }
        Ok(at - (1 << count))
    }
    /// The same from the lowest on
    fn tree_back(&mut self, input: &mut Input, chances: &mut [u16], count: u32) -> Got<u32> {
        let (mut at, mut value) = (1, 0);
        for i in 0..count {
            let bit = self.bit(input, &mut chances[at])?;
            at = at << 1 | bit;
            value |= (bit as u32) << i;
        }
        Ok(value)
    }
}
struct Lengths {
    choice: [u16; 2],
    low: [[u16; 8]; 16],
    middle: [[u16; 8]; 16],
    high: [u16; 256],
}
impl Lengths {
    const NEW: Lengths = Lengths { choice: [HALF; 2], low: [[HALF; 8]; 16], middle: [[HALF; 8]; 16], high: [HALF; 256] };
    fn read(&mut self, range: &mut Range, input: &mut Input, place: usize) -> Got<usize> {
        if range.bit(input, &mut self.choice[0])? == 0 {
            Ok(2 + range.tree(input, &mut self.low[place], 3)?)
        } else if range.bit(input, &mut self.choice[1])? == 0 {
            Ok(10 + range.tree(input, &mut self.middle[place], 3)?)
        } else {
            Ok(18 + range.tree(input, &mut self.high, 8)?)
        }
    }
}
const STATES: usize = 12;
struct Model {
    range: Range,
    /// Bits of the previous byte and of the place that choose the chances for a letter, and those of the place for the rest
    lc: u32,
    lp: u32,
    pb: u32,
    letters: Vec<u16>,
    is_match: [[u16; 16]; STATES],
    is_again: [u16; STATES],
    /// Which of the last four distances it is
    again: [[u16; STATES]; 3],
    again_long: [[u16; 16]; STATES],
    slots: [[u16; 64]; 4],
    special: [u16; 115],
    low: [u16; 16],
    lengths: Lengths,
    again_lengths: Lengths,
    state: usize,
    /// The last four distances, 0 is the byte right before
    last: [u32; 4],
}
impl Model {
    /// One byte holds all three numbers.
    fn new(settings: u8) -> Got<Self> {
        let value = u32::from(settings);
        let (lc, lp, pb) = (value % 9, value / 9 % 5, value / 45);
        if pb > 4 {
            return Err(Fault::Broken);
        }
        Ok(Model { range: Range { range: 0, code: 0 }, lc, lp, pb, letters: vec![HALF; 0x300 << (lc + lp)], is_match: [[HALF; 16]; STATES], is_again: [HALF; STATES],
            again: [[HALF; STATES]; 3], again_long: [[HALF; 16]; STATES], slots: [[HALF; 64]; 4], special: [HALF; 115], low: [HALF; 16], lengths: Lengths::NEW, again_lengths: Lengths::NEW,
            state: 0, last: [0; 4] })
    }
    fn settings(&self) -> u8 {
        ((self.pb * 5 + self.lp) * 9 + self.lc) as u8
    }
    /// Unpacks until a piece is full or `left` bytes are done. `true`: the end was marked.
    fn run(&mut self, input: &mut Input, window: &mut Window, left: &mut u64) -> Got<bool> {
        let Model { range, lc, lp, pb, state, last, .. } = self;
        let (lc, lp, pb) = (*lc, *lp, (1usize << *pb) - 1);
        while *left > 0 && window.pending() < PIECE {
            let at = window.all as usize;
            let place = at & pb;
            if range.bit(input, &mut self.is_match[*state][place])? == 0 {
                let before = if window.all == 0 { 0 } else { usize::from(window.back(1)) };
                let set = ((at & ((1 << lp) - 1)) << lc) + (before >> (8 - lc));
                let chances = &mut self.letters[0x300 * set..][..0x300];
                let mut letter = 1;
                if *state >= 7 {
                    // After a repetition it is likely not the byte with which it would go on.
                    let mut other = usize::from(window.back(last[0] as usize + 1));
                    while letter < 0x100 {
                        let wanted = other >> 7 & 1;
                        other <<= 1;
                        let bit = range.bit(input, &mut chances[((1 + wanted) << 8) + letter])?;
                        letter = letter << 1 | bit;
                        if bit != wanted {
                            break;
                        }
                    }
                }
                while letter < 0x100 {
                    letter = letter << 1 | range.bit(input, &mut chances[letter])?;
                }
                window.push(letter as u8);
                *left -= 1;
                *state = match *state { 0..=3 => 0, old @ 4..=9 => old - 3, old => old - 6 };
                continue;
            }
            let length = if range.bit(input, &mut self.is_again[*state])? == 0 {
                let length = self.lengths.read(range, input, place)?;
                *state = if *state < 7 { 7 } else { 10 };
                let slot = range.tree(input, &mut self.slots[(length - 2).min(3)], 6)?;
                let distance = if slot < 4 { slot as u32 } else {
                    let count = (slot as u32 >> 1) - 1;
                    let start = (2 | slot as u32 & 1) << count;
                    start + if slot < 14 { range.tree_back(input, &mut self.special[start as usize - slot..], count)? } else {
                        (range.plain(input, count - 4)? << 4) + range.tree_back(input, &mut self.low, 4)?
                    }
                };
                if distance == u32::MAX {
                    return Ok(true);
                }
                *last = [distance, last[0], last[1], last[2]];
                length
            } else {
                if window.all == 0 {
                    return Err(Fault::Broken);
                }
                if range.bit(input, &mut self.again[0][*state])? == 0 {
                    if range.bit(input, &mut self.again_long[*state][place])? == 0 {
                        *state = if *state < 7 { 9 } else { 11 };
                        window.copy((last[0] as usize).saturating_add(1), 1)?;
                        *left -= 1;
                        continue;
                    }
                } else if range.bit(input, &mut self.again[1][*state])? == 0 {
                    last.swap(0, 1);
                } else if range.bit(input, &mut self.again[2][*state])? == 0 {
                    *last = [last[2], last[0], last[1], last[3]];
                } else {
                    *last = [last[3], last[0], last[1], last[2]];
                }
                *state = if *state < 7 { 8 } else { 11 };
                self.again_lengths.read(range, input, place)?
            };
            *left = left.checked_sub(length as u64).ok_or(Fault::Broken)?;
            window.copy((last[0] as usize).saturating_add(1), length)?;
        }
        Ok(false)
    }
}

/// Plain LZMA, the size is known from outside.
pub struct Lzma<'a> {
    input: Input<'a>,
    model: Model,
    window: Window,
    left: u64,
    begun: bool,
}
impl<'a> Lzma<'a> {
    /// `settings`: one byte for the model and four for the size of the dictionary
    pub fn new(input: Input<'a>, settings: &[u8], size: u64) -> Got<Self> {
        let model = Model::new(*settings.first().ok_or(Fault::Broken)?)?;
        Ok(Lzma { input, model, window: Window::new(u64::from(long(settings, 1)?).max(4096).min(size))?, left: size, begun: false })
    }
}
impl Stream for Lzma<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        if !core::mem::replace(&mut self.begun, true) {
            self.model.range.start(&mut self.input)?;
        }
        self.window.prepare()?;
        if self.model.run(&mut self.input, &mut self.window, &mut self.left)? && self.left > 0 {
            return Err(Fault::Broken);
        }
        self.window.take(out);
        Ok(())
    }
}

enum Chunk {
    Head,
    /// So many bytes stand there as they are.
    Plain(u64),
    /// So many to unpack, and where the packed ones have to end
    Packed(u64, u64),
    End,
}
/// LZMA in chunks, each with its own sizes. The input comes from outside, because something else can follow behind it.
pub struct Lzma2 {
    model: Option<Model>,
    window: Window,
    chunk: Chunk,
    /// The first chunk has to start with an empty dictionary.
    begun: bool,
}
impl Lzma2 {
    /// `size` stands in one byte. If `most` is known, more than that is never needed.
    pub fn new(size: u8, most: u64) -> Got<Self> {
        let size = match size {
            40 => u64::from(u32::MAX),
            0..40 => (2 | u64::from(size) & 1) << (size / 2 + 11),
            _ => return Err(Fault::Broken),
        };
        Ok(Lzma2 { model: None, window: Window::new(size.min(most))?, chunk: Chunk::Head, begun: false })
    }
    /// The next piece, nothing at the end
    pub fn next(&mut self, input: &mut Input, out: &mut Vec<u8>) -> Got {
        while self.window.pending() == 0 {
            self.window.prepare()?;
            match &mut self.chunk {
                Chunk::End => return Ok(()),
                Chunk::Head => self.chunk = self.head(input)?,
                Chunk::Plain(left) => {
                    if input.is_empty()? {
                        return Err(Fault::Broken);
                    }
                    let here = input.here();
                    let size = (here.len() as u64).min(*left).min(PIECE as u64) as usize;
                    self.window.extend(&here[..size]);
                    input.skip(size);
                    *left -= size as u64;
                    if *left == 0 {
                        self.chunk = Chunk::Head;
                    }
                }
                Chunk::Packed(left, end) => {
                    let Some(model) = &mut self.model else { return Err(Fault::Broken) };
                    if model.run(input, &mut self.window, left)? {
                        return Err(Fault::Broken);
                    }
                    if *left == 0 {
                        model.range.refill(input)?;
                        if input.count != *end || model.range.code != 0 {
                            return Err(Fault::Broken);
                        }
                        self.chunk = Chunk::Head;
                    }
                }
            }
        }
        self.window.take(out);
        Ok(())
    }
    fn head(&mut self, input: &mut Input) -> Got<Chunk> {
        let kind = input.byte()?;
        if kind == 0 {
            return Ok(Chunk::End);
        }
        if kind == 1 || kind >= 0xe0 {
            self.window.reset();
            self.begun = true;
        }
        if !self.begun {
            return Err(Fault::Broken);
        }
        let size = u64::from(u16::from_be_bytes(input.take()?)) + 1;
        if kind < 0x80 {
            return if kind < 3 { Ok(Chunk::Plain(size)) } else { Err(Fault::Broken) };
        }
        let size = size + (u64::from(kind & 0x1f) << 16);
        let packed = u64::from(u16::from_be_bytes(input.take()?)) + 1;
        match kind >> 5 & 3 {
            0 if self.model.is_some() => {}
            1 => {
                let settings = self.model.as_ref().ok_or(Fault::Broken)?.settings();
                self.model = Some(Model::new(settings)?);
            }
            2 | 3 => {
                let model = Model::new(input.byte()?)?;
                if model.lc + model.lp > 4 {
                    return Err(Fault::Broken);
                }
                self.model = Some(model);
            }
            _ => return Err(Fault::Broken),
        }
        let end = input.count + packed;
        self.model.as_mut().ok_or(Fault::Broken)?.range.start(input)?;
        Ok(Chunk::Packed(size, end))
    }
}
