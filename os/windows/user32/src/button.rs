// SPDX-License-Identifier: GPL-2.0-or-later
//! Knöpfe, Kästchen, Gruppen und feste Texte, im Design der UwUSuite
use crate::{draw::draw, gdi::*, message::*, window::*, *};
use grafik::{motion::WHOLE, theme::*};

const BM_GETCHECK: u32 = 0xf0;
const BM_SETCHECK: u32 = 0xf1;
const BM_GETSTATE: u32 = 0xf2;
const BM_SETSTATE: u32 = 0xf3;
const BM_CLICK: u32 = 0xf5;
const GROUP: u32 = 7;
const SPACE: u64 = 0x20;

fn kind(style: u32) -> u32 {
    style & 15
}
fn is_radio(kind: u32) -> bool {
    kind == 4 || kind == 9
}
/// Mausmeldungen gehen durch diese Elemente hindurch an das Fenster dahinter.
pub fn ignores_mouse(window: &Window) -> bool {
    match window.class.atom {
        0xc001 => kind(window.style) == GROUP,
        0xc002 => window.style & 0x100 == 0,
        _ => false,
    }
}

/// Ändert den Zustand und zeichnet neu, wenn sich etwas tut.
fn change<R>(handle: u64, work: impl FnOnce(&mut Data) -> R) -> Option<R> {
    let mut state = state();
    let window = state.windows.get_mut(&handle)?;
    let old = window.data.checked;
    let look = |data: &Data| (data.font, data.checked, data.pressed, data.hover, data.shield);
    let (before, size) = (look(&window.data), window.size());
    let result = work(&mut window.data);
    let (new, style) = (window.data.checked, window.style);
    if new != old {
        // Nur was der Benutzer gerade selbst ankreuzt, schreibt sich. Was ein Fenster beim Öffnen setzt, steht gleich da.
        let writes = new == 1 && matches!(kind(style), 2 | 3 | 5 | 6) && window.data.writes;
        window.data.since = if writes { now().max(1) } else { 0 };
    }
    if look(&window.data) != before {
        state.invalidate(handle, &size, true);
    }
    Some(result)
}
fn snapshot(handle: u64) -> Option<(Data, u32, Vec<u16>, Rect, u64)> {
    let state = state();
    let window = state.windows.get(&handle)?;
    Some((window.data, window.style, window.text.clone(), window.size(), window.parent))
}
pub unsafe fn notify(handle: u64, code: u32) {
    let (parent, number) = match state().windows.get(&handle) {
        Some(window) => (window.parent, window.number),
        None => return,
    };
    send(parent, WM_COMMAND, number & 0xffff | u64::from(code) << 16, handle as i64);
}
/// Was alle Steuerelemente gleich behandeln. `None` = nicht dabei
pub unsafe fn common(handle: u64, message: u32, first: u64, second: i64) -> Option<i64> {
    match message {
        WM_SETFONT => change(handle, |data| data.font = first).map(|_| 0),
        WM_GETFONT => change(handle, |data| data.font as i64),
        WM_ERASEBKGND => Some(1),
        WM_SETTEXT => {
            DefWindowProcW(handle, message, first, second);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            Some(1)
        }
        WM_ENABLE => {
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            Some(0)
        }
        _ => None,
    }
}
/// Beginnt zu zeichnen: DC mit Schrift und Farben, wie sie das Elternfenster will
pub unsafe fn begin(handle: u64, paint: &mut paint::Paint, message: u32) -> Option<(u64, u64)> {
    let (data, style, _, size, parent) = snapshot(handle)?;
    let class = state().windows.get(&handle)?.class.atom;
    let dc = paint::BeginPaint(handle, paint);
    SelectObject(dc, if data.font != 0 { data.font } else { GetStockObject(17) });
    SetBkMode(dc, 1);
    let brush = send(parent, message, dc, handle as i64) as u64;
    // Eine Gruppe liegt oft vor ihrem Inhalt und darf ihn nicht verdecken.
    // Dasselbe gilt für selbst gezeichnete Bilder, außer das Elternfenster spart ihren Platz aus.
    let own = style & 0x1f == 0xd && class == class::STATIC
        && state().windows.get(&parent).is_some_and(|parent| !parent.has(0x0200_0000));
    if message != WM_CTLCOLOREDIT && !(style & 15 == GROUP && class == class::BUTTON) && !own {
        NyuFillRect(dc, &size, brush);
    }
    Some((dc, brush))
}

