// SPDX-License-Identifier: GPL-2.0-or-later AND BSD-2-Clause
//! How RAR 2.9 to 4 pack: repetitions or PPMd, block by block. After the reader of libarchive, see `rar.rs` for its license.
//!
//! In this format a filter is a small program for a machine of its own. RAR only ever wrote a handful of them, those we recognize by
//! their checksum and do the same here. Nothing foreign ever runs.
use super::{ppmd::{Loose, Ppmd, Rar}, rar_new::{lengths, Bits, Code, Common, Filter, How}, *};

const REACH: u64 = 4 << 20;
const MAIN: usize = 299;
const FAR: usize = 60;
const LOW: usize = 17;
const AGAIN: usize = 28;

struct Program {
    how: How,
    size: usize,
}
pub struct Old {
    pub common: Common,
    lengths: [u8; MAIN + FAR + LOW + AGAIN],
    codes: Option<[Code; 4]>,
    /// The next file starts with new codes.
    fresh: bool,
    /// The last four bits of the last distance, and how often they come again without being written
    low: usize,
    low_again: u32,
    /// The current block is PPMd.
    guesses: bool,
    model: Option<Ppmd>,
    numbers: Loose,
    escape: u8,
    programs: Vec<Program>,
    program: usize,
}
impl Old {
    pub fn new() -> Got<Self> {
        Ok(Old { common: Common::new(REACH)?, lengths: [0; _], codes: None, fresh: true, low: 0, low_again: 0, guesses: false, model: None, numbers: Loose::default(), escape: 2, programs: Vec::new(), program: 0 })
    }
    pub fn begin(&mut self, solid: bool) {
        self.common.begin(solid);
        if !solid {
            (self.lengths, self.codes, self.fresh, self.low, self.low_again, self.guesses, self.model, self.escape, self.program) = ([0; _], None, true, 0, 0, false, None, 2, 0);
            self.programs.clear();
        }
    }
    fn head(&mut self, bits: &mut Bits) -> Got {
        bits.align()?;
        self.guesses = bits.see(1)? != 0;
        if self.guesses {
            let flags = bits.byte()?;
            if flags & 0x20 != 0 {
                let (size, order) = (bits.take(8)? + 1, usize::from(flags & 31) + 1);
                self.model = None;
                let model = Ppmd::new(if order > 16 { 16 + (order - 16) * 3 } else { order }, size << 20)?;
                self.escape = if flags & 0x40 != 0 { bits.byte()? } else { self.escape };
                self.model = Some(model);
            } else {
                if flags & 0x40 != 0 {
                    self.escape = bits.byte()?;
                }
                if self.model.is_none() {
                    return Err(Fault::Broken);
                }
            }
            return self.numbers.start(|| bits.byte());
        }
        if bits.take(2)? & 1 == 0 {
            self.lengths.fill(0);
        }
        (self.low, self.low_again) = (0, 0);
        lengths(bits, &mut self.lengths, true)?;
        let (main, rest) = self.lengths.split_at(MAIN);
        let (far, rest) = rest.split_at(FAR);
        let (low, again) = rest.split_at(LOW);
        self.codes = Some([Code::new(main)?, Code::new(far)?, Code::new(low)?, Code::new(again)?]);
        Ok(())
    }
    /// A filter: which one, where and with what
    fn filter(&mut self, first: u8, data: &[u8]) -> Got {
        let mut bits = Small { data, at: 0 };
        if first & 0x80 != 0 {
            let number = bits.number()? as usize;
            if number == 0 {
                self.programs.clear();
            }
            self.program = number.saturating_sub(1);
        }
        let mut start = self.common.window.all + u64::from(bits.number()?);
        if first & 0x40 != 0 {
            start += 258;
        }
        let size = if first & 0x20 != 0 { Some(bits.number()? as usize) } else { None };
        let mut registers = [0usize; 7];
        if first & 0x10 != 0 {
            let which = bits.take(7)?;
            for (at, register) in registers.iter_mut().enumerate() {
                if which >> at & 1 != 0 {
                    *register = bits.number()? as usize;
                }
            }
        }
        if self.program == self.programs.len() {
            let length = bits.number()? as usize;
            if length == 0 || length > 1 << 16 || self.programs.len() >= 1 << 10 {
                return Err(Fault::Broken);
            }
            let code = (0..length).map(|_| Ok(bits.take(8)? as u8)).collect::<Got<Vec<u8>>>()?;
            let how = match (length, zip::sum(0, &code)) {
                (29, 0x0e06_077d) => How::Delta(0),
                (53, 0xad57_6887) => How::Calls(false),
                (57, 0x3cd7_e57e) => How::Calls(true),
                (149, 0x1c2c_5dc8) => How::Picture(0, 0),
                (216, 0xbc85_e701) => How::Sound(0),
                _ => return Err(Fault::Method),
            };
            self.programs.push(Program { how, size: 0 });
        }
        let program = self.programs.get_mut(self.program).ok_or(Fault::Broken)?;
        program.size = size.unwrap_or(program.size);
        let size = program.size;
        let fits = match program.how {
            How::Delta(_) | How::Sound(_) => (1..=128).contains(&registers[0]) && size <= 0x1_e000,
            How::Picture(..) => registers[0] >= 3 && registers[1] <= 2 && size <= 0x1_e000,
            _ => size <= 0x3_c000,
        };
        if !fits {
            return Err(Fault::Broken);
        }
        let how = match program.how {
            How::Delta(_) => How::Delta(registers[0]),
            How::Sound(_) => How::Sound(registers[0]),
            How::Picture(..) => How::Picture(registers[0], registers[1]),
            other => other,
        };
        if size == 0 { Ok(()) } else { self.common.filters.add(Filter { start, size, how }) }
    }
}
/// Bits from a few bytes that are already here
struct Small<'a> {
    data: &'a [u8],
    at: usize,
}
impl Small<'_> {
    fn take(&mut self, count: usize) -> Got<u32> {
        let mut value = 0;
        for at in self.at..self.at + count {
            value = value << 1 | u32::from(*self.data.get(at / 8).ok_or(Fault::Broken)? >> (7 - at % 8) & 1);
        }
        self.at += count;
        Ok(value)
    }
    fn number(&mut self) -> Got<u32> {
        Ok(match self.take(2)? {
            0 => self.take(4)?,
            1 => match self.take(8)? {
                value @ 0..16 => 0xffff_ff00 | value << 4 | self.take(4)?,
                value => value,
            },
            2 => self.take(16)?,
            _ => self.take(32)?,
        })
    }
}
/// The data of a filter: how long they are stands in the first bits.
fn filter_data(mut byte: impl FnMut() -> Got<u8>) -> Got<(u8, Vec<u8>)> {
    let first = byte()?;
    let length = match usize::from(first & 7) + 1 {
        7 => usize::from(byte()?) + 7,
        8 => usize::from(byte()?) << 8 | usize::from(byte()?),
        length => length,
    };
    Ok((first, (0..length).map(|_| byte()).collect::<Got<_>>()?))
}
/// Extra bits of a length, and where it starts
fn length(slot: usize) -> (u32, usize) {
    if slot < 8 {
        return (0, slot);
    }
    let more = slot as u32 / 4 - 1;
    (more, (4 | slot & 3) << more)
}
/// The same for a distance
fn distance(slot: usize) -> (u32, usize) {
    match slot {
        0..4 => (0, slot),
        4..34 => (slot as u32 / 2 - 1, (2 | slot & 1) << (slot / 2 - 1)),
        34..48 => (16, (slot - 32) << 16),
        _ => (18, (slot - 44) << 18),
    }
}
const NEAR: [(u32, usize); 8] = [(2, 0), (2, 4), (3, 8), (4, 16), (5, 32), (6, 64), (6, 128), (6, 192)];

