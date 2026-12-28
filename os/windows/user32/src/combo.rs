// SPDX-License-Identifier: GPL-2.0-or-later
//! Auswahlfelder (ComboBox): ein Feld und darunter eine Liste zum Aufklappen.
//!
//! Die Liste ist immer ein Kindfenster des Felds. Erst zum Aufklappen zieht sie in ein eigenes
//! äußeres Fenster um, sonst bräuchte ein Dialog mit vielen Feldern auch viele Fenster des Kernels.
use crate::{button::{begin, common, notify}, class::Name, gdi::*, menu::DrawItem, message::*, window::*, *};
use alloc::boxed::Box;
use grafik::theme::*;

/// Art: 1 = Liste immer sichtbar, 2 = Eingabe mit Liste, 3 = nur Auswahl
fn kind(style: u32) -> u32 {
    style & 3
}
const SIMPLE: u32 = 1;
const ONLY_LIST: u32 = 3;

const SELCHANGE: u32 = 1;
const DROPDOWN: u32 = 7;
const CLOSEUP: u32 = 8;
const SELENDOK: u32 = 9;
const SELENDCANCEL: u32 = 10;

const ARROW: i32 = 26;
const PADDING: i32 = 8;

#[derive(Clone, Copy, Default)]
pub struct Combo {
    list: u64,
    /// 0 = nur Auswahl
    edit: u64,
    /// Äußeres Fenster, solange die Liste offen ist
    popup: u64,
    /// Auswahl beim Aufklappen, falls der Benutzer abbricht
    before: i64,
    /// Größte Höhe der Liste, so hoch wollte das Programm das ganze Fenster
    room: i32,
    wide: i32,
    height: i32,
    hover: bool,
    /// Der Text ändert sich gerade durch die Auswahl, nicht durch Tippen.
    quiet: bool,
}
fn get(handle: u64) -> Option<Combo> {
    state().windows.get(&handle)?.combo.as_deref().copied()
}
fn change(handle: u64, work: impl FnOnce(&mut Combo)) {
    if let Some(combo) = state().windows.get_mut(&handle).and_then(|window| window.combo.as_deref_mut()) {
        work(combo);
    }
}
fn style(handle: u64) -> u32 {
    state().windows.get(&handle).map_or(0, |window| window.style)
}
/// Stil der Liste, wenn sie zu einem Auswahlfeld gehört, das selbst zeichnet
pub fn owner_style(combo: u64) -> Option<u32> {
    (combo != 0).then(|| style(combo) & 0x30)
}
/// Stehen in der Liste Texte?
pub fn has_strings(style: u32) -> bool {
    style & 0x30 == 0 || style & 0x200 != 0
}