/// Zeitgeber, solange sich ein Haken schreibt
const WRITES: u64 = 0x4e79_7531;

unsafe fn click(handle: u64) {
    let moves = system::desktop()[23] & nt::option::BAR_CALM == 0;
    change(handle, |data| data.writes = moves);
    choose(handle);
    if change(handle, |data| core::mem::take(&mut data.writes) && data.since != 0) == Some(true) {
        input::SetTimer(handle, WRITES, 16, 0);
    }
}
unsafe fn choose(handle: u64) {
    let Some((data, style, _, _, parent)) = snapshot(handle) else { return };
    match kind(style) {
        3 => {
            change(handle, |data| data.checked ^= 1);
        }
        6 => {
            change(handle, |data| data.checked = (data.checked + 1) % 3);
        }
        9 if data.checked == 0 => {
            // Von einer Gruppe ist immer nur einer an. Sie beginnt bei WS_GROUP.
            let siblings: Vec<(u64, u32, bool)> = {
                let state = state();
                let Some(parent) = state.windows.get(&parent) else { return };
                parent.children.iter().filter_map(|child| state.windows.get(child).map(|window|
                    (*child, window.style, window.class.atom == 0xc001))).collect()
            };
            let at = siblings.iter().position(|sibling| sibling.0 == handle).unwrap_or(0);
            let starts = |i: &usize| siblings[*i].1 & 0x2_0000 != 0;
            let first = (0..=at).rev().find(starts).unwrap_or(0);
            let end = (at + 1..siblings.len()).find(starts).unwrap_or(siblings.len());
            for &(sibling, style, button) in &siblings[first..end] {
                if button && kind(style) == 9 {
                    change(sibling, |data| data.checked = (sibling == handle).into());
                }
            }
        }
        _ => {}
    }
    notify(handle, 0);
}

