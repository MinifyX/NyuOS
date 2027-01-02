// SPDX-License-Identifier: GPL-2.0-or-later
//! PPMd, version H: guesses each byte from the ones before it. After the model of Dmitry Shkarin and its version in the LZMA SDK by
//! Igor Pavlov, both in the public domain.
//!
//! The model lives in one piece of memory with its own management. When that is full, the model starts again. Both sides have to run
//! out of memory at exactly the same place, so even the order of the free blocks has to be the same.
use super::*;
use alloc::boxed::Box;

pub const MOST_ORDER: usize = 64;
const MOST_FREQ: u32 = 124;
/// Size of a context, and of two symbols with their counts
const UNIT: u32 = 12;
const SIZES: usize = 38;
/// Where the memory begins, 0 means "nothing".
const START: u32 = 4;
const ESCAPES: [u16; 8] = [0x3cdd, 0x1f3f, 0x59bf, 0x48f3, 0x64a1, 0x5abc, 0x6632, 0x6051];
const GROWN: [u8; 16] = [25, 14, 9, 7, 5, 5, 4, 4, 4, 3, 3, 3, 2, 2, 2, 2];

/// The arithmetic decoder behind it. 7z and RAR have different ones.
pub trait Range {
    /// Which of `total` equal parts it is. More than `total` is possible if the data are damaged.
    fn part(&mut self, total: u32) -> Got<u32>;
    /// Takes the parts from `start` on. `part` with the right total came before.
    fn take(&mut self, start: u32, size: u32) -> Got;
    /// One of two, the first has `size` of 16384 parts.
    fn bit(&mut self, size: u32) -> Got<bool>;
    /// Shows the tests which letters are possible now and how likely each one is. They pack with that.
    #[cfg(test)]
    fn show(&mut self, _: &mut dyn Iterator<Item = (u8, u32)>) {}
}

#[derive(Clone, Copy)]
struct See {
    sum: u16,
    shift: u8,
    count: u8,
}
#[derive(Clone, Copy)]
struct Symbol {
    letter: u8,
    freq: u8,
    next: u32,
}
/// Which list a block with so many units belongs to, and how large the blocks of each list are
struct Sizes {
    list: [u8; 128],
    units: [u8; SIZES],
}
const fn sizes() -> Sizes {
    let (mut all, mut units, mut at) = (Sizes { list: [0; 128], units: [0; SIZES] }, 0, 0);
    while at < SIZES {
        let mut step = if at >= 12 { 4 } else { (at >> 2) + 1 };
        while step > 0 {
            all.list[units] = at as u8;
            units += 1;
            step -= 1;
        }
        all.units[at] = units as u8;
        at += 1;
    }
    all
}
static TABLE: Sizes = sizes();
fn list(units: u32) -> usize {
    TABLE.list[units as usize - 1].into()
}
fn units(list: usize) -> u32 {
    TABLE.units[list].into()
}
/// Which estimate for the escape belongs to so many symbols
const fn steps() -> [u8; 256] {
    let (mut all, mut i, mut value, mut left) = ([0; 256], 3, 3, 1);
    (all[1], all[2]) = (1, 2);
    while i < 256 {
        all[i] = value;
        left -= 1;
        if left == 0 {
            value += 1;
            left = value as usize - 2;
        }
        i += 1;
    }
    all
}
static STEPS: [u8; 256] = steps();

