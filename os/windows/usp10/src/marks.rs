// SPDX-License-Identifier: GPL-2.0-or-later
//! Where a line may end, where the caret stops and where words begin
use crate::*;
use alloc::vec::Vec;
use schriftsatz::lines::{self, Between};

const SOFT_BREAK: u8 = 1;
const BLANK: u8 = 2;
const STOP: u8 = 4;
const WORD: u8 = 8;

/// SCRIPT_LOGATTR for each unit of the text
pub fn of(text: &[u16]) -> Vec<u8> {
    let codes = codes(text);
    let plain: Vec<u32> = codes.iter().map(|code| code.0).collect();
    let breaks = lines::breaks(&plain);
    let mut marks = alloc::vec![0; text.len()];
    for (i, &(c, place)) in codes.iter().enumerate() {
        if i > 0 && lines::is_attached(c) {
            continue;
        }
        let gap = |c: u32| lines::is_blank(c) && c >= 0x20;
        let ends = |c: u32| gap(c) || c < 0x20;
        let starts = i > 0 && !ends(c) && {
            let before = plain[i - 1];
            // Between two ideographs the rules of Unicode decide. Elsewhere words end at blanks and hyphens only, as in `c/d`.
            let wide = |c: u32| (0x2e80..0xa000).contains(&c) || (0xac00..0xd7b0).contains(&c) || (0xf900..0xfb00).contains(&c) || c >= 0x2_0000;
            ends(before) || before == u32::from('-') && u8::try_from(c).is_ok_and(|c| c.is_ascii_alphabetic())
                || wide(before) && wide(c) && breaks.get(i - 1).is_some_and(|between| !matches!(between, Between::MayNot))
        };
        marks[place] = STOP | if gap(c) { BLANK } else { 0 } | if starts { SOFT_BREAK | WORD } else { 0 };
    }
    marks
}
#[bridge::export]
pub unsafe extern "system" fn ScriptBreak(text: *const u16, count: i32, analysis: *const Analysis, marks: *mut u8) -> Answer {
    if text.is_null() || count <= 0 || analysis.is_null() || marks.is_null() {
        return INVALID;
    }
    fill(marks, of(slice(text, count)));
    OK
}