unsafe fn create_parts(handle: u64) {
    let (look, size, number) = {
        let state = state();
        let Some(window) = state.windows.get(&handle) else { return };
        (window.style, window.size(), window.number)
    };
    let child = |class: u16, style: u32, place: [i32; 4], number: u64| create(New { ex_style: 0, class: Name::Atom(class),
        text: Vec::new(), style: WS_CHILD | style, place, parent: handle, menu: number, instance: 0, parameter: 0 });
    let height = if look & 0x30 == 0 { natural_height(0) } else {
        let mut entry = menu::MeasureItem { kind: 3, control: number as u32, item: u32::MAX, width: 0, height: 24, data: 0 };
        send(GetAncestor(handle, 1), 0x2c, number, &raw mut entry as i64);
        entry.height.clamp(1, 2000) as i32 + 8
    };
    let mut flags = WS_VSCROLL | 1 | look & 0x30;
    for (from, to) in [(0x100, 2), (0x200, list::HAS_STRINGS), (0x800, 0x1000)] {
        flags |= if look & from != 0 { to } else { 0 };
    }
    let simple = kind(look) == SIMPLE;
    let list_style = flags | if simple { WS_VISIBLE | WS_BORDER } else { 0 };
    // Programme suchen das Feld als erstes Kind.
    let edit = if kind(look) == ONLY_LIST { 0 } else {
        let area = edit_area(&size, height, simple);
        let place = [area.left, area.top, area.width(), area.height()];
        child(class::EDIT, WS_VISIBLE | look & 0x40 << 1, place, 1001)
    };
    let list = child(class::LIST, list_style, [0, height + 4, size.right, (size.bottom - height - 4).max(0)], 1000);
    if let Some(list) = state().windows.get_mut(&list).and_then(|window| window.list.as_mut()) {
        list.combo = handle;
    }
    if let Some(window) = state().windows.get_mut(&edit) {
        window.data.combo = handle;
    }
    change(handle, |combo| (combo.list, combo.edit, combo.height, combo.room) = (list, edit, height, size.bottom - height));
    if !simple {
        // Von dem Fenster bleibt nur das Feld, die übrige Höhe war für die Liste gedacht.
        SetWindowPos(handle, 0, 0, 0, size.right, height, 0x16);
    }
}
/// Eine Zeile in dieser Schrift und je vier Punkte darüber und darunter, wie in Windows
unsafe fn natural_height(font: u64) -> i32 {
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, if font != 0 { font } else { GetStockObject(17) });
    let height = line_height(dc) + 8;
    DeleteDC(dc);
    height
}
fn edit_area(size: &Rect, height: i32, simple: bool) -> Rect {
    Rect::new(3, 3, size.right - if simple { 3 } else { ARROW }, height - 3)
}
unsafe fn arrange(handle: u64) {
    let Some(combo) = get(handle) else { return };
    let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
    let simple = kind(style(handle)) == SIMPLE;
    if !simple && size.bottom != combo.height {
        // Programme geben beim Ändern der Größe wieder die ganze Höhe an.
        change(handle, |combo| combo.room = if size.bottom > combo.height { size.bottom - combo.height } else { combo.room });
        SetWindowPos(handle, 0, 0, 0, size.right, combo.height, 0x16);
        return;
    }
    if combo.edit != 0 {
        let area = edit_area(&size, combo.height, simple);
        SetWindowPos(combo.edit, 0, area.left, area.top, area.width().max(0), area.height().max(0), 0x14);
    }
    if simple {
        let top = combo.height + 4;
        SetWindowPos(combo.list, 0, 0, top, size.right, (size.bottom - top).max(0), 0x14);
    }
    paint::InvalidateRect(handle, core::ptr::null(), 1);
}

unsafe fn paint(handle: u64) {
    let (Some(combo), look) = (get(handle), style(handle)) else { return };
    let mut paint = paint::Paint::default();
    let Some((dc, _)) = begin(handle, &mut paint, WM_CTLCOLORSTATIC) else { return };
    let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
    let enabled = look & WS_DISABLED == 0;
    let focus = [handle, combo.edit].contains(&input::GetFocus());
    let area = Rect { bottom: combo.height, ..size };
    let border = if !enabled { BORDER } else if focus || combo.popup != 0 { INK } else { CONTROL };
    let back = if !enabled { CANVAS } else if combo.hover && combo.edit == 0 { ELEVATED } else { SURFACE };
    field(dc, &area, CONTROL_RADIUS, border, back);
    if kind(look) != SIMPLE {
        menu::chevron(dc, area.right - ARROW + 12, area.bottom / 2, &[(-4, -2), (0, 2), (4, -2)], if enabled { MUTED } else { FAINT });
    }
    if combo.edit == 0 {
        let at = send(combo.list, list::SELECTED, 0, 0);
        let inner = Rect::new(4, 4, area.right - ARROW, area.bottom - 4);
        if look & 0x30 != 0 {
            let (parent, number, data) = {
                let state = state();
                let window = &state.windows[&handle];
                (window.parent, window.number, if at >= 0 { at } else { 0 })
            };
            let data = if at >= 0 { send(combo.list, 0x199, data as u64, 0) as u64 } else { 0 };
            let item = DrawItem { kind: 3, control: number as u32, item: at as u32, action: 1,
                state: 0x1000 | u32::from(!enabled) << 2, window: handle as nt::Word, dc: dc as nt::Word, area: inner, data: data as nt::Word };
            SaveDC(dc);
            IntersectClipRect(dc, inner.left, inner.top, inner.right, inner.bottom);
            SetBkColor(dc, color(back));
            send(parent, 0x2b, number, &raw const item as i64);
            RestoreDC(dc, -1);
        } else if at >= 0 {
            SetTextColor(dc, color(if enabled { INK } else { FAINT }));
            draw::draw(dc, &item_text(combo.list, at), Rect { left: PADDING, ..inner }, 0x8824);
        }
    }
    paint::EndPaint(handle, &paint);
}
unsafe fn item_text(list: u64, at: i64) -> Vec<u16> {
    let length = send(list, list::TEXT_LENGTH, at as u64, 0);
    let strings = state().windows.get(&list).is_some_and(|window| list::has_strings(window.style));
    if at < 0 || length < 0 || !strings {
        return Vec::new();
    }
    let mut text = alloc::vec![0; length as usize + 1];
    send(list, list::TEXT, at as u64, text.as_mut_ptr() as i64);
    text.pop();
    text
}
/// Text der Auswahl in das Eingabefeld
unsafe fn show_choice(handle: u64) {
    let Some(combo) = get(handle) else { return };
    let at = send(combo.list, list::SELECTED, 0, 0);
    if combo.edit != 0 {
        let text = zero(item_text(combo.list, at));
        change(handle, |combo| combo.quiet = true);
        send(combo.edit, WM_SETTEXT, 0, text.as_ptr() as i64);
        change(handle, |combo| combo.quiet = false);
        send(combo.edit, 0xb1, 0, -1);
    }
    paint::InvalidateRect(handle, core::ptr::null(), 1);
}