pub struct Ppmd {
    memory: Vec<u8>,
    size: u32,
    order: u32,
    /// The current and the longest context
    now: u32,
    longest: u32,
    /// The symbol found last
    found: u32,
    fall: u32,
    escape: u32,
    success: u32,
    high: u32,
    run: i32,
    first_run: i32,
    text: u32,
    units_start: u32,
    low: u32,
    top: u32,
    glue: u32,
    free: [u32; SIZES],
    see: Box<[[See; 16]; 25]>,
    binary: Box<[[u16; 64]; 128]>,
}
impl Ppmd {
    pub fn new(order: usize, size: u32) -> Got<Self> {
        if !(2..=MOST_ORDER).contains(&order) || size < 1 << 11 {
            return Err(Fault::Broken);
        }
        if u64::from(size) > MOST_WINDOW {
            return Err(Fault::Memory);
        }
        let (mut memory, all) = (Vec::new(), (START + size + 2 * UNIT) as usize);
        memory.try_reserve_exact(all).map_err(|_| Fault::Memory)?;
        memory.resize(all, 0);
        let mut ppmd = Ppmd { memory, size, order: order as u32, now: 0, longest: 0, found: 0, fall: 0, escape: 0, success: 0, high: 0, run: 0, first_run: 0, text: 0, units_start: 0, low: 0, top: 0, glue: 0,
            free: [0; SIZES], see: Box::new([[See { sum: 0, shift: 0, count: 0 }; 16]; 25]), binary: Box::new([[0; 64]; 128]) };
        ppmd.restart();
        Ok(ppmd)
    }
    #[inline]
    fn word(&self, at: u32) -> u32 {
        u16::from_le_bytes([self.memory[at as usize], self.memory[at as usize + 1]]).into()
    }
    #[inline]
    fn set_word(&mut self, at: u32, value: u32) {
        self.memory[at as usize..][..2].copy_from_slice(&(value as u16).to_le_bytes());
    }
    #[inline]
    fn long(&self, at: u32) -> u32 {
        let at = at as usize;
        u32::from_le_bytes([self.memory[at], self.memory[at + 1], self.memory[at + 2], self.memory[at + 3]])
    }
    #[inline]
    fn set_long(&mut self, at: u32, value: u32) {
        self.memory[at as usize..][..4].copy_from_slice(&value.to_le_bytes());
    }
    // A context: how many symbols, the sum of their counts, where they are, and the next shorter context. With just one symbol that
    // stands in the place of sum and list.
    fn count(&self, context: u32) -> u32 {
        self.word(context)
    }
    fn sum(&self, context: u32) -> u32 {
        self.word(context + 2)
    }
    fn set_sum(&mut self, context: u32, sum: u32) {
        self.set_word(context + 2, sum);
    }
    fn symbols(&self, context: u32) -> u32 {
        self.long(context + 4)
    }
    fn shorter(&self, context: u32) -> u32 {
        self.long(context + 8)
    }
    #[inline]
    fn letter(&self, symbol: u32) -> u8 {
        self.memory[symbol as usize]
    }
    #[inline]
    fn freq(&self, symbol: u32) -> u32 {
        self.memory[symbol as usize + 1].into()
    }
    #[inline]
    fn set_freq(&mut self, symbol: u32, freq: u32) {
        self.memory[symbol as usize + 1] = freq as u8;
    }
    fn next(&self, symbol: u32) -> u32 {
        self.long(symbol + 2)
    }
    fn symbol(&self, at: u32) -> Symbol {
        Symbol { letter: self.letter(at), freq: self.memory[at as usize + 1], next: self.next(at) }
    }
    fn set_symbol(&mut self, at: u32, symbol: Symbol) {
        (self.memory[at as usize], self.memory[at as usize + 1]) = (symbol.letter, symbol.freq);
        self.set_long(at + 2, symbol.next);
    }
    fn swap(&mut self, a: u32, b: u32) {
        let (one, other) = (self.symbol(a), self.symbol(b));
        self.set_symbol(a, other);
        self.set_symbol(b, one);
    }
    /// Where this letter stands in a context that surely has it
    fn find(&self, context: u32, letter: u8) -> u32 {
        if self.count(context) == 1 {
            return context + 2;
        }
        let mut at = self.symbols(context);
        while self.letter(at) != letter {
            at += 6;
        }
        at
    }

