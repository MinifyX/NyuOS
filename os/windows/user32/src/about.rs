// SPDX-License-Identifier: GPL-2.0-or-later
//! Seltener gebrauchte Auskünfte über Fenster und Zeichnungen einzelner Bedienelemente
use crate::{button, draw::DrawTextW, gdi::*, *};
use grafik::theme::*;

/// DRAWTEXTPARAMS: Größe, Breite eines Tabulators, linker und rechter Rand, gezeichnete Zeichen
#[bridge::export]
pub unsafe extern "system" fn DrawTextExW(dc: u64, text: *mut u16, count: i32, rect: *mut Rect, flags: u32,
    more: *mut [u32; 5]) -> i32 {
    if more.is_null() {
        return DrawTextW(dc, text, count, rect, flags);
    }
    let [_, _, left, right, drawn] = &mut *more;
    let (left, right) = (*left as i32, *right as i32);
    let mut inner = Rect { left: (*rect).left.saturating_add(left), right: (*rect).right.saturating_sub(right), ..*rect };
    *drawn = if count < 0 { slice(text).len() as u32 } else { count as u32 };
    let height = DrawTextW(dc, text, count, &mut inner, flags);
    rect.write(Rect { left: inner.left.saturating_sub(left), right: inner.right.saturating_add(right), ..inner });
    height
}

/// Zeichnet ein Bedienelement in unserem Design, ohne dass es ein Fenster dafür gibt.
#[bridge::export]
pub unsafe extern "system" fn DrawFrameControl(dc: u64, rect: *mut Rect, kind: u32, state: u32) -> i32 {
    const CAPTION: u32 = 1;
    const MENU: u32 = 2;
    const SCROLL: u32 = 3;
    const BUTTON: u32 = 4;
    const PUSH: u32 = 0x10;
    let area = rect.read();
    if area.is_empty() {
        return 1;
    }
    let side = area.width().min(area.height());
    let square = Rect::sized(area.left + (area.width() - side) / 2, area.top + (area.height() - side) / 2, side, side);
    let (enabled, pressed, checked) = (state & 0x100 == 0, state & 0x200 != 0, state & 0x400 != 0);
    let ink = if enabled { INK } else { FAINT };
    let back = |inside: u32| field(dc, &area, CONTROL_RADIUS.min(side / 4), BORDER, inside);
    let up: &[(i32, i32)] = &[(5, 11), (9, 7), (13, 11)];
    let down: &[(i32, i32)] = &[(5, 7), (9, 11), (13, 7)];
    let left: &[(i32, i32)] = &[(11, 5), (7, 9), (11, 13)];
    let right: &[(i32, i32)] = &[(7, 5), (11, 9), (7, 13)];
    let lines: &[&[(i32, i32)]] = match (kind, state & 0x1f) {
        (BUTTON, PUSH) => {
            back(if pressed || checked { ELEVATED } else { SURFACE });
            &[]
        }
        (BUTTON, form) => {
            // 8 = drei Zustände, angekreuzt heißt dort unbestimmt
            let checked = if checked { if form == 8 { 2 } else { 1 } } else { 0 };
            button::mark(dc, &square, matches!(form, 1 | 2 | 4), checked, enabled, None, grafik::motion::WHOLE);
            &[]
        }
        (MENU, 1) => &[&[(4, 9), (8, 13), (14, 5)]],
        (MENU, 2) => {
            field(dc, &Rect::sized(square.left + side / 3, square.top + side / 3, side / 3, side / 3), side / 6, ink, ink);
            &[]
        }
        (MENU, 4) => &[left],
        (MENU, _) => &[right],
        (CAPTION | SCROLL, form) => {
            back(if pressed { ELEVATED } else { SURFACE });
            match (kind, form) {
                (CAPTION, 0) => &[&[(5, 5), (13, 13)], &[(13, 5), (5, 13)]],
                (CAPTION, 1) => &[&[(5, 12), (13, 12)]],
                (CAPTION, 2) => &[&[(5, 5), (13, 5), (13, 13), (5, 13), (5, 5)]],
                (CAPTION, 3) => &[&[(5, 7), (11, 7), (11, 13), (5, 13), (5, 7)], &[(7, 5), (13, 5), (13, 11)]],
                (CAPTION, _) => &[&[(6, 7), (9, 5), (12, 7), (9, 10), (9, 11)], &[(9, 13), (9, 14)]],
                (_, 0) => &[up],
                (_, 2) => &[left],
                (_, 3) => &[right],
                _ => &[down],
            }
        }
        _ => return 0,
    };
    for line in lines {
        button::strokes(dc, &square, line, ink);
    }
    1
}

