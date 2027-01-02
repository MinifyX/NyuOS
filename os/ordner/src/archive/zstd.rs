// SPDX-License-Identifier: GPL-2.0-or-later
//! Zstandard after RFC 8878. Several frames in a row make one file.
use super::*;
use alloc::vec;

const MOST_BLOCK: usize = 128 << 10;

/// Bits from the end of the data to the front. The highest set bit of the last byte only marks where they start.
struct Back<'a> {
    data: &'a [u8],
    /// Bits that are left. Negative once more were taken than there are, those are zeros.
    left: isize,
}
impl<'a> Back<'a> {
    fn new(data: &'a [u8]) -> Got<Self> {
        let last = *data.last().filter(|&&last| last != 0).ok_or(Fault::Broken)?;
        Ok(Back { data, left: 8 * data.len() as isize - last.leading_zeros() as isize - 1 })
    }
    /// Up to 56 bits, without taking them
    #[inline]
    fn see(&self, count: u32) -> u64 {
        if count == 0 {
            return 0;
        }
        let from = self.left - count as isize;
        let byte = from.div_euclid(8);
        let mut eight = [0; 8];
        if byte >= 0 && byte as usize + 8 <= self.data.len() {
            eight.copy_from_slice(&self.data[byte as usize..][..8]);
        } else {
            for (at, to) in (byte..).zip(&mut eight) {
                *to = usize::try_from(at).ok().and_then(|at| self.data.get(at)).copied().unwrap_or(0);
            }
        }
        u64::from_le_bytes(eight) >> from.rem_euclid(8) & ((1 << count) - 1)
    }
    #[inline]
    fn take(&mut self, count: u32) -> u64 {
        let value = self.see(count);
        self.left -= count as isize;
        value
    }
}
/// A table for FSE: each state stands for a symbol and says how to get to the next one.
#[derive(Clone, Default)]
struct Table {
    bits: u32,
    /// Symbol, bits to read, and what to add to them
    states: Vec<(u8, u8, u16)>,
}
impl Table {
    /// How often each symbol comes, -1 is less than once.
    fn new(counts: &[i16], bits: u32) -> Got<Self> {
        let size = 1usize << bits;
        let (mut symbols, mut high) = (vec![0u8; size], size);
        for (symbol, _) in counts.iter().enumerate().filter(|one| *one.1 == -1) {
            high -= 1;
            symbols[high] = symbol as u8;
        }
        let (step, mut at) = ((size >> 1) + (size >> 3) + 3, 0);
        for (symbol, &count) in counts.iter().enumerate() {
            for _ in 0..count.max(0) {
                symbols[at] = symbol as u8;
                at = (at + step) % size;
                while at >= high {
                    at = (at + step) % size;
                }
            }
        }
        if at != 0 {
            return Err(Fault::Broken);
        }
        let mut next: Vec<u16> = counts.iter().map(|&count| count.unsigned_abs()).collect();
        let states = symbols.into_iter().map(|symbol| {
            let now = next[usize::from(symbol)];
            next[usize::from(symbol)] += 1;
            let read = bits - now.ilog2();
            (symbol, read as u8, (now << read).wrapping_sub(size as u16))
        }).collect();
        Ok(Table { bits, states })
    }
    fn single(symbol: u8) -> Self {
        Table { bits: 0, states: vec![(symbol, 0, 0)] }
    }
    /// Reads the counts from the front of the data. Also says how long they were.
    fn read(data: &[u8], most_bits: u32, symbols: usize) -> Got<(Self, usize)> {
        let mut at = 0usize;
        let see = |at: usize, count: u32| {
            let eight = core::array::from_fn(|i| data.get(at / 8 + i).copied().unwrap_or(0));
            (u64::from_le_bytes(eight) >> (at % 8)) as u32 & ((1 << count) - 1)
        };
        let bits = see(at, 4) + 5;
        at += 4;
        if bits > most_bits {
            return Err(Fault::Broken);
        }
        let (mut left, mut counts) = (1i32 << bits, Vec::new());
        while left > 0 {
            if counts.len() >= symbols {
                return Err(Fault::Broken);
            }
            // Small values save one bit.
            let width = (left as u32 + 1).ilog2() + 1;
            let least = (1u32 << width) - 2 - left as u32;
            let mut value = see(at, width);
            let low = value & ((1 << (width - 1)) - 1);
            if low < least {
                value = low;
                at += width as usize - 1;
            } else {
                if value >= 1 << (width - 1) {
                    value -= least;
                }
                at += width as usize;
            }
            let count = value as i32 - 1;
            left -= count.abs();
            counts.push(count as i16);
            if count == 0 {
                loop {
                    let more = see(at, 2);
                    at += 2;
                    counts.extend((0..more).map(|_| 0));
                    if more < 3 || counts.len() > symbols {
                        break;
                    }
                }
            }
        }
        let used = at.div_ceil(8);
        if left < 0 || counts.len() > symbols || used > data.len() {
            return Err(Fault::Broken);
        }
        Ok((Table::new(&counts, bits)?, used))
    }
}
/// The code for letters: for the next bits the letter and how many bits it takes
#[derive(Clone, Default)]
struct Letters {
    bits: u32,
    table: Vec<(u8, u8)>,
}
impl Letters {
    fn read(data: &[u8]) -> Got<(Self, usize)> {
        let head = usize::from(*data.first().ok_or(Fault::Broken)?);
        let (mut weights, used) = (Vec::<u8>::with_capacity(256), if head < 128 { 1 + head } else { 1 + (head - 127).div_ceil(2) });
        let body = data.get(1..used).ok_or(Fault::Broken)?;
        if head >= 128 {
            weights.extend(body.iter().flat_map(|byte| [byte >> 4, byte & 15]).take(head - 127));
        } else {
            let (table, size) = Table::read(body, 6, 13)?;
            let mut bits = Back::new(&body[size..])?;
            let mut states = [bits.take(table.bits), bits.take(table.bits)].map(|state| state as usize);
            // Two states take turns. Whichever needs more than there is was the last but one.
            'all: loop {
                for now in 0..2 {
                    let (symbol, read, base) = table.states[states[now]];
                    weights.push(symbol);
                    if weights.len() > 254 {
                        return Err(Fault::Broken);
                    }
                    if bits.left < isize::from(read) {
                        weights.push(table.states[states[1 - now]].0);
                        break 'all;
                    }
                    states[now] = usize::from(base) + bits.take(read.into()) as usize;
                }
            }
        }
        // The last weight is what is missing to a power of two.
        let sum: u32 = weights.iter().map(|&weight| if weight > 0 { 1u32.checked_shl(u32::from(weight) - 1).unwrap_or(1 << 20) } else { 0 }).sum();
        if sum == 0 {
            return Err(Fault::Broken);
        }
        let bits = sum.ilog2() + 1;
        let rest = (1 << bits) - sum;
        if bits > 11 || !rest.is_power_of_two() {
            return Err(Fault::Broken);
        }
        weights.push(rest.ilog2() as u8 + 1);
        let mut table = Vec::with_capacity(1 << bits);
        for weight in 1..=bits as u8 {
            for (letter, _) in weights.iter().enumerate().filter(|one| *one.1 == weight) {
                table.extend(core::iter::repeat_n((letter as u8, bits as u8 + 1 - weight), 1 << (weight - 1)));
            }
        }
        if table.len() != 1 << bits { Err(Fault::Broken) } else { Ok((Letters { bits, table }, used)) }
    }
    fn unpack(&self, data: &[u8], size: usize, out: &mut Vec<u8>) -> Got {
        let mut bits = Back::new(data)?;
        for _ in 0..size {
            let (letter, length) = self.table[bits.see(self.bits) as usize];
            bits.left -= isize::from(length);
            out.push(letter);
        }
        if bits.left == 0 { Ok(()) } else { Err(Fault::Broken) }
    }
}
const LENGTHS: [u32; 36] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 18, 20, 22, 24, 28, 32, 40, 48, 64, 128, 256, 512, 1024, 2048, 4096, 8192, 16384, 32768, 65536];
const LENGTH_BITS: [u8; 36] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
const COPIES: [u32; 53] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31, 32, 33, 34, 35, 37, 39, 41, 43, 47, 51, 59, 67, 83, 99,
    131, 259, 515, 1027, 2051, 4099, 8195, 16387, 32771, 65539];
