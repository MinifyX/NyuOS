// SPDX-License-Identifier: GPL-2.0-or-later
//! `propsys`: Eigenschaften von Dateien haben eine Kennung und eine Nummer. Hier wird Text daraus.
use alloc::{format, string::String, vec::Vec};

/// PROPERTYKEY
#[repr(C)]
pub struct Key {
    first: u32,
    second: u16,
    third: u16,
    last: [u8; 8],
    number: u32,
}
/// `{GUID} Nummer`
#[bridge::export]
pub unsafe extern "system" fn PSStringFromPropertyKey(key: *const Key, target: *mut u16, room: u32) -> u32 {
    const INVALID: u32 = 0x8007_0057;
    const TOO_SMALL: u32 = 0x8007_007a;
    if key.is_null() || target.is_null() {
        return INVALID;
    }
    let Key { first, second, third, last, number } = key.read_unaligned();
    let last: String = last.iter().map(|byte| format!("{byte:02X}")).collect();
    let text: Vec<u16> = format!("{{{first:08X}-{second:04X}-{third:04X}-{}-{}}} {number}", &last[..4], &last[4..]).encode_utf16().chain([0]).collect();
    if room < text.len() as u32 {
        return TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len());
    0
}