/// Äußere Fenster dieses Threads. Andere Programme sieht man bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn EnumThreadWindows(thread: u32, work: unsafe extern "system" fn(nt::Word, nt::SignedWord) -> i32, parameter: i64) -> i32 {
    let all: Vec<u64> = state().windows.iter().filter(|(_, window)| !window.is_child() && window.home == 0 && window.thread == thread)
        .map(|(&handle, _)| handle).collect();
    for window in all {
        if work(window as nt::Word, parameter as nt::SignedWord) == 0 {
            return 0;
        }
    }
    1
}
/// Zuletzt aktives Fenster, das diesem gehört, sonst es selbst
#[bridge::export]
pub extern "system" fn GetLastActivePopup(handle: u64) -> u64 {
    let active = window::GetActiveWindow();
    let owned = state().windows.get(&active).is_some_and(|window| !window.is_child() && window.parent == handle);
    if owned { active } else { handle }
}

const MENU_BAR: i32 = -3;
/// MENUBARINFO: Größe, Fläche, Menü, Fenster des Untermenüs, ausgewählt
#[repr(C)]
pub struct BarInfo {
    size: u32,
    area: Rect,
    menu: nt::Word,
    window: nt::Word,
    flags: u32,
}
/// `item` 0 meint die ganze Leiste, sonst zählt es ab 1.
#[bridge::export]
pub unsafe extern "system" fn GetMenuBarInfo(window: u64, object: i32, item: i32, info: *mut BarInfo) -> i32 {
    let menu = menu::GetMenu(window);
    let count = menu::GetMenuItemCount(menu);
    if object != MENU_BAR || menu == 0 || !(0..=count).contains(&item) || (*info).size as usize != size_of::<BarInfo>() {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut area = Rect::default();
    for index in if item == 0 { 0..count } else { item - 1..item } {
        let mut part = Rect::default();
        menu::GetMenuItemRect(window, menu, index as u32, &mut part);
        area = area.join(&part);
    }
    if item == 0 {
        let mut outer = Rect::default();
        window::GetClientRect(window, &mut outer);
        area.right = area.left + outer.width();
    }
    info.write(BarInfo { size: (*info).size, area, menu: menu as nt::Word, window: 0, flags: 0 });
    1
}
/// SCROLLBARINFO: Größe, Fläche, Länge eines Pfeils, Anfang und Ende des Schiebers, Zustände
#[repr(C)]
pub struct ScrollInfo {
    size: u32,
    area: Rect,
    button: i32,
    thumb: [i32; 2],
    reserved: u32,
    states: [u32; 6],
}
#[bridge::export]
pub unsafe extern "system" fn GetScrollBarInfo(handle: u64, object: i32, info: *mut ScrollInfo) -> i32 {
    const INVISIBLE: u32 = 0x8000;
    const UNAVAILABLE: u32 = 1;
    let mut outer = Rect::default();
    if window::GetWindowRect(handle, &mut outer) == 0 {
        return 0;
    }
    let state = state();
    let Some(window) = state.windows.get(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    let which = match object {
        -6 => 0,
        -5 => 1,
        -4 if window.class.atom == class::SCROLLBAR => usize::from(window.style & 1 != 0), // SBS_VERT
        _ => return fail(ERROR_INVALID_PARAMETER),
    };
    let (mut area, mut thumb, mut shown) = (Rect::default(), [0; 2], INVISIBLE);
    if let Some(place) = state.bar_area(handle, which) {
        // Unsere Leisten haben keine Pfeile, der Schieber hat die ganze Länge für sich.
        let length = if which == 1 { place.height() } else { place.width() };
        let found = window.bars[which].thumb(length);
        thumb = found.map_or([0; 2], |(start, size)| [start, start + size]);
        shown = if found.is_none() { UNAVAILABLE } else { 0 };
        area = place.moved(outer.left, outer.top);
    }
    info.write(ScrollInfo { size: (*info).size, area, button: 0, thumb, reserved: 0, states: [shown, 0, 0, 0, 0, 0] });
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetUpdateRgn(handle: u64, region: u64, _erase: i32) -> i32 {
    let Some(update) = state().windows.get(&handle).map(|window| window.update) else { return fail(ERROR_INVALID_WINDOW) };
    match SetRectRgn(region, update.left, update.top, update.right, update.bottom) {
        0 => 0,
        _ => if update.is_empty() { 1 } else { 2 },
    }
}

/// Eigene Fenster antworten immer irgendwann, deshalb gilt die Frist nur für andere Prozesse.
#[bridge::export]
pub unsafe extern "system" fn SendMessageTimeoutW(window: u64, message: u32, first: u64, second: i64, _flags: u32,
    milliseconds: u32, result: *mut u64) -> i64 {
    send_in_time(window, message, first, second, milliseconds, result, false)
}
#[bridge::export]
pub unsafe extern "system" fn SendMessageTimeoutA(window: u64, message: u32, first: u64, second: i64, _flags: u32,
    milliseconds: u32, result: *mut u64) -> i64 {
    send_in_time(window, message, first, second, milliseconds, result, true)
}
unsafe fn send_in_time(window: u64, message: u32, first: u64, second: i64, milliseconds: u32, result: *mut u64, ansi: bool) -> i64 {
    if !result.is_null() {
        result.write(0);
    }
    if let Some(id) = message::outside(window).filter(|_| message == message::WM_COPYDATA) {
        let Some(answer) = message::give_data(id, first, second, milliseconds) else { return 0 };
        if !result.is_null() {
            result.write(answer as u64);
        }
        return 1;
    }
    if !state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_WINDOW).into();
    }
    let answer = message::send_from(window, message, first, second, ansi);
    if !result.is_null() {
        result.write(answer as u64);
    }
    1
}

/// Zeichnen anzuhalten spart nur Flackern, wir zeigen ohnehin erst fertige Bilder.
#[bridge::export]
pub extern "system" fn LockWindowUpdate(_window: u64) -> i32 {
    1
}
/// Bildschirmleser gibt es noch nicht. Nur wo der Schreibstrich ist, will schon jemand wissen: der Schreibtisch, siehe `NyuCaret`. Firefox legt
/// ihn erst an, wenn jemand danach fragt, deshalb kommt hier dieselbe Frage zurück, die unter Windows die Anzeige des Textcursors stellt.
#[bridge::export]
pub unsafe extern "system" fn NotifyWinEvent(event: u32, window: u64, object: i32, _child: i32) {
    const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800b;
    const OBJID_CARET: i32 = -8;
    if event == EVENT_OBJECT_LOCATIONCHANGE && object == OBJID_CARET && state().windows.get(&window).is_some_and(|w| w.thread == thread()) {
        // WM_GETOBJECT
        message::send(window, 0x3d, 0, OBJID_CARET.into());
    }
}
/// Von anderen Programmen kommt nichts an, vom selben nur WM_COPYDATA. Zu filtern ist also nichts.
#[bridge::export]
pub extern "system" fn ChangeWindowMessageFilterEx(_window: u64, _message: u32, _action: u32, _result: u64) -> i32 {
    1
}
pub const NOT_SUPPORTED: u32 = 50;
/// Macht ein Fenster durchscheinend (`flags` 2) oder nur eine Farbe darin (1). Kindfenster können das nicht.
#[bridge::export]
pub extern "system" fn SetLayeredWindowAttributes(handle: u64, key: u32, alpha: u8, flags: u32) -> i32 {
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return fail(ERROR_INVALID_WINDOW) };
    if window.ex_style & window::WS_EX_LAYERED == 0 || flags & !3 != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if window.is_child() {
        return fail(NOT_SUPPORTED);
    }
    // Eine durchsichtige Farbe und eine Form zugleich kann der Kernel nicht.
    if flags & 1 != 0 && window.shape.is_some() {
        return fail(NOT_SUPPORTED);
    }
    let shown_key = if flags & 1 != 0 { (key & 0xff_ffff).swap_bytes() >> 8 } else { window.depth() };
    let shown_alpha = if flags & 2 != 0 { alpha.into() } else { 255 };
    if done(unsafe { NyuSetWindowOpacity(window.kernel, shown_alpha, shown_key) }) == 0 {
        return 0;
    }
    window.layer = Some((key, alpha, flags));
    if window.picture.take().is_some() {
        state.invalidate_tree(handle);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetLayeredWindowAttributes(window: u64, key: *mut u32, alpha: *mut u8, flags: *mut u32) -> i32 {
    let state = state();
    let Some(window) = state.windows.get(&window) else { return fail(ERROR_INVALID_WINDOW) };
    let Some(layer) = window.layer else { return fail(ERROR_INVALID_PARAMETER) };
    if !key.is_null() {
        *key = layer.0;
    }
    if !alpha.is_null() {
        *alpha = layer.1;
    }
    if !flags.is_null() {
        *flags = layer.2;
    }
    1
}
/// Maus und Tastatur bedient nur der Benutzer.
#[bridge::export]
pub extern "system" fn mouse_event(_flags: u32, _x: u32, _y: u32, _data: u32, _extra: u64) {}
#[bridge::export]
pub extern "system" fn keybd_event(_key: u8, _scan: u8, _flags: u32, _extra: u64) {}