unsafe fn open(handle: u64) {
    let Some(combo) = get(handle).filter(|combo| combo.popup == 0 && kind(style(handle)) != SIMPLE) else { return };
    notify(handle, DROPDOWN); // Manche füllen die Liste erst jetzt.
    let mut frame = Rect::default();
    GetWindowRect(handle, &mut frame);
    let work = system::work_near(&frame);
    let most = (combo.room.max(120) - 8).min(work.height() - 8);
    let height = list::whole_height(combo.list, 1000).min(most.max(list::whole_height(combo.list, 1))) + 8;
    let width = frame.width().max(combo.wide);
    let below = frame.bottom + 2;
    let y = if below + height <= work.bottom || frame.top - 2 - height < work.top { below } else { frame.top - 2 - height };
    let x = frame.left.min(work.right - width).max(work.left);
    let popup = create(New { ex_style: 0x0800_0088, class: Name::Atom(class::MENU), text: Vec::new(), style: WS_POPUP,
        place: [x, y, width, height], parent: handle, menu: 0, instance: 0, parameter: 0 });
    if popup == 0 {
        return;
    }
    SetWindowLongPtrW(popup, -4, host_proc as *const () as i64);
    let before = send(combo.list, list::SELECTED, 0, 0);
    change(handle, |combo| (combo.popup, combo.before) = (popup, before));
    SetParent(combo.list, popup);
    SetWindowPos(combo.list, 0, 4, 4, width - 8, height - 8, 0x14);
    if before >= 0 {
        send(combo.list, list::SET_SELECTED, before as u64, 0);
    }
    ShowWindow(combo.list, 8);
    ShowWindow(popup, 8);
    paint::InvalidateRect(handle, core::ptr::null(), 1);
    // Ab jetzt bekommt das Feld jede Bewegung der Maus.
    input::SetCapture(handle);
}
/// `take`: Die markierte Zeile gilt, sonst die von vorher.
unsafe fn close(handle: u64, take: bool) {
    let Some(combo) = get(handle).filter(|combo| combo.popup != 0) else { return };
    let popup = combo.popup;
    change(handle, |combo| combo.popup = 0);
    if input::GetCapture() == handle {
        input::ReleaseCapture();
    }
    ShowWindow(combo.list, 0);
    SetParent(combo.list, handle);
    DestroyWindow(popup);
    let now = send(combo.list, list::SELECTED, 0, 0);
    if !take && now != combo.before {
        send(combo.list, list::SET_SELECTED, combo.before as u64, 0);
    }
    notify(handle, if take { SELENDOK } else { SELENDCANCEL });
    if take && now != combo.before {
        show_choice(handle);
        notify(handle, SELCHANGE);
    }
    notify(handle, CLOSEUP);
    paint::InvalidateRect(handle, core::ptr::null(), 1);
}
/// Rahmen um die aufgeklappte Liste
#[bridge::callback]
unsafe extern "system" fn host_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_PAINT => {
            let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
            let mut paint = paint::Paint::default();
            let dc = paint::BeginPaint(handle, &mut paint);
            fill(dc, &size, SURFACE);
            draw::FrameRect(dc, &size, 11);
            paint::EndPaint(handle, &paint);
            0
        }
        WM_ERASEBKGND => 1,
        _ => DefWindowProcW(handle, message, first, second),
    }
}
/// Meldung unserer Liste. Aufgeklappt bedienen wir sie selbst, hier geht es um die feste.
pub unsafe fn list_changed(handle: u64, code: u32) {
    if kind(style(handle)) != SIMPLE {
        return;
    }
    if code == SELCHANGE {
        show_choice(handle);
    }
    if code <= 2 {
        notify(handle, code);
    }
}

