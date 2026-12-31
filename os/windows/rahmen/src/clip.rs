// SPDX-License-Identifier: GPL-2.0-or-later
//! Text und Bilder in der Zwischenablage
use alloc::{string::String, vec::Vec};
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
    fn GlobalSize(block: u64) -> usize;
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
/// Ein Bild als PNG, wenn eines in der Zwischenablage liegt
pub unsafe fn paste_png(window: u64) -> Option<Vec<u8>> {
    if OpenClipboard(window) == 0 {
        return None;
    }
    let block = GetClipboardData(RegisterClipboardFormatW(wide("PNG").as_ptr()));
    let from = if block != 0 { GlobalLock(block).cast::<u8>() } else { null_mut() };
    let found = (!from.is_null()).then(|| core::slice::from_raw_parts(from, GlobalSize(block)).to_vec());
    if found.is_some() {
        GlobalUnlock(block);
    }
    CloseClipboard();
    found
}
unsafe fn put(format: u32, data: &[u8]) -> bool {
    // GMEM_MOVEABLE
    let block = GlobalAlloc(2, data.len());
    let to = GlobalLock(block).cast::<u8>();
    if to.is_null() {
        return false;
    }
    to.copy_from_nonoverlapping(data.as_ptr(), data.len());
    GlobalUnlock(block);
    if SetClipboardData(format, block) == 0 {
        GlobalFree(block);
        return false;
    }
    true
}
/// Ein Bild, das jedes Programm versteht. Die Zeilen kommen von oben nach unten.
pub unsafe fn copy_image(window: u64, image: &grafik::Surface) -> bool {
    let (width, height) = (image.bounds().width(), image.bounds().height());
    let long = (width * 3 + 3) as usize / 4 * 4;
    let mut data = Vec::new();
    if data.try_reserve_exact(40 + long * height as usize).is_err() || OpenClipboard(window) == 0 {
        return false;
    }
    // BITMAPINFOHEADER mit 24 Bit, die unterste Zeile zuerst
    [40u32, width as u32, height as u32, 1 | 24 << 16, 0, (long * height as usize) as u32, 0, 0, 0, 0].iter().for_each(|part| data.extend(part.to_le_bytes()));
    for y in (0..height).rev() {
        let start = data.len();
        image.read(y).iter().for_each(|&pixel| data.extend([pixel as u8, (pixel >> 8) as u8, (pixel >> 16) as u8]));
        data.resize(start + long, 0);
    }
    EmptyClipboard();
    // CF_DIB
    let good = put(8, &data);
    CloseClipboard();
    good
}
/// Legt dasselbe Bild als PNG dazu, wenn seitdem niemand anderes etwas kopiert hat.
pub unsafe fn add_png(window: u64, file: &[u8]) {
    if GetClipboardOwner() == window && OpenClipboard(window) != 0 {
        put(RegisterClipboardFormatW(wide("PNG").as_ptr()), file);
        CloseClipboard();
    }
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClipboardOwner() -> u64;
}
