// SPDX-License-Identifier: GPL-2.0-or-later
//! `usp10` (Uniscribe): splits text into pieces of one direction and script, finds and places their glyphs and draws whole lines.
//!
//! Direction and line breaks come from `schriftsatz`, letters and widths from `gdi32`. Our fonts have no Arabic, Hebrew or Indic letters, so
//! nothing is joined here. Accents merge with their letter or sit above it. What the newer functions for OpenType features do is not here.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;
mod items;
mod marks;
mod shape;
mod string;

pub type Rect = [i32; 4];

pub type Answer = u32;
pub const OK: Answer = 0;
/// S_FALSE
pub const NO: Answer = 1;
pub const INVALID: Answer = 0x8007_0057;
pub const TOO_SMALL: Answer = 0x8007_000e;
pub const FAILED: Answer = 0x8000_4005;
/// E_PENDING: the cache does not know it yet, the same call needs a DC.
pub const NEEDS_DC: Answer = 0x8000_000a;
/// USP_E_SCRIPT_NOT_IN_FONT
pub const NOT_IN_FONT: Answer = 0x8004_0200;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    pub fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const Rect, text: *const u16, count: u32, steps: *const i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
    pub fn GetCharWidthI(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut i32) -> i32;
    pub fn GetFontData(dc: u64, name: u32, offset: u32, buffer: *mut u8, length: u32) -> u32;
    pub fn GetTextMetricsW(dc: u64, target: *mut Metrics) -> i32;
    pub fn GetGlyphIndicesW(dc: u64, text: *const u16, count: i32, target: *mut u16, flags: u32) -> u32;
    pub fn SetTextColor(dc: u64, color: u32) -> u32;
    pub fn GetTextColor(dc: u64) -> u32;
    pub fn SetBkColor(dc: u64, color: u32) -> u32;
    pub fn GetTextAlign(dc: u64) -> u32;
    pub fn SetTextAlign(dc: u64, align: u32) -> u32;
    pub fn SetBkMode(dc: u64, mode: i32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    pub fn GetSysColor(index: i32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    pub fn GetUserDefaultLangID() -> u16;
}
/// TEXTMETRICW
#[repr(C)]
#[derive(Default)]
pub struct Metrics {
    pub height: i32,
    pub ascent: i32,
    pub descent: i32,
    pub inside: i32,
    pub outside: i32,
    /// Average width of a letter
    pub average: i32,
    rest: [i32; 5],
    chars: [u16; 4],
    flags: [u8; 5],
}

/// SCRIPT_ANALYSIS: which script and how the piece runs, then SCRIPT_STATE
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Analysis {
    pub bits: u16,
    pub state: u16,
}
pub const RIGHT_TO_LEFT: u16 = 0x400;
pub const LAID_RIGHT: u16 = 0x800;
/// Glyphs stand in the order of the text, not the way they are seen.
pub const LOGICAL: u16 = 0x4000;
pub const LEVEL: u16 = 0x1f;
pub const OVERRIDE: u16 = 0x20;
/// Brackets are not mirrored.
pub const NO_SWAP: u16 = 0x40;
impl Analysis {
    pub fn is_rightward(&self) -> bool {
        self.bits & RIGHT_TO_LEFT == 0
    }
    pub fn script(&self) -> u16 {
        self.bits & 0x3ff
    }
    pub fn mirrors(&self) -> bool {
        !self.is_rightward() && self.state & NO_SWAP == 0
    }
}
/// Each character with its place in UTF-16. Halves without their partner count as U+FFFD.
pub fn codes(text: &[u16]) -> alloc::vec::Vec<(u32, usize)> {
    let mut at = 0;
    char::decode_utf16(text.iter().copied()).map(|c| {
        let (code, length) = c.map_or((0xfffd, 1), |c| (u32::from(c), c.len_utf16()));
        at += length;
        (code, at - length)
    }).collect()
}
/// Takes no room and is never drawn: joiners, directions, line ends and other controls.
pub fn is_hidden(c: u32) -> bool {
    c < 0x20 || matches!(c, 0x7f..=0x9f | 0xad | 0x61c | 0x200b..=0x200f | 0x2028..=0x202e | 0x2060..=0x206f | 0xfe00..=0xfe0f | 0xfeff | 0xe_0100..=0xe_01ef)
}
pub unsafe fn slice<'a, T>(start: *const T, count: i32) -> &'a [T] {
    if start.is_null() || count <= 0 { &[] } else { core::slice::from_raw_parts(start, count as usize) }
}
/// Writes as many values as there are, or none if the program does not want them.
pub unsafe fn fill<T: Copy>(target: *mut T, values: impl IntoIterator<Item = T>) {
    if !target.is_null() {
        values.into_iter().enumerate().for_each(|(i, value)| target.add(i).write(value));
    }
}
