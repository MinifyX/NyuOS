// SPDX-License-Identifier: GPL-2.0-or-later
//! Entpackt gzip und deflate, während es ankommt (RFC 1950 bis 1952).
//!
//! Reicht das Angekommene nicht für einen ganzen Schritt, zählt er nicht und fängt mit mehr Daten von vorn an.
use crate::Broken;
use alloc::{boxed::Box, vec::Vec};

const LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195, 227, 258];
const LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCES: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577];
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];
/// So weit zurück reichen Wiederholungen.
const WINDOW: usize = 1 << 15;

/// Warum ein Schritt nicht ging
enum Stop {
    /// Es fehlen noch Daten.
    More,
    Broken,
}
use Stop::More;

/// Stelle in den Daten, in Bits
#[derive(Clone, Copy)]
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
}
impl Bits<'_> {
    fn take(&mut self, count: usize) -> Result<usize, Stop> {
        if self.at + count > 8 * self.data.len() {
            return Err(More);
        }
        let value = (0..count).fold(0, |sum, bit| sum | usize::from(self.data[(self.at + bit) / 8] >> ((self.at + bit) % 8) & 1) << bit);
        self.at += count;
        Ok(value)
    }
    fn align(&mut self) {
        self.at = self.at.next_multiple_of(8);
    }
}
/// Huffman-Code: wie viele Codes jede Länge hat, und die Zeichen dazu der Reihe nach
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Result<Self, Stop> {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&length| counts[usize::from(length)] += 1);
        counts[0] = 0;
        // Mehr Codes, als es geben kann?
        let mut left = 1i32;
        for &count in &counts[1..] {
            left = 2 * left - i32::from(count);
            if left < 0 {
                return Err(Stop::Broken);
            }
        }
        let mut symbols = Vec::new();
        for length in 1..16 {
            symbols.extend((0..lengths.len()).filter(|&at| lengths[at] == length).map(|at| at as u16));
        }
        Ok(Code { counts, symbols })
    }
    fn read(&self, bits: &mut Bits) -> Result<usize, Stop> {
        let (mut code, mut first, mut index) = (0, 0, 0);
        for &count in &self.counts[1..] {
            code |= bits.take(1)?;
            let count = usize::from(count);
            if code < first + count {
                return Ok(self.symbols[index + code - first].into());
            }
            (index, first) = (index + count, (first + count) << 1);
            code <<= 1;
        }
        Err(Stop::Broken)
    }
}
enum Stage {
    /// Kopf von gzip oder zlib
    Start,
    Block,
    Stored(usize),
    Coded(Box<(Code, Code)>),
    /// Prüfsumme und Länge
    End,
    Done,
}
pub struct Unpack {
    gzip: bool,
    stage: Stage,
    input: Vec<u8>,
    /// Schon gelesene Bits am Anfang von `input`
    used: usize,
    /// Das zuletzt Entpackte, dahinter das Neue
    window: Vec<u8>,
    last: bool,
    sum: u32,
    count: u32,
}
impl Unpack {
    pub fn new(gzip: bool) -> Self {
        Unpack { gzip, stage: Stage::Start, input: Vec::new(), used: 0, window: Vec::new(), last: false, sum: if gzip { u32::MAX } else { 1 }, count: 0 }
    }
    pub fn is_done(&self) -> bool {
        matches!(self.stage, Stage::Done)
    }
    pub fn feed(&mut self, bytes: &[u8], out: &mut Vec<u8>) -> Result<(), Broken> {
        if self.is_done() {
            return Ok(()); // Was danach noch kommt, gehört nicht dazu.
        }
        self.input.extend_from_slice(bytes);
        let input = core::mem::take(&mut self.input);
        let (mut bits, mut start) = (Bits { data: &input, at: self.used }, self.window.len());
        let result = loop {
            let before = bits.at;
            match self.step(&mut bits) {
                Ok(()) if self.is_done() => break Ok(()),
                Ok(()) => {}
                Err(More) => {
                    bits.at = before;
                    break Ok(());
                }
                Err(Stop::Broken) => break Err(Broken),
            }
            if self.window.len() > 4 * WINDOW {
                self.hand_over(start, out);
                let rest = self.window.len() - WINDOW;
                self.window.drain(..rest);
                start = WINDOW;
            }
        };
        self.hand_over(start, out);
        self.used = bits.at % 8;
        self.input = input[bits.at / 8..].to_vec();
        result
    }
    fn hand_over(&mut self, start: usize, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.window[start..]);
    }
    /// Rechnet `new` in die Prüfsumme ein.
    fn check(&mut self, from: usize) {
        let new = &self.window[from..];
        self.count = self.count.wrapping_add(new.len() as u32);
        if self.gzip {
            for &byte in new {
                self.sum ^= u32::from(byte);
                for _ in 0..8 {
                    self.sum = self.sum >> 1 ^ if self.sum & 1 != 0 { 0xedb8_8320 } else { 0 };
                }
            }
        } else {
            for &byte in new {
                let low = ((self.sum & 0xffff) + u32::from(byte)) % 65521;
                self.sum = ((self.sum >> 16) + low) % 65521 << 16 | low;
            }
        }
    }
    fn step(&mut self, bits: &mut Bits) -> Result<(), Stop> {
        let from = self.window.len();
        match &mut self.stage {
            Stage::Done => {}
            Stage::Start => {
                self.stage = Stage::Block;
                let result = start(self.gzip, bits);
                if result.is_err() {
                    self.stage = Stage::Start;
                }
                return result;
            }
            Stage::Block if self.last => self.stage = Stage::End,
            Stage::Block => {
                let last = bits.take(1)? == 1;
                self.stage = match bits.take(2)? {
                    0 => {
                        bits.align();
                        let (length, check) = (bits.take(16)?, bits.take(16)?);
                        if length != !check & 0xffff {
                            return Err(Stop::Broken);
                        }
                        Stage::Stored(length)
                    }
                    1 => {
                        let lengths: Vec<u8> = (0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                        Stage::Coded(Box::new((Code::new(&lengths)?, Code::new(&[5; 30])?)))
                    }
                    2 => Stage::Coded(Box::new(codes(bits)?)),
                    _ => return Err(Stop::Broken),
                };
                self.last = last;
            }
            Stage::Stored(0) => self.stage = Stage::Block,
            Stage::Stored(left) => {
                // Beginnt immer an einem ganzen Byte.
                let rest = &bits.data[bits.at / 8..];
                let count = rest.len().min(*left);
                if count == 0 {
                    return Err(More);
                }
                self.window.extend_from_slice(&rest[..count]);
                *left -= count;
                bits.at += 8 * count;
                self.check(from);
            }
            Stage::Coded(codes) => {
                match codes.0.read(bits)? {
                    symbol @ 0..=255 => self.window.push(symbol as u8),
                    256 => self.stage = Stage::Block,
                    symbol => {
                        let at = symbol - 257;
                        let length = usize::from(*LENGTHS.get(at).ok_or(Stop::Broken)?) + bits.take(LENGTH_BITS[at].into())?;
                        let symbol = codes.1.read(bits)?;
                        let distance = usize::from(*DISTANCES.get(symbol).ok_or(Stop::Broken)?) + bits.take((symbol / 2).saturating_sub(1))?;
                        let start = self.window.len().checked_sub(distance).ok_or(Stop::Broken)?;
                        (start..start + length).for_each(|at| self.window.push(self.window[at]));
                    }
                }
                self.check(from);
            }
            Stage::End => {
                bits.align();
                let mut number = || (0..4).try_fold(0, |sum, at| bits.take(8).map(|byte| sum | (byte as u32) << (8 * at)));
                let fine = if self.gzip { (number()?, number()?) == (!self.sum, self.count) } else { number()?.swap_bytes() == self.sum };
                if !fine {
                    return Err(Stop::Broken);
                }
                self.stage = Stage::Done;
            }
        }
        Ok(())
    }
}
fn start(gzip: bool, bits: &mut Bits) -> Result<(), Stop> {
    let mut byte = || bits.take(8);
    if !gzip {
        let (first, second) = (byte()?, byte()?);
        return if first & 15 == 8 && second & 0x20 == 0 && (first << 8 | second) % 31 == 0 { Ok(()) } else { Err(Stop::Broken) };
    }
    if [byte()?, byte()?, byte()?] != [0x1f, 0x8b, 8] {
        return Err(Stop::Broken);
    }
    let flags = byte()?;
    for _ in 0..6 {
        byte()?; // Zeit, Verfahren, System
    }
    if flags & 4 != 0 {
        for _ in 0..byte()? | byte()? << 8 {
            byte()?;
        }
    }
    // Name und Bemerkung enden mit einer Null.
    for flag in [8, 16] {
        while flags & flag != 0 && byte()? != 0 {}
    }
    if flags & 2 != 0 {
        (byte()?, byte()?);
    }
    if flags & 0xe0 == 0 { Ok(()) } else { Err(Stop::Broken) }
}
fn codes(bits: &mut Bits) -> Result<(Code, Code), Stop> {
    let (literals, distances, count) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
    let mut lengths = [0u8; 19];
    for &place in &ORDER[..count] {
        lengths[place] = bits.take(3)? as u8;
    }
    let code = Code::new(&lengths)?;
    let mut lengths: Vec<u8> = Vec::with_capacity(320);
    while lengths.len() < literals + distances {
        let (value, count) = match code.read(bits)? {
            16 => (*lengths.last().ok_or(Stop::Broken)?, 3 + bits.take(2)?),
            17 => (0, 3 + bits.take(3)?),
            18 => (0, 11 + bits.take(7)?),
            length => (length as u8, 1),
        };
        lengths.extend(core::iter::repeat_n(value, count));
    }
    if lengths.len() > literals + distances {
        return Err(Stop::Broken);
    }
    Ok((Code::new(&lengths[..literals])?, Code::new(&lengths[literals..])?))
}
