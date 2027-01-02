// SPDX-License-Identifier: GPL-2.0-or-later
//! Data that arrives piece by piece. Every decoder is a [`Stream`] and pulls from the one in front of it, so they can be chained in
//! any order and nothing large ever sits in memory as a whole.
use crate::zip::{Fault, Source};
use alloc::{boxed::Box, vec::Vec};
use core::cell::{Cell, RefCell};

pub type Got<T = ()> = Result<T, Fault>;

/// A piece has roughly this size. It may be a little larger when a repetition runs over the end.
pub const PIECE: usize = 64 << 10;
/// No decoder writes more than this between two calls of [`Window::take`].
pub const SLACK: usize = 256 << 10;
/// The largest dictionary we accept. It only takes memory as far as the data really fills it.
pub const MOST_WINDOW: u64 = 1 << 30;

pub trait Stream {
    /// Appends the next piece. Nothing appended means the end.
    fn next(&mut self, out: &mut Vec<u8>) -> Got;
}

/// The archive itself, shared by all streams that read from it
pub struct File<'s> {
    source: RefCell<&'s mut (dyn Source + 's)>,
    pub size: u64,
    /// The furthest place read so far
    seen: Cell<u64>,
}
impl<'s> File<'s> {
    pub fn new(source: &'s mut (dyn Source + 's)) -> Self {
        let size = source.size();
        File { source: RefCell::new(source), size, seen: Cell::new(0) }
    }
    pub fn seen(&self) -> u64 {
        self.seen.get()
    }
    pub fn read(&self, at: u64, target: &mut [u8]) -> Got {
        let end = at.checked_add(target.len() as u64).filter(|&end| end <= self.size).ok_or(Fault::Broken)?;
        self.seen.set(self.seen.get().max(end));
        self.source.borrow_mut().read(at, target).map_err(Fault::Disk)
    }
    /// Only for small things: the whole piece at once
    pub fn load(&self, at: u64, size: u64) -> Got<Vec<u8>> {
        if at.checked_add(size).is_none_or(|end| end > self.size) {
            return Err(Fault::Broken);
        }
        let mut data = room(usize::try_from(size).map_err(|_| Fault::Memory)?)?;
        data.resize(size as usize, 0);
        self.read(at, &mut data)?;
        Ok(data)
    }
    pub fn piece(&self, at: u64, size: u64) -> Got<Piece<'_, 's>> {
        let end = at.checked_add(size).filter(|&end| end <= self.size).ok_or(Fault::Broken)?;
        Ok(Piece { file: self, at, end })
    }
    /// Gives the source back, for readers that do not need streams
    pub fn with<T>(&self, work: impl FnOnce(&mut dyn Source) -> T) -> T {
        work(&mut **self.source.borrow_mut())
    }
}
/// An empty list with room for this much, or an honest no
pub fn room(size: usize) -> Got<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(size).map_err(|_| Fault::Memory)?;
    Ok(data)
}
/// A part of the archive
pub struct Piece<'a, 's> {
    file: &'a File<'s>,
    at: u64,
    end: u64,
}
impl Stream for Piece<'_, '_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let (size, from) = ((self.end - self.at).min(PIECE as u64) as usize, out.len());
        out.resize(from + size, 0);
        self.file.read(self.at, &mut out[from..])?;
        self.at += size as u64;
        Ok(())
    }
}

/// Reads single bytes and small heads from a stream
pub struct Input<'a> {
    from: Box<dyn Stream + 'a>,
    data: Vec<u8>,
    at: usize,
    ended: bool,
    /// Once something is wrong, nothing good can follow.
    fault: Option<Fault>,
    /// Bytes taken so far
    pub count: u64,
}
impl<'a> Input<'a> {
    pub fn new(from: impl Stream + 'a) -> Self {
        Input { from: Box::new(from), data: Vec::new(), at: 0, ended: false, fault: None, count: 0 }
    }
    #[cold]
    fn more(&mut self) -> Got<bool> {
        if let Some(fault) = self.fault {
            return Err(fault);
        }
        if self.ended {
            return Ok(false);
        }
        self.data.drain(..self.at);
        self.at = 0;
        let before = self.data.len();
        if let Err(fault) = self.from.next(&mut self.data) {
            self.data.truncate(before);
            self.fault = Some(fault);
            return Err(fault);
        }
        self.ended = self.data.len() == before;
        Ok(!self.ended)
    }
    /// What is already here, without taking it
    pub fn here(&self) -> &[u8] {
        &self.data[self.at..]
    }
    /// Makes sure that at least this much is here. `false`: the stream ends before that.
    pub fn fill(&mut self, size: usize) -> Got<bool> {
        while self.data.len() - self.at < size {
            if !self.more()? {
                return Ok(false);
            }
        }
        Ok(true)
    }
    /// Puts the last bytes back that were taken.
    pub fn give_back(&mut self, data: &[u8]) {
        self.data.splice(self.at..self.at, data.iter().copied());
        self.count -= data.len() as u64;
    }
    pub fn skip(&mut self, size: usize) {
        self.at += size;
        self.count += size as u64;
    }
    #[inline(always)]
    pub fn byte(&mut self) -> Got<u8> {
        if let Some(&byte) = self.data.get(self.at) {
            self.at += 1;
            self.count += 1;
            return Ok(byte);
        }
        self.late_byte()
    }
    #[cold]
    fn late_byte(&mut self) -> Got<u8> {
        if self.more()? { self.byte() } else { Err(Fault::Broken) }
    }
    pub fn take<const N: usize>(&mut self) -> Got<[u8; N]> {
        if !self.fill(N)? {
            return Err(Fault::Broken);
        }
        let mut data = [0; N];
        data.copy_from_slice(&self.data[self.at..][..N]);
        self.skip(N);
        Ok(data)
    }
    pub fn take_all(&mut self, size: usize) -> Got<Vec<u8>> {
        let mut data = Vec::new();
        while data.len() < size {
            let most = size - data.len();
            if !self.pass(most as u64, &mut data)? {
                return Err(Fault::Broken);
            }
        }
        Ok(data)
    }
    /// Is there nothing left?
    pub fn is_empty(&mut self) -> Got<bool> {
        Ok(!self.fill(1)?)
    }
    /// Appends what is here, at most this much. `false`: nothing came any more.
    pub fn pass(&mut self, most: u64, out: &mut Vec<u8>) -> Got<bool> {
        if most > 0 && self.is_empty()? {
            return Ok(false);
        }
        let size = (self.here().len() as u64).min(most) as usize;
        out.extend_from_slice(&self.here()[..size]);
        self.skip(size);
        Ok(true)
    }
    /// Throws this much away.
    pub fn drop(&mut self, mut size: u64) -> Got {
        while size > 0 {
            if self.is_empty()? {
                return Err(Fault::Broken);
            }
            let now = (self.here().len() as u64).min(size);
            self.skip(now as usize);
            size -= now;
        }
        Ok(())
    }
}
/// Ends exactly here. If the data ends earlier, they are broken.
pub struct Limited<'a> {
    pub from: Input<'a>,
    pub left: u64,
}
impl Stream for Limited<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        let before = out.len();
        if !self.from.pass(self.left, out)? {
            return Err(Fault::Broken);
        }
        self.left -= (out.len() - before) as u64;
        Ok(())
    }
}

