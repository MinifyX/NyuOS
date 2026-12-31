// SPDX-License-Identifier: GPL-2.0-or-later
//! Text in der Zwischenablage
use alloc::string::String;
use base::text::slice;
use core::ptr::null_mut;
use gui::{wide, *};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAlloc(flags: u32, size: usize) -> u64;
    fn GlobalFree(block: u64) -> u64;
    fn GlobalLock(block: u64) -> *mut u16;
    fn GlobalUnlock(block: u64) -> i32;
}
pub unsafe fn copy(window: u64, text: &str) -> bool {
    let text = wide(text);
    if OpenClipboard(window) == 0 {
        return false;
    }
    EmptyClipboard();
    // GMEM_MOVEABLE, CF_UNICODETEXT
    let block = GlobalAlloc(2, text.len() * 2);
    let to = GlobalLock(block);
    let mut good = !to.is_null();
    if good {
        to.copy_from_nonoverlapping(text.as_ptr(), text.len());
        GlobalUnlock(block);
        good = SetClipboardData(13, block) != 0;
    }
    if !good && block != 0 {
        GlobalFree(block);
    }
    CloseClipboard();
    good
}
pub unsafe fn paste(window: u64) -> String {
    let mut found = String::new();
    if OpenClipboard(window) == 0 {
        return found;
    }
    let block = GetClipboardData(13);
    let text = if block != 0 { GlobalLock(block) } else { null_mut() };
    if !text.is_null() {
        found = String::from_utf16_lossy(slice(text));
        GlobalUnlock(block);
    }
    CloseClipboard();
    found
}
