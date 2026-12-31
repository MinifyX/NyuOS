// SPDX-License-Identifier: GPL-2.0-or-later
use crate::{ogg::Codec, Pair};
use alloc::vec::Vec;
pub(crate) struct Opus;
impl Opus { pub fn new(_: &[u8]) -> Option<Opus> { None } }
impl Codec for Opus { fn packet(&mut self, _: &[u8], _: &mut Vec<Pair>) {} fn forget(&mut self) {} }