    fn insert(&mut self, block: u32, list: usize) {
        self.set_long(block, self.free[list]);
        self.free[list] = block;
    }
    fn remove(&mut self, list: usize) -> u32 {
        let block = self.free[list];
        self.free[list] = self.long(block);
        block
    }
    /// Gives back what is behind so many units.
    fn give(&mut self, block: u32, count: u32) {
        let mut at = list(count);
        if units(at) != count {
            at -= 1;
            let first = units(at);
            self.insert(block + first * UNIT, (count - first - 1) as usize);
        }
        self.insert(block, at);
    }
    fn split(&mut self, block: u32, old: usize, new: usize) {
        self.give(block + units(new) * UNIT, units(old) - units(new));
    }
    /// Joins free blocks that lie next to each other. A free one has: 0, its size, the next and the one before it in the list.
    fn join(&mut self) {
        let head = START + self.size;
        let mut at = head;
        self.glue = 255;
        for list in 0..SIZES {
            let mut next = core::mem::take(&mut self.free[list]);
            while next != 0 {
                self.set_long(next + 4, at);
                self.set_long(at + 8, next);
                at = next;
                next = self.long(next);
                self.set_word(at, 0);
                self.set_word(at + 2, units(list));
            }
        }
        self.set_word(head, 1);
        self.set_long(head + 4, at);
        self.set_long(at + 8, head);
        if self.low != self.top {
            self.set_word(self.low, 1);
        }
        while at != head {
            let mut count = self.word(at + 2);
            loop {
                let other = at + count * UNIT;
                count += self.word(other + 2);
                if self.word(other) != 0 || count >= 0x1_0000 {
                    break;
                }
                let (next, before) = (self.long(other + 4), self.long(other + 8));
                self.set_long(before + 4, next);
                self.set_long(next + 8, before);
                self.set_word(at + 2, count);
            }
            at = self.long(at + 4);
        }
        at = self.long(head + 4);
        while at != head {
            let (next, mut count) = (self.long(at + 4), self.word(at + 2));
            while count > 128 {
                self.insert(at, SIZES - 1);
                (count, at) = (count - 128, at + 128 * UNIT);
            }
            self.give(at, count);
            at = next;
        }
    }
    fn reserve_rare(&mut self, list: usize) -> Option<u32> {
        if self.glue == 0 {
            self.join();
            if self.free[list] != 0 {
                return Some(self.remove(list));
            }
        }
        for larger in list + 1..SIZES {
            if self.free[larger] != 0 {
                let block = self.remove(larger);
                self.split(block, larger, list);
                return Some(block);
            }
        }
        let size = units(list) * UNIT;
        self.glue -= 1;
        (self.units_start - self.text > size).then(|| {
            self.units_start -= size;
            self.units_start
        })
    }
    fn reserve(&mut self, list: usize) -> Option<u32> {
        if self.free[list] != 0 {
            return Some(self.remove(list));
        }
        let size = units(list) * UNIT;
        if size <= self.top - self.low {
            self.low += size;
            return Some(self.low - size);
        }
        self.reserve_rare(list)
    }
    fn reserve_context(&mut self) -> Option<u32> {
        if self.top != self.low {
            self.top -= UNIT;
            return Some(self.top);
        }
        if self.free[0] != 0 { Some(self.remove(0)) } else { self.reserve_rare(0) }
    }
    fn shrink(&mut self, block: u32, old: u32, new: u32) -> u32 {
        let (from, to) = (list(old), list(new));
        if from == to {
            return block;
        }
        if self.free[to] != 0 {
            let other = self.remove(to);
            self.memory.copy_within(block as usize..(block + new * UNIT) as usize, other as usize);
            self.insert(block, from);
            return other;
        }
        self.split(block, from, to);
        block
    }

