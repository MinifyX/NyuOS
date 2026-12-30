// SPDX-License-Identifier: GPL-2.0-or-later
//! `user32` und `gdi32` für Bibliotheken, die selbst Fenster und Dialoge zeigen. Bis auf
//! `NyuDrawPixels`, `NyuFillPill` und `NyuCopyBitmap` sind das nur Funktionen, die es auch bei Windows gibt.
#![no_std]
#![allow(clippy::missing_safety_doc)]
extern crate alloc;

pub mod depth;
pub mod template;
mod trouble;

use alloc::vec::Vec;
use grafik::{Point, Rect};
pub use depth::*;
pub use trouble::trouble;
use nt::shortcut::{Act, Keys, What, ALT, CONTROL, SHIFT};

/// So groß ist BITMAP: vier Zahlen, zwei kurze und ein Zeiger.
pub const BITMAP_SIZE: i32 = 16 + 2 * size_of::<nt::Word>() as i32;

pub type Proc = unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord) -> nt::SignedWord;

/// WNDCLASSEXW
#[repr(C)]
pub struct Class {
    pub size: u32,
    pub style: u32,
    pub proc: Proc,
    pub class_extra: i32,
    pub window_extra: i32,
    pub instance: nt::Word,
    pub icon: nt::Word,
    pub cursor: nt::Word,
    pub background: nt::Word,
    pub menu: *const u16,
    pub name: *const u16,
    pub small_icon: nt::Word,
}
/// SCROLLINFO
#[repr(C)]
#[derive(Default)]
pub struct Scroll {
    pub size: u32,
    pub mask: u32,
    pub min: i32,
    pub max: i32,
    pub page: u32,
    pub position: i32,
    pub track: i32,
}
/// PAINTSTRUCT
#[repr(C)]
#[derive(Default)]
pub struct Paint {
    pub dc: nt::Word,
    erase: i32,
    pub area: Rect,
    rest: [u32; 10],
}
/// TRACKMOUSEEVENT
#[repr(C)]
pub struct Track {
    pub size: u32,
    pub flags: u32,
    pub window: nt::Word,
    pub time: u32,
}

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    pub fn RegisterClassExW(class: *const Class) -> u16;
    pub fn LoadCursorW(module: u64, name: *const u16) -> u64;
    pub fn DefWindowProcW(window: u64, message: u32, first: u64, second: i64) -> i64;
    pub fn SendMessageW(window: u64, message: u32, first: u64, second: i64) -> i64;
    pub fn GetWindowLongPtrW(window: u64, index: i32) -> i64;
    pub fn SetWindowLongPtrW(window: u64, index: i32, value: i64) -> i64;
    pub fn CreateWindowExW(ex_style: u32, class: *const u16, text: *const u16, style: u32, x: i32, y: i32, width: i32,
        height: i32, parent: u64, menu: u64, instance: u64, parameter: u64) -> u64;
    pub fn DestroyWindow(window: u64) -> i32;
    pub fn IsWindow(window: u64) -> i32;
    pub fn ShowWindow(window: u64, command: i32) -> i32;
    pub fn SetWindowPos(window: u64, after: u64, x: i32, y: i32, width: i32, height: i32, flags: u32) -> i32;
    pub fn GetWindowRect(window: u64, area: *mut Rect) -> i32;
    pub fn GetWindowTextW(window: u64, buffer: *mut u16, size: i32) -> i32;
    pub fn GetWindowTextLengthW(window: u64) -> i32;
    pub fn GetWindow(window: u64, kind: u32) -> u64;
    pub fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    pub fn CallWindowProcW(proc: i64, window: u64, message: u32, first: u64, second: i64) -> i64;
    pub fn SetCapture(window: u64) -> u64;
    pub fn GetCapture() -> u64;
    pub fn ReleaseCapture() -> i32;
    pub fn GetKeyState(key: i32) -> i16;
    pub fn MapVirtualKeyW(code: u32, kind: u32) -> u32;
    pub fn GetKeyNameTextW(details: i32, buffer: *mut u16, size: i32) -> i32;
    pub fn SystemParametersInfoW(what: u32, number: u32, target: *mut Rect, save: u32) -> i32;
    pub fn SetCursor(cursor: u64) -> u64;
    pub fn GetCursorPos(place: *mut Point) -> i32;
    pub fn ScreenToClient(window: u64, place: *mut Point) -> i32;
    pub fn SetTimer(window: u64, number: u64, period: u32, work: u64) -> u64;
    pub fn KillTimer(window: u64, number: u64) -> i32;
    pub fn TrackMouseEvent(track: *const Track) -> i32;
    pub fn LoadImageW(module: u64, name: *const u16, kind: u32, width: i32, height: i32, flags: u32) -> u64;
    pub fn LoadStringW(module: u64, number: u32, buffer: *mut u16, size: i32) -> i32;
    pub fn GetSystemMetrics(index: i32) -> i32;
    pub fn GetIconInfo(icon: u64, info: *mut [u32; 8]) -> i32;
    pub fn CreateIconIndirect(info: *const [u32; 8]) -> u64;
    pub fn CreateDialogIndirectParamW(instance: u64, template: *const u8, owner: u64, proc: u64, parameter: i64) -> u64;
    pub fn IsDialogMessageW(dialog: u64, message: *const u8) -> i32;
    pub fn IsWindowUnicode(window: u64) -> i32;
    pub fn IsWindowEnabled(window: u64) -> i32;
    pub fn EnableWindow(window: u64, enable: i32) -> i32;
    pub fn SetParent(window: u64, parent: u64) -> u64;
    pub fn GetParent(window: u64) -> u64;
    pub fn GetFocus() -> u64;
    pub fn SetFocus(window: u64) -> u64;
    pub fn GetClientRect(window: u64, area: *mut Rect) -> i32;
    pub fn InvalidateRect(window: u64, area: *const Rect, erase: i32) -> i32;
    pub fn BeginPaint(window: u64, paint: *mut Paint) -> u64;
    pub fn EndPaint(window: u64, paint: *const Paint) -> i32;
    pub fn FillRect(dc: u64, area: *const Rect, brush: u64) -> i32;
    pub fn DrawTextW(dc: u64, text: *const u16, length: i32, area: *mut Rect, format: u32) -> i32;
    pub fn SetScrollInfo(window: u64, bar: i32, info: *const Scroll, redraw: i32) -> i32;
    pub fn GetScrollInfo(window: u64, bar: i32, info: *mut Scroll) -> i32;
    pub fn SetWindowTextW(window: u64, text: *const u16) -> i32;
    pub fn GetDlgItem(dialog: u64, number: i32) -> u64;
    pub fn SetDlgItemTextW(dialog: u64, number: i32, text: *const u16) -> i32;
    pub fn GetDlgItemTextW(dialog: u64, number: i32, buffer: *mut u16, size: i32) -> u32;
    pub fn SendDlgItemMessageW(dialog: u64, number: i32, message: u32, first: u64, second: i64) -> i64;
    pub fn CheckDlgButton(dialog: u64, number: i32, state: u32) -> i32;
    pub fn IsDlgButtonChecked(dialog: u64, number: i32) -> u32;
    pub fn SetDlgItemInt(dialog: u64, number: i32, value: u32, signed: i32) -> i32;
    pub fn GetDlgItemInt(dialog: u64, number: i32, valid: *mut i32, signed: i32) -> u32;
    pub fn DialogBoxIndirectParamW(instance: u64, template: *const u8, owner: u64, proc: Proc, parameter: i64) -> i64;
    pub fn EndDialog(dialog: u64, result: i64) -> i32;
    pub fn MapDialogRect(dialog: u64, area: *mut Rect) -> i32;
    pub fn CreateCaret(window: u64, bitmap: u64, width: i32, height: i32) -> i32;
    pub fn SetCaretPos(x: i32, y: i32) -> i32;
    pub fn ShowCaret(window: u64) -> i32;
    pub fn DestroyCaret() -> i32;
    pub fn GetSysColor(index: i32) -> u32;
    pub fn ShowScrollBar(window: u64, bar: i32, show: i32) -> i32;
    pub fn GetDoubleClickTime() -> u32;
    pub fn OpenClipboard(window: u64) -> i32;
    pub fn CloseClipboard() -> i32;
    pub fn EmptyClipboard() -> i32;
    pub fn SetClipboardData(format: u32, block: u64) -> u64;
    pub fn GetClipboardData(format: u32) -> u64;
    pub fn IsClipboardFormatAvailable(format: u32) -> i32;
    pub fn RegisterClipboardFormatW(name: *const u16) -> u32;
    pub fn MessageBoxW(owner: u64, text: *const u16, title: *const u16, flags: u32) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    pub fn CreateCompatibleDC(dc: u64) -> u64;
    pub fn DeleteDC(dc: u64) -> i32;
    pub fn GetStockObject(index: i32) -> u64;
    pub fn SelectObject(dc: u64, object: u64) -> u64;
    pub fn DeleteObject(object: u64) -> i32;
    pub fn CreateSolidBrush(color: u32) -> u64;
    pub fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    pub fn CreateFontIndirectW(font: *const u8) -> u64;
    pub fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
    pub fn RoundRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32;
    pub fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Point) -> i32;
    pub fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    pub fn SetTextColor(dc: u64, color: u32) -> u32;
    pub fn SetBkMode(dc: u64, mode: i32) -> i32;
    pub fn SaveDC(dc: u64) -> i32;
    pub fn RestoreDC(dc: u64, level: i32) -> i32;
    pub fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    pub fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u8) -> u64;
    pub fn NyuPercent(dc: u64) -> i32;
    pub fn NyuDrawPixels(dc: u64, area: *const Rect, pixels: *const u32, width: i32, height: i32);
    fn NyuFillPill(dc: u64, area: *const Rect, color: u32);
    pub fn NyuCopyBitmap(bitmap: u64, pixels: *mut u32, width: i32, height: i32) -> i32;
    pub fn GetTextExtentExPointW(dc: u64, text: *const u16, count: i32, limit: i32, fits: *mut i32, sums: *mut i32,
        size: *mut [i32; 2]) -> i32;
    pub fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const Rect, text: *const u16, count: u32,
        steps: *const i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
}

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn NyuUseShade();
    fn NyuShade() -> u32;
}
/// Der Haken in einem Kästchen, `area` ist das ganze Kästchen
pub unsafe fn tick(dc: u64, area: &Rect, ink: u32) {
    NyuDrawPixels(dc, area, grafik::tick(grafik::motion::WHOLE, ink).as_ptr(), grafik::TICK, grafik::TICK);
}
/// Dieses Programm macht bei Gedämpft und Dunkel mit. `shade` steht im 27. Wort von `NtUserGetDesktopInfo`.
pub fn use_shade(shade: u32) {
    grafik::set_shade(shade);
    unsafe { NyuUseShade() };
}
/// Für Bibliotheken: Sie sehen aus wie das Programm, in dem sie gerade laufen.
pub fn follow_shade() {
    grafik::set_shade(unsafe { NyuShade() });
}
/// Eine Farbe des Designs, wie sie in diesem Programm gerade aussieht
pub fn own(rgb: u32) -> u32 {
    grafik::shade::shaded(rgb, unsafe { NyuShade() })
}
pub fn own_color(rgb: u32) -> u32 {
    color(own(rgb))
}