/// Kästchen oder Kreis. `checked`: 0 leer, 1 mit Haken, 2 unbestimmt. `edge`: Rand und Fläche, wenn es leer ist
pub unsafe fn mark(dc: u64, area: &Rect, radio: bool, checked: u64, enabled: bool, edge: Option<(u32, u32)>, done: i32) {
    let (side, on) = (area.width(), checked != 0);
    let at = |part: i32| part * side / 18;
    let (border, inside) = match (enabled, on) {
        (false, _) => (BORDER, if on { BORDER } else { CANVAS }),
        (_, true) => (system::accent(), system::accent()),
        _ => edge.unwrap_or((CONTROL, SURFACE)),
    };
    field(dc, area, if radio { side / 2 } else { at(5) }, border, inside);
    if on && radio {
        field(dc, &Rect::sized(area.left + at(6), area.top + at(6), side - 2 * at(6), side - 2 * at(6)), at(3), ON_ACCENT, ON_ACCENT);
    } else if checked == 2 {
        fill(dc, &Rect::sized(area.left + at(5), area.top + at(8), side - 2 * at(5), 2), ON_ACCENT);
    } else if on {
        tick(dc, area, done);
    }
}
/// Haken in einem Kästchen, soweit er geschrieben ist, siehe `grafik::tick`
unsafe fn tick(dc: u64, area: &Rect, done: i32) {
    NyuDrawPixels(dc, area, grafik::tick(done, grafik::tone(ON_ACCENT)).as_ptr(), grafik::TICK, grafik::TICK);
}
/// Verbundene Linien auf einem Feld mit 18 mal 18 Punkten, auf `area` umgerechnet
pub unsafe fn strokes(dc: u64, area: &Rect, points: &[(i32, i32)], rgb: u32) {
    let at = |(x, y): (i32, i32)| (area.left + x * area.width() / 18, area.top + y * area.height() / 18);
    SaveDC(dc);
    let pen = CreatePen(0, 2, color(rgb));
    SelectObject(dc, pen);
    for (i, &point) in points.iter().enumerate() {
        let (x, y) = at(point);
        if i == 0 {
            MoveToEx(dc, x, y, core::ptr::null_mut());
        } else {
            LineTo(dc, x, y);
        }
    }
    RestoreDC(dc, -1);
    DeleteObject(pen);
}
unsafe fn paint_button(handle: u64) {
    let Some((data, style, text, size, _)) = snapshot(handle) else { return };
    let mut paint = paint::Paint::default();
    let kind = kind(style);
    if kind == 0xb {
        return paint_owned(handle, &data, style, size);
    }
    let boxed = matches!(kind, 2..=6 | 9);
    let Some((dc, brush)) = begin(handle, &mut paint, if boxed || kind == GROUP { WM_CTLCOLORSTATIC } else {
        WM_CTLCOLORBTN }) else { return };
    let enabled = style & WS_DISABLED == 0;
    let focus = input::GetFocus() == handle;
    let main = kind == 1;
    if !enabled {
        SetTextColor(dc, color(FAINT));
    }
    if kind == GROUP {
        let line = line_height(dc);
        field_outline(dc, &Rect { top: line / 2, ..size });
        if !text.is_empty() {
            // Ohne das & vor dem Buchstaben, sonst wird die Lücke zu breit.
            let mut place = Rect::default();
            draw::draw_text(dc, &text, &mut place, 0x420);
            let left = match style >> 8 & 3 {
                2 => size.right - 13 - place.width(),
                3 => (size.right - place.width()) / 2,
                _ => 13,
            }.max(13);
            NyuFillRect(dc, &Rect::sized(left - 4, 0, place.width() + 8, line), brush);
            draw(dc, &text, Rect { left, bottom: line, ..size }, 0x20);
        }
    } else if boxed {
        // Dialoge mit kleiner Schrift haben niedrigere Zeilen.
        let side = size.height().min(18);
        let top = (size.height() - side) / 2;
        let area = Rect::sized(1, top, side, side);
        let on = data.checked != 0;
        let edge = if on || !enabled { None } else { Some((if focus { INK } else { CONTROL }, if data.hover { ELEVATED } else { SURFACE })) };
        let done = if data.since == 0 { WHOLE } else { grafik::written(now().saturating_sub(data.since)) };
        mark(dc, &area, is_radio(kind), data.checked, enabled, edge, done);
        let flags = if style & 0x2000 != 0 { 0x10 } else { 0x24 };
        let mut place = Rect { left: 27, ..size };
        draw(dc, &text, place, flags);
        if focus {
            // Nur um den Text
            let (wide, high) = (width(dc, &text), line_height(dc));
            place = Rect::sized(place.left - 3, (size.height() - high) / 2 - 1, wide + 6, high + 2);
            draw::DrawFocusRect(dc, &place);
        }
    } else {
        let (border, inside, ink) = match (enabled, main) {
            (false, _) => (HAIRLINE, CANVAS, FAINT),
            (_, true) if data.pressed => (INK, INK, ON_ACCENT),
            (_, true) => (if focus { INK } else { system::accent() }, if data.hover { grafik::mix(system::accent(), INK, 58) } else { system::accent() }, ON_ACCENT),
            _ if data.pressed => (CONTROL, HAIRLINE, INK),
            _ => (if focus { CONTROL } else { BORDER }, if data.hover { ELEVATED } else { SURFACE }, INK),
        };
        field(dc, &size, CONTROL_RADIUS, border, inside);
        SetTextColor(dc, color(ink));
        // Mehrzeilige Knöpfe stehen in der Mitte.
        let picture = if style & 0x40 != 0 { image::icon_size(data.image) } else { image::bitmap_size(data.image) };
        if let Some((width, height)) = picture.filter(|_| style & 0xc0 != 0) {
            let place = Rect::sized((size.right - width) / 2, (size.bottom - height) / 2, width, height);
            if style & 0x40 != 0 {
                image::DrawIconEx(dc, place.left, place.top, data.image, width, height, 0, 0, 3);
            } else {
                NyuDrawBitmap(dc, &place, data.image);
            }
        } else if style & 0x2000 != 0 {
            let inner = Rect::new(6, 0, size.right - 6, size.bottom);
            let height = lines_height(dc, &text, inner.width());
            draw(dc, &text, Rect { top: (size.bottom - height) / 2, ..inner }, 0x11);
        } else {
            let left = style & 0x300 == 0x100;
            // Passt der Text sonst nicht, rückt er näher an den Rand, statt vorn und hinten zu fehlen.
            let edge = ((size.right - width(dc, &text)) / 2).clamp(3, 8);
            let mut place = Rect::new(edge, 0, size.right - edge, size.bottom);
            if data.shield {
                let start = if left { place.left } else { place.left + ((place.width() - width(dc, &text) - 20) / 2).max(0) };
                image::DrawIconEx(dc, start, (size.bottom - 16) / 2, image::shield(), 16, 16, 0, 0, 3);
                place.left = start + 20;
            }
            draw(dc, &text, place, if left || data.shield { 0x24 } else { 0x25 });
        }
        if focus {
            field_ring(dc, &size.grown(-3), if main { ON_ACCENT } else { CONTROL });
        }
    }
    paint::EndPaint(handle, &paint);
}
unsafe fn paint_owned(handle: u64, data: &Data, style: u32, size: Rect) {
    let mut paint = paint::Paint::default();
    let Some((dc, _)) = begin(handle, &mut paint, WM_CTLCOLORBTN) else { return };
    let (parent, number) = state().windows.get(&handle).map_or((0, 0), |window| (window.parent, window.number));
    let focus = input::GetFocus() == handle;
    let flags = u32::from(data.pressed) | u32::from(style & WS_DISABLED != 0) << 2 | u32::from(focus) << 4;
    let item = menu::DrawItem { kind: 4, control: number as u32, item: 0, action: 1, state: flags, window: handle as nt::Word, dc: dc as nt::Word,
        area: size, data: 0 };
    send(parent, 0x2b, number, &raw const item as i64);
    paint::EndPaint(handle, &paint);
}
unsafe fn lines_height(dc: u64, text: &[u16], wide: i32) -> i32 {
    let mut area = Rect::new(0, 0, wide, 0);
    draw::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0x410)
}
unsafe fn field_outline(dc: u64, area: &Rect) {
    SaveDC(dc);
    SelectObject(dc, GetStockObject(5));
    SelectObject(dc, GetStockObject(19));
    SetDCPenColor(dc, color(BORDER));
    RoundRect(dc, area.left, area.top, area.right, area.bottom, 2 * CONTROL_RADIUS, 2 * CONTROL_RADIUS);
    RestoreDC(dc, -1);
}
/// Ring innen im Knopf, der den Fokus hat
unsafe fn field_ring(dc: u64, area: &Rect, border: u32) {
    SaveDC(dc);
    SelectObject(dc, GetStockObject(5));
    SelectObject(dc, GetStockObject(19));
    SetDCPenColor(dc, color(border));
    RoundRect(dc, area.left, area.top, area.right, area.bottom, 10, 10);
    RestoreDC(dc, -1);
}