const COPY_BITS: [u8; 53] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 3, 3, 4, 4, 5, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
/// Counts that hold when a block brings none of its own: lengths of letters, distances, lengths of repetitions
const USUAL: [(&[i16], u32); 3] = [
    (&[4, 3, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 2, 1, 1, 1, 2, 2, 2, 2, 2, 2, 2, 2, 2, 3, 2, 1, 1, 1, 1, 1, -1, -1, -1, -1], 6),
    (&[1, 1, 1, 1, 1, 1, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1], 5),
    (&[1, 4, 3, 2, 2, 2, 2, 2, 2, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, -1, -1, -1, -1, -1, -1, -1], 6)];
/// Most bits and symbols for each of them
const LIMITS: [(u32, usize); 3] = [(9, 36), (8, 32), (9, 53)];

/// XXH64 with the start value 0
struct Sum {
    lanes: [u64; 4],
    held: Vec<u8>,
    size: u64,
}
const P: [u64; 5] = [0x9e37_79b1_85eb_ca87, 0xc2b2_ae3d_27d4_eb4f, 0x1656_67b1_9e37_79f9, 0x85eb_ca77_c2b2_ae63, 0x27d4_eb2f_1656_67c5];
fn mixed(lane: u64, value: u64) -> u64 {
    lane.wrapping_add(value.wrapping_mul(P[1])).rotate_left(31).wrapping_mul(P[0])
}
impl Sum {
    fn new() -> Self {
        Sum { lanes: [P[0].wrapping_add(P[1]), P[1], 0, 0u64.wrapping_sub(P[0])], held: Vec::new(), size: 0 }
    }
    fn add(&mut self, data: &[u8]) {
        self.size += data.len() as u64;
        self.held.extend_from_slice(data);
        let (blocks, rest) = self.held.as_chunks::<32>();
        for block in blocks {
            for (lane, eight) in self.lanes.iter_mut().zip(block.as_chunks().0) {
                *lane = mixed(*lane, u64::from_le_bytes(*eight));
            }
        }
        let done = self.held.len() - rest.len();
        self.held.drain(..done);
    }
    fn finish(&self) -> u64 {
        let [a, b, c, d] = self.lanes;
        let mut all = if self.size < 32 { P[4] } else {
            let start = a.rotate_left(1).wrapping_add(b.rotate_left(7)).wrapping_add(c.rotate_left(12)).wrapping_add(d.rotate_left(18));
            self.lanes.iter().fold(start, |all, &lane| (all ^ mixed(0, lane)).wrapping_mul(P[0]).wrapping_add(P[3]))
        };
        all = all.wrapping_add(self.size);
        let (eights, rest) = self.held.as_chunks::<8>();
        for eight in eights {
            all = (all ^ mixed(0, u64::from_le_bytes(*eight))).rotate_left(27).wrapping_mul(P[0]).wrapping_add(P[3]);
        }
        let (fours, rest) = rest.as_chunks::<4>();
        for four in fours {
            all = (all ^ u64::from(u32::from_le_bytes(*four)).wrapping_mul(P[0])).rotate_left(23).wrapping_mul(P[1]).wrapping_add(P[2]);
        }
        for &byte in rest {
            all = (all ^ u64::from(byte).wrapping_mul(P[4])).rotate_left(11).wrapping_mul(P[0]);
        }
        all = (all ^ all >> 33).wrapping_mul(P[1]);
        all = (all ^ all >> 29).wrapping_mul(P[2]);
        all ^ all >> 32
    }
}
/// What goes on from block to block within a frame
struct Frame {
    window: Window,
    most_block: usize,
    size: Option<u64>,
    sum: Option<Sum>,
    letters: Option<Letters>,
    tables: [Option<Table>; 3],
    last: [u64; 3],
    ended: bool,
}
pub struct Zstd<'a> {
    input: Input<'a>,
    frame: Option<Frame>,
    first: bool,
}
impl<'a> Zstd<'a> {
    pub fn new(input: Input<'a>) -> Self {
        Zstd { input, frame: None, first: true }
    }
    /// The next frame. `None`: nothing more follows.
    fn head(&mut self) -> Got<Option<Frame>> {
        let input = &mut self.input;
        loop {
            if input.is_empty()? && !self.first {
                return Ok(None);
            }
            match u32::from_le_bytes(input.take()?) {
                0xfd2f_b528 => break,
                // Something for others, we skip it.
                0x184d_2a50..=0x184d_2a5f => {
                    let size = u32::from_le_bytes(input.take()?);
                    input.drop(size.into())?;
                    self.first = false;
                }
                _ => return Err(Fault::Broken),
            }
        }
        self.first = false;
        let flags = input.byte()?;
        let single = flags & 0x20 != 0;
        let mut reach = 0;
        if !single {
            let value = u64::from(input.byte()?);
            let base = 1 << (10 + (value >> 3));
            reach = base + (base >> 3) * (value & 7);
        }
        let mut number = |size: usize| (0..size).try_fold(0u64, |all, at| Ok::<_, Fault>(all | u64::from(input.byte()?) << (8 * at)));
        // With a dictionary that only the packer has
        if number([0, 1, 2, 4][usize::from(flags & 3)])? != 0 {
            return Err(Fault::Method);
        }
        if flags & 8 != 0 {
            return Err(Fault::Broken);
        }
        let size = match flags >> 6 {
            0 if !single => None,
            0 => Some(number(1)?),
            1 => Some(number(2)? + 256),
            2 => Some(number(4)?),
            _ => Some(number(8)?),
        };
        if let (true, Some(size)) = (single, size) {
            reach = size;
        }
        let most_block = reach.min(MOST_BLOCK as u64) as usize;
        Ok(Some(Frame { window: Window::new(size.map_or(reach, |size| size.min(reach)))?, most_block, size, sum: (flags & 4 != 0).then(Sum::new), letters: None, tables: [None, None, None], last: [1, 4, 8],
            ended: false }))
    }
}
impl Frame {
    /// The letters of a block and where they end
    fn letters(&mut self, data: &[u8]) -> Got<(Vec<u8>, usize)> {
        let first = *data.first().ok_or(Fault::Broken)?;
        let head = u64::from_le_bytes(core::array::from_fn(|at| data.get(at).copied().unwrap_or(0)));
        let (kind, form) = (first & 3, first >> 2 & 3);
        if kind < 2 {
            let (start, size) = match form {
                0 | 2 => (1, (head & 0xff) >> 3),
                1 => (2, (head & 0xffff) >> 4),
                _ => (3, (head & 0xff_ffff) >> 4),
            };
            let size = size as usize;
            if size > self.most_block {
                return Err(Fault::Broken);
            }
            return if kind == 0 { Ok((data.get(start..start + size).ok_or(Fault::Broken)?.to_vec(), start + size)) } else { Ok((vec![*data.get(start).ok_or(Fault::Broken)?; size], start + 1)) };
        }
        let (start, width) = match form { 0 | 1 => (3, 10), 2 => (4, 14), _ => (5, 18) };
        let (size, packed) = ((head >> 4) as usize & ((1 << width) - 1), (head >> (4 + width)) as usize & ((1 << width) - 1));
        let end = start + packed;
        let mut body = data.get(start..end).ok_or(Fault::Broken)?;
        if size > self.most_block {
            return Err(Fault::Broken);
        }
        if kind == 2 {
            let (letters, used) = Letters::read(body)?;
            self.letters = Some(letters);
            body = &body[used..];
        }
        let code = self.letters.as_ref().ok_or(Fault::Broken)?;
        let mut out = Vec::with_capacity(size);
        if form == 0 {
            code.unpack(body, size, &mut out)?;
        } else {
            // Four streams, in front stand the sizes of the first three.
            let (mut rest, part) = (body.get(6..).ok_or(Fault::Broken)?, size.div_ceil(4));
            for at in 0..3 {
                let (now, after) = rest.split_at_checked(word(body, 2 * at)?.into()).ok_or(Fault::Broken)?;
                code.unpack(now, part.min(size - out.len()), &mut out)?;
                rest = after;
            }
            code.unpack(rest, size - out.len(), &mut out)?;
        }
        Ok((out, end))
    }
    fn block(&mut self, data: &[u8]) -> Got {
        let (letters, used) = self.letters(data)?;
        let (mut letters, mut rest) = (&letters[..], &data[used..]);
        let (count, head) = match *rest {
            [0, ..] => (0, 1),
            [a @ 1..=127, ..] => (usize::from(a), 1),
            [a @ 128..=254, b, ..] => (usize::from(a - 128) << 8 | usize::from(b), 2),
            [255, a, b, ..] => (usize::from(a) + (usize::from(b) << 8) + 0x7f00, 3),
            _ => return Err(Fault::Broken),
        };
        rest = &rest[head..];
        if count == 0 {
            self.window.extend(letters);
            return if rest.is_empty() { Ok(()) } else { Err(Fault::Broken) };
        }
        let modes = *rest.first().ok_or(Fault::Broken)?;
        rest = &rest[1..];
        for (at, table) in self.tables.iter_mut().enumerate() {
            match modes >> (6 - 2 * at) & 3 {
                0 => *table = Some(Table::new(USUAL[at].0, USUAL[at].1)?),
                1 => {
                    let symbol = *rest.first().filter(|&&symbol| usize::from(symbol) < LIMITS[at].1).ok_or(Fault::Broken)?;
                    *table = Some(Table::single(symbol));
                    rest = &rest[1..];
                }
                2 => {
                    let (new, used) = Table::read(rest, LIMITS[at].0, LIMITS[at].1)?;
                    *table = Some(new);
                    rest = &rest[used..];
                }
                _ => {}
            }
        }
        let [Some(by_letters), Some(by_distance), Some(by_copy)] = &self.tables else { return Err(Fault::Broken) };
        let mut bits = Back::new(rest)?;
        let (mut a, mut b, mut c) = (bits.take(by_letters.bits) as usize, bits.take(by_distance.bits) as usize, bits.take(by_copy.bits) as usize);
        let mut all = letters.len();
        for left in (0..count).rev() {
            let (one, two, three) = (by_letters.states[a], by_distance.states[b], by_copy.states[c]);
            let value = (1u64 << two.0) + bits.take(two.0.into());
            let (copy, lead) = (usize::from(three.0), usize::from(one.0));
            let copy = COPIES[copy] as usize + bits.take(COPY_BITS[copy].into()) as usize;
            let lead = LENGTHS[lead] as usize + bits.take(LENGTH_BITS[lead].into()) as usize;
            let last = &mut self.last;
            let distance = if value > 3 {
                *last = [value - 3, last[0], last[1]];
                value - 3
            } else {
                // One of the last three. Without letters in front the first would make no sense, then they move up by one.
                let which = value as usize - 1 + usize::from(lead == 0);
                let distance = if which < 3 { last[which] } else { last[0].wrapping_sub(1) };
                match which {
                    0 => {}
                    1 => last.swap(0, 1),
                    _ => *last = [distance, last[0], last[1]],
                }
                distance
            };
            all += copy;
            if all > self.most_block {
                return Err(Fault::Broken);
            }
            let (now, after) = letters.split_at_checked(lead).ok_or(Fault::Broken)?;
            self.window.extend(now);
            letters = after;
            self.window.copy(usize::try_from(distance).map_err(|_| Fault::Broken)?, copy)?;
            if left > 0 {
                a = usize::from(one.2) + bits.take(one.1.into()) as usize;
                c = usize::from(three.2) + bits.take(three.1.into()) as usize;
                b = usize::from(two.2) + bits.take(two.1.into()) as usize;
            }
        }
        if bits.left != 0 {
            return Err(Fault::Broken);
        }
        self.window.extend(letters);
        Ok(())
    }
}
impl Stream for Zstd<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        loop {
            let frame = match &mut self.frame {
                Some(frame) => frame,
                None => match self.head()? {
                    Some(frame) => self.frame.insert(frame),
                    None => return Ok(()),
                },
            };
            if frame.ended {
                if frame.size.is_some_and(|size| size != frame.window.all) {
                    return Err(Fault::Broken);
                }
                if let Some(sum) = &frame.sum {
                    if u32::from_le_bytes(self.input.take()?) != sum.finish() as u32 {
                        return Err(Fault::Broken);
                    }
                }
                self.frame = None;
                continue;
            }
            let [a, b, c] = self.input.take()?;
            let head = u32::from_le_bytes([a, b, c, 0]);
            let size = (head >> 3) as usize;
            frame.ended = head & 1 != 0;
            frame.window.prepare()?;
            if size > frame.most_block {
                return Err(Fault::Broken);
            }
            match head >> 1 & 3 {
                0 => frame.window.extend(&self.input.take_all(size)?),
                1 => frame.window.extend(&vec![self.input.byte()?; size]),
                2 => frame.block(&self.input.take_all(size)?)?,
                _ => return Err(Fault::Broken),
            }
            if frame.size.is_some_and(|size| frame.window.all > size) {
                return Err(Fault::Broken);
            }
            let from = out.len();
            frame.window.take(out);
            if let Some(sum) = &mut frame.sum {
                sum.add(&out[from..]);
            }
            if out.len() > from {
                return Ok(());
            }
        }
    }
}