/// Farbe aus dem Design (0xRRGGBB) als COLORREF
pub const fn color(rgb: u32) -> u32 {
    rgb >> 16 & 0xff | rgb & 0xff00 | (rgb & 0xff) << 16
}
/// Text mit einer 0 am Ende
pub fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
pub fn low(value: i64) -> i32 {
    i32::from(value as i16)
}
pub fn high(value: i64) -> i32 {
    i32::from((value >> 16) as i16)
}
/// Fläche in einer Farbe, als COLORREF
pub unsafe fn fill(dc: u64, area: &Rect, color: u32) {
    let brush = CreateSolidBrush(color);
    FillRect(dc, area, brush);
    DeleteObject(brush);
}
/// Fläche mit runden Ecken
pub unsafe fn round(dc: u64, area: &Rect, radius: i32, back: u32, border: u32) {
    let (brush, pen) = (CreateSolidBrush(back), CreatePen(0, 1, border));
    let (old_brush, old_pen) = (SelectObject(dc, brush), SelectObject(dc, pen));
    RoundRect(dc, area.left, area.top, area.right, area.bottom, 2 * radius, 2 * radius);
    SelectObject(dc, old_brush);
    SelectObject(dc, old_pen);
    DeleteObject(brush);
    DeleteObject(pen);
}
/// Schalter: an ist er gefüllt und der Knopf rechts, aus nur ein Rahmen mit kleinem Knopf. So erkennt man es auch ohne Farbe.
/// `fill` füllt ihn, `edge` ist der Rahmen, `back` die Fläche dahinter, alles als COLORREF.
pub unsafe fn toggle(dc: u64, area: &Rect, on: bool, fill: u32, edge: u32, back: u32) {
    if on {
        pill(dc, area, fill);
        return pill(dc, &Rect::sized(area.right - area.height() + 3, area.top + 3, area.height() - 6, area.height() - 6), color(0xffffff));
    }
    pill(dc, area, edge);
    pill(dc, &area.grown(-2), back);
    pill(dc, &Rect::sized(area.left + 6, area.top + 6, area.height() - 12, area.height() - 12), edge);
}
/// Balken mit zwei runden Enden in einer Farbe, als COLORREF
pub unsafe fn pill(dc: u64, area: &Rect, color: u32) {
    if !area.is_empty() {
        NyuFillPill(dc, area, color);
    }
}
/// Waagerechter Balken aus Abschnitten mit ihrer Farbe. Ganz voll ist er bei `all`.
pub unsafe fn bar(dc: u64, area: &Rect, back: u32, parts: &[(u64, u32)], all: u64) {
    pill(dc, area, back);
    let sizes: Vec<u64> = parts.iter().map(|part| part.0).collect();
    for ((from, to), part) in grafik::spans(area.width(), area.height(), &sizes, all).into_iter().zip(parts) {
        pill(dc, &Rect { left: area.left + from, right: area.left + to, ..*area }, part.1);
    }
}
/// Größe eines Texts in einer Schrift
pub unsafe fn measure(font: u64, text: &[u16]) -> [i32; 2] {
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, font);
    let mut size = [0; 2];
    GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
    DeleteDC(dc);
    size
}
/// Inhalt eines Fensters
pub unsafe fn size(window: u64) -> Rect {
    let mut area = Rect::default();
    GetClientRect(window, &mut area);
    area
}
pub unsafe fn style(window: u64) -> u32 {
    GetWindowLongPtrW(window, -16) as u32
}
pub unsafe fn repaint(window: u64) {
    InvalidateRect(window, core::ptr::null(), 1);
}
/// Text eines Fensters
pub unsafe fn window_text(window: u64) -> Vec<u16> {
    let mut buffer = alloc::vec![0u16; GetWindowTextLengthW(window).max(0) as usize + 1];
    let length = GetWindowTextW(window, buffer.as_mut_ptr(), buffer.len() as i32);
    buffer.truncate(length.max(0) as usize);
    buffer
}
/// Text in einem Steuerelement
pub unsafe fn item_text(dialog: u64, number: i32) -> Vec<u16> {
    let mut buffer = alloc::vec![0u16; 1024];
    let length = GetDlgItemTextW(dialog, number, buffer.as_mut_ptr(), 1024);
    buffer.truncate(length as usize);
    buffer
}
/// Was in diesem Programm auf der Taste liegt, die gerade gedrückt wurde. `inside` ist das Bit des Programms, etwa `IN_FILES`.
pub fn pressed(inside: u8, code: u32) -> Option<Act> {
    let down = |key: i32| unsafe { GetKeyState(key) } < 0;
    let held = [(0x11, CONTROL), (0x12, ALT), (0x10, SHIFT)].into_iter().filter(|one| down(one.0)).fold(0, |all, one| all | one.1);
    let code = u8::try_from(code).ok()?;
    // Beim Tippen muss niemand nachsehen, und mit AltGr schreibt man.
    if held & (CONTROL | ALT) == CONTROL | ALT || held & !SHIFT == 0 && !matches!(code, 0x70..=0x7b) {
        return None;
    }
    let held = held | inside;
    match client::shortcuts::Shortcuts::read().on(Keys { held, code }) {
        What::Act(act) => Some(act),
        _ => None,
    }
}
