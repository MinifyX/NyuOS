// SPDX-License-Identifier: GPL-2.0-or-later
//! Text in Rechtecken, Systemfarben und Rechnen mit Rechtecken
use crate::{gdi::*, message::*, *};
use grafik::theme;

/// Systemfarben (COLOR_…) im Design von NyuOS
fn system_color(index: i32) -> u32 {
    match index {
        1 => theme::DESKTOP_COLORS.0,
        2 | 4 | 5 | 23 | 24 | 30 => theme::SURFACE,
        6..=9 | 18 | 19 => theme::INK,
        10 | 11 => theme::BORDER,
        // Qt writes the menu bar of a window in this color while another window is in front, so it has to be readable.
        16 => theme::CONTROL,
        13 | 26 | 28 | 29 => system::accent(),
        14 => theme::ON_ACCENT,
        17 => theme::FAINT,
        20 | 22 => theme::SURFACE,
        21 => theme::MUTED,
        _ => theme::CANVAS,
    }
}
#[bridge::export]
pub extern "system" fn GetSysColor(index: i32) -> u32 {
    color(system_color(index))
}
static BRUSHES: Mutex<[u64; 32]> = Mutex::new([0; 32]);
#[bridge::export]
pub extern "system" fn GetSysColorBrush(index: i32) -> u64 {
    let mut brushes = BRUSHES.lock();
    let Some(brush) = brushes.get_mut(index as usize) else { return 0 };
    if *brush == 0 {
        *brush = unsafe { CreateSolidBrush(GetSysColor(index)) };
    }
    *brush
}
/// Die Pinsel mit der alten Farbe bleiben gültig, denn Programme behalten sie. Neu gefragt gibt es andere.
pub fn forget_brushes() {
    BRUSHES.lock().fill(0);
}
/// Statt eines Pinsels darf auch die Nummer einer Systemfarbe plus 1 stehen.
fn real_brush(brush: u64) -> u64 {
    if (1..=32).contains(&brush) { GetSysColorBrush(brush as i32 - 1) } else { brush }
}
#[bridge::export]
pub unsafe extern "system" fn FillRect(dc: u64, rect: *const Rect, brush: u64) -> i32 {
    NyuFillRect(dc, rect, real_brush(brush))
}
#[bridge::export]
pub unsafe extern "system" fn FrameRect(dc: u64, rect: *const Rect, brush: u64) -> i32 {
    let r = rect.read();
    for side in [Rect { bottom: r.top + 1, ..r }, Rect { top: r.bottom - 1, ..r }, Rect { right: r.left + 1, ..r },
        Rect { left: r.right - 1, ..r }] {
        FillRect(dc, &side, brush);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn InvertRect(dc: u64, rect: *const Rect) -> i32 {
    let r = rect.read();
    PatBlt(dc, r.left, r.top, r.width(), r.height(), 0x55_0009)
}
/// Gepunktete Linie, zweimal gezeichnet ist sie wieder weg.
#[bridge::export]
pub unsafe extern "system" fn DrawFocusRect(dc: u64, rect: *const Rect) -> i32 {
    let r = rect.read();
    for x in (r.left..r.right).step_by(2) {
        PatBlt(dc, x, r.top, 1, 1, 0x55_0009);
        PatBlt(dc, x, r.bottom - 1, 1, 1, 0x55_0009);
    }
    for y in (r.top + 2..r.bottom - 1).step_by(2) {
        PatBlt(dc, r.left, y, 1, 1, 0x55_0009);
        PatBlt(dc, r.right - 1, y, 1, 1, 0x55_0009);
    }
    1
}
/// Schlichte Linie statt der alten Kanten. `sides`: 1 links, 2 oben, 4 rechts, 8 unten,
/// 0x2000 = `rect` danach verkleinern
#[bridge::export]
pub unsafe extern "system" fn DrawEdge(dc: u64, rect: *mut Rect, _edge: u32, sides: u32) -> i32 {
    let r = rect.read();
    let on = |bit: u32| i32::from(sides & bit != 0);
    for (bit, side) in [(1, Rect { right: r.left + 1, ..r }), (2, Rect { bottom: r.top + 1, ..r }),
        (4, Rect { left: r.right - 1, ..r }), (8, Rect { top: r.bottom - 1, ..r })] {
        if on(bit) != 0 {
            fill(dc, &side, theme::BORDER);
        }
    }
    if sides & 0x2000 != 0 {
        rect.write(Rect::new(r.left + on(1), r.top + on(2), r.right - on(4), r.bottom - on(8)));
    }
    1
}

/// Farben für ein Steuerelement, wenn das Programm nichts anderes will
pub unsafe fn control_colors(parent: u64, message: u32, dc: u64, control: u64) -> u64 {
    SetTextColor(dc, color(theme::INK));
    // Ein Dialog hat immer die Farbe der Dialoge, egal was in seiner Klasse steht.
    let own = state().windows.get(&parent).map_or(0, |window| if window.dialog.is_some() { 16 } else { window.class.background });
    // Ein hohler Pinsel, wie ihn Windows Forms angibt, malt nichts. Neben runden Ecken bliebe dann Schwarz.
    let own = if own == GetStockObject(5) { 16 } else { own };
    // Unter einem Knopf, den das Programm selbst zeichnet, liegt immer die Farbe der Knöpfe, sonst wäre dort etwa Schwarz aus der Klasse.
    let own = if message == WM_CTLCOLORBTN && state().windows.get(&control).is_some_and(|control| control.style & 15 == 0xb) { 16 } else { own };
    // Ohne eigene Farbe liegen Beschriftungen auf Grau, auch wenn die Klasse Weiß angibt. So macht es Windows.
    let brush = if matches!(message, WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX) { 6 } else if matches!(own, 0 | 6) { 16 } else { own };
    let index = (1..=32).contains(&brush).then(|| brush as i32 - 1);
    SetBkColor(dc, GetSysColor(index.unwrap_or(5)));
    if index.is_none() {
        SetBkMode(dc, 1);
    }
    real_brush(brush)
}

const CENTER: u32 = 1;
const RIGHT: u32 = 2;
const VCENTER: u32 = 4;
const BOTTOM: u32 = 8;
const WORDBREAK: u32 = 0x10;
const SINGLELINE: u32 = 0x20;
const EXPANDTABS: u32 = 0x40;
const NOCLIP: u32 = 0x100;
const CALCRECT: u32 = 0x400;
const NOPREFIX: u32 = 0x800;
const ELLIPSIS: u32 = 0x8000 | 0x4000 | 0x4_0000;

/// Teilt Text in Zeilen. `limit` ist die Breite, ab der umbrochen wird.
pub unsafe fn lines(dc: u64, text: &[u16], limit: Option<i32>) -> Vec<core::ops::Range<usize>> {
    let (mut lines, mut start) = (Vec::new(), 0);
    loop {
        let end = text[start..].iter().position(|&c| c == 10).map_or(text.len(), |at| start + at);
        let last = end == text.len();
        let trimmed = if end > start && text[end - 1] == 13 { end - 1 } else { end };
        let mut from = start;
        while let Some(limit) = limit.filter(|&limit| width(dc, &text[from..trimmed]) > limit) {
            // So viele Zeichen passen in die Zeile, mindestens eines.
            let (mut fits, mut sum) = (from, 0);
            while fits < trimmed {
                let next = fits + if text[fits] & 0xfc00 == 0xd800 && fits + 1 < trimmed { 2 } else { 1 };
                sum += width(dc, &text[fits..next]);
                if sum > limit && fits > from {
                    break;
                }
                fits = next;
            }
            // Am letzten Leerzeichen trennen, sonst mitten im Wort. Es darf selbst überstehen.
            let space = text[from..trimmed.min(fits + 1)].iter().rposition(|&c| c == 32);
            let cut = space.map_or(fits, |at| from + at + 1);
            lines.push(from..cut);
            from = cut;
        }
        lines.push(from..trimmed);
        if last {
            return lines;
        }
        start = end + 1;
    }
}

pub unsafe fn draw_text(dc: u64, text: &[u16], rect: &mut Rect, flags: u32) -> i32 {
    let mut text: Vec<u16> = text.to_vec();
    if flags & NOPREFIX == 0 {
        // "&" kennzeichnet nur die Taste zum Auswählen, "&&" ist ein echtes.
        let mut before = false;
        text.retain(|&c| {
            before = c == 38 && !before;
            !before
        });
    }
    if flags & EXPANDTABS != 0 {
        text = text.iter().flat_map(|&c| if c == 9 { [32u16; 8].to_vec() } else { alloc::vec![c] }).collect();
    }
    let single = flags & SINGLELINE != 0;
    if single {
        text.retain(|&c| c != 10 && c != 13);
    }
    let mut lines = lines(dc, &text, (flags & WORDBREAK != 0 && !single).then(|| rect.width().max(1)));
    // Wo eine Zeile umbricht, zählen die Leerzeichen am Ende nicht mit. Der nächsten Zeile gehören sie auch nicht.
    for at in 1..lines.len() {
        if lines[at - 1].end == lines[at].start {
            let next = &mut lines[at];
            next.start += text[next.clone()].iter().take_while(|&&c| c == 32).count();
            let before = &mut lines[at - 1];
            before.end -= text[before.clone()].iter().rev().take_while(|&&c| c == 32).count();
        }
    }
    lines.dedup_by(|next, before| next.start == next.end && before.start < before.end && before.end < next.start && text[before.end..next.start].iter().all(|&c| c == 32));
    let line = line_height(dc);
    let height = line * lines.len() as i32;
    if !text.is_empty() {
        set_last_error(0); // wie bei `gdi32`
    }
    if flags & CALCRECT != 0 {
        let widest = lines.iter().map(|range| width(dc, &text[range.clone()])).max().unwrap_or(0);
        *rect = Rect::sized(rect.left, rect.top, widest, height);
        return height;
    }
    let mut y = match flags {
        _ if !single => rect.top,
        _ if flags & VCENTER != 0 => rect.top + (rect.height() - height) / 2,
        _ if flags & BOTTOM != 0 => rect.bottom - height,
        _ => rect.top,
    };
    SaveDC(dc);
    SetTextAlign(dc, 0);
    if flags & NOCLIP == 0 {
        IntersectClipRect(dc, rect.left, rect.top, rect.right, rect.bottom);
    }
    for range in lines {
        let mut part = text[range].to_vec();
        if flags & ELLIPSIS != 0 && width(dc, &part) > rect.width() {
            let room = rect.width() - width(dc, &[0x2026]);
            while !part.is_empty() && width(dc, &part) > room {
                part.pop();
            }
            part.push(0x2026);
        }
        let free = rect.width() - width(dc, &part);
        let x = rect.left + if flags & CENTER != 0 { free / 2 } else if flags & RIGHT != 0 { free } else { 0 };
        gdi::text(dc, x, y, &part);
        y += line;
    }
    RestoreDC(dc, -1);
    height
}
#[bridge::export]
pub unsafe extern "system" fn DrawTextW(dc: u64, text: *const u16, count: i32, rect: *mut Rect, flags: u32) -> i32 {
    let text = if count < 0 { slice(text) } else { core::slice::from_raw_parts(text, count as usize) };
    draw_text(dc, text, &mut *rect, flags)
}
#[bridge::export]
pub unsafe extern "system" fn DrawTextA(dc: u64, text: *const u8, count: i32, rect: *mut Rect, flags: u32) -> i32 {
    let text = if count < 0 { slice(text) } else { core::slice::from_raw_parts(text, count as usize) };
    draw_text(dc, &utf16(from_ansi(text)).collect::<Vec<_>>(), &mut *rect, flags)
}
pub unsafe fn draw(dc: u64, text: &[u16], mut rect: Rect, flags: u32) -> i32 {
    draw_text(dc, text, &mut rect, flags)
}

#[bridge::export]
pub unsafe extern "system" fn SetRect(rect: *mut Rect, left: i32, top: i32, right: i32, bottom: i32) -> i32 {
    rect.write(Rect::new(left, top, right, bottom));
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetRectEmpty(rect: *mut Rect) -> i32 {
    rect.write(Rect::default());
    1
}
#[bridge::export]
pub unsafe extern "system" fn CopyRect(to: *mut Rect, from: *const Rect) -> i32 {
    to.write(from.read());
    1
}
#[bridge::export]
pub unsafe extern "system" fn InflateRect(rect: *mut Rect, x: i32, y: i32) -> i32 {
    let r = rect.read();
    rect.write(Rect::new(r.left - x, r.top - y, r.right + x, r.bottom + y));
    1
}
#[bridge::export]
pub unsafe extern "system" fn OffsetRect(rect: *mut Rect, x: i32, y: i32) -> i32 {
    rect.write(rect.read().moved(x, y));
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsRectEmpty(rect: *const Rect) -> i32 {
    (*rect).is_empty().into()
}
#[bridge::export]
pub unsafe extern "system" fn EqualRect(a: *const Rect, b: *const Rect) -> i32 {
    (*a == *b).into()
}
#[bridge::export]
pub unsafe extern "system" fn PtInRect(rect: *const Rect, point: Point) -> i32 {
    (*rect).contains(point.x, point.y).into()
}
#[bridge::export]
pub unsafe extern "system" fn IntersectRect(to: *mut Rect, a: *const Rect, b: *const Rect) -> i32 {
    let both = (*a).meet(&*b);
    to.write(if both.is_empty() { Rect::default() } else { both });
    (!both.is_empty()).into()
}
#[bridge::export]
pub unsafe extern "system" fn UnionRect(to: *mut Rect, a: *const Rect, b: *const Rect) -> i32 {
    let all = (*a).join(&*b);
    to.write(all);
    (!all.is_empty()).into()
}
