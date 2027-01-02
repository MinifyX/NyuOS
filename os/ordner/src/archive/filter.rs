// SPDX-License-Identifier: GPL-2.0-or-later
//! Filters that make programs easier to pack: jumps count from the start instead of from their own place. Here comes the way back.
//! After the LZMA SDK and the first versions of XZ Utils, both in the public domain.
use super::*;
use alloc::boxed::Box;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    X86,
    Ppc,
    Ia64,
    Arm,
    Thumb,
    Sparc,
    Arm64,
    /// Each byte is the difference to the one so far back.
    Delta(usize),
}
pub struct Filter {
    kind: Kind,
    /// Place of the first byte in `held`
    at: u32,
    held: Vec<u8>,
    /// For x86: where the last jump was and what stood around it
    mask: u32,
    before: u32,
    /// For `Delta`: the last bytes and where the next one goes
    last: [u8; 256],
    slot: usize,
}
impl Filter {
    pub fn new(kind: Kind, at: u32) -> Self {
        Filter { kind, at, held: Vec::new(), mask: 0, before: 0u32.wrapping_sub(5), last: [0; 256], slot: 0 }
    }
    /// Takes a piece and hands over what is finished. An empty one is the end.
    pub fn pass(&mut self, data: &[u8], out: &mut Vec<u8>) {
        self.held.extend_from_slice(data);
        // At the end the last bytes stay as they are, no jump fits in there.
        let size = if data.is_empty() { self.held.len() } else { self.convert() };
        self.at = self.at.wrapping_add(size as u32);
        out.extend_from_slice(&self.held[..size]);
        self.held.drain(..size);
    }
    fn convert(&mut self) -> usize {
        let (data, at) = (&mut self.held[..], self.at);
        let whole = |step: usize, size: usize| size / step * step;
        match self.kind {
            Kind::X86 => return self.x86(),
            Kind::Delta(back) => {
                for byte in &mut *data {
                    *byte = byte.wrapping_add(self.last[self.slot]);
                    self.last[self.slot] = *byte;
                    self.slot = (self.slot + 1) % back;
                }
                return data.len();
            }
            Kind::Ia64 => {
                for (place, block) in (0u32..).step_by(16).zip(data.chunks_exact_mut(16)) {
                    ia64(block, at.wrapping_add(place));
                }
                return whole(16, data.len());
            }
            Kind::Thumb => {
                let mut place = 0;
                while let Some([a, b, c, d]) = data.get_mut(place..).and_then(|rest| rest.first_chunk_mut()) {
                    if *b & 0xf8 == 0xf0 && *d & 0xf8 == 0xf8 {
                        let from = u32::from(*b & 7) << 19 | u32::from(*a) << 11 | u32::from(*d & 7) << 8 | u32::from(*c);
                        let to = (from << 1).wrapping_sub(at.wrapping_add(place as u32).wrapping_add(4)) >> 1;
                        (*a, *b, *c, *d) = ((to >> 11) as u8, 0xf0 | (to >> 19) as u8 & 7, to as u8, 0xf8 | (to >> 8) as u8 & 7);
                        place += 2;
                    }
                    place += 2;
                }
                return place;
            }
            _ => {}
        }
        for (place, four) in (0u32..).step_by(4).zip(data.as_chunks_mut::<4>().0) {
            let at = at.wrapping_add(place);
            match self.kind {
                Kind::Arm if four[3] == 0xeb => {
                    let from = u32::from_le_bytes([four[0], four[1], four[2], 0]) << 2;
                    let to = (from.wrapping_sub(at.wrapping_add(8)) >> 2).to_le_bytes();
                    four[..3].copy_from_slice(&to[..3]);
                }
                Kind::Ppc if four[0] >> 2 == 0x12 && four[3] & 3 == 1 => {
                    let from = u32::from_be_bytes(*four) & 0x03ff_fffc;
                    *four = (0x4800_0001 | from.wrapping_sub(at) & 0x03ff_fffc).to_be_bytes();
                }
                Kind::Sparc if four[0] == 0x40 && four[1] & 0xc0 == 0 || four[0] == 0x7f && four[1] & 0xc0 == 0xc0 => {
                    let to = (u32::from_be_bytes(*four) << 2).wrapping_sub(at) >> 2;
                    *four = (0u32.wrapping_sub(to >> 22 & 1) << 22 & 0x3fff_ffff | to & 0x3f_ffff | 0x4000_0000).to_be_bytes();
                }
                Kind::Arm64 => {
                    let code = u32::from_le_bytes(*four);
                    if code >> 26 == 0x25 {
                        *four = (0x9400_0000 | code.wrapping_sub(at >> 2) & 0x03ff_ffff).to_le_bytes();
                    } else if code & 0x9f00_0000 == 0x9000_0000 {
                        let from = code >> 29 & 3 | code >> 3 & 0x1f_fffc;
                        if from.wrapping_add(0x2_0000) & 0x1c_0000 == 0 {
                            let to = from.wrapping_sub(at >> 12);
                            *four = (code & 0x9000_001f | (to & 3) << 29 | (to & 0x3_fffc) << 3 | 0u32.wrapping_sub(to & 0x2_0000) & 0xe0_0000).to_le_bytes();
                        }
                    }
                }
                _ => {}
            }
        }
        whole(4, data.len())
    }
    fn x86(&mut self) -> usize {
        const ALLOWED: [bool; 8] = [true, true, true, false, true, false, false, false];
        const PLACES: [u32; 8] = [0, 1, 2, 2, 3, 3, 3, 3];
        let is_edge = |byte: u8| byte == 0 || byte == 0xff;
        let (data, at) = (&mut self.held[..], self.at);
        if at.wrapping_sub(self.before) > 5 {
            self.before = at.wrapping_sub(5);
        }
        let mut place = 0;
        while place + 5 <= data.len() {
            if data[place] & 0xfe != 0xe8 {
                place += 1;
                continue;
            }
            let now = at.wrapping_add(place as u32);
            let back = now.wrapping_sub(self.before);
            self.before = now;
            self.mask = if back > 5 { 0 } else { (0..back).fold(self.mask, |mask, _| (mask & 0x77) << 1) };
            let high = data[place + 4];
            if !is_edge(high) || !ALLOWED[(self.mask >> 1 & 7) as usize] || self.mask >> 1 >= 0x10 {
                self.mask |= if is_edge(high) { 0x11 } else { 1 };
                place += 1;
                continue;
            }
            let mut from = u32::from_le_bytes([data[place + 1], data[place + 2], data[place + 3], high]);
            let to = loop {
                let to = from.wrapping_sub(now.wrapping_add(5));
                if self.mask == 0 {
                    break to;
                }
                let bits = 8 * PLACES[(self.mask >> 1 & 7) as usize];
                if !is_edge((to >> (24 - bits)) as u8) {
                    break to;
                }
                from = to ^ ((1u64 << (32 - bits)) - 1) as u32;
            };
            let [a, b, c, _] = to.to_le_bytes();
            data[place + 1..place + 5].copy_from_slice(&[a, b, c, 0u8.wrapping_sub((to >> 24) as u8 & 1)]);
            self.mask = 0;
            place += 5;
        }
        place
    }
}
/// Three commands with 41 bits each in 16 bytes. The first five bits say which of them can be a jump.
fn ia64(block: &mut [u8], at: u32) {
    const JUMPS: [u8; 32] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4, 4, 6, 6, 0, 0, 7, 7, 4, 4, 0, 0, 4, 4, 0, 0];
    let which = JUMPS[usize::from(block[0] & 0x1f)];
    for slot in (0..3).filter(|slot| which >> slot & 1 != 0) {
        let bit = 5 + 41 * slot;
        let (byte, rest) = (bit >> 3, bit & 7);
        let mut raw = [0; 8];
        raw[..6].copy_from_slice(&block[byte..byte + 6]);
        let all = u64::from_le_bytes(raw);
        let mut code = all >> rest;
        if code >> 37 & 15 == 5 && code >> 9 & 7 == 0 {
            let from = ((code >> 13 & 0xf_ffff) as u32 | ((code >> 36 & 1) as u32) << 20) << 4;
            let to = u64::from(from.wrapping_sub(at) >> 4);
            code = code & !(0x8f_ffff << 13) | (to & 0xf_ffff) << 13 | (to & 0x10_0000) << 16;
            block[byte..byte + 6].copy_from_slice(&(all & ((1 << rest) - 1) | code << rest).to_le_bytes()[..6]);
        }
    }
}
/// A filter behind another stream
pub struct Filtered<'a> {
    pub from: Box<dyn Stream + 'a>,
    pub filter: Filter,
}
impl Stream for Filtered<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let (before, mut part) = (out.len(), Vec::new());
        while out.len() == before {
            part.clear();
            self.from.next(&mut part)?;
            self.filter.pass(&part, out);
            if part.is_empty() {
                break;
            }
        }
        Ok(())
    }
}

