// SPDX-License-Identifier: GPL-2.0-or-later
//! Einzelne Zeichen und Groß- und Kleinschreibung
use crate::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn LCMapStringW(locale: u32, flags: u32, from: *const u16, length: i32, to: *mut u16, size: i32) -> i32;
}
const LOWER: u32 = 0x100;
const UPPER: u32 = 0x200;

unsafe fn convert_w(text: *mut u16, length: u32, flags: u32) -> u32 {
    LCMapStringW(0x400, flags, text, length as i32, text, length as i32) as u32
}
/// Zeichen, die dabei in UTF-8 länger würden, bleiben stehen, der Platz ist ja festgelegt.
unsafe fn convert_a(text: *mut u8, length: u32, flags: u32) -> u32 {
    let bytes = core::slice::from_raw_parts_mut(text, length as usize);
    let mut at = 0;
    while at < bytes.len() {
        let size = match bytes[at] { 0xc2..=0xdf => 2, 0xe0..=0xef => 3, 0xf0..=0xf4 => 4, _ => 1 }.min(bytes.len() - at);
        let mut units: Vec<u16> = base::text::utf16(base::text::from_utf8(&bytes[at..at + size])).collect();
        convert_w(units.as_mut_ptr(), units.len() as u32, flags);
        let new: Vec<u8> = base::text::utf8(base::text::from_utf16(&units)).collect();
        if new.len() == size {
            bytes[at..at + size].copy_from_slice(&new);
        }
        at += size;
    }
    length
}
/// Ist der Zeiger so klein, dass er nur ein einzelnes Zeichen meint, kommt dieses zurück.
macro_rules! convert {
    ($($wide:ident $wide_buffer:ident $narrow:ident $narrow_buffer:ident $flags:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide_buffer(text: *mut u16, length: u32) -> u32 {
            if length == 0 { 0 } else { convert_w(text, length, $flags) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow_buffer(text: *mut u8, length: u32) -> u32 {
            if length == 0 { 0 } else { convert_a(text, length, $flags) }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $wide(text: *mut u16) -> *mut u16 {
            if (text as usize) < 0x10000 {
                let mut unit = text as usize as u16;
                convert_w(&mut unit, 1, $flags);
                return usize::from(unit) as *mut u16;
            }
            $wide_buffer(text, base::text::slice(text).len() as u32);
            text
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(text: *mut u8) -> *mut u8 {
            if (text as usize) < 0x10000 {
                let mut unit = text as usize as u8;
                convert_a(&mut unit, 1, $flags);
                return usize::from(unit) as *mut u8;
            }
            $narrow_buffer(text, base::text::slice(text).len() as u32);
            text
        }
    )* };
}
convert! {
    CharUpperW CharUpperBuffW CharUpperA CharUpperBuffA UPPER;
    CharLowerW CharLowerBuffW CharLowerA CharLowerBuffA LOWER;
}

#[bridge::export]
pub unsafe extern "system" fn CharNextW(text: *const u16) -> *const u16 {
    if text.read() == 0 { text } else { text.add(1) }
}
#[bridge::export]
pub unsafe extern "system" fn CharPrevW(start: *const u16, text: *const u16) -> *const u16 {
    if text > start { text.sub(1) } else { start }
}
#[bridge::export]
pub unsafe extern "system" fn CharNextA(mut text: *const u8) -> *const u8 {
    if text.read() != 0 {
        text = text.add(1);
        while text.read() & 0xc0 == 0x80 {
            text = text.add(1);
        }
    }
    text
}
#[bridge::export]
pub unsafe extern "system" fn CharPrevA(start: *const u8, mut text: *const u8) -> *const u8 {
    let earliest = text.wrapping_sub(4);
    while text > start {
        text = text.sub(1);
        if text.read() & 0xc0 != 0x80 || text <= earliest {
            break;
        }
    }
    text
}
#[bridge::export]
pub unsafe extern "system" fn CharNextExA(_code: u16, text: *const u8, _flags: u32) -> *const u8 {
    CharNextA(text)
}
#[bridge::export]
pub unsafe extern "system" fn CharPrevExA(_code: u16, start: *const u8, text: *const u8, _flags: u32) -> *const u8 {
    CharPrevA(start, text)
}
fn character(unit: u16) -> char {
    char::from_u32(unit.into()).unwrap_or('\0')
}
#[bridge::export]
pub extern "system" fn IsCharAlphaW(unit: u16) -> i32 {
    character(unit).is_alphabetic().into()
}
#[bridge::export]
pub extern "system" fn IsCharAlphaNumericW(unit: u16) -> i32 {
    character(unit).is_alphanumeric().into()
}
#[bridge::export]
pub extern "system" fn IsCharUpperW(unit: u16) -> i32 {
    character(unit).is_uppercase().into()
}
#[bridge::export]
pub extern "system" fn IsCharLowerW(unit: u16) -> i32 {
    character(unit).is_lowercase().into()
}
/// Auch die alte Konsolenschrift ist hier UTF-8, es gibt nichts umzurechnen.
unsafe fn copy(from: *const u8, to: *mut u8) -> i32 {
    let length = base::text::slice(from).len();
    core::ptr::copy(from, to, length + 1);
    1
}
#[bridge::export]
pub unsafe extern "system" fn OemToCharA(from: *const u8, to: *mut u8) -> i32 {
    copy(from, to)
}
#[bridge::export]
pub unsafe extern "system" fn CharToOemA(from: *const u8, to: *mut u8) -> i32 {
    copy(from, to)
}