/// Maus, solange die Liste offen ist. Stellen gelten im Inhalt des Felds.
unsafe fn mouse(handle: u64, message: u32, first: u64, second: i64) {
    let Some(combo) = get(handle) else { return };
    let mut place = Point::from(unpack(second));
    input::MapWindowPoints(handle, combo.list, &mut place, 1);
    let at = list::at_point(combo.list, place.x, place.y);
    match message {
        WM_MOUSEMOVE => {
            if let Some(at) = at {
                list::mark(combo.list, at);
            }
        }
        WM_LBUTTONUP if at.is_some() => close(handle, true),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if at.is_none() => {
            let mut screen = Point::from(unpack(second));
            input::ClientToScreen(handle, &mut screen);
            let hit = frame::hit(combo.list, screen.x, screen.y);
            let mut area = Rect::default();
            GetWindowRect(combo.popup, &mut area);
            if area.contains(screen.x, screen.y) {
                // Die Bildlaufleiste hält die Maus solange selbst fest.
                change(handle, |combo| combo.hover = false);
                HOLD.store(handle, core::sync::atomic::Ordering::Relaxed);
                frame::press(combo.list, hit, screen.x, screen.y);
                HOLD.store(0, core::sync::atomic::Ordering::Relaxed);
                input::SetCapture(handle);
                return;
            }
            let inside = state().windows.get(&handle).is_some_and(|w| w.size().contains(unpack(second).0, unpack(second).1));
            close(handle, false);
            if !inside {
                again(handle, &state_message(message, first, screen));
            }
        }
        _ => {}
    }
}
/// Feld, dessen Liste gerade gerollt wird. Dann verliert es die Maus nur kurz.
static HOLD: core::sync::atomic::AtomicU64 = core::sync::atomic::AtomicU64::new(0);
fn state_message(message: u32, first: u64, place: Point) -> Message {
    Message { message, first: first as nt::Word, place, time: now() as u32, ..Message::default() }
}

/// Tasten im Feld oder in seiner Eingabe. Liefert, ob das Feld sie verbraucht hat.
unsafe fn key(handle: u64, code: u64, alt: bool) -> bool {
    let Some(combo) = get(handle) else { return false };
    let opened = combo.popup != 0;
    match code {
        0x73 if !alt => if opened { close(handle, true) } else { open(handle) },
        0x26 | 0x28 if alt => if opened { close(handle, true) } else { open(handle) },
        0x0d if opened => close(handle, true),
        0x1b if opened => close(handle, false),
        0x26 | 0x28 | 0x21 | 0x22 => step(handle, code),
        0x23..=0x25 | 0x27 if combo.edit == 0 => step(handle, code),
        _ => return false,
    }
    true
}
/// Wählt mit den Pfeiltasten. Ist die Liste zu, gilt die Wahl sofort.
unsafe fn step(handle: u64, code: u64) {
    let Some(combo) = get(handle) else { return };
    let (count, now) = (send(combo.list, list::COUNT, 0, 0), send(combo.list, list::SELECTED, 0, 0));
    let to = match code {
        0x26 | 0x25 => (now - 1).max(0),
        0x28 | 0x27 => now + 1,
        0x21 => (now - 8).max(0),
        0x22 => now + 8,
        0x24 => 0,
        _ => count - 1,
    }.min(count - 1);
    select(handle, to, now);
}
unsafe fn select(handle: u64, to: i64, now: i64) {
    let Some(combo) = get(handle).filter(|_| to >= 0 && to != now) else { return };
    send(combo.list, list::SET_SELECTED, to as u64, 0);
    if combo.popup == 0 {
        show_choice(handle);
        notify(handle, SELENDOK);
        notify(handle, SELCHANGE);
    }
}
/// Was die Eingabe eines Auswahlfelds nicht selbst behandelt. `None` = doch
pub unsafe fn from_edit(handle: u64, message: u32, first: u64) -> Option<i64> {
    let opened = get(handle)?.popup != 0;
    match message {
        // Mit offener Liste gehören Eingabetaste und Esc uns.
        WM_GETDLGCODE if opened && matches!(first, 0x0d | 0x1b) => Some(4),
        WM_KEYDOWN | WM_SYSKEYDOWN => key(handle, first, message == WM_SYSKEYDOWN).then_some(0),
        WM_CHAR if matches!(first, 0x0d | 0x1b) => Some(0),
        _ => None,
    }
}
/// Meldung der Eingabe an das Programm weitergeben
unsafe fn from_child(handle: u64, code: u32) {
    if get(handle).is_some_and(|combo| combo.quiet) {
        return;
    }
    let focus = |on: bool| {
        paint::InvalidateRect(handle, core::ptr::null(), 0);
        notify(handle, if on { 3 } else { 4 });
    };
    match code {
        0x100 => focus(true),
        0x200 => {
            close(handle, false);
            focus(false);
        }
        0x300 => {
            // Wer etwas anderes tippt, hat nichts mehr aus der Liste gewählt.
            notify(handle, 5);
        }
        0x400 => notify(handle, 6),
        _ => {}
    }
}