/// BCJ2 puts the targets of calls and jumps into streams of their own, from the highest byte on. A fourth one says where they belong.
pub struct Bcj2<'a> {
    main: Input<'a>,
    calls: Input<'a>,
    jumps: Input<'a>,
    marks: Input<'a>,
    range: u32,
    code: u32,
    chances: [u16; 258],
    before: u8,
    at: u32,
    left: u64,
    begun: bool,
}
impl<'a> Bcj2<'a> {
    pub fn new([main, calls, jumps, marks]: [Input<'a>; 4], size: u64) -> Self {
        Bcj2 { main, calls, jumps, marks, range: u32::MAX, code: 0, chances: [1 << 10; 258], before: 0, at: 0, left: size, begun: false }
    }
    fn is_marked(&mut self, letter: u8) -> Got<bool> {
        let chance = &mut self.chances[match letter { 0xe8 => self.before.into(), 0xe9 => 256, _ => 257 }];
        if self.range < 1 << 24 {
            self.range <<= 8;
            self.code = self.code << 8 | u32::from(self.marks.byte()?);
        }
        let bound = (self.range >> 11) * u32::from(*chance);
        if self.code < bound {
            self.range = bound;
            *chance += (2048 - *chance) >> 5;
            return Ok(false);
        }
        self.range -= bound;
        self.code -= bound;
        *chance -= *chance >> 5;
        Ok(true)
    }
}
impl Stream for Bcj2<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        if !core::mem::replace(&mut self.begun, true) {
            let [zero, code @ ..] = self.marks.take::<5>()?;
            self.code = u32::from_be_bytes(code);
            if zero != 0 || self.code == u32::MAX {
                return Err(Fault::Broken);
            }
        }
        let start = out.len();
        while self.left > 0 && out.len() - start < PIECE {
            let letter = self.main.byte()?;
            out.push(letter);
            (self.at, self.left) = (self.at.wrapping_add(1), self.left - 1);
            let is_jump = letter & 0xfe == 0xe8 || self.before == 0x0f && letter & 0xf0 == 0x80;
            if is_jump && self.left > 0 && self.is_marked(letter)? {
                let from = u32::from_be_bytes(if letter == 0xe8 { self.calls.take()? } else { self.jumps.take()? });
                self.at = self.at.wrapping_add(4);
                let to = from.wrapping_sub(self.at).to_le_bytes();
                // The last target can reach over the end.
                let size = self.left.min(4) as usize;
                out.extend(&to[..size]);
                (self.before, self.left) = (to[3], self.left - size as u64);
            } else {
                self.before = letter;
            }
        }
        Ok(())
    }
}