    fn restart(&mut self) {
        self.free = [0; SIZES];
        self.text = START;
        self.top = START + self.size;
        self.low = self.top - self.size / 8 / UNIT * 7 * UNIT;
        (self.units_start, self.glue, self.fall, self.success) = (self.low, 0, self.order, 0);
        self.first_run = -(self.order.min(12) as i32) - 1;
        self.run = self.first_run;
        self.top -= UNIT;
        (self.now, self.longest, self.found) = (self.top, self.top, self.low);
        self.low += 128 * UNIT;
        self.set_word(self.now, 256);
        self.set_sum(self.now, 257);
        self.set_long(self.now + 4, self.found);
        self.set_long(self.now + 8, 0);
        for letter in 0..=255u8 {
            self.set_symbol(self.found + 6 * u32::from(letter), Symbol { letter, freq: 1, next: 0 });
        }
        for (i, row) in (2..).zip(self.binary.iter_mut()) {
            row.iter_mut().enumerate().for_each(|(at, value)| *value = (1 << 14) - ESCAPES[at % 8] / i);
        }
        for (i, row) in (0..).zip(self.see.iter_mut()) {
            *row = [See { sum: (5 * i + 10) << 3, shift: 3, count: 4 }; 16];
        }
    }
    fn successors(&mut self, skip: bool) -> Option<u32> {
        let (mut context, letter, branch) = (self.now, self.letter(self.found), self.next(self.found));
        let (mut waiting, mut count) = ([0; MOST_ORDER + 1], 0);
        if !skip {
            waiting[0] = self.found;
            count = 1;
        }
        while self.shorter(context) != 0 {
            context = self.shorter(context);
            let symbol = self.find(context, letter);
            let next = self.next(symbol);
            if next != branch {
                context = next;
                if count == 0 {
                    return Some(context);
                }
                break;
            }
            *waiting.get_mut(count)? = symbol;
            count += 1;
        }
        let letter = self.letter(branch);
        let freq = if self.count(context) == 1 { self.freq(context + 2) } else {
            let freq = self.freq(self.find(context, letter)).wrapping_sub(1);
            let rest = self.sum(context).wrapping_sub(self.count(context)).wrapping_sub(freq).max(1);
            1 + if 2 * freq <= rest { u32::from(5 * freq > rest) } else { (2 * freq + 3 * rest - 1) / (2 * rest) }
        };
        let new = Symbol { letter, freq: freq as u8, next: branch + 1 };
        while count > 0 {
            let fresh = self.reserve_context()?;
            self.set_word(fresh, 1);
            self.set_symbol(fresh + 2, new);
            self.set_long(fresh + 8, context);
            count -= 1;
            self.set_long(waiting[count] + 2, fresh);
            context = fresh;
        }
        Some(context)
    }
    /// Learns the symbol found last in all contexts that did not know it. `None`: the memory is full.
    fn learn(&mut self) -> Option<()> {
        let new = self.symbol(self.found);
        let freq = u32::from(new.freq);
        if freq < MOST_FREQ / 4 && self.shorter(self.now) != 0 {
            let context = self.shorter(self.now);
            let mut symbol = self.find(context, new.letter);
            if self.count(context) == 1 {
                if self.freq(symbol) < 32 {
                    self.set_freq(symbol, self.freq(symbol) + 1);
                }
            } else {
                if symbol != self.symbols(context) && self.freq(symbol) >= self.freq(symbol - 6) {
                    self.swap(symbol, symbol - 6);
                    symbol -= 6;
                }
                if self.freq(symbol) < MOST_FREQ - 9 {
                    self.set_freq(symbol, self.freq(symbol) + 2);
                    self.set_sum(context, self.sum(context) + 2);
                }
            }
        }
        if self.fall == 0 {
            let context = self.successors(true)?;
            (self.now, self.longest) = (context, context);
            self.set_long(self.found + 2, context);
            return Some(());
        }
        self.memory[self.text as usize] = new.letter;
        self.text += 1;
        let (mut next, mut known) = (self.text, new.next);
        if self.text >= self.units_start {
            return None;
        }
        if known == 0 {
            self.set_long(self.found + 2, next);
            known = self.now;
        } else {
            // So far it only points into the text.
            if known < self.units_start {
                known = self.successors(false)?;
            }
            self.fall -= 1;
            if self.fall == 0 {
                next = known;
                self.text -= u32::from(self.longest != self.now);
            }
        }
        let count = self.count(self.now);
        let rest = self.sum(self.now).wrapping_sub(count).wrapping_sub(freq.wrapping_sub(1));
        let mut context = self.longest;
        while context != self.now {
            let own = self.count(context);
            if own != 1 {
                if own & 1 == 0 {
                    let (old, size) = (own / 2, list(own / 2));
                    if size != list(old + 1) {
                        let (block, before) = (self.reserve(size + 1)?, self.symbols(context));
                        self.memory.copy_within(before as usize..(before + old * UNIT) as usize, block as usize);
                        self.insert(before, size);
                        self.set_long(context + 4, block);
                    }
                }
                let sum = self.sum(context);
                self.set_sum(context, sum + u32::from(2 * own < count) + 2 * u32::from(4 * own <= count && sum <= 8 * own));
            } else {
                let (block, mut symbol) = (self.reserve(0)?, self.symbol(context + 2));
                symbol.freq = if u32::from(symbol.freq) < MOST_FREQ / 4 - 1 { symbol.freq * 2 } else { MOST_FREQ as u8 - 4 };
                self.set_symbol(block, symbol);
                self.set_long(context + 4, block);
                self.set_sum(context, u32::from(symbol.freq) + self.escape + u32::from(count > 3));
            }
            let sum = self.sum(context);
            let (mut share, all) = (2 * freq * (sum + 6), rest.wrapping_add(sum));
            if share < 6 * all {
                share = 1 + u32::from(share > all) + u32::from(share >= 4 * all);
                self.set_sum(context, sum + 3);
            } else {
                share = 4 + u32::from(share >= 9 * all) + u32::from(share >= 12 * all) + u32::from(share >= 15 * all);
                self.set_sum(context, sum + share);
            }
            self.set_symbol(self.symbols(context) + 6 * own, Symbol { letter: new.letter, freq: share as u8, next });
            self.set_word(context, own + 1);
            context = self.shorter(context);
        }
        (self.now, self.longest) = (known, known);
        Some(())
    }
    fn learn_or_restart(&mut self) {
        if self.learn().is_none() {
            self.restart();
        }
    }
    fn go_on(&mut self) {
        let context = self.next(self.found);
        if self.fall == 0 && context > self.text {
            (self.now, self.longest) = (context, context);
        } else {
            self.learn_or_restart();
        }
    }
    /// Halves all counts of the current context.
    fn halve(&mut self) {
        let (start, mut at, count) = (self.symbols(self.now), self.found, self.count(self.now));
        while at != start {
            self.swap(at, at - 6);
            at -= 6;
        }
        let add = u32::from(self.fall != 0);
        let mut escape = self.sum(self.now).wrapping_sub(self.freq(at));
        let first = (self.freq(at) + 4 + add) >> 1;
        self.set_freq(at, first);
        let mut sum = first;
        for _ in 1..count {
            at += 6;
            escape = escape.wrapping_sub(self.freq(at));
            let freq = (self.freq(at) + add) >> 1;
            self.set_freq(at, freq);
            sum += freq;
            let mut to = at;
            while to != start && freq > self.freq(to - 6) {
                self.swap(to, to - 6);
                to -= 6;
            }
        }
        if self.freq(at) == 0 {
            let mut gone = 0;
            while self.freq(at) == 0 {
                gone += 1;
                at -= 6;
            }
            escape = escape.wrapping_add(gone);
            let left = count - gone;
            self.set_word(self.now, left);
            let old = count.div_ceil(2);
            if left == 1 {
                let mut symbol = self.symbol(start);
                loop {
                    symbol.freq -= symbol.freq >> 1;
                    escape >>= 1;
                    if escape <= 1 {
                        break;
                    }
                }
                self.insert(start, list(old));
                self.found = self.now + 2;
                return self.set_symbol(self.found, symbol);
            }
            if old != left.div_ceil(2) {
                let block = self.shrink(start, old, left.div_ceil(2));
                self.set_long(self.now + 4, block);
            }
        }
        self.set_sum(self.now, sum.wrapping_add(escape).wrapping_sub(escape >> 1));
        self.found = self.symbols(self.now);
    }
    /// The symbol found last comes more often now.
    fn raise(&mut self) {
        self.set_sum(self.now, self.sum(self.now) + 4);
        self.set_freq(self.found, self.freq(self.found) + 4);
    }
    /// Letters from the upper half behave differently.
    fn flag(&self, symbol: u32) -> u32 {
        if self.letter(symbol) >= 0x40 { 8 } else { 0 }
    }
    /// The next byte. `None`: the end was written here.
    pub fn read(&mut self, range: &mut dyn Range) -> Got<Option<u8>> {
        let mut masked = [false; 256];
        if self.count(self.now) != 1 {
            let (mut at, sum, count) = (self.symbols(self.now), self.sum(self.now), self.count(self.now));
            #[cfg(test)]
            range.show(&mut (0..count).map(|i| (self.letter(at + 6 * i), self.freq(at + 6 * i))));
            let part = range.part(sum)?;
            let mut high = self.freq(at);
            if part < high {
                range.take(0, high)?;
                (self.found, self.success) = (at, u32::from(2 * high > sum));
                self.run = self.run.wrapping_add(self.success as i32);
                let letter = self.letter(at);
                self.raise();
                if self.freq(at) > MOST_FREQ {
                    self.halve();
                }
                self.go_on();
                return Ok(Some(letter));
            }
            self.success = 0;
            for _ in 1..count {
                at += 6;
                let freq = self.freq(at);
                high += freq;
                if high > part {
                    range.take(high - freq, freq)?;
                    self.found = at;
                    let letter = self.letter(at);
                    self.raise();
                    if self.freq(at) > self.freq(at - 6) {
                        self.swap(at, at - 6);
                        self.found = at - 6;
                        if self.freq(self.found) > MOST_FREQ {
                            self.halve();
                        }
                    }
                    self.go_on();
                    return Ok(Some(letter));
                }
            }
            if part >= sum {
                return Err(Fault::Broken);
            }
            self.high = self.flag(self.found);
            range.take(high, sum - high)?;
            (0..count).for_each(|i| masked[usize::from(self.letter(at - 6 * i))] = true);
        } else {
            let symbol = self.now + 2;
            self.high = self.flag(self.found);
            let before = match self.count(self.shorter(self.now)) - 1 {
                0 => 0,
                1 => 2,
                2..=10 => 4,
                _ => 6,
            };
            let column = self.success + before + self.high + 2 * self.flag(symbol) + (self.run >> 26 & 0x20) as u32;
            let chance = &mut self.binary[(self.freq(symbol) as usize - 1) % 128][column as usize];
            let (old, mean) = (*chance, (*chance + 32) >> 7);
            #[cfg(test)]
            range.show(&mut core::iter::once((self.memory[symbol as usize], 0)));
            if !range.bit(old.into())? {
                *chance = old + 128 - mean;
                self.found = symbol;
                let (letter, freq) = (self.letter(symbol), self.freq(symbol));
                self.set_freq(symbol, freq + u32::from(freq < 128));
                self.success = 1;
                self.run = self.run.wrapping_add(1);
                self.go_on();
                return Ok(Some(letter));
            }
            *chance = old - mean;
            self.escape = GROWN[usize::from((old - mean) >> 10)].into();
            masked[usize::from(self.letter(symbol))] = true;
            self.success = 0;
        }
        loop {
            let known = self.count(self.now);
            while self.count(self.now) == known {
                self.fall += 1;
                self.now = self.shorter(self.now);
                if self.now == 0 {
                    // Nothing sensible can follow in here.
                    self.restart();
                    return Ok(None);
                }
            }
            let (start, count) = (self.symbols(self.now), self.count(self.now));
            let open = |ppmd: &Self, at: u32| !masked[usize::from(ppmd.letter(at))];
            let high: u32 = (0..count).map(|i| start + 6 * i).filter(|&at| open(self, at)).map(|at| self.freq(at)).sum();
            // How likely it is that it was not here either
            let (mut see, left) = (None, count - known);
            let mut total = 1;
            if count != 256 {
                let column = u32::from(left < self.count(self.shorter(self.now)) - count) + 2 * u32::from(self.sum(self.now) < 11 * count) + 4 * u32::from(known > left) + self.high;
                let place = (usize::from(STEPS[left as usize - 1]), column as usize);
                let one = self.see.get_mut(place.0).ok_or(Fault::Broken)?.get_mut(place.1).ok_or(Fault::Broken)?;
                let part = one.sum >> one.shift;
                one.sum = one.sum.wrapping_sub(part);
                total = u32::from(part).max(1);
                see = Some(place);
            }
            total += high;
            #[cfg(test)]
            range.show(&mut (0..count).map(|i| start + 6 * i).filter(|&at| open(self, at)).map(|at| (self.letter(at), self.freq(at))));
            let part = range.part(total)?;
            if part < high {
                let (mut sum, mut at) = (0, start);
                loop {
                    if open(self, at) {
                        sum += self.freq(at);
                        if sum > part {
                            break;
                        }
                    }
                    at += 6;
                }
                range.take(sum - self.freq(at), self.freq(at))?;
                if let Some(place) = see {
                    let one = &mut self.see[place.0][place.1];
                    if one.shift < 7 {
                        one.count = one.count.wrapping_sub(1);
                        if one.count == 0 {
                            one.sum <<= 1;
                            one.count = (3u32 << one.shift) as u8;
                            one.shift += 1;
                        }
                    }
                }
                self.found = at;
                let letter = self.letter(at);
                self.raise();
                if self.freq(at) > MOST_FREQ {
                    self.halve();
                }
                self.run = self.first_run;
                self.learn_or_restart();
                return Ok(Some(letter));
            }
            if part >= total {
                return Err(Fault::Broken);
            }
            range.take(high, total - high)?;
            if let Some(place) = see {
                let one = &mut self.see[place.0][place.1];
                one.sum = one.sum.wrapping_add(total as u16);
            }
            (0..count).for_each(|i| masked[usize::from(self.letter(start + 6 * i))] = true);
        }
    }
}

