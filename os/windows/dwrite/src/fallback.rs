// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteFontFallback`: Welche Schrift zeichnet ein Zeichen, das die gewünschte nicht hat?
//!
//! Zuerst zählt die gewünschte Familie, danach die erste installierte, die das Zeichen kennt. Eine Liste, welche Schrift zu welcher Sprache
//! am besten passt, führen wir nicht. Bunt wird ein Zeichen, wenn es keine andere Schrift hat oder der Text es mit U+FE0F so verlangt.
use crate::{fonts::{Choice, Collection, FontObject}};
use com::{kind, object::{Ref, This}};
use alloc::vec::Vec;
use base::text::slice;
use com::{guid, Guid, INVALID, OK};
use core::ptr::{null, null_mut};

const FALLBACK: Guid = guid(0xefa0_08f9, 0xf7a1, 0x48bf, [0xb0, 0x5c, 0xf2, 0x24, 0x71, 0x3c, 0xc0, 0xff]);

pub struct Fallback(pub Ref<Collection>);
kind!(Fallback, [FALLBACK], 4, [map]);

/// Gehört zum Zeichen davor und wechselt die Schrift nie: Verbinder, Schreibrichtung, Auswahl der Form
fn follows(c: u32) -> bool {
    matches!(c, 0x200b..=0x200f | 0x202a..=0x202e | 0x2060..=0x2069 | 0xfe00..=0xfe0f | 0xfeff | 0x20e3 | 0xe_0020..=0xe_007f | 0xe_0100..=0xe_01ef)
}

/// Text aus der Quelle des Programms. Sie darf ihn in Stücken liefern.
unsafe fn read(source: *mut (), from: u32, length: u32) -> Result<Vec<u16>, u32> {
    let text = com::method::<unsafe extern "system" fn(*mut (), u32, *mut *const u16, *mut u32) -> u32>(source as u64, 3);
    let mut all = Vec::new();
    while all.len() < length as usize {
        let (mut part, mut count) = (null(), 0);
        let status = text(source, from.wrapping_add(all.len() as u32), &mut part, &mut count);
        if (status as i32) < 0 {
            return Err(status);
        }
        if part.is_null() || count == 0 {
            break;
        }
        all.extend_from_slice(core::slice::from_raw_parts(part, count.min(length - all.len() as u32) as usize));
    }
    Ok(all)
}
unsafe extern "system" fn map(this: This<Fallback>, source: *mut (), from: u32, length: u32, wanted: *mut (), name: *const u16, weight: u32, style: u32, stretch: u32,
    mapped: *mut u32, result: *mut *mut (), scale: *mut f32) -> u32 {
    if source.is_null() || mapped.is_null() || result.is_null() || scale.is_null() {
        return INVALID;
    }
    mapped.write(0);
    result.write(null_mut());
    scale.write(1.0);
    if length == 0 {
        return OK;
    }
    let text = match read(source, from, length) {
        Ok(text) => text,
        Err(status) => return status,
    };
    // Eine fremde Sammlung kennt nur sich selbst, gesucht wird dann in den Schriften des Systems.
    let own = Ref::<Collection>::known(wanted);
    let base = own.as_ref().unwrap_or(&(*this).inner.0);
    let wish = (weight, stretch, style);
    let first = if name.is_null() { None } else { base.family(slice(name)).map(|family| base.font_of(family, wish)) };
    let mut chosen: Option<Option<Ref<FontObject>>> = None;
    let mut done = 0;
    let mut all = char::decode_utf16(text.iter().copied()).peekable();
    while let Some(c) = all.next() {
        const COLORED: char = '\u{fe0f}';
        let (code, units) = c.map_or((0xfffd, 1), |c| (c.into(), c.len_utf16() as u32));
        let colored = all.peek() == Some(&Ok(COLORED));
        if !follows(code) {
            // So weit wie möglich mit derselben Schrift. Ein Leerzeichen trennt sie nicht, die gewünschte gewinnt aber immer.
            let wanted = first.as_ref().filter(|font| font.has(code) && (!colored || font.is_colored()));
            let now = match (&chosen, wanted) {
                (_, Some(font)) => Some(font.clone()),
                (Some(Some(font)), None) if font.has(code) && (!colored || font.is_colored()) => Some(font.clone()),
                _ => (*this).inner.0.covering(code, wish, colored),
            };
            match &chosen {
                None => chosen = Some(now),
                Some(before) if !match (before, &now) { (Some(a), Some(b)) => a.is(b), (a, b) => a.is_none() && b.is_none() } => break,
                _ => {}
            }
        }
        done += units;
    }
    mapped.write(done);
    match chosen {
        Some(Some(font)) => font.give(result),
        // Nur Zeichen ohne eigene Form: Damit kommt die gewünschte Schrift zurecht.
        None => first.map_or(OK, |font| font.give(result)),
        Some(None) => OK,
    }
}
