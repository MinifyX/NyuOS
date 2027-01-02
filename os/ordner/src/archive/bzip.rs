// SPDX-License-Identifier: GPL-2.0-or-later
//! BZIP2: blocks of up to 900 KB, sorted by what follows each byte. Several streams in a row make one file.
use super::*;
use alloc::vec;

/// CRC-32 as everywhere, only from the highest bit on
const fn sums() -> [u32; 256] {
    let (mut all, mut i) = ([0; 256], 0);
    while i < 256 {
        let (mut value, mut bit) = ((i as u32) << 24, 0);
        while bit < 8 {
            value = value << 1 ^ if value & 1 << 31 != 0 { 0x04c1_1db7 } else { 0 };
            bit += 1;
        }
        all[i] = value;
        i += 1;
    }
    all
}
static SUMS: [u32; 256] = sums();
const BLOCK: u64 = 0x3141_5926_5359;
const END: u64 = 0x1772_4538_5090;
/// So many symbols share one code.
const GROUP: usize = 50;
const LONGEST: usize = 20;

struct Bits<'a> {
    input: Input<'a>,
    store: u64,
    count: u32,
}
impl Bits<'_> {
    /// Up to 48 at once
    fn take(&mut self, count: u32) -> Got<u64> {
        while self.count < count {
            self.store = self.store << 8 | u64::from(self.input.byte()?);
            self.count += 8;
        }
        self.count -= count;
        Ok(self.store >> self.count & ((1 << count) - 1))
    }
    fn one(&mut self) -> Got<bool> {
        Ok(self.take(1)? != 0)
    }
}
/// For each length the first code behind it and how far its symbols are from there
struct Code {
    ends: [u32; LONGEST + 2],
    starts: [u32; LONGEST + 2],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Self {
        let (mut ends, mut starts, mut code, mut all) = ([0; LONGEST + 2], [0; LONGEST + 2], 0u32, 0u32);
        for length in 1..=LONGEST {
            let count = lengths.iter().filter(|&&one| usize::from(one) == length).count() as u32;
            starts[length] = all.wrapping_sub(code);
            code += count;
            all += count;
            ends[length] = code;
            code <<= 1;
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).collect();
        symbols.sort_by_key(|&symbol| lengths[usize::from(symbol)]);
        Code { ends, starts, symbols }
    }
    fn read(&self, bits: &mut Bits) -> Got<usize> {
        let mut code = 0;
        for length in 1..=LONGEST {
            code = code << 1 | bits.take(1)? as u32;
            if code < self.ends[length] {
                return self.symbols.get(self.starts[length].wrapping_add(code) as usize).map(|&symbol| symbol.into()).ok_or(Fault::Broken);
            }
        }
        Err(Fault::Broken)
    }
}
pub struct Bzip<'a> {
    bits: Bits<'a>,
    /// The largest block in this stream
    most: usize,
    /// The bytes of a block with their order above them, and the place of the next one
    block: Vec<u32>,
    at: u32,
    left: usize,
    /// How often the last byte came in a row, and how often it still has to come again
    last: Option<u8>,
    run: u32,
    again: u32,
    sum: u32,
    wanted: u32,
    all: u32,
    first: bool,
    done: bool,
}
impl<'a> Bzip<'a> {
    pub fn new(input: Input<'a>) -> Self {
        Bzip { bits: Bits { input, store: 0, count: 0 }, most: 0, block: Vec::new(), at: 0, left: 0, last: None, run: 0, again: 0, sum: 0, wanted: 0, all: 0, first: true, done: false }
    }
    /// Head of a stream. `false`: nothing more follows.
    fn head(&mut self) -> Got<bool> {
        let input = &mut self.bits.input;
        let fits = input.fill(4)? && matches!(input.here(), [b'B', b'Z', b'h', b'1'..=b'9', ..]);
        if !fits {
            return if self.first { Err(Fault::Broken) } else { Ok(false) };
        }
        self.most = usize::from(input.here()[3] - b'0') * 100_000;
        input.skip(4);
        (self.first, self.all) = (false, 0);
        Ok(true)
    }
    /// The next block, or the end
    fn next_block(&mut self) -> Got {
        while self.left == 0 && !self.done {
            if self.most == 0 {
                self.done = !self.head()?;
                continue;
            }
            match self.bits.take(48)? {
                BLOCK => self.load()?,
                END => {
                    if self.bits.take(32)? as u32 != self.all {
                        return Err(Fault::Broken);
                    }
                    self.bits.count = 0;
                    self.most = 0;
                }
                _ => return Err(Fault::Broken),
            }
        }
        Ok(())
    }
    fn load(&mut self) -> Got {
        let bits = &mut self.bits;
        self.wanted = bits.take(32)? as u32;
        // Only a very old version mixed the bytes up on purpose.
        if bits.one()? {
            return Err(Fault::Method);
        }
        let start = bits.take(24)? as usize;
        let rows = bits.take(16)?;
        let mut letters = Vec::with_capacity(256);
        for row in (0..16u8).filter(|row| rows >> (15 - row) & 1 != 0) {
            let used = bits.take(16)?;
            letters.extend((0..16).filter(|at| used >> (15 - at) & 1 != 0).map(|at| row << 4 | at));
        }
        let (codes, count) = (bits.take(3)? as usize, bits.take(15)? as usize);
        if letters.is_empty() || !(2..=6).contains(&codes) || count == 0 {
            return Err(Fault::Broken);
        }
        let mut order = [0u8, 1, 2, 3, 4, 5];
        let mut which = Vec::with_capacity(count);
        for _ in 0..count {
            let mut at = 0;
            while bits.one()? {
                at += 1;
                if at == codes {
                    return Err(Fault::Broken);
                }
            }
            order[..=at].rotate_right(1);
            which.push(order[0]);
        }
        let symbols = letters.len() + 2;
        let mut tables = Vec::with_capacity(codes);
        for _ in 0..codes {
            let mut length = bits.take(5)? as usize;
            let mut lengths = vec![0u8; symbols];
            for one in &mut lengths {
                loop {
                    if !(1..=LONGEST).contains(&length) {
                        return Err(Fault::Broken);
                    }
                    if !bits.one()? {
                        break;
                    }
                    length = if bits.one()? { length - 1 } else { length + 1 };
                }
                *one = length as u8;
            }
            tables.push(Code::new(&lengths));
        }
        self.block.clear();
        self.block.try_reserve_exact(self.most).map_err(|_| Fault::Memory)?;
        let mut counts = [0u32; 256];
        let (mut run, mut weight) = (0usize, 1usize);
        'groups: for which in which {
            let table = &tables[usize::from(which)];
            for _ in 0..GROUP {
                let symbol = table.read(bits)?;
                if symbol < 2 {
                    // How often the front letter comes, in a number system with only 1 and 2
                    run += weight << symbol;
                    weight <<= 1;
                    if run > self.most {
                        return Err(Fault::Broken);
                    }
                    continue;
                }
                if run > 0 {
                    if self.block.len() + run > self.most {
                        return Err(Fault::Broken);
                    }
                    counts[usize::from(letters[0])] += run as u32;
                    self.block.resize(self.block.len() + run, letters[0].into());
                    (run, weight) = (0, 1);
                }
                if symbol == symbols - 1 {
                    weight = 0;
                    break 'groups;
                }
                letters[..symbol].rotate_right(1);
                if self.block.len() == self.most {
                    return Err(Fault::Broken);
                }
                counts[usize::from(letters[0])] += 1;
                self.block.push(letters[0].into());
            }
        }
        if weight != 0 || start >= self.block.len() {
            return Err(Fault::Broken);
        }
        // Which byte follows which: the n-th of a kind in the last column is the n-th of it in the first one.
        let mut next = 0;
        for count in &mut counts {
            (*count, next) = (next, next + *count);
        }
        for at in 0..self.block.len() {
            let place = &mut counts[(self.block[at] & 0xff) as usize];
            self.block[*place as usize] |= (at as u32) << 8;
            *place += 1;
        }
        (self.at, self.left) = (self.block[start] >> 8, self.block.len());
        (self.last, self.run, self.sum) = (None, 0, u32::MAX);
        Ok(())
    }
}
impl Stream for Bzip<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let start = out.len();
        while out.len() - start < PIECE {
            if self.left == 0 && self.again == 0 {
                self.next_block()?;
                if self.done {
                    return Ok(());
                }
            }
            let from = out.len();
            while out.len() - start < PIECE {
                if self.again > 0 {
                    let now = (self.again as usize).min(PIECE);
                    out.resize(out.len() + now, self.last.unwrap_or(0));
                    self.again -= now as u32;
                    continue;
                }
                if self.left == 0 {
                    break;
                }
                let entry = self.block[self.at as usize];
                (self.at, self.left) = (entry >> 8, self.left - 1);
                let letter = entry as u8;
                // After four equal ones comes how many more.
                if self.run == 4 {
                    (self.again, self.run) = (letter.into(), 0);
                    continue;
                }
                self.run = if self.last == Some(letter) && self.run > 0 { self.run + 1 } else { 1 };
                self.last = Some(letter);
                out.push(letter);
            }
            self.sum = out[from..].iter().fold(self.sum, |sum, &byte| sum << 8 ^ SUMS[usize::from((sum >> 24) as u8 ^ byte)]);
            if self.left == 0 && self.again == 0 {
                if !self.sum != self.wanted {
                    return Err(Fault::Broken);
                }
                self.all = self.all.rotate_left(1) ^ self.wanted;
            }
        }
        Ok(())
    }
}
