// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungsfenster und was Fenster mit Steuerelementen brauchen
use crate::{class::Name, gdi::*, message::*, window::*, *};
use grafik::theme;

#[bridge::export]
pub extern "system" fn GetDlgItem(window: u64, number: i32) -> u64 {
    let state = state();
    let children = state.windows.get(&window).map_or(&[][..], |window| &window.children);
    let found = children.iter().find(|child| state.windows.get(child).is_some_and(|w| w.number as i32 == number));
    found.copied().unwrap_or_else(|| fail(1421) as u64)
}
#[bridge::export]
pub unsafe extern "system" fn SendDlgItemMessageW(window: u64, number: i32, message: u32, first: u64, second: i64)
    -> i64 {
    SendMessageW(GetDlgItem(window, number), message, first, second)
}
#[bridge::export]
pub unsafe extern "system" fn SendDlgItemMessageA(window: u64, number: i32, message: u32, first: u64, second: i64)
    -> i64 {
    SendMessageA(GetDlgItem(window, number), message, first, second)
}
#[bridge::export]
pub unsafe extern "system" fn SetDlgItemTextW(window: u64, number: i32, text: *const u16) -> i32 {
    SetWindowTextW(GetDlgItem(window, number), text)
}
#[bridge::export]
pub unsafe extern "system" fn SetDlgItemTextA(window: u64, number: i32, text: *const u8) -> i32 {
    SetWindowTextA(GetDlgItem(window, number), text)
}
#[bridge::export]
pub unsafe extern "system" fn GetDlgItemTextW(window: u64, number: i32, buffer: *mut u16, size: i32) -> u32 {
    GetWindowTextW(GetDlgItem(window, number), buffer, size) as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetDlgItemTextA(window: u64, number: i32, buffer: *mut u8, size: i32) -> u32 {
    GetWindowTextA(GetDlgItem(window, number), buffer, size) as u32
}
#[bridge::export]
pub unsafe extern "system" fn SetDlgItemInt(window: u64, number: i32, value: u32, signed: i32) -> i32 {
    let value = if signed != 0 { i64::from(value as i32) } else { value.into() };
    SetDlgItemTextW(window, number, zero(encode(&alloc::format!("{value}"))).as_ptr())
}
#[bridge::export]
pub unsafe extern "system" fn GetDlgItemInt(window: u64, number: i32, valid: *mut i32, signed: i32) -> u32 {
    let mut text = [0u16; 32];
    let length = GetDlgItemTextW(window, number, text.as_mut_ptr(), 32) as usize;
    let text: alloc::string::String = from_utf16(&text[..length]).collect();
    let value = text.trim().parse::<i64>().ok()
        .filter(|value| if signed != 0 { i32::try_from(*value).is_ok() } else { u32::try_from(*value).is_ok() });
    if !valid.is_null() {
        valid.write(value.is_some().into());
    }
    value.unwrap_or(0) as u32
}
#[bridge::export]
pub unsafe extern "system" fn CheckDlgButton(window: u64, number: i32, state: u32) -> i32 {
    SendDlgItemMessageW(window, number, 0xf1, state.into(), 0);
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsDlgButtonChecked(window: u64, number: i32) -> u32 {
    SendDlgItemMessageW(window, number, 0xf0, 0, 0) as u32
}
#[bridge::export]
pub unsafe extern "system" fn CheckRadioButton(window: u64, first: i32, last: i32, chosen: i32) -> i32 {
    for number in first..=last {
        CheckDlgButton(window, number, (number == chosen).into());
    }
    1
}
const WS_GROUP: u32 = 0x0002_0000;
/// WS_EX_CONTROLPARENT: Das Fenster ist selbst ein Dialog, sein Inhalt zählt mit.
const NESTED: u32 = 0x1_0000;
impl State {
    fn usable(&self, window: u64, style: u32) -> bool {
        self.windows.get(&window).is_some_and(|w| w.has(style | WS_VISIBLE) && !w.has(WS_DISABLED))
    }
    /// Alle Steuerelemente in der Reihenfolge des Dialogs, mit denen in verschachtelten
    fn controls(&self, dialog: u64, all: &mut Vec<u64>) {
        for &child in self.windows.get(&dialog).map_or(&[][..], |window| &window.children) {
            let nested = self.windows.get(&child).is_some_and(|w| w.ex_style & NESTED != 0);
            if !nested {
                all.push(child);
            } else if self.usable(child, 0) {
                self.controls(child, all);
            }
        }
    }
}
/// Der Reihe nach ab `control`, vorwärts oder rückwärts, das erste, das passt
fn around(all: &[u64], control: u64, back: bool, fits: impl Fn(u64) -> bool) -> Option<u64> {
    let count = all.len();
    let at = all.iter().position(|&other| other == control);
    (1..=count).map(|step| all[match (at, back) {
        (Some(at), false) => (at + step) % count,
        (Some(at), true) => (at + count - step) % count,
        (None, false) => step - 1,
        (None, true) => count - step,
    }]).find(|&child| fits(child))
}
/// Nächstes Steuerelement, das den Fokus haben will
#[bridge::export]
pub extern "system" fn GetNextDlgTabItem(dialog: u64, control: u64, previous: i32) -> u64 {
    let state = state();
    if !state.windows.contains_key(&dialog) {
        return fail(ERROR_INVALID_WINDOW) as u64;
    }
    let mut all = Vec::new();
    state.controls(dialog, &mut all);
    around(&all, control, previous != 0, |child| state.usable(child, WS_TABSTOP)).unwrap_or(control)
}
/// Nächstes in derselben Gruppe. Eine Gruppe beginnt bei WS_GROUP.
#[bridge::export]
pub extern "system" fn GetNextDlgGroupItem(dialog: u64, control: u64, previous: i32) -> u64 {
    let state = state();
    let mut all = Vec::new();
    state.controls(dialog, &mut all);
    let Some(at) = all.iter().position(|&other| other == control) else { return control };
    let starts = |i: &usize| state.windows.get(&all[*i]).is_some_and(|window| window.has(WS_GROUP));
    let first = (0..=at).rev().find(starts).unwrap_or(0);
    let end = (at + 1..all.len()).find(starts).unwrap_or(all.len());
    around(&all[first..end], control, previous != 0, |child| state.usable(child, 0)).unwrap_or(control)
}
/// Setzt den Fokus wie mit der Tabulatortaste, dabei wird Text gleich ausgewählt.
unsafe fn focus(control: u64) {
    if control != 0 {
        input::SetFocus(control);
        if send(control, WM_GETDLGCODE, 0, 0) & 8 != 0 {
            send(control, 0xb1, 0, -1);
        }
    }
}
/// Steuerelement zu einem unterstrichenen Buchstaben
fn by_letter(dialog: u64, letter: char, after: u64) -> Option<u64> {
    let wanted = letter.to_lowercase().next();
    let state = state();
    let mut all = Vec::new();
    state.controls(dialog, &mut all);
    around(&all, after, false, |child| {
        let Some(window) = state.windows.get(&child).filter(|_| state.usable(child, 0)) else { return false };
        let labels = window.class.atom == class::BUTTON || window.class.atom == class::STATIC && window.style & 0x80 == 0;
        let mut text = from_utf16(&window.text);
        while let Some(c) = text.next().filter(|_| labels) {
            if c == '&' {
                match text.next() {
                    Some('&') => {}
                    c => return c.and_then(|c| c.to_lowercase().next()) == wanted,
                }
            }
        }
        false
    })
}
/// Tab, Pfeile, Eingabetaste, Esc und Buchstaben in einem Fenster mit Steuerelementen
#[bridge::export]
pub unsafe extern "system" fn IsDialogMessageW(dialog: u64, message: *const Message) -> i32 {
    let entry = message.read();
    if !state().contains(dialog, client::sign(entry.window)) {
        return 0;
    }
    let now = input::GetFocus();
    let code = |first: u64| if now == 0 { 0 } else { send(now, WM_GETDLGCODE, first, message as i64) };
    match entry.message {
        WM_KEYDOWN => {
            let code = code(client::sign(entry.first));
            match entry.first {
                9 if code & 6 == 0 => {
                    focus(GetNextDlgTabItem(dialog, now, (input::GetKeyState(0x10) < 0).into()));
                    return 1;
                }
                0x25..=0x28 if code & 5 == 0 && now != 0 => {
                    let next = GetNextDlgGroupItem(dialog, now, (entry.first < 0x27).into());
                    if next != now {
                        focus(next);
                        // Bei Kreisen wählt der Pfeil gleich aus.
                        let radio = state().windows.get(&next).is_some_and(|w| w.class.atom == class::BUTTON && w.style & 15 == 9);
                        if radio {
                            send(next, 0xf5, 0, 0);
                        }
                    }
                    return 1;
                }
                13 if code & 4 == 0 => {
                    // Der Knopf mit dem Fokus, sonst der hervorgehobene
                    let button = if code & 0x2000 != 0 && is_push(now) { now } else { default_button(dialog) };
                    if button == 0 {
                        send(dialog, WM_COMMAND, 1, GetDlgItem(dialog, 1) as i64);
                    } else if IsWindowEnabled(button) != 0 {
                        send(button, 0xf5, 0, 0);
                    }
                    return 1;
                }
                27 if code & 4 == 0 => {
                    let button = GetDlgItem(dialog, 2);
                    if button == 0 || IsWindowEnabled(button) != 0 {
                        send(dialog, WM_COMMAND, 2, button as i64);
                    }
                    return 1;
                }
                _ => {}
            }
        }
        WM_SYSCHAR | WM_CHAR if entry.first > 32 && (entry.message == WM_SYSCHAR || code(client::sign(entry.first)) & 0x84 == 0) => {
            let c = char::from_u32(entry.first as u32);
            if let Some(found) = c.and_then(|c| by_letter(dialog, c, now)) {
                let button = state().windows.get(&found).is_some_and(|w| w.class.atom == class::BUTTON && w.style & 15 != 7);
                if button {
                    input::SetFocus(found);
                    send(found, 0xf5, 0, 0);
                } else {
                    // Vor einem Feld steht sein Name.
                    focus(GetNextDlgTabItem(dialog, found, 0));
                }
                return 1;
            }
        }
        _ => {}
    }
    TranslateMessage(message);
    DispatchMessageW(message);
    1
}
#[bridge::export]
pub unsafe extern "system" fn IsDialogMessageA(dialog: u64, message: *const Message) -> i32 {
    IsDialogMessageW(dialog, message)
}
#[bridge::export]
pub unsafe extern "system" fn IsDialogMessage(dialog: u64, message: *const Message) -> i32 {
    IsDialogMessageW(dialog, message)
}
fn is_push(button: u64) -> bool {
    state().windows.get(&button).is_some_and(|w| w.class.atom == class::BUTTON && matches!(w.style & 15, 0 | 1 | 0xb))
}
fn default_button(dialog: u64) -> u64 {
    let state = state();
    let mut all = Vec::new();
    state.controls(dialog, &mut all);
    all.into_iter()
        .find(|child| state.windows.get(child).is_some_and(|w| w.class.atom == class::BUTTON && w.style & 15 == 1)).unwrap_or(0)
}

// ---- Dialoge aus Vorlagen ----

/// Was ein Fenster zu einem Dialog macht
#[derive(Clone, Copy)]
pub struct Dialog {
    font: u64,
    units: (i32, i32),
    /// `EndDialog` war da
    result: Option<i64>,
    default: u32,
    /// Angelegt mit einer Funktion auf A
    ansi: bool,
}
/// Stellen der Werte im freien Speicher des Fensters
const RESULT: i32 = 0;
const PROC: i32 = size_of::<usize>() as i32;

/// Mittlere Breite eines Zeichens und Höhe einer Zeile
unsafe fn units(font: u64) -> (i32, i32) {
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, font);
    let letters = encode("ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz");
    let result = ((width(dc, &letters) / 26 + 1) / 2, line_height(dc));
    DeleteDC(dc);
    result
}
pub fn base_units() -> (i32, i32) {
    unsafe { units(GetStockObject(17)) }
}
#[bridge::export]
pub extern "system" fn GetDialogBaseUnits() -> i32 {
    let (x, y) = base_units();
    pack(x, y) as i32
}
fn scale(units: (i32, i32), [x, y, width, height]: [i32; 4]) -> [i32; 4] {
    let (across, down) = (|v: i32| (v * units.0 + 2) / 4, |v: i32| (v * units.1 + 4) / 8);
    [across(x), down(y), across(width), down(height)]
}
#[bridge::export]
pub unsafe extern "system" fn MapDialogRect(dialog: u64, rect: *mut Rect) -> i32 {
    let Some(units) = state().windows.get(&dialog).and_then(|window| window.dialog).map(|dialog| dialog.units) else {
        return fail(ERROR_INVALID_WINDOW);
    };
    let r = rect.read();
    let [left, top, right, bottom] = scale(units, [r.left, r.top, r.right, r.bottom].map(|v| v.clamp(-32000, 32000)));
    rect.write(Rect::new(left, top, right, bottom));
    1
}

struct Template {
    style: u32,
    ex_style: u32,
    place: [i32; 4],
    menu: Name,
    class: Name,
    title: Vec<u16>,
    /// Größe in Punkt, Dicke, kursiv und Name
    font: Option<(i32, i32, bool, Vec<u16>)>,
    items: Vec<Entry>,
}
struct Entry {
    style: u32,
    ex_style: u32,
    place: [i32; 4],
    number: u32,
    class: Name,
    text: Vec<u16>,
    /// Zusätzliche Bytes für WM_CREATE
    extra: Vec<u8>,
}
/// Name oder Nummer hinter 0xffff
fn name(reader: &mut menu::Reader) -> Option<Name> {
    let start = reader.at;
    if reader.word()? == 0xffff {
        return Some(Name::Atom(reader.word()?));
    }
    reader.at = start;
    let text = reader.text()?;
    Some(if text.is_empty() { Name::Atom(0) } else { Name::Text(text) })
}
fn title(name: Name) -> Vec<u16> {
    match name {
        Name::Atom(number) => number_text(number.into()),
        Name::Text(text) => text,
    }
}
fn read(bytes: &[u8]) -> Option<Template> {
    let mut r = menu::Reader { bytes, at: 0 };
    let new = bytes.get(..4)? == [1, 0, 0xff, 0xff];
    let four = |r: &mut menu::Reader| Some([r.word()?, r.word()?, r.word()?, r.word()?].map(|v| i32::from(v as i16)));
    let (style, ex_style);
    if new {
        r.at = 8;
        (ex_style, style) = (r.long()?, r.long()?);
    } else {
        (style, ex_style) = (r.long()?, r.long()?);
    }
    let count = r.word()?;
    let place = four(&mut r)?;
    let (menu, class, text) = (name(&mut r)?, name(&mut r)?, r.text()?);
    let font = if style & 0x40 != 0 {
        let size = i32::from(r.word()?);
        let (weight, italic) = if new { (r.word()?.into(), r.word()? & 0xff != 0) } else { (400, false) };
        Some((size, weight, italic, r.text()?))
    } else {
        None
    };
    let mut items = Vec::new();
    for _ in 0..count {
        r.align();
        let (style, ex_style);
        if new {
            r.long()?; // Nummer für die Hilfe
            (ex_style, style) = (r.long()?, r.long()?);
        } else {
            (style, ex_style) = (r.long()?, r.long()?);
        }
        let place = four(&mut r)?;
        let number = if new { r.long()? } else { r.word()?.into() };
        let (class, text) = (name(&mut r)?, title(name(&mut r)?));
        let extra = usize::from(r.word()?);
        let data = bytes.get(r.at..r.at + extra)?.to_vec();
        r.at += extra;
        // Die eingebauten Klassen haben in Vorlagen eigene Nummern.
        let class = match class {
            Name::Atom(number @ 0x80..=0x85) => Name::Atom([class::BUTTON, class::EDIT, class::STATIC, class::LIST,
                class::SCROLLBAR, class::COMBO][number as usize - 0x80]),
            class => class,
        };
        items.push(Entry { style, ex_style, place, number, class, text, extra: data });
    }
    Some(Template { style, ex_style, place, menu, class, title: text, font, items })
}

const DS_CENTER: u32 = 0x800;
const DS_CONTROL: u32 = 0x400;

/// Legt den Dialog mit allen Steuerelementen an, noch unsichtbar. Liefert auch, ob er sich zeigen will.
unsafe fn build(instance: u64, bytes: &[u8], owner: u64, proc: u64, parameter: i64, ansi: bool)
    -> Option<(u64, bool)> {
    let Some(t) = read(bytes) else {
        fail(1813);
        return None;
    };
    let font = match &t.font {
        // Die kleinen Schriften von früher zeigen wir in der des Systems.
        Some((size, weight, italic, name)) if *size > 9 && *size < 0x7fff || *weight > 500 && *italic =>
            CreateFontW(-(size * 96 / 72), 0, 0, 0, *weight, (*italic).into(), 0, 0, 0, 0, 0, 0, 0, zero(name.clone()).as_ptr()),
        _ => GetStockObject(17),
    };
    let (mut font, mut units) = (font, units(font));
    let child = t.style & WS_CHILD != 0;
    // Sie ist größer als die von früher. Passt der Dialog damit nicht auf den Bildschirm, nehmen wir eine kleinere,
    // sonst wären die Knöpfe unten nicht zu erreichen.
    let work = system::work_area();
    for size in (11..=13).rev() {
        let [_, _, width, height] = scale(units, t.place);
        let mut frame = Rect::sized(0, 0, width, height);
        AdjustWindowRectEx(&mut frame, t.style, i32::from(t.menu != Name::Atom(0)), t.ex_style);
        if child || frame.width() <= work.width() && frame.height() <= work.height() {
            break;
        }
        DeleteObject(font);
        font = CreateFontW(-size, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, core::ptr::null());
        units = self::units(font);
    }
    let shown = t.style & WS_VISIBLE != 0;
    let style = t.style & !WS_VISIBLE;
    // Ein Dialog als Teil eines anderen gibt seine Steuerelemente an ihn weiter.
    let ex_style = t.ex_style | if style & DS_CONTROL != 0 { NESTED } else { 0 };
    let menu = menu::load(instance, &t.menu);
    let [x, y, width, height] = scale(units, t.place);
    let mut frame = Rect::sized(0, 0, width, height);
    let mut place = [x, y, width, height];
    if !child {
        AdjustWindowRectEx(&mut frame, style, (menu != 0).into(), ex_style);
        let mut corner = Point { x, y };
        if t.style & 1 == 0 && owner != 0 {
            input::ClientToScreen(owner, &mut corner);
        }
        let root = state().root(owner).map(|(root, _)| root);
        let around = root.map_or(work, state_frame);
        if t.style & DS_CENTER != 0 || t.place[..2] == [0, 0] && t.style & 1 == 0 {
            corner = Point { x: around.left + (around.width() - frame.width()) / 2, y: around.top + (around.height() - frame.height()) / 2 };
        } else {
            corner = Point { x: corner.x + frame.left, y: corner.y + frame.top };
        }
        // Ganz auf dem Bildschirm, wenn es geht
        place = [corner.x.min(work.right - frame.width()).max(0), corner.y.min(work.bottom - frame.height()).max(0),
            frame.width(), frame.height()];
        if t.place[0] == -32768 {
            place[0] = i32::MIN;
        }
    }
    let class = if t.class == Name::Atom(0) { Name::Atom(class::DIALOG) } else { t.class };
    let handle = create(New { ex_style, class, text: t.title, style, place, parent: owner, menu, instance, parameter: 0 });
    if handle == 0 {
        return None;
    }
    let default = t.items.iter().find(|item| item.class == Name::Atom(class::BUTTON) && item.style & 15 == 1).map_or(0, |item| item.number);
    if let Some(window) = state().windows.get_mut(&handle) {
        window.dialog = Some(Dialog { font, units, result: None, default, ansi });
    }
    if t.font.is_some() {
        send(handle, WM_SETFONT, font, 0);
    }
    for item in t.items {
        // Das Fenster bekommt die Länge und dahinter die Bytes.
        let mut extra = (item.extra.len() as u16).to_le_bytes().to_vec();
        extra.extend(&item.extra);
        let control = create(New { ex_style: item.ex_style, class: item.class, text: item.text, style: item.style | WS_CHILD,
            place: scale(units, item.place), parent: handle, menu: item.number.into(), instance,
            parameter: if item.extra.is_empty() { 0 } else { extra.as_ptr() as u64 } });
        if control != 0 {
            send(control, WM_SETFONT, font, 0);
        } else if t.style & 0x10 == 0 {
            // Ohne ein Steuerelement gibt es keinen Dialog, außer die Vorlage erlaubt es.
            DestroyWindow(handle);
            fail(ERROR_NO_CLASS);
            return None;
        }
    }
    SetWindowLongPtrW(handle, PROC, proc as i64);
    let first = GetNextDlgTabItem(handle, 0, 0);
    if send(handle, WM_INITDIALOG, first, parameter) != 0 && !child {
        // Das Programm kann inzwischen etwas gesperrt haben.
        let first = GetNextDlgTabItem(handle, 0, 0);
        if let Some(window) = state().windows.get_mut(&handle) {
            window.focus = first;
        }
        focus(first);
    }
    (IsWindow(handle) != 0).then_some((handle, shown))
}
fn state_frame(window: u64) -> Rect {
    state().windows.get(&window).map_or(Rect::default(), |window| window.frame)
}
unsafe fn modeless(instance: u64, template: Option<&[u8]>, owner: u64, proc: u64, parameter: i64, ansi: bool) -> u64 {
    let Some((handle, shown)) = template.and_then(|bytes| build(instance, bytes, owner, proc, parameter, ansi)) else { return 0 };
    if shown {
        ShowWindow(handle, 5);
    }
    handle
}
unsafe fn modal_dialog(instance: u64, template: Option<&[u8]>, owner: u64, proc: u64, parameter: i64, ansi: bool)
    -> i64 {
    let Some(template) = template else { return -1 };
    if owner != 0 && IsWindow(owner) == 0 {
        return fail(ERROR_INVALID_WINDOW).into(); // so steht es in der Doku: 0 statt -1
    }
    let owner = state().root(owner).map_or(0, |(root, _)| root);
    let enabled = owner != 0 && IsWindowEnabled(owner) != 0;
    if enabled {
        EnableWindow(owner, 0);
    }
    let ended = |handle: u64| state().windows.get(&handle).map(|window| window.dialog.and_then(|dialog| dialog.result));
    let mut result = -1;
    if let Some((handle, _)) = build(instance, template, owner, proc, parameter, ansi) {
        if ended(handle) == Some(None) {
            ShowWindow(handle, 5);
        }
        let mut message = Message::default();
        loop {
            match ended(handle) {
                None => break,
                Some(Some(value)) => {
                    result = value;
                    break;
                }
                Some(None) => {}
            }
            if GetMessageW(&mut message, 0, 0, 0) <= 0 {
                PostQuitMessage(message.first as i32); // Das gehört der Schleife außen.
                break;
            }
            if IsDialogMessageW(handle, &message) == 0 {
                TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        // Erst freigeben, dann schließen, sonst käme ein anderes Programm nach vorn.
        if enabled {
            EnableWindow(owner, 1);
        }
        DestroyWindow(handle);
    } else if enabled {
        EnableWindow(owner, 1);
    }
    if enabled {
        SetForegroundWindow(owner);
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn EndDialog(handle: u64, result: i64) -> i32 {
    {
        let mut state = state();
        let Some(dialog) = state.windows.get_mut(&handle).and_then(|window| window.dialog.as_mut()) else {
            return fail(ERROR_INVALID_WINDOW);
        };
        dialog.result = Some(result);
    }
    let owner = GetWindow(handle, 4);
    if owner != 0 {
        EnableWindow(owner, 1);
    }
    ShowWindow(handle, 0);
    post(handle, 0, 0, 0); // damit die Schleife es merkt
    1
}
/// Vorlage im Speicher. Wie lang sie ist, sagt niemand, sie endet mit ihrem letzten Eintrag.
unsafe fn indirect(template: *const u8) -> Option<&'static [u8]> {
    (!template.is_null()).then(|| core::slice::from_raw_parts(template, 0x1_0000))
}
macro_rules! dialogs {
    ($($wide:ident $ansi:ident $indirect:ident $indirect_ansi:ident $work:ident $result:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide(instance: u64, name: *const u16, owner: u64, proc: u64, parameter: i64) -> $result {
            $work(instance, resource::find(instance, resource::DIALOG, &Name::wide(name)), owner, proc, parameter, false)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $ansi(instance: u64, name: *const u8, owner: u64, proc: u64, parameter: i64) -> $result {
            $work(instance, resource::find(instance, resource::DIALOG, &Name::ansi(name)), owner, proc, parameter, true)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $indirect(instance: u64, template: *const u8, owner: u64, proc: u64, parameter: i64) -> $result {
            $work(instance, indirect(template), owner, proc, parameter, false)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $indirect_ansi(instance: u64, template: *const u8, owner: u64, proc: u64, parameter: i64) -> $result {
            $work(instance, indirect(template), owner, proc, parameter, true)
        }
    )* };
}
dialogs! {
    CreateDialogParamW CreateDialogParamA CreateDialogIndirectParamW CreateDialogIndirectParamA modeless u64;
    DialogBoxParamW DialogBoxParamA DialogBoxIndirectParamW DialogBoxIndirectParamA modal_dialog i64;
}

/// Fragt die Funktion des Programms, dann gilt das übliche Verhalten eines Dialogs.
unsafe fn default_proc(handle: u64, message: u32, first: u64, second: i64, ansi: bool) -> i64 {
    let proc = GetWindowLongPtrW(handle, PROC);
    if proc != 0 {
        SetWindowLongPtrW(handle, RESULT, 0);
        let work = core::mem::transmute::<usize, Proc>(proc as usize);
        let wants = state().windows.get(&handle).and_then(|window| window.dialog).map_or(ansi, |dialog| dialog.ansi);
        let answer = convert_text(handle, message, first, second, ansi, wants, |first, second| i64::from(work(handle as nt::Word, message, first as nt::Word, second as nt::SignedWord)));
        // Bei diesen zählt die Antwort selbst, sonst steht das Ergebnis im Fenster.
        if matches!(message, WM_CTLCOLORMSG..=WM_CTLCOLORSTATIC | 0x2e | 0x2f | 0x37 | 0x39 | WM_INITDIALOG) {
            if answer != 0 || message == WM_INITDIALOG {
                return answer;
            }
        } else if answer as i32 != 0 {
            return GetWindowLongPtrW(handle, RESULT);
        }
    }
    let dialog = state().windows.get(&handle).and_then(|window| window.dialog);
    match message {
        WM_ERASEBKGND => {
            let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
            let brush = send(handle, WM_CTLCOLORDLG, first, handle as i64) as u64;
            draw::FillRect(first, &size, brush)
        }
        .into(),
        WM_CLOSE => {
            let button = GetDlgItem(handle, 2);
            if button == 0 || IsWindowEnabled(button) != 0 {
                post(handle, WM_COMMAND, 2, button as i64);
            }
            0
        }
        WM_SETFOCUS => {
            focus(GetNextDlgTabItem(handle, 0, 0));
            0
        }
        WM_SETFONT => 0,
        WM_GETFONT => dialog.map_or(0, |dialog| dialog.font as i64),
        WM_NCDESTROY => {
            if let Some(dialog) = dialog.filter(|dialog| dialog.font != GetStockObject(17)) {
                DeleteObject(dialog.font);
            }
            0
        }
        // WM_NEXTDLGCTL
        0x28 => {
            focus(if second as u16 != 0 { first } else { GetNextDlgTabItem(handle, input::GetFocus(), first as i32) });
            0
        }
        // WM_NOTIFYFORMAT: Welche Zeichenart sollen Meldungen haben?
        0x55 if second == 3 && dialog.is_some() => if dialog.is_some_and(|dialog| dialog.ansi) { 1 } else { 2 },
        // DM_GETDEFID, DM_SETDEFID
        0x400 => dialog.filter(|dialog| dialog.default != 0).map_or(0, |dialog| 0x534b_0000 | i64::from(dialog.default as u16)),
        0x401 => {
            if let Some(dialog) = state().windows.get_mut(&handle).and_then(|window| window.dialog.as_mut()) {
                dialog.default = first as u32;
            }
            let old = default_button(handle);
            for (button, kind) in [(old, 0), (GetDlgItem(handle, first as i32), 1)] {
                if button != 0 && is_push(button) {
                    send(button, 0xf4, GetWindowLongPtrW(button, -16) as u64 & 0xfff0 | kind, 1);
                }
            }
            1
        }
        _ if ansi => DefWindowProcA(handle, message, first, second),
        _ => DefWindowProcW(handle, message, first, second),
    }
}
#[bridge::export]
pub unsafe extern "system" fn DefDlgProcW(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    default_proc(handle, message, first, second, false)
}
#[bridge::export]
pub unsafe extern "system" fn DefDlgProcA(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    default_proc(handle, message, first, second, true)
}
const WM_CTLCOLORMSG: u32 = 0x132;
const WM_CTLCOLORDLG: u32 = 0x136;

/// Fenster von `MessageBox`. Die gedrückte Taste landet im freien Feld des Fensters.
#[bridge::callback]
pub unsafe extern "system" fn box_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        WM_COMMAND if first >> 16 == 0 => {
            let number = first as i32 & 0xffff;
            // Esc zählt nur, wenn es "Abbrechen" gibt oder nur einen Knopf.
            let cancel = GetDlgItem(handle, 2) != 0 || GetDlgItem(handle, 1) != 0 && single(handle);
            if number != 2 || cancel {
                SetWindowLongPtrW(handle, -21, number.into());
            }
            0
        }
        WM_CLOSE => {
            box_proc(handle as nt::Word, WM_COMMAND, 2, 0);
            0
        }
        // Unten ein ruhiger Streifen für die Knöpfe
        WM_ERASEBKGND => {
            let size = state().windows.get(&handle).map_or(Rect::default(), Window::size);
            let split = size.bottom - FOOT;
            fill(first, &Rect { bottom: split, ..size }, theme::SURFACE);
            fill(first, &Rect { top: split, ..size }, theme::CANVAS);
            fill(first, &Rect { top: split, bottom: split + 1, ..size }, theme::HAIRLINE);
            1
        }
        WM_CTLCOLORBTN => draw::GetSysColorBrush(15) as i64,
        WM_CTLCOLORSTATIC => {
            SetTextColor(first, color(theme::INK));
            SetBkMode(first, 1);
            draw::GetSysColorBrush(5) as i64
        }
        _ => DefWindowProcW(handle, message, first, second),
    }
}
fn single(handle: u64) -> bool {
    let state = state();
    let buttons = |child: &&u64| state.windows.get(child).is_some_and(|w| w.class.atom == 0xc001);
    state.windows.get(&handle).is_some_and(|window| window.children.iter().filter(buttons).count() == 1)
}
const FOOT: i32 = 60;

unsafe fn message_box(owner: u64, text: Vec<u16>, title: Vec<u16>, flags: u32) -> i32 {
    let buttons: &[(&str, i32)] = match flags & 15 {
        1 => &[("OK", 1), ("Abbrechen", 2)],
        2 => &[("Abbrechen", 3), ("Wiederholen", 4), ("Ignorieren", 5)],
        3 => &[("Ja", 6), ("Nein", 7), ("Abbrechen", 2)],
        4 => &[("Ja", 6), ("Nein", 7)],
        5 => &[("Wiederholen", 4), ("Abbrechen", 2)],
        6 => &[("Abbrechen", 2), ("Wiederholen", 10), ("Weiter", 11)],
        _ => &[("OK", 1)],
    };
    let default = ((flags >> 8 & 3) as usize).min(buttons.len() - 1);
    // Größe nach dem Text, höchstens 420 Punkte breit
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, GetStockObject(17));
    let mut area = Rect::new(0, 0, 420, 0);
    draw::DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut area, 0xc10);
    let wide = |label: &str| width(dc, &encode(label)).max(56) + 32;
    let row: i32 = buttons.iter().map(|(label, _)| wide(label) + 8).sum::<i32>() - 8;
    let size = (area.width().max(row).max(220) + 48, area.height() + 48 + FOOT);
    let icon = flags & 0xf0;
    let shift = if icon != 0 { 48 } else { 0 };
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
    let mut frame = Rect::new(0, 0, size.0 + shift, size.1.max(if icon != 0 { 80 + FOOT } else { 0 }));
    let client = frame;
    AdjustWindowRect(&mut frame, style, 0);
    let screen = Rect::new(0, 0, system::GetSystemMetrics(0), system::GetSystemMetrics(1));
    let around = state().windows.get(&owner).map_or(screen, |window| window.frame);
    let x = around.left + (around.width() - frame.width()) / 2;
    let y = around.top + (around.height() - frame.height()) / 2;
    let child = |class: &str, text: Vec<u16>, style, place, parent, menu| create(New { ex_style: 0,
        class: Name::Text(encode(class)), text, style, place, parent, menu, instance: 0, parameter: 0 });
    let place = [x.max(0), y.max(0), frame.width(), frame.height()];
    let handle = child("#32770", title, style, place, owner, 0);
    if handle == 0 {
        DeleteDC(dc);
        return 0;
    }
    SetWindowLongPtrW(handle, -4, box_proc as *const () as i64);
    let part = WS_CHILD | WS_VISIBLE;
    if icon != 0 {
        // Zeichen links: Fehler, Frage, Warnung oder Hinweis
        let sign = match icon {
            0x10 => "×",
            0x20 => "?",
            0x30 => "!",
            _ => "i",
        };
        let label = child("Static", encode(sign), part | 0x201, [24, 24, 32, 32], handle, 0);
        SetWindowLongPtrW(label, -4, sign_proc as *const () as i64);
    }
    child("Static", text, part | 0x80, [24 + shift, 24, area.width() + 2, area.height()], handle, 0);
    let mut left = client.right - 24 - row;
    let mut focus = 0;
    for (i, (label, number)) in buttons.iter().enumerate() {
        let width = wide(label);
        let place = [left, client.bottom - FOOT + 14, width, 32];
        let style = part | WS_TABSTOP | u32::from(i == default);
        let button = child("Button", encode(label), style, place, handle, *number as u64);
        focus = if i == default { button } else { focus };
        left += width + 8;
    }
    DeleteDC(dc);
    let owner = state().root(owner).map_or(0, |(root, _)| root);
    let enabled = owner != 0 && IsWindowEnabled(owner) != 0;
    if enabled {
        EnableWindow(owner, 0);
    }
    if let Some(window) = state().windows.get_mut(&handle) {
        window.focus = focus;
    }
    ShowWindow(handle, 5);
    input::SetFocus(focus);
    system::MessageBeep(icon);
    let mut message = Message::default();
    let mut result = 0;
    while IsWindow(handle) != 0 {
        result = GetWindowLongPtrW(handle, -21) as i32;
        if result != 0 {
            break;
        }
        if GetMessageW(&mut message, 0, 0, 0) <= 0 {
            PostQuitMessage(message.first as i32); // Das gehört der Schleife außen.
            break;
        }
        if IsDialogMessageW(handle, &message) == 0 {
            TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    // Erst freigeben, dann schließen, sonst käme ein anderes Programm nach vorn.
    if enabled {
        EnableWindow(owner, 1);
    }
    DestroyWindow(handle);
    if enabled {
        SetForegroundWindow(owner);
    }
    if result == 2 && buttons.len() == 1 { 1 } else { result }
}
#[bridge::callback]
unsafe extern "system" fn sign_proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    if message != WM_PAINT {
        return i64::from(button::static_proc(handle as nt::Word, message, first as nt::Word, second as nt::SignedWord));
    }
    let sign = state().windows.get(&handle).map_or(Vec::new(), |window| window.text.clone());
    let mut paint = paint::Paint::default();
    let dc = paint::BeginPaint(handle, &mut paint);
    let area = Rect::new(0, 0, 32, 32);
    let back = if sign.first() == Some(&0xd7) { theme::DANGER } else { system::accent() };
    fill(dc, &area, theme::SURFACE);
    field(dc, &area, 16, back, back);
    let font = CreateFontW(-18, 0, 0, 0, 700, 0, 0, 0, 0, 0, 0, 0, 0, core::ptr::null());
    let old = SelectObject(dc, font);
    SetBkMode(dc, 1);
    SetTextColor(dc, color(theme::ON_ACCENT));
    draw::draw(dc, &sign, area, 0x25);
    SelectObject(dc, old);
    DeleteObject(font);
    paint::EndPaint(handle, &paint);
    0
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxW(owner: u64, text: *const u16, title: *const u16, flags: u32) -> i32 {
    let title = if title.is_null() { encode("Fehler") } else { slice(title).to_vec() };
    message_box(owner, if text.is_null() { Vec::new() } else { slice(text).to_vec() }, title, flags)
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxA(owner: u64, text: *const u8, title: *const u8, flags: u32) -> i32 {
    let title = if title.is_null() { encode("Fehler") } else { wide(title) };
    message_box(owner, if text.is_null() { Vec::new() } else { wide(text) }, title, flags)
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxExW(owner: u64, text: *const u16, title: *const u16, flags: u32, _language: u16)
    -> i32 {
    MessageBoxW(owner, text, title, flags)
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxExA(owner: u64, text: *const u8, title: *const u8, flags: u32, _language: u16)
    -> i32 {
    MessageBoxA(owner, text, title, flags)
}

/// MSGBOXPARAMS: Größe, Besitzer, Programm, Text, Titel, Art, Symbol, Hilfe, Rückruf, Sprache
#[repr(C)]
pub struct BoxParameters<T> {
    size: u32,
    owner: nt::Word,
    instance: nt::Word,
    text: *const T,
    title: *const T,
    flags: u32,
    icon: nt::Word,
    help: nt::Word,
    work: nt::Word,
    language: u32,
}
/// Text oder Nummer eines Texts im Programm
unsafe fn box_text(instance: u64, name: Name) -> Vec<u16> {
    match name {
        Name::Text(text) => text,
        Name::Atom(number) => {
            let mut buffer = alloc::vec![0u16; 1024];
            let length = resource::LoadStringW(instance, number.into(), buffer.as_mut_ptr(), 1024);
            buffer.truncate(length.max(0) as usize);
            buffer
        }
    }
}
unsafe fn box_indirect(owner: u64, instance: u64, text: Name, title: Name, flags: u32) -> i32 {
    let title = if title == Name::Atom(0) { encode("Fehler") } else { box_text(instance, title) };
    // Ein eigenes Symbol zeigen wir als Hinweis.
    message_box(owner, box_text(instance, text), title, if flags & 0xf0 == 0x80 { flags & !0xf0 | 0x40 } else { flags })
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxIndirectW(parameters: *const BoxParameters<u16>) -> i32 {
    let p = &*parameters;
    box_indirect(client::sign(p.owner), client::sign(p.instance), Name::wide(p.text), Name::wide(p.title), p.flags)
}
#[bridge::export]
pub unsafe extern "system" fn MessageBoxIndirectA(parameters: *const BoxParameters<u8>) -> i32 {
    let p = &*parameters;
    box_indirect(client::sign(p.owner), client::sign(p.instance), Name::ansi(p.text), Name::ansi(p.title), p.flags)
}
