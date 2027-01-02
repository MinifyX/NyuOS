// SPDX-License-Identifier: GPL-2.0-or-later
//! XZ after its public description: blocks with LZMA2 and filters in front of it, each with its sum, and an index at the end.
use super::{filter::{Filter, Kind}, lzma::Lzma2, *};
use krypto::hash::{Hash, Sha256};

const MAGIC: [u8; 6] = [0xfd, b'7', b'z', b'X', b'Z', 0];
/// More blocks than that are not plausible, their sizes are kept until the index.
const MOST_BLOCKS: usize = 1 << 22;

const fn sums() -> [u64; 256] {
    let (mut all, mut i) = ([0; 256], 0);
    while i < 256 {
        let (mut value, mut bit) = (i as u64, 0);
        while bit < 8 {
            value = if value & 1 != 0 { 0xc96c_5795_d787_0f42 ^ value >> 1 } else { value >> 1 };
            bit += 1;
        }
        all[i] = value;
        i += 1;
    }
    all
}
static SUMS: [u64; 256] = sums();

enum Check {
    /// None, or a kind without a meaning yet. So many bytes stand there.
    Unknown(usize),
    Short(u32),
    Long(u64),
    Sha256(Sha256),
}
impl Check {
    fn new(kind: u8) -> Self {
        match kind {
            1 => Check::Short(0),
            4 => Check::Long(0),
            10 => Check::Sha256(Sha256::default()),
            0 => Check::Unknown(0),
            _ => Check::Unknown(4 << ((kind - 1) / 3)),
        }
    }
    fn size(&self) -> usize {
        match self {
            Check::Unknown(size) => *size,
            Check::Short(_) => 4,
            Check::Long(_) => 8,
            Check::Sha256(_) => 32,
        }
    }
    fn add(&mut self, data: &[u8]) {
        match self {
            Check::Unknown(_) => {}
            Check::Short(sum) => *sum = zip::sum(*sum, data),
            Check::Long(sum) => *sum = !data.iter().fold(!*sum, |sum, &byte| SUMS[usize::from(sum as u8 ^ byte)] ^ sum >> 8),
            Check::Sha256(sum) => Hash::add(sum, data),
        }
    }
    fn fits(self, wanted: &[u8]) -> bool {
        match self {
            Check::Unknown(size) => size == wanted.len(),
            Check::Short(sum) => sum.to_le_bytes() == wanted,
            Check::Long(sum) => sum.to_le_bytes() == wanted,
            Check::Sha256(sum) => Hash::finish(sum) == wanted,
        }
    }
}
struct Block {
    /// Where it began, and how long its head was
    start: u64,
    head: u64,
    lzma: Lzma2,
    filters: Vec<Filter>,
    check: Check,
    /// What the head says about its sizes
    packed: Option<u64>,
    size: Option<u64>,
    done: u64,
}
pub struct Xz<'a> {
    input: Input<'a>,
    /// Kind of sum, the whole time of a stream
    kind: Option<u8>,
    block: Option<Block>,
    /// Sizes of all blocks so far, for the index
    sizes: Vec<(u64, u64)>,
    first: bool,
}
/// Seven bits in each byte, the lowest first
fn number(mut byte: impl FnMut() -> Got<u8>) -> Got<u64> {
    let mut value = 0;
    for at in 0..9 {
        let next = byte()?;
        value |= u64::from(next & 0x7f) << (7 * at);
        if next & 0x80 == 0 {
            return if next == 0 && at > 0 { Err(Fault::Broken) } else { Ok(value) };
        }
    }
    Err(Fault::Broken)
}
impl<'a> Xz<'a> {
    pub fn new(input: Input<'a>) -> Self {
        Xz { input, kind: None, block: None, sizes: Vec::new(), first: true }
    }
    /// Head of a stream. `false`: nothing more follows.
    fn head(&mut self) -> Got<bool> {
        while !self.first && self.input.fill(4)? && self.input.here()[..4] == [0; 4] {
            self.input.skip(4);
        }
        if !self.first && self.input.is_empty()? {
            return Ok(false);
        }
        self.first = false;
        let head: [u8; 12] = self.input.take()?;
        if head[..6] != MAGIC || long(&head, 8)? != zip::sum(0, &head[6..8]) {
            return Err(Fault::Broken);
        }
        if head[6] != 0 || head[7] > 15 {
            return Err(Fault::Method);
        }
        self.kind = Some(head[7]);
        Ok(true)
    }
    fn begin(&mut self, kind: u8, size: u8) -> Got<Block> {
        let start = self.input.count - 1;
        let head_size = (usize::from(size) + 1) * 4;
        let head = self.input.take_all(head_size - 1)?;
        let (body, sum) = head.split_at(head_size - 5);
        if long(sum, 0)? != zip::sum(zip::sum(0, &[size]), body) {
            return Err(Fault::Broken);
        }
        let mut bytes = body.iter().copied();
        let mut next = || bytes.next().ok_or(Fault::Broken);
        let flags = next()?;
        let packed = if flags & 0x40 != 0 { Some(number(&mut next)?) } else { None };
        let size = if flags & 0x80 != 0 { Some(number(&mut next)?) } else { None };
        let (mut filters, mut lzma) = (Vec::new(), None);
        for _ in 0..=flags & 3 {
            let (id, length) = (number(&mut next)?, number(&mut next)?);
            let settings = (0..length.min(64)).map(|_| next()).collect::<Got<Vec<u8>>>()?;
            // LZMA2 has to be the last one.
            if lzma.is_some() {
                return Err(Fault::Broken);
            }
            let kind = match id {
                0x21 => {
                    let [dictionary] = settings[..] else { return Err(Fault::Broken) };
                    lzma = Some(Lzma2::new(dictionary, size.unwrap_or(u64::MAX))?);
                    continue;
                }
                3 => Kind::Delta(usize::from(*settings.first().ok_or(Fault::Broken)?) + 1),
                4 => Kind::X86,
                5 => Kind::Ppc,
                6 => Kind::Ia64,
                7 => Kind::Arm,
                8 => Kind::Thumb,
                9 => Kind::Sparc,
                10 => Kind::Arm64,
                _ => return Err(Fault::Method),
            };
            let at = if id == 3 || settings.is_empty() { 0 } else { long(&settings, 0)? };
            filters.push(Filter::new(kind, at));
        }
        // What was packed first is unpacked last.
        filters.reverse();
        Ok(Block { start, head: self.input.count, lzma: lzma.ok_or(Fault::Broken)?, filters, check: Check::new(kind), packed, size, done: 0 })
    }
    fn end(&mut self, block: Block) -> Got {
        let packed = self.input.count - block.head;
        if block.packed.is_some_and(|size| size != packed) || block.size.is_some_and(|size| size != block.done) {
            return Err(Fault::Broken);
        }
        self.zeros(packed)?;
        let size = block.check.size();
        let wanted = self.input.take_all(size)?;
        if !block.check.fits(&wanted) || self.sizes.len() >= MOST_BLOCKS {
            return Err(Fault::Broken);
        }
        self.sizes.push((block.head - block.start + packed + size as u64, block.done));
        Ok(())
    }
    /// Filled up to four bytes
    fn zeros(&mut self, size: u64) -> Got {
        for _ in 0..(4 - size % 4) % 4 {
            if self.input.byte()? != 0 {
                return Err(Fault::Broken);
            }
        }
        Ok(())
    }
    /// The index lists all blocks once more.
    fn index(&mut self, kind: u8) -> Got {
        let (start, mut sum) = (self.input.count - 1, zip::sum(0, &[0]));
        let input = &mut self.input;
        let mut next = || {
            let byte = input.byte()?;
            sum = zip::sum(sum, &[byte]);
            Ok(byte)
        };
        if number(&mut next)? != self.sizes.len() as u64 {
            return Err(Fault::Broken);
        }
        for &sizes in &self.sizes {
            if (number(&mut next)?, number(&mut next)?) != sizes {
                return Err(Fault::Broken);
            }
        }
        let size = self.input.count - start;
        for _ in 0..(4 - size % 4) % 4 {
            let byte = self.input.byte()?;
            sum = zip::sum(sum, &[byte]);
            if byte != 0 {
                return Err(Fault::Broken);
            }
        }
        let size = self.input.count - start + 4;
        let end: [u8; 16] = self.input.take()?;
        if long(&end, 0)? != sum || end[14..] != *b"YZ" || long(&end, 4)? != zip::sum(0, &end[8..14]) || (u64::from(long(&end, 8)?) + 1) * 4 != size || end[12..14] != [0, kind] {
            return Err(Fault::Broken);
        }
        self.sizes.clear();
        Ok(())
    }
}
impl Stream for Xz<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let from = out.len();
        while out.len() == from {
            if let Some(mut block) = self.block.take() {
                let mut part = Vec::new();
                block.lzma.next(&mut self.input, &mut part)?;
                let ended = part.is_empty();
                for filter in &mut block.filters {
                    let mut next = Vec::with_capacity(part.len());
                    if !part.is_empty() {
                        filter.pass(&part, &mut next);
                    }
                    if ended {
                        filter.pass(&[], &mut next);
                    }
                    part = next;
                }
                block.done += part.len() as u64;
                block.check.add(&part);
                out.append(&mut part);
                if ended {
                    self.end(block)?;
                } else {
                    self.block = Some(block);
                }
                continue;
            }
            let Some(kind) = self.kind else {
                if self.head()? {
                    continue;
                }
                return Ok(());
            };
            match self.input.byte()? {
                0 => {
                    self.index(kind)?;
                    self.kind = None;
                }
                size => self.block = Some(self.begin(kind, size)?),
            }
        }
        Ok(())
    }
}