#[bridge::callback]
pub unsafe extern "system" fn button_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let inside = || {
        let (x, y) = unpack(second);
        snapshot(handle).is_some_and(|(_, _, _, size, _)| size.contains(x, y))
    };
    match message {
        WM_PAINT => paint_button(handle),
        WM_GETDLGCODE => {
            return snapshot(handle).map_or(0, |(_, style, ..)| match kind(style) {
                0 => 0x2020,
                1 => 0x2010,
                4 | 9 => 0x2040,
                GROUP => 0x100,
                _ => 0x2000,
            });
        }
        WM_MOUSEMOVE => {
            let inside = inside();
            let held = first & 1 != 0 && input::GetCapture() == handle;
            change(handle, |data| {
                data.hover = inside;
                data.pressed = held && inside;
            });
            if let Some(window) = state().windows.get_mut(&handle) {
                window.track = true;
            }
        }
        WM_MOUSELEAVE => {
            change(handle, |data| data.hover = false);
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            input::SetCapture(handle);
            input::SetFocus(handle);
            change(handle, |data| data.pressed = true);
        }
        WM_LBUTTONUP => {
            let held = input::GetCapture() == handle;
            if held {
                input::ReleaseCapture();
            }
            change(handle, |data| data.pressed = false);
            if held && inside() {
                click(handle);
            }
        }
        // Verliert der Knopf die Maus, zählt der Klick nicht.
        0x215 => {
            change(handle, |data| data.pressed = false);
        }
        WM_KEYDOWN if first == SPACE => {
            change(handle, |data| data.pressed = true);
        }
        WM_KEYUP if first == SPACE => {
            if change(handle, |data| core::mem::take(&mut data.pressed)) == Some(true) {
                click(handle);
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            change(handle, |data| data.pressed = false);
            paint::InvalidateRect(handle, core::ptr::null(), 1);
        }
        WM_TIMER if first == WRITES => {
            let over = change(handle, |data| {
                let over = data.since == 0 || now().saturating_sub(data.since) >= grafik::TICK_LONG;
                if over {
                    data.since = 0;
                }
                over
            });
            if over != Some(false) {
                input::KillTimer(handle, WRITES);
            }
            paint::InvalidateRect(handle, core::ptr::null(), 1);
        }
        BM_CLICK => click(handle),
        BM_GETCHECK => return snapshot(handle).map_or(0, |(data, ..)| data.checked as i64),
        BM_SETCHECK => {
            change(handle, |data| data.checked = first.min(2));
        }
        BM_GETSTATE => {
            return snapshot(handle).map_or(0, |(data, ..)| {
                data.checked as i64 | i64::from(data.pressed) << 2 | i64::from(input::GetFocus() == handle) << 3
            });
        }
        BM_SETSTATE => {
            change(handle, |data| data.pressed = first != 0);
        }
        // BM_SETIMAGE, BM_GETIMAGE
        0xf7 => return change(handle, |data| core::mem::replace(&mut data.image, second as u64)).map_or(0, |old| {
            paint::InvalidateRect(handle, core::ptr::null(), 1);
            old as i64
        }),
        0xf6 => return snapshot(handle).map_or(0, |(data, ..)| data.image as i64),
        // BCM_SETSHIELD
        0x160c => return change(handle, |data| data.shield = second != 0).map_or(0, |()| 1),
        // Neue Art des Knopfs
        0xf4 => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.style = window.style & !0xffff | first as u32 & 0xffff;
            }
            paint::InvalidateRect(handle, core::ptr::null(), 1);
        }
        _ => return common(handle, message, first, second)
            .unwrap_or_else(|| DefWindowProcW(handle, message, first, second)),
    }
    0
}