/// PPMd as 7z has it
pub struct Seven<'a> {
    model: Ppmd,
    input: Input<'a>,
    range: u32,
    code: u32,
    /// So much is still to come.
    left: u64,
}
impl<'a> Seven<'a> {
    pub fn new(mut input: Input<'a>, settings: &[u8], size: u64) -> Got<Self> {
        let model = Ppmd::new((*settings.first().ok_or(Fault::Broken)?).into(), long(settings, 1)?)?;
        let (mut range, mut code) = (0, 0);
        if size > 0 {
            let [zero, rest @ ..] = input.take::<5>()?;
            if zero != 0 {
                return Err(Fault::Broken);
            }
            (range, code) = (u32::MAX, u32::from_be_bytes(rest));
        }
        Ok(Seven { model, input, range, code, left: size })
    }
}
struct Plain<'x, 'a> {
    input: &'x mut Input<'a>,
    range: &'x mut u32,
    code: &'x mut u32,
}
impl Plain<'_, '_> {
    fn refill(&mut self) -> Got {
        while *self.range < 1 << 24 {
            if *self.range == 0 {
                return Err(Fault::Broken);
            }
            *self.code = *self.code << 8 | u32::from(self.input.byte()?);
            *self.range <<= 8;
        }
        Ok(())
    }
}
impl Range for Plain<'_, '_> {
    fn part(&mut self, total: u32) -> Got<u32> {
        *self.range /= total.max(1);
        (*self.code).checked_div(*self.range).ok_or(Fault::Broken)
    }
    fn take(&mut self, start: u32, size: u32) -> Got {
        *self.code = self.code.wrapping_sub(start.wrapping_mul(*self.range));
        *self.range = self.range.wrapping_mul(size);
        self.refill()
    }
    fn bit(&mut self, size: u32) -> Got<bool> {
        let bound = (*self.range >> 14) * size;
        let second = *self.code >= bound;
        if second {
            *self.code -= bound;
            *self.range -= bound;
        } else {
            *self.range = bound;
        }
        self.refill()?;
        Ok(second)
    }
}
impl Stream for Seven<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let size = self.left.min(PIECE as u64);
        let mut coder = Plain { input: &mut self.input, range: &mut self.range, code: &mut self.code };
        for _ in 0..size {
            out.push(self.model.read(&mut coder)?.ok_or(Fault::Broken)?);
        }
        self.left -= size;
        Ok(())
    }
}

