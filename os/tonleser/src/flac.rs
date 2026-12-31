// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest FLAC nach RFC 9639, Block für Block.
use crate::{Pair, Reading, Source};
use alloc::{vec, vec::Vec};

struct Bits<'a> {
    bytes: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn take(&mut self, count: u32) -> Option<u64> {
        let end = self.at + count as usize;
        if end > 8 * self.bytes.len() {
            return None;
        }
        let mut value = 0u64;
        while self.at < end {
            let (inside, left) = (self.at % 8, end - self.at);
            let own = (8 - inside).min(left);
            value = value << own | u64::from(self.bytes[self.at / 8] << inside >> (8 - own));
            self.at += own;
        }
        Some(value)
    }
    fn signed(&mut self, count: u32) -> Option<i64> {
        if count == 0 {
            return Some(0);
        }
        Some((self.take(count)? << (64 - count)) as i64 >> (64 - count))
    }
    /// So viele Nullen stehen vor der nächsten Eins.
    fn zeros(&mut self) -> Option<u64> {
        let mut count = 0;
        loop {
            let byte = self.bytes.get(self.at / 8)? << (self.at % 8);
            if byte != 0 {
                let own = byte.leading_zeros();
                self.at += own as usize + 1;
                return Some(count + u64::from(own));
            }
            let own = 8 - self.at % 8;
            count += own as u64;
            self.at += own;
        }
    }
}
pub struct Flac<'a> {
    /// Ab dem ersten Block
    data: &'a [u8],
    about: Reading,
    wide: u32,
    /// Größe der Blöcke, wenn alle gleich groß sind
    even: u64,
    /// Paar und Stelle, zum Springen
    marks: Vec<(u64, usize)>,
    at: usize,
    /// So viele Paare sind schon heraus, und bis hierher wird übersprungen.
    done: u64,
    skip: u64,
}
struct Block {
    first: u64,
    count: usize,
    layout: usize,
    wide: u32,
    /// Bytes bis zum Inhalt
    long: usize,
}
/// Der Kopf eines Blocks. Er hat eine Prüfsumme, darum lässt er sich mitten in der Datei finden.
fn head(data: &[u8], usual: u32, even: u64) -> Option<Block> {
    let mut bits = Bits { bytes: data, at: 0 };
    if bits.take(15)? != 0x7ffc {
        return None;
    }
    let counted = bits.take(1)? != 0;
    let (size, rate, layout, wide) = (bits.take(4)?, bits.take(4)?, bits.take(4)? as usize, bits.take(3)?);
    if bits.take(1)? != 0 || layout > 10 {
        return None;
    }
    let first = bits.take(8)?;
    let more = (first as u8).leading_ones();
    let mut number = if more == 0 { first } else if (2..=7).contains(&more) { first & (0x7f >> more) } else { return None };
    for _ in 1..more {
        let next = bits.take(8)?;
        if next >> 6 != 2 {
            return None;
        }
        number = number << 6 | next & 63;
    }
    let count = match size {
        1 => 192,
        2..=5 => 576 << (size - 2),
        6 => bits.take(8)? as usize + 1,
        7 => bits.take(16)? as usize + 1,
        8.. => 256 << (size - 8),
        _ => return None,
    };
    match rate {
        12 => _ = bits.take(8)?,
        13 | 14 => _ = bits.take(16)?,
        15 => return None,
        _ => {}
    }
    let wide = match wide { 0 => usual, 1 => 8, 2 => 12, 4 => 16, 5 => 20, 6 => 24, 7 => 32, _ => return None };
    let long = bits.at / 8;
    let sum = data[..long].iter().fold(0u8, |sum, byte| (0..8).fold(sum ^ byte, |sum, _| if sum & 0x80 != 0 { sum << 1 ^ 7 } else { sum << 1 }));
    (*data.get(long)? == sum).then_some(Block { first: if counted { number } else { number * even }, count, layout, wide, long: long + 1 })
}
fn channel(bits: &mut Bits, count: usize, wide: u32, values: &mut Vec<i64>) -> Option<()> {
    values.clear();
    if bits.take(1)? != 0 {
        return None;
    }
    let kind = bits.take(6)? as usize;
    let lost = if bits.take(1)? != 0 { bits.zeros()? as u32 + 1 } else { 0 };
    let wide = wide.checked_sub(lost).filter(|&wide| wide > 0)?;
    match kind {
        0 => values.resize(count, bits.signed(wide)?),
        1 => for _ in 0..count {
            values.push(bits.signed(wide)?);
        },
        8..=12 => {
            let order = kind - 8;
            for _ in 0..order.min(count) {
                values.push(bits.signed(wide)?);
            }
            rest(bits, values, order, count)?;
            for at in order..count {
                let back = |i: usize| values[at - i];
                let guess = match order {
                    0 => 0,
                    1 => back(1),
                    2 => 2 * back(1) - back(2),
                    3 => 3 * (back(1) - back(2)) + back(3),
                    _ => 4 * (back(1) + back(3)) - 6 * back(2) - back(4),
                };
                values[at] = (values[at] + guess) << 24 >> 24;
            }
        }
        32.. => {
            let order = kind - 31;
            for _ in 0..order.min(count) {
                values.push(bits.signed(wide)?);
            }
            let fine = bits.take(4)? as u32 + 1;
            let down = bits.signed(5)?;
            if fine == 16 || down < 0 {
                return None;
            }
            let mut factors = [0i64; 32];
            for factor in &mut factors[..order] {
                *factor = bits.signed(fine)?;
            }
            rest(bits, values, order, count)?;
            for at in order..count {
                let guess: i64 = factors[..order].iter().zip(values[at - order..at].iter().rev()).map(|(factor, value)| factor * value).sum();
                // Mehr als 40 Bit braucht kein echter Ton, und so läuft nichts über.
                values[at] = (values[at] + (guess >> down)) << 24 >> 24;
            }
        }
        _ => return None,
    }
    if lost > 0 {
        values.iter_mut().for_each(|value| *value <<= lost);
    }
    Some(())
}
fn rest(bits: &mut Bits, values: &mut Vec<i64>, order: usize, count: usize) -> Option<()> {
    let (four, parts) = (if bits.take(2)? == 0 { 4 } else { 5 }, bits.take(4)? as u32);
    let own = count >> parts;
    if own << parts != count || own < order {
        return None;
    }
    for part in 0..1usize << parts {
        let left = if part == 0 { own - order } else { own };
        let fine = bits.take(four)? as u32;
        if fine == (1 << four) - 1 {
            let wide = bits.take(5)? as u32;
            for _ in 0..left {
                values.push(bits.signed(wide)?);
            }
        } else {
            for _ in 0..left {
                let value = bits.zeros()?.min(1 << 34) << fine | bits.take(fine)?;
                values.push((value >> 1) as i64 ^ -((value & 1) as i64));
            }
        }
    }
    Some(())
}
impl<'a> Flac<'a> {
    pub fn open(bytes: &'a [u8]) -> Option<Self> {
        let mut rest = bytes.strip_prefix(b"fLaC")?;
        let (mut known, mut marks) = (None, Vec::new());
        loop {
            let (kind, long) = (*rest.first()?, u32::from_be_bytes([0, *rest.get(1)?, *rest.get(2)?, *rest.get(3)?]) as usize);
            let body = rest.get(4..4 + long)?;
            match kind & 0x7f {
                0 => {
                    let mut bits = Bits { bytes: body, at: 0 };
                    let sizes = (bits.take(16)?, bits.take(16)?);
                    bits.at += 48;
                    known = Some((sizes, bits.take(20)? as u32, bits.take(3)? as usize + 1, bits.take(5)? as u32 + 1, bits.take(36)?));
                }
                3 => marks = body.chunks_exact(18).filter_map(|one| {
                    let number = |at: usize| u64::from_be_bytes(one[at..at + 8].try_into().unwrap_or_default());
                    (number(0) != u64::MAX).then_some((number(0), usize::try_from(number(8)).ok()?))
                }).collect(),
                _ => {}
            }
            rest = &rest[4 + long..];
            if kind & 0x80 != 0 {
                break;
            }
        }
        let (sizes, rate, channels, wide, length) = known.filter(|own| (4000..=768_000).contains(&own.1) && own.3 >= 4)?;
        let mut own = Flac { data: rest, about: Reading { rate, channels, length }, wide, even: sizes.0, marks, at: 0, done: 0, skip: 0 };
        head(rest, wide, own.even)?;
        if length == 0 {
            own.about.length = own.last();
        }
        Some(own)
    }
    /// Steht die Länge nicht in der Datei, sagt sie der letzte Block.
    fn last(&self) -> u64 {
        let from = self.data.len().saturating_sub(1 << 20);
        (from..self.data.len()).rev().find_map(|at| head(&self.data[at..], self.wide, self.even)).map_or(0, |block| block.first + block.count as u64)
    }
}
impl Source for Flac<'_> {
    fn about(&self) -> Reading {
        self.about
    }
    fn more(&mut self, out: &mut Vec<Pair>) -> bool {
        let mut all: Vec<Vec<i64>> = vec![Vec::new(); self.about.channels.max(2)];
        while self.done < self.about.length {
            let Some(block) = self.data.get(self.at..).and_then(|rest| head(rest, self.wide, self.even)) else {
                // Weitersuchen, bis wieder ein Block anfängt
                match (self.at + 1..self.data.len()).find(|&at| self.data[at] == 0xff && head(&self.data[at..], self.wide, self.even).is_some()) {
                    Some(at) => self.at = at,
                    None => return false,
                }
                continue;
            };
            let mut bits = Bits { bytes: &self.data[self.at + block.long..], at: 0 };
            let count = if block.layout < 8 { block.layout + 1 } else { 2 };
            let more = |i: usize| u32::from(matches!((block.layout, i), (8 | 10, 1) | (9, 0)));
            if count > all.len() || (0..count).any(|i| channel(&mut bits, block.count, block.wide + more(i), &mut all[i]).is_none()) {
                self.at += 1;
                continue;
            }
            // Dahinter stehen noch 16 Bit Prüfsumme.
            self.at += block.long + bits.at.div_ceil(8) + 2;
            let (first, rest) = all.split_at_mut(1);
            for (a, b) in first[0].iter_mut().zip(&mut rest[0]) {
                match block.layout {
                    8 => *b = *a - *b,
                    9 => *a += *b,
                    10 => {
                        let middle = *a << 1 | *b & 1;
                        (*a, *b) = ((middle + *b) >> 1, (middle - *b) >> 1);
                    }
                    _ => {}
                }
            }
            let from = self.skip.saturating_sub(block.first).min(block.count as u64) as usize;
            self.done = block.first + block.count as u64;
            if from < block.count {
                let loud = 1.0 / (1u64 << (block.wide - 1)) as f32;
                out.extend((from..block.count).map(|at| {
                    let mut values = [0.0; 8];
                    values.iter_mut().zip(&all[..count]).for_each(|(value, all)| *value = all[at] as f32 * loud);
                    crate::mixed(&values[..count])
                }));
                return true;
            }
        }
        false
    }
    fn seek(&mut self, to: u64) {
        let to = to.min(self.about.length);
        let known = self.marks.iter().rev().find(|mark| mark.0 <= to && mark.1 < self.data.len()).copied().unwrap_or((0, 0));
        // Zwischen den Marken halbieren, bis der Weg kurz ist. Jeder Block nennt seine Stelle.
        let (mut low, mut high) = (known.1, self.marks.iter().find(|mark| mark.0 > to).map_or(self.data.len(), |mark| mark.1.min(self.data.len())));
        while high.saturating_sub(low) > 65_536 {
            let middle = low + (high - low) / 2;
            match (middle..high).find_map(|at| (self.data[at] == 0xff).then(|| head(&self.data[at..], self.wide, self.even).map(|block| (at, block.first))).flatten()) {
                Some((at, first)) if first <= to => low = at,
                _ => high = middle,
            }
        }
        (self.at, self.done, self.skip) = (low, to.min(self.about.length.saturating_sub(1)), to);
        if to == self.about.length {
            self.done = to;
        }
    }
}
