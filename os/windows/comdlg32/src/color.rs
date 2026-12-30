// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbe auswählen: aus einer Tafel oder mit drei Zahlen
use crate::*;
use gui::{template::*, *};
use grafik::{theme, Rect};

/// CHOOSECOLOR, für beide Zeichenarten gleich
#[repr(C)]
pub struct Request {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    result: u32,
    custom: *mut u32,
    flags: u32,
}
const COLUMNS: i32 = 8;
const ROWS: i32 = 6;
/// Feld für Rot, danach Grün und Blau
const PARTS: i32 = 20;

/// Oben Grautöne, darunter Reihen von dunkel nach hell
fn swatch(column: i32, row: i32) -> u32 {
    if row == 0 {
        return (column * 255 / (COLUMNS - 1)) as u32 * 0x1_0101;
    }
    // Rot, Orange, Gelb, Grün, Türkis, Blau, Violett, Rosa
    const HUES: [[i32; 3]; 8] = [[255, 0, 0], [255, 128, 0], [255, 255, 0], [0, 255, 0], [0, 255, 255], [0, 0, 255],
        [128, 0, 255], [255, 0, 255]];
    let part = |i: usize| {
        let full = HUES[column as usize][i];
        (if row <= 3 { full * (row + 1) / 4 } else { full + (255 - full) * (row - 3) / 3 }) as u32
    };
    part(0) | part(1) << 8 | part(2) << 16
}
unsafe fn place(dialog: u64, column: i32, row: i32) -> Rect {
    let mut area = Rect::new(8 + column * 19, 8 + row * 15, 8 + column * 19 + 17, 8 + row * 15 + 13);
    MapDialogRect(dialog, &mut area);
    area
}
/// Probe der gewählten Farbe
unsafe fn sample(dialog: u64) -> Rect {
    let mut area = Rect::new(172, 65, 246, 98);
    MapDialogRect(dialog, &mut area);
    area
}
#[bridge::callback]
unsafe extern "system" fn proc(dialog: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(chosen) = data::<u32>(dialog, message, second) else { return 0 };
    let show = |color: u32| (0..3).for_each(|i| {
        SetDlgItemInt(dialog, PARTS + i, color >> (8 * i) & 255, 0);
    });
    match (message, first as i32 & 0xffff, first >> 16) {
        (INIT, ..) => show(*chosen),
        (COMMAND, 1 | 2, _) => drop(EndDialog(dialog, i64::from(first as u16 == 1))),
        // EN_CHANGE
        (COMMAND, PARTS..23, 0x300) => {
            let part = |i| GetDlgItemInt(dialog, PARTS + i, core::ptr::null_mut(), 0).min(255) << (8 * i);
            *chosen = part(0) | part(1) | part(2);
            InvalidateRect(dialog, &sample(dialog), 1);
        }
        // WM_LBUTTONDOWN
        (0x201, ..) => {
            let all = (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |column| (column, row)));
            for (column, row) in all {
                if place(dialog, column, row).contains(low(second), high(second)) {
                    show(swatch(column, row));
                }
            }
        }
        // WM_PAINT
        (0xf, ..) => {
            let mut paint = Paint::default();
            let dc = BeginPaint(dialog, &mut paint);
            for (column, row) in (0..ROWS).flat_map(|row| (0..COLUMNS).map(move |column| (column, row))) {
                round(dc, &place(dialog, column, row), 4, swatch(column, row), own_color(theme::BORDER));
            }
            round(dc, &sample(dialog), 6, *chosen, own_color(theme::BORDER));
            EndPaint(dialog, &paint);
        }
        _ => return 0,
    }
    1
}
unsafe fn ask(request: *mut Request) -> i32 {
    const START: u32 = 1; // CC_RGBINIT
    if request.is_null() {
        return finish(2);
    }
    let mut chosen = if (*request).flags & START != 0 { (*request).result & 0xff_ffff } else { 0 };
    let number = TAB | 0x80_2080; // nur Ziffern
    let template = Template::new("Farbe", 254, 126)
        .add(STATIC, 0xffff, VISIBLE, [172, 11, 34, 10], "&Rot:").add(EDIT, 20, number, [208, 8, 38, 15], "")
        .add(STATIC, 0xffff, VISIBLE, [172, 30, 34, 10], "&Grün:").add(EDIT, 21, number, [208, 27, 38, 15], "")
        .add(STATIC, 0xffff, VISIBLE, [172, 49, 34, 10], "&Blau:").add(EDIT, 22, number, [208, 46, 38, 15], "")
        .add(BUTTON, 1, TAB | 1, [122, 106, 60, 15], "OK").add(BUTTON, 2, TAB, [186, 106, 60, 15], "Abbrechen");
    match template.show(client::sign((*request).owner), proc, &raw mut chosen as i64) {
        1 => {
            (*request).result = chosen;
            finish(0);
            1
        }
        answer => finish(if answer < 0 { 6 } else { 0 }),
    }
}
#[bridge::export]
pub unsafe extern "system" fn ChooseColorW(request: *mut Request) -> i32 {
    ask(request)
}
#[bridge::export]
pub unsafe extern "system" fn ChooseColorA(request: *mut Request) -> i32 {
    ask(request)
}