/// The numbers of the decoder in RAR, without carrying over
#[derive(Default)]
pub struct Loose {
    low: u32,
    range: u32,
    code: u32,
}
impl Loose {
    pub fn start(&mut self, mut byte: impl FnMut() -> Got<u8>) -> Got {
        *self = Loose { low: 0, range: u32::MAX, code: 0 };
        for _ in 0..4 {
            self.code = self.code << 8 | u32::from(byte()?);
        }
        Ok(())
    }
}
pub struct Rar<'x, F: FnMut() -> Got<u8>>(pub &'x mut Loose, pub F);
impl<F: FnMut() -> Got<u8>> Range for Rar<'_, F> {
    fn part(&mut self, total: u32) -> Got<u32> {
        let Loose { low, range, code } = &mut *self.0;
        *range /= total.max(1);
        code.wrapping_sub(*low).checked_div(*range).ok_or(Fault::Broken)
    }
    fn take(&mut self, start: u32, size: u32) -> Got {
        let Loose { low, range, code } = &mut *self.0;
        *low = low.wrapping_add(start.wrapping_mul(*range));
        *range = range.wrapping_mul(size);
        loop {
            if (*low ^ low.wrapping_add(*range)) >= 1 << 24 {
                if *range >= 1 << 15 {
                    return Ok(());
                }
                *range = low.wrapping_neg() & 0x7fff;
            }
            *code = *code << 8 | u32::from((self.1)()?);
            *range <<= 8;
            *low <<= 8;
        }
    }
    fn bit(&mut self, size: u32) -> Got<bool> {
        let second = self.part(1 << 14)? >= size;
        if second { self.take(size, (1 << 14) - size)? } else { self.take(0, size)? }
        Ok(second)
    }
}
