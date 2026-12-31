// SPDX-License-Identifier: GPL-2.0-or-later
//! Druckt einfachen Text, oben der Name, unten die Seite.
use alloc::{format, string::String, vec::Vec};
use core::ptr::null;
use gui::{wide, DeleteDC, DeleteObject, SelectObject};
use nt::Word;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
    fn StartDocW(dc: u64, order: *const Order) -> i32;
    fn EndDoc(dc: u64) -> i32;
    fn AbortDoc(dc: u64) -> i32;
    fn StartPage(dc: u64) -> i32;
    fn EndPage(dc: u64) -> i32;
    fn TextOutW(dc: u64, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32;
    #[allow(clippy::too_many_arguments)]
    fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32, underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn PrintDlgW(request: *mut Print) -> i32;
    fn CommDlgExtendedError() -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalFree(memory: u64) -> u64;
    fn GetLastError() -> u32;
}
/// DOCINFOW
#[repr(C)]
struct Order {
    size: i32,
    name: *const u16,
    output: *const u16,
    data: *const u16,
    kind: u32,
}
/// PRINTDLGW
#[repr(C)]
struct Print {
    size: u32,
    owner: Word,
    blocks: [Word; 2],
    dc: Word,
    flags: u32,
    /// Von, bis, erste und letzte mögliche Seite, wie oft
    pages: [u16; 5],
    instance: Word,
    rest: [Word; 7],
}
const _: () = assert!(size_of::<Print>() == 120);

/// Zeilen, die in `columns` Zeichen passen. Umgebrochen wird vor einem Wort.
fn lines(text: &str, columns: usize) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let mut now: Vec<char> = Vec::new();
        for c in line.chars() {
            match c {
                '\t' => (0..4 - now.len() % 4).for_each(|_| now.push(' ')),
                c if c.is_control() => {}
                c => now.push(c),
            }
            if now.len() > columns {
                let cut = now.iter().rposition(|c| *c == ' ').map_or(columns, |at| at + 1).min(columns);
                let rest = now.split_off(if cut == 0 { columns } else { cut });
                out.push(now.into_iter().collect());
                now = rest;
            }
        }
        out.push(now.into_iter().collect());
    }
    out
}
/// Fragt nach Drucker und Seiten. `Ok(false)`, wenn doch nicht gedruckt werden soll, sonst kommt die Nummer des Fehlers.
pub unsafe fn print(window: u64, name: &str, text: &str) -> Result<bool, u32> {
    // PD_NOSELECTION, PD_RETURNDC, PD_USEDEVMODECOPIESANDCOLLATE
    let mut request = Print { size: size_of::<Print>() as u32, owner: window as Word, blocks: [0; 2], dc: 0, flags: 0x4_0104, pages: [1, 1, 1, 9999, 1], instance: 0, rest: [0; 7] };
    let chosen = PrintDlgW(&mut request) != 0;
    for block in request.blocks.into_iter().filter(|block| *block != 0) {
        GlobalFree(block as u64);
    }
    if !chosen {
        return match CommDlgExtendedError() {
            0 => Ok(false),
            code => Err(code),
        };
    }
    let dc = request.dc as u64;
    let done = pages(dc, name, text, if request.flags & 2 != 0 { (request.pages[0].into(), request.pages[1].into()) } else { (1, usize::MAX) });
    DeleteDC(dc);
    done.map(|_| true)
}
unsafe fn pages(dc: u64, name: &str, text: &str, (first, last): (usize, usize)) -> Result<(), u32> {
    // HORZRES, VERTRES, LOGPIXELSX, LOGPIXELSY
    let [width, height, across, down] = [8, 10, 88, 90].map(|index| GetDeviceCaps(dc, index));
    let mm = |value: i32, dots: i32| value * dots * 10 / 254;
    let face = wide("Consolas");
    let font = CreateFontW(-(down * 10 / 72), 0, 0, 0, 400, 0, 0, 0, 1, 0, 0, 0, 0x31, face.as_ptr());
    let old = SelectObject(dc, font);
    let write = |x: i32, y: i32, text: &str| {
        let text: Vec<u16> = text.encode_utf16().collect();
        TextOutW(dc, x, y, text.as_ptr(), text.len() as i32);
    };
    let mut cell = [0; 2];
    GetTextExtentPoint32W(dc, wide("x").as_ptr(), 1, &mut cell);
    let (cell, line) = (cell[0].max(1), (cell[1] * 5 / 4).max(1));
    let (left, top) = (mm(20, across), mm(15, down));
    let columns = ((width - left - mm(15, across)) / cell).max(8) as usize;
    let rows = ((height - 2 * top) / line - 4).max(1) as usize;
    let all = lines(text, columns);
    let title = wide(name);
    let order = Order { size: size_of::<Order>() as i32, name: title.as_ptr(), output: null(), data: null(), kind: 0 };
    let mut good = StartDocW(dc, &order) > 0;
    if good {
        let count = all.len().div_ceil(rows).max(1);
        for number in first.max(1)..=last.min(count) {
            good = good && StartPage(dc) > 0;
            if !good {
                break;
            }
            // Eine neue Seite kann die Schrift vergessen haben.
            SelectObject(dc, font);
            write(left, top, name);
            for (at, text) in all.iter().skip((number - 1) * rows).take(rows).enumerate() {
                write(left, top + (at as i32 + 2) * line, text);
            }
            let foot = format!("{number} / {count}");
            write((width - foot.len() as i32 * cell) / 2, height - top - line, &foot);
            good = EndPage(dc) > 0;
        }
        good = if good { EndDoc(dc) > 0 } else { AbortDoc(dc); false };
    }
    let code = GetLastError();
    SelectObject(dc, old);
    DeleteObject(font);
    // ERROR_CANCELLED: Beim PDF fragt der Drucker nach einem Namen, und dort wurde abgebrochen.
    if good || code == 1223 { Ok(()) } else { Err(code) }
}