#[bridge::callback]
pub unsafe extern "system" fn combo_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    if message == WM_NCCREATE {
        let mut state = state();
        if let Some(window) = state.windows.get_mut(&handle) {
            window.combo = Some(Box::new(Combo { before: -1, ..Combo::default() }));
            window.style &= !(WS_VSCROLL | WS_HSCROLL | WS_BORDER);
        }
        state.arrange(handle);
        return 1;
    }
    let Some(combo) = get(handle) else { return DefWindowProcW(handle, message, first, second) };
    let pass = |message: u32| send(combo.list, message, first, second);
    match message {
        WM_CREATE => create_parts(handle),
        WM_SIZE if combo.list != 0 => arrange(handle),
        WM_PAINT => paint(handle),
        WM_COMMAND if second as u64 == combo.edit && combo.edit != 0 => from_child(handle, (first >> 16) as u32),
        WM_GETDLGCODE => return if combo.popup != 0 && matches!(first, 0x0d | 0x1b) { 4 } else { 0x81 },
        WM_SETFOCUS => {
            if combo.edit != 0 {
                input::SetFocus(combo.edit);
                send(combo.edit, 0xb1, 0, -1);
            } else {
                paint::InvalidateRect(handle, core::ptr::null(), 0);
                notify(handle, 3);
            }
        }
        WM_KILLFOCUS if combo.edit == 0 => {
            close(handle, false);
            paint::InvalidateRect(handle, core::ptr::null(), 0);
            notify(handle, 4);
        }
        // Die Maus gehört jetzt einem anderen, dann geht die Liste zu.
        0x215 if HOLD.load(core::sync::atomic::Ordering::Relaxed) != handle => close(handle, false),
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if !key(handle, first, message == WM_SYSKEYDOWN) {
                return DefWindowProcW(handle, message, first, second);
            }
        }
        WM_CHAR if combo.edit == 0 && first > 32 => {
            let now = send(combo.list, list::SELECTED, 0, 0);
            let text = [first as u16, 0];
            let to = send(combo.list, 0x18f, now as u64, text.as_ptr() as i64);
            select(handle, to, now);
        }
        WM_MOUSEWHEEL => {
            if combo.popup != 0 {
                return pass(message);
            }
            let up = (first >> 16) as i16 > 0;
            if input::GetFocus() == handle || combo.edit != 0 && input::GetFocus() == combo.edit {
                step(handle, if up { 0x26 } else { 0x28 });
            }
        }
        WM_MOUSEMOVE..=WM_MOUSEWHEEL if combo.popup != 0 => mouse(handle, message, first, second),
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK if kind(style(handle)) != SIMPLE => {
            input::SetFocus(handle);
            open(handle);
        }
        WM_MOUSEMOVE => {
            if let Some(window) = state().windows.get_mut(&handle) {
                window.track = true;
            }
            if !combo.hover {
                change(handle, |combo| combo.hover = true);
                paint::InvalidateRect(handle, core::ptr::null(), 0);
            }
        }
        WM_MOUSELEAVE => {
            change(handle, |combo| combo.hover = false);
            paint::InvalidateRect(handle, core::ptr::null(), 0);
        }
        WM_SETFONT => {
            for child in [combo.list, combo.edit] {
                if child != 0 {
                    send(child, message, first, second);
                }
            }
            let result = common(handle, message, first, second).unwrap_or(0);
            if style(handle) & 0x30 == 0 {
                let height = natural_height(first);
                change(handle, |combo| combo.height = height);
                if kind(style(handle)) == SIMPLE {
                    arrange(handle);
                } else {
                    let wide = state().windows.get(&handle).map_or(0, |window| window.size().right);
                    SetWindowPos(handle, 0, 0, 0, wide, height, 0x16);
                }
            }
            return result;
        }
        WM_ENABLE => {
            for child in [combo.list, combo.edit] {
                if child != 0 {
                    EnableWindow(child, first as i32);
                }
            }
            paint::InvalidateRect(handle, core::ptr::null(), 1);
        }
        WM_SETTEXT | WM_GETTEXT | WM_GETTEXTLENGTH if combo.edit != 0 => return send(combo.edit, message, first, second),
        WM_GETTEXT => {
            let text = item_text(combo.list, send(combo.list, list::SELECTED, 0, 0));
            return give(&text, second as *mut u16, first as usize) as i64;
        }
        WM_GETTEXTLENGTH => return item_text(combo.list, send(combo.list, list::SELECTED, 0, 0)).len() as i64,
        WM_CTLCOLOREDIT | WM_CTLCOLORLISTBOX => return send(GetAncestor(handle, 1), message, first, second),
        0x300..=0x304 if combo.edit != 0 => return send(combo.edit, message, first, second),
        // Zeichnen und Messen der Einträge fragt gleich das Programm.
        0x140 | 0x142 if combo.edit != 0 => {
            return if message == 0x140 { send(combo.edit, 0xb0, first, second) } else {
                let (from, to) = (second as i16, (second >> 16) as i16);
                send(combo.edit, 0xb1, from as i64 as u64, to.into())
            };
        }
        0x141 => {
            send(combo.edit, 0xc5, first, 0);
            return 1;
        }
        0x143 => return pass(list::ADD),
        0x144 => return pass(0x182),
        0x146 => return pass(list::COUNT),
        0x147 => return pass(list::SELECTED),
        0x148 => return pass(list::TEXT),
        0x149 => return pass(list::TEXT_LENGTH),
        0x14a => return pass(0x181),
        0x14b => {
            pass(0x184);
            show_choice(handle);
        }
        0x14c => return pass(0x18f),
        0x14d => {
            let found = pass(0x18c);
            if found >= 0 {
                show_choice(handle);
            }
            return found;
        }
        0x14e => {
            let result = pass(list::SET_SELECTED);
            show_choice(handle);
            return result;
        }
        0x14f => {
            if first != 0 { open(handle) } else { close(handle, true) }
            return 1;
        }
        0x150 => return pass(0x199),
        0x151 => return pass(0x19a),
        // CB_GETDROPPEDCONTROLRECT
        0x152 => {
            let mut area = Rect::default();
            GetWindowRect(handle, &mut area);
            area.bottom += combo.room;
            (second as *mut Rect).write(area);
            return 1;
        }
        0x153 => {
            if first as i32 == -1 {
                change(handle, |combo| combo.height = (second as i32).clamp(1, 2000) + 8);
                arrange(handle);
                return 0;
            }
            return pass(list::SET_HEIGHT);
        }
        0x154 => return if first as i32 == -1 { (combo.height - 8).into() } else { pass(list::HEIGHT) },
        0x157 => return (combo.popup != 0).into(),
        0x158 => return pass(0x1a2),
        0x15b => return pass(0x18e),
        0x15c => return pass(0x197),
        0x15f => return combo.wide.max(state().windows.get(&handle).map_or(0, |w| w.frame.width())).into(),
        0x160 => {
            change(handle, |combo| combo.wide = first as i32);
            return first as i64;
        }
        0x161 => return first as i64,
        // CB_GETCOMBOBOXINFO
        0x164 => return GetComboBoxInfo(handle, second as *mut Info).into(),
        _ => return common(handle, message, first, second)
            .unwrap_or_else(|| DefWindowProcW(handle, message, first, second)),
    }
    0
}
/// COMBOBOXINFO
#[repr(C)]
pub struct Info {
    size: u32,
    item: Rect,
    button: Rect,
    state: u32,
    combo: nt::Word,
    edit: nt::Word,
    list: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn GetComboBoxInfo(handle: u64, info: *mut Info) -> i32 {
    let Some(combo) = get(handle) else { return fail(ERROR_INVALID_PARAMETER) };
    let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
    info.write(Info { size: (*info).size, item: edit_area(&size, combo.height, false),
        button: Rect::new(size.right - ARROW, 0, size.right, combo.height), state: 0, combo: handle as nt::Word, edit: combo.edit as nt::Word, list: combo.list as nt::Word });
    1
}