pub struct Unpacked<'x, 'a> {
    state: &'x mut Old,
    bits: Bits<'a>,
    size: u64,
    started: bool,
    done: bool,
}
impl<'x, 'a> Unpacked<'x, 'a> {
    pub fn new(input: Input<'a>, state: &'x mut Old, size: u64) -> Self {
        Unpacked { state, bits: Bits::new(input), size, started: false, done: false }
    }
    /// One step with codes. `false`: the file ends here.
    fn step(&mut self) -> Got<bool> {
        let (state, bits) = (&mut *self.state, &mut self.bits);
        let [main, far, low, again] = state.codes.as_ref().ok_or(Fault::Broken)?;
        let common = &mut state.common;
        match main.read(bits)? {
            byte @ 0..=255 => common.window.push(byte as u8),
            256 => {
                if bits.take(1)? == 0 {
                    state.fresh = bits.take(1)? != 0;
                    return Ok(false);
                }
                state.head(bits)?;
            }
            257 => {
                let (first, data) = filter_data(|| bits.byte())?;
                state.filter(first, &data)?;
            }
            258 => if common.length > 0 {
                common.copy(common.old[0], common.length)?;
            },
            which @ 259..=262 => {
                let back = common.again(which - 259);
                let (more, from) = length(again.read(bits)?);
                common.copy(back, from + 2 + bits.take(more)? as usize)?;
            }
            which @ 263..=270 => {
                let (more, from) = NEAR[which - 263];
                let back = from + 1 + bits.take(more)? as usize;
                common.remember(back);
                common.copy(back, 2)?;
            }
            slot => {
                let (more, from) = length(slot - 271);
                let size = from + 3 + bits.take(more)? as usize;
                let slot = far.read(bits)?;
                let (more, from) = distance(slot);
                let mut back = from + 1;
                if slot > 9 {
                    back += (bits.take(more - 4)? as usize) << 4;
                    if state.low_again > 0 {
                        state.low_again -= 1;
                    } else {
                        match low.read(bits)? {
                            16 => state.low_again = 15,
                            value => state.low = value,
                        }
                    }
                    back += state.low;
                } else {
                    back += bits.take(more)? as usize;
                }
                common.remember(back);
                common.copy(back, size + usize::from(back >= 0x2000) + usize::from(back >= 0x4_0000))?;
            }
        }
        Ok(true)
    }
    /// One step with PPMd
    fn guess(&mut self) -> Got<bool> {
        let (state, bits) = (&mut *self.state, &mut self.bits);
        let model = state.model.as_mut().ok_or(Fault::Broken)?;
        let mut range = Rar(&mut state.numbers, || bits.byte());
        let Some(byte) = model.read(&mut range)? else { return Ok(false) };
        if byte != state.escape {
            state.common.window.push(byte);
            return Ok(true);
        }
        let mut byte = || model.read(&mut range)?.ok_or(Fault::Broken);
        match byte()? {
            0 => state.head(bits)?,
            2 => return Ok(false),
            3 => {
                let (first, data) = filter_data(byte)?;
                state.filter(first, &data)?;
            }
            4 => {
                let back = (0..3).try_fold(0, |all, _| Ok(all << 8 | usize::from(byte()?)))?;
                let length = usize::from(byte()?);
                state.common.window.copy(back + 2, length + 32)?;
            }
            5 => {
                let length = usize::from(byte()?);
                state.common.window.copy(1, length + 4)?;
            }
            _ => state.common.window.push(state.escape),
        }
        Ok(true)
    }
}
impl Stream for Unpacked<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        if !core::mem::replace(&mut self.started, true) && self.state.fresh && self.size > 0 {
            self.state.fresh = false;
            self.state.head(&mut self.bits)?;
        }
        self.done |= self.size == 0;
        let from = out.len();
        while out.len() == from && !self.done {
            self.state.common.window.prepare()?;
            while self.state.common.window.pending() < PIECE && !self.done {
                // Once everything is here only the mark for the end may follow. Some leave it out.
                let full = self.state.common.window.all - self.state.common.start >= self.size;
                let go_on = if full && self.bits.is_over()? { Ok(false) } else if self.state.guesses { self.guess() } else { self.step() };
                self.done = if full { !go_on.unwrap_or(false) } else { !go_on? };
            }
            self.state.common.flush(out)?;
            if self.done {
                self.state.common.finish()?;
            }
        }
        Ok(())
    }
}