/// The last part of what was unpacked, for repetitions
pub struct Window {
    /// Grows until it has its full size, from then on it is a ring.
    data: Vec<u8>,
    full: usize,
    reach: usize,
    at: usize,
    /// Written in total, and how much of it has been taken
    pub all: u64,
    taken: u64,
}
impl Window {
    pub fn new(reach: u64) -> Got<Self> {
        if reach > MOST_WINDOW {
            return Err(Fault::Memory);
        }
        let reach = (reach as usize).max(1);
        Ok(Window { data: Vec::new(), full: reach + SLACK, reach, at: 0, all: 0, taken: 0 })
    }
    /// Everything before this is forgotten.
    pub fn reset(&mut self) {
        (self.all, self.taken, self.at) = (0, 0, 0);
    }
    /// Has to come before each piece: room for `SLACK` more bytes.
    pub fn prepare(&mut self) -> Got {
        let needed = (self.at + SLACK).min(self.full);
        if self.data.len() < needed {
            let new = (2 * self.data.len()).clamp(needed, self.full);
            self.data.try_reserve_exact(new - self.data.len()).map_err(|_| Fault::Memory)?;
            self.data.resize(new, 0);
        }
        Ok(())
    }
    pub fn pending(&self) -> usize {
        (self.all - self.taken) as usize
    }
    #[inline]
    pub fn push(&mut self, byte: u8) {
        self.data[self.at] = byte;
        self.at += 1;
        if self.at == self.data.len() {
            self.at = 0;
        }
        self.all += 1;
    }
    pub fn extend(&mut self, mut data: &[u8]) {
        self.all += data.len() as u64;
        while !data.is_empty() {
            let size = data.len().min(self.data.len() - self.at);
            self.data[self.at..][..size].copy_from_slice(&data[..size]);
            self.at = (self.at + size) % self.data.len();
            data = &data[size..];
        }
    }
    /// The byte `distance` back, 1 is the last one. 0 where nothing was yet.
    #[inline]
    pub fn back(&self, distance: usize) -> u8 {
        let at = if distance <= self.at { self.at - distance } else { self.at + self.data.len() - distance };
        self.data.get(at).copied().unwrap_or(0)
    }
    /// Repeats `length` bytes from `distance` back. Both may overlap, then the piece repeats itself.
    #[inline]
    pub fn copy(&mut self, distance: usize, length: usize) -> Got {
        if distance == 0 || distance > self.reach || distance as u64 > self.all {
            return Err(Fault::Broken);
        }
        let mut from = if distance <= self.at { self.at - distance } else { self.at + self.data.len() - distance };
        if distance >= length && from + length <= self.data.len() && self.at + length < self.data.len() {
            self.data.copy_within(from..from + length, self.at);
            self.at += length;
            self.all += length as u64;
            return Ok(());
        }
        for _ in 0..length {
            let byte = self.data[from];
            self.push(byte);
            from = if from + 1 == self.data.len() { 0 } else { from + 1 };
        }
        Ok(())
    }
    /// Hands over everything written since the last time.
    pub fn take(&mut self, out: &mut Vec<u8>) {
        let size = self.pending();
        self.taken = self.all;
        if size <= self.at {
            out.extend_from_slice(&self.data[self.at - size..self.at]);
        } else {
            out.extend_from_slice(&self.data[self.data.len() - (size - self.at)..]);
            out.extend_from_slice(&self.data[..self.at]);
        }
    }
}

pub fn word(data: &[u8], at: usize) -> Got<u16> {
    data.get(at..).and_then(|rest| rest.first_chunk()).map(|two| u16::from_le_bytes(*two)).ok_or(Fault::Broken)
}
pub fn long(data: &[u8], at: usize) -> Got<u32> {
    data.get(at..).and_then(|rest| rest.first_chunk()).map(|four| u32::from_le_bytes(*four)).ok_or(Fault::Broken)
}
pub fn huge(data: &[u8], at: usize) -> Got<u64> {
    data.get(at..).and_then(|rest| rest.first_chunk()).map(|eight| u64::from_le_bytes(*eight)).ok_or(Fault::Broken)
}