/// Neues Bild, das Fenster wird so groß wie das Bild.
unsafe fn set_image(handle: u64, image: u64) -> i64 {
    let old = change(handle, |data| core::mem::replace(&mut data.image, image)).unwrap_or(0);
    let style = state().windows.get(&handle).map_or(0, |window| window.style);
    let size = match style & 0x1f {
        3 => image::icon_size(image),
        0xe => image::bitmap_size(image),
        _ => None,
    };
    if let Some((width, height)) = size.filter(|_| style & 0x240 == 0) {
        SetWindowPos(handle, 0, 0, 0, width, height, 0x16);
    }
    paint::InvalidateRect(handle, core::ptr::null(), 1);
    old as i64
}
#[bridge::callback]
pub unsafe extern "system" fn static_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_PAINT => {
            let Some((_, style, text, size, _)) = snapshot(handle) else { return 0 };
            let mut paint = paint::Paint::default();
            let Some((dc, _)) = begin(handle, &mut paint, WM_CTLCOLORSTATIC) else { return 0 };
            if style & WS_DISABLED != 0 {
                SetTextColor(dc, color(FAINT));
            }
            let mut flags = if style & 0x80 != 0 { 0x800 } else { 0 };
            flags |= if style & 0x200 != 0 { 0x24 } else { 0 };
            match style & 0x1f {
                // Waagerechte und senkrechte Linie, Rahmen
                0x10 | 0x11 => fill(dc, &Rect::new(0, 0, if style & 1 != 0 { 1 } else { size.right },
                    if style & 1 != 0 { size.bottom } else { 1 }), BORDER),
                0x12 | 7..=9 => {
                    draw::FrameRect(dc, &size, 17);
                }
                3 | 0xe => {
                    let image = snapshot(handle).map_or(0, |(data, ..)| data.image);
                    let found = if style & 0x1f == 3 { image::icon_size(image) } else { image::bitmap_size(image) };
                    if let Some((width, height)) = found {
                        let (x, y) = if style & 0x200 != 0 { ((size.right - width) / 2, (size.bottom - height) / 2) } else { (0, 0) };
                        if style & 0x1f == 3 {
                            image::DrawIconEx(dc, x, y, image, width, height, 0, 0, 3);
                        } else {
                            NyuDrawBitmap(dc, &Rect::sized(x, y, width, height), image);
                        }
                    }
                }
                0xd => {
                    let (parent, number) = match state().windows.get(&handle) {
                        Some(window) => (window.parent, window.number),
                        None => return 0,
                    };
                    let item = menu::DrawItem { kind: 5, control: number as u32, item: 0, action: 1, state: 0, window: handle as nt::Word,
                        dc: dc as nt::Word, area: size, data: 0 };
                    send(parent, 0x2b, number, &raw const item as i64);
                }
                0xb | 0xc => {
                    // Beim zweiten bricht der Text nur um, wo er es selbst sagt.
                    draw(dc, &text, size, flags | if style & 0x1f == 0xb { 0x20 } else { 0 });
                }
                align @ 0..=2 => {
                    draw(dc, &text, size, flags | align | 0x50);
                }
                _ => {}
            }
            paint::EndPaint(handle, &paint);
        }
        WM_LBUTTONUP => notify(handle, 0),
        // Bei Bildern ist der Text ihr Name in den Ressourcen.
        WM_CREATE => {
            let Some((_, style, text, ..)) = snapshot(handle).filter(|look| !look.2.is_empty()) else { return 0 };
            let module = state().windows.get(&handle).map_or(0, |window| window.instance);
            let name = zero(text);
            let image = match style & 0x1f {
                3 => image::LoadIconW(module, name.as_ptr()),
                0xe => image::LoadBitmapW(module, name.as_ptr()),
                _ => return 0,
            };
            set_image(handle, image);
        }
        // STM_SETICON, STM_GETICON, STM_SETIMAGE, STM_GETIMAGE
        0x170 => return set_image(handle, first),
        0x172 => return set_image(handle, second as u64),
        0x171 | 0x173 => return snapshot(handle).map_or(0, |(data, ..)| data.image as i64),
        WM_GETDLGCODE => return 0x100,
        _ => return common(handle, message, first, second)
            .unwrap_or_else(|| DefWindowProcW(handle, message, first, second)),
    }
    0
}
