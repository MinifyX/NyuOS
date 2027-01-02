// SPDX-License-Identifier: GPL-2.0-or-later
//! GZIP after RFC 1952, also several parts in a row, which together make one file.
use crate::{deflate::Inflate, stream::*, zip::{sum, Fault}};
use alloc::vec::Vec;

enum State<'a> {
    Head(Input<'a>),
    Body(Inflate<'a>),
    End,
}
pub struct Gzip<'a> {
    state: State<'a>,
    first: bool,
    sum: u32,
    size: u32,
}
impl<'a> Gzip<'a> {
    pub fn new(input: Input<'a>) -> Self {
        Gzip { state: State::Head(input), first: true, sum: 0, size: 0 }
    }
    /// `None`: nothing more follows. After the first part anything may stand there, usually zeros.
    fn head(&mut self, mut input: Input<'a>) -> Got<Option<Inflate<'a>>> {
        if !self.first && !(input.fill(3)? && input.here().starts_with(&[0x1f, 0x8b, 8])) {
            return Ok(None);
        }
        self.first = false;
        let [first, second, method, flags, ..] = input.take::<10>()?;
        if [first, second] != [0x1f, 0x8b] {
            return Err(Fault::Broken);
        }
        if method != 8 || flags & 0xe0 != 0 {
            return Err(Fault::Method);
        }
        if flags & 4 != 0 {
            let size = u16::from_le_bytes(input.take()?);
            input.drop(size.into())?;
        }
        // Name and remark, each up to a zero
        for _ in 0..(flags >> 3 & 1) + (flags >> 4 & 1) {
            while input.byte()? != 0 {}
        }
        if flags & 2 != 0 {
            input.take::<2>()?;
        }
        (self.sum, self.size) = (0, 0);
        Inflate::new(input, false).map(Some)
    }
}
impl Stream for Gzip<'_> {
    fn next(&mut self, out: &mut Vec<u8>) -> Got {
        loop {
            match core::mem::replace(&mut self.state, State::End) {
                State::End => return Ok(()),
                State::Head(input) => if let Some(body) = self.head(input)? {
                    self.state = State::Body(body);
                },
                State::Body(mut body) => {
                    let from = out.len();
                    body.next(out)?;
                    if out.len() > from {
                        self.sum = sum(self.sum, &out[from..]);
                        self.size = self.size.wrapping_add((out.len() - from) as u32);
                        self.state = State::Body(body);
                        return Ok(());
                    }
                    let mut input = body.rest();
                    if [input.take()?, input.take()?].map(u32::from_le_bytes) != [self.sum, self.size] {
                        return Err(Fault::Broken);
                    }
                    self.state = State::Head(input);
                }
            }
        }
    }
}
