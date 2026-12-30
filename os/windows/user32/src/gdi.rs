// SPDX-License-Identifier: GPL-2.0-or-later
//! Was wir aus unserer `gdi32` brauchen
use grafik::{Point, Rect};

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    pub fn GdiDllInitialize(module: u64, reason: u32) -> i32;
    pub fn NyuCreateWindowBitmap(width: i32, height: i32, percent: i32) -> u64;
    pub fn NyuResizeWindowBitmap(bitmap: u64, width: i32, height: i32, percent: i32) -> i32;
    pub fn NyuCreateWindowDC(bitmap: u64, x: i32, y: i32, visible: *const Rect, count: usize) -> u64;
    pub fn NyuMoveWindowDC(dc: u64, x: i32, y: i32, visible: *const Rect, count: usize);
    pub fn NyuTakeChanged(dc: u64, bitmap: *mut u64, area: *mut Rect) -> i32;
    pub fn NyuBitmapBits(bitmap: u64, size: *mut [i32; 2]) -> *const u32;
    pub fn NyuCopyBitmap(bitmap: u64, pixels: *mut u32, width: i32, height: i32) -> i32;
    pub fn NyuPercent(dc: u64) -> i32;
    pub fn NyuReadPixels(dc: u64, area: *const Rect, percent: i32, pixels: *mut u32) -> i32;
    pub fn NyuFillPill(dc: u64, area: *const Rect, color: u32);
    pub fn NyuFillRect(dc: u64, area: *const Rect, brush: u64) -> i32;
    pub fn NyuDrawPixels(dc: u64, area: *const Rect, pixels: *const u32, width: i32, height: i32);
    pub fn NyuDrawBitmap(dc: u64, area: *const Rect, bitmap: u64);
    pub fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u8) -> u64;
    pub fn CreateDIBitmap(dc: u64, header: *const u32, flags: u32, bits: *const u8, info: *const u32, usage: u32) -> u64;
    pub fn GetDIBits(dc: u64, bitmap: u64, start: u32, lines: u32, bits: *mut u32, info: *mut u32, usage: u32) -> i32;
    pub fn CreateDIBSection(dc: u64, info: *const u32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    pub fn StretchDIBits(dc: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32,
        bits: *const u8, info: *const u32, usage: u32, code: u32) -> i32;
    pub fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
    pub fn GetObjectA(object: u64, size: i32, buffer: *mut u8) -> i32;
    pub fn CreateCompatibleDC(dc: u64) -> u64;
    pub fn CreateDCA(driver: *const u8, device: *const u8, port: *const u8, mode: *const u8) -> u64;
    pub fn DeleteDC(dc: u64) -> i32;
    pub fn GetRegionData(region: u64, size: u32, data: *mut u8) -> u32;
    pub fn ExtCreateRegion(transform: *const [f32; 6], size: u32, data: *const u8) -> u64;
    pub fn CombineRgn(target: u64, one: u64, two: u64, mode: i32) -> i32;
    pub fn DeleteObject(object: u64) -> i32;
    pub fn GetStockObject(index: i32) -> u64;
    pub fn SelectObject(dc: u64, object: u64) -> u64;
    pub fn SaveDC(dc: u64) -> i32;
    pub fn RestoreDC(dc: u64, level: i32) -> i32;
    pub fn CreateSolidBrush(color: u32) -> u64;
    pub fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32, underline: u32,
        strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64;
    pub fn SetDCBrushColor(dc: u64, color: u32) -> u32;
    pub fn SetDCPenColor(dc: u64, color: u32) -> u32;
    pub fn SetTextColor(dc: u64, color: u32) -> u32;
    pub fn SetBkColor(dc: u64, color: u32) -> u32;
    pub fn SetBkMode(dc: u64, mode: i32) -> i32;
    pub fn SetTextAlign(dc: u64, align: u32) -> u32;
    pub fn RoundRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32;
    pub fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Point) -> i32;
    pub fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    pub fn SetRectRgn(region: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    pub fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    pub fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const Rect, text: *const u16, count: u32,
        steps: *const i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
}

/// Farbe aus dem Design (0xRRGGBB) als COLORREF, im Dunkeln die dunkle, wenn das Programm mitmacht
pub fn color(rgb: u32) -> u32 {
    let rgb = grafik::tone(rgb);
    rgb >> 16 & 0xff | rgb & 0xff00 | (rgb & 0xff) << 16
}
pub unsafe fn width(dc: u64, text: &[u16]) -> i32 {
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    size[0]
}
pub unsafe fn line_height(dc: u64) -> i32 {
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, [32u16].as_ptr(), 1, &mut size);
    size[1]
}
pub unsafe fn text(dc: u64, x: i32, y: i32, text: &[u16]) {
    ExtTextOutW(dc, x, y, 0, core::ptr::null(), text.as_ptr(), text.len() as u32, core::ptr::null());
}
/// Abgerundetes Feld mit Rand
pub unsafe fn field(dc: u64, area: &Rect, radius: i32, border: u32, inside: u32) {
    SaveDC(dc);
    SelectObject(dc, GetStockObject(18));
    SelectObject(dc, GetStockObject(19));
    SetDCBrushColor(dc, color(inside));
    SetDCPenColor(dc, color(border));
    RoundRect(dc, area.left, area.top, area.right, area.bottom, 2 * radius, 2 * radius);
    RestoreDC(dc, -1);
}
pub unsafe fn fill(dc: u64, area: &Rect, rgb: u32) {
    SaveDC(dc);
    SetDCBrushColor(dc, color(rgb));
    NyuFillRect(dc, area, GetStockObject(18));
    RestoreDC(dc, -1);
}
