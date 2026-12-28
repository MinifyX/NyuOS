// SPDX-License-Identifier: GPL-2.0-or-later
//! Text, RTF und Bilder in der Zwischenablage
use alloc::vec::Vec;
use gui::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalLock(block: u64) -> *mut u8;
    fn GlobalUnlock(block: u64) -> i32;
    fn GlobalSize(block: u64) -> usize;
}
pub const TEXT: u32 = 1;
pub const UNICODE: u32 = 13;
pub const DIB: u32 = 8;

pub unsafe fn rtf() -> u32 {
    RegisterClipboardFormatW(wide("Rich Text Format").as_ptr())
}
/// Verschiebbarer Speicher mit diesen Daten, 0 = kein Platz
pub unsafe fn new_block(data: &[u8]) -> u64 {
    let block = GlobalAlloc(2, data.len());
    let target = GlobalLock(block);
    if !target.is_null() {
        core::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
        GlobalUnlock(block);
    }
    block
}
pub unsafe fn read_block(block: u64) -> Option<Vec<u8>> {
    let data = GlobalLock(block);
    let bytes = (!data.is_null()).then(|| core::slice::from_raw_parts(data, GlobalSize(block)).to_vec());
    GlobalUnlock(block);
    bytes
}
pub unsafe fn put(window: u64, text: &[u16], rtf_text: Option<Vec<u8>>, picture: Option<Vec<u8>>) -> bool {
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    let text = text.iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes()).collect();
    for (format, data) in [(UNICODE, Some(text)), (rtf(), rtf_text.map(|text| text.into_iter().chain([0]).collect::<Vec<u8>>())),
        (DIB, picture)] {
        let Some(data) = data else { continue };
        let block = new_block(&data);
        if block != 0 {
            SetClipboardData(format, block);
        }
    }
    CloseClipboard() != 0
}
/// Inhalt eines Formats, ohne die 0 am Ende und was dahinter steht
pub unsafe fn get(window: u64, format: u32) -> Option<Vec<u8>> {
    if IsClipboardFormatAvailable(format) == 0 || OpenClipboard(window) == 0 {
        return None;
    }
    let block = GetClipboardData(format);
    let bytes = read_block(block);
    CloseClipboard();
    bytes
}
pub unsafe fn get_text(window: u64) -> Option<Vec<u16>> {
    let bytes = get(window, UNICODE)?;
    Some(bytes.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).take_while(|&unit| unit != 0).collect())
}
