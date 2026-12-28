// SPDX-License-Identifier: GPL-2.0-or-later
//! Was `user32` aus den Ressourcen einer Programmdatei holt
use crate::{class::Name, *};
use client::resource::{Id, Resources};

pub const CURSOR: u16 = 1;
pub const BITMAP: u16 = 2;
pub const ICON: u16 = 3;
pub const MENU: u16 = 4;
pub const DIALOG: u16 = 5;
const STRING: u16 = 6;
pub const ACCELERATOR: u16 = 9;
pub const GROUP_CURSOR: u16 = 12;
pub const GROUP_ICON: u16 = 14;

pub unsafe fn find(module: u64, kind: u16, name: &Name) -> Option<&'static [u8]> {
    let name = match name {
        Name::Atom(number) => Id::Number(*number),
        Name::Text(text) => Id::text(text),
    };
    let found = Resources::of(module).and_then(|all| all.find(&Id::Number(kind), &name, 0).map(|data| all.bytes(data)));
    if found.is_none() {
        set_last_error(1814);
    }
    found
}
/// Texte stehen zu je 16 beisammen, vor jedem seine Länge.
unsafe fn string(module: u64, number: u32) -> Option<&'static [u16]> {
    let bytes = find(module, STRING, &Name::Atom((number >> 4) as u16 + 1))?;
    let words = core::slice::from_raw_parts(bytes.as_ptr().cast::<u16>(), bytes.len() / 2);
    let mut at = 0;
    for _ in 0..number & 15 {
        at += 1 + usize::from(*words.get(at)?);
    }
    words.get(at + 1..at + 1 + usize::from(*words.get(at)?)).filter(|text| !text.is_empty())
}
#[bridge::export]
pub unsafe extern "system" fn LoadStringW(module: u64, number: u32, buffer: *mut u16, size: i32) -> i32 {
    let Some(text) = string(module, number) else {
        give(&[], buffer, size.max(0) as usize);
        return 0;
    };
    if size == 0 {
        // Dann will das Programm nur wissen, wo der Text steht.
        buffer.cast::<*const u16>().write_unaligned(text.as_ptr());
        return text.len() as i32;
    }
    give(text, buffer, size.max(0) as usize) as i32
}
#[bridge::export]
pub unsafe extern "system" fn LoadStringA(module: u64, number: u32, buffer: *mut u8, size: i32) -> i32 {
    let text = string(module, number).map_or(Vec::new(), narrow);
    give(&text, buffer, size.max(0) as usize) as i32
}
