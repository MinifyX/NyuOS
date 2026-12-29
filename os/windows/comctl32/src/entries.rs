// SPDX-License-Identifier: GPL-2.0-or-later
//! Felder für eine IP-Adresse (SysIPAddress32) und ein Tastenkürzel (msctls_hotkey32)
use crate::{common::*, field::*};
use alloc::{format, string::String, vec::Vec};
use core::net::Ipv4Addr;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

/// Sagt dem Fenster darüber wie ein Eingabefeld Bescheid (EN_…).
unsafe fn command(handle: u64, code: u32) {
    SendMessageW(GetParent(handle), 0x111, u64::from(number(handle) & 0xffff | code << 16), handle as i64);
}
const CHANGED: u32 = 0x300;
const FOCUSED: u32 = 0x100;
const LEFT: u32 = 0x200;

// ---- IP-Adresse ----

/// NMIPADDRESS
#[repr(C)]
struct Entry {
    header: Header,
    field: i32,
    value: i32,
}
#[derive(Clone)]
struct Address {
    fields: [String; 4],
    ranges: [(u8, u8); 4],
    now: usize,
    /// Der ganze Teil ist markiert, die nächste Ziffer ersetzt ihn.
    marked: bool,
    font: u64,
}
static ADDRESSES: Store<Address> = Store::new();
fn address<T>(handle: u64, work: impl FnOnce(&mut Address) -> T) -> Option<T> {
    ADDRESSES.with(handle, work)
}
impl Address {
    fn text(&self) -> String {
        self.fields.each_ref().map(|field| if field.is_empty() { "0" } else { field }).join(".")
    }
}
unsafe fn part(handle: u64, at: usize) -> Rect {
    let area = size(handle);
    let wide = (area.width() - 12) / 4;
    Rect { left: 6 + at as i32 * wide, right: 6 + (at as i32 + 1) * wide, ..area }
}
unsafe fn paint_address(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (area, focus, enabled) = (size(handle), GetFocus() == handle, IsWindowEnabled(handle) != 0);
    if let Some(state) = address(handle, |address| address.clone()) {
        frame(dc, &area, 8.min(area.height() / 2), color(theme::SURFACE), focus && enabled);
        SetBkMode(dc, 1);
        let old = SelectObject(dc, state.font);
        let ink = color(if enabled { theme::INK } else { theme::FAINT });
        for (at, field) in state.fields.iter().enumerate() {
            let place = part(handle, at);
            let text: Vec<u16> = field.encode_utf16().collect();
            let [width, height] = measure(state.font, if text.is_empty() { &[0x30] } else { &text });
            let left = if text.is_empty() { (place.left + place.right) / 2 } else { (place.left + place.right - width) / 2 };
            let own = Rect::sized(left, (area.height() - height) / 2, if text.is_empty() { 0 } else { width }, height);
            let marked = focus && enabled && state.marked && at == state.now && !text.is_empty();
            if marked {
                round(dc, &Rect { left: own.left - 2, right: own.right + 1, ..own }, 4, color(crate::accent()), color(crate::accent()));
            }
            SetTextColor(dc, if marked { color(theme::ON_ACCENT) } else { ink });
            DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut { own }, 0x924);
            if focus && at == state.now {
                SetCaretPos(own.right, own.top);
            }
            if at < 3 {
                SetTextColor(dc, ink);
                DrawTextW(dc, [0x2eu16].as_ptr(), 1, &mut Rect { left: place.right - 5, right: place.right + 5, ..own }, 0x925);
            }
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
/// Meldet den Teil, wenn man ihn verlässt oder etwas getippt hat, und bringt ihn in seine Grenzen.
unsafe fn settle(handle: u64) {
    let entry = address(handle, |address| {
        let field = &mut address.fields[address.now];
        let value = field.parse::<i32>().ok().map(|value| {
            let (least, most) = address.ranges[address.now];
            value.clamp(least.into(), most.into())
        });
        if let Some(value) = value {
            *field = format!("{value}");
        }
        Entry { header: Header::default(), field: address.now as i32, value: value.unwrap_or(-1) }
    });
    let Some(mut entry) = entry else { return };
    let (at, before) = (entry.field, entry.value);
    notify(handle, -860, &mut entry);
    // Das Programm darf den Wert ändern.
    if entry.value != before && (0..=255).contains(&entry.value) {
        address(handle, |address| address.fields[at as usize] = format!("{}", entry.value));
    }
    repaint(handle);
}
unsafe fn enter(handle: u64, at: usize) {
    settle(handle);
    address(handle, |address| (address.now, address.marked) = (at.min(3), true));
    repaint(handle);
}
unsafe fn set_address(handle: u64, new: Option<Ipv4Addr>) {
    let changed = address(handle, |address| {
        let fields = new.map_or_else(Default::default, |new| new.octets().map(|part| format!("{part}")));
        (address.now, address.marked) = (0, true);
        core::mem::replace(&mut address.fields, fields.clone()) != fields
    });
    repaint(handle);
    if changed == Some(true) {
        command(handle, CHANGED);
    }
}
unsafe fn digit(handle: u64, unit: u16) {
    let c = char::from_u32(unit.into()).unwrap_or(' ');
    match c {
        '0'..='9' => {
            let next = address(handle, |address| {
                let field = &mut address.fields[address.now];
                if address.marked || field.len() >= 3 {
                    field.clear();
                }
                address.marked = false;
                field.push(c);
                // Nach drei Ziffern geht es wie bei Windows von selbst weiter.
                (field.len() == 3).then_some(address.now + 1)
            }).flatten();
            repaint(handle);
            command(handle, CHANGED);
            if let Some(next) = next {
                if next < 4 { enter(handle, next) } else { settle(handle) }
            }
        }
        '.' | ' ' => {
            if let Some(next) = address(handle, |address| (!address.fields[address.now].is_empty() && address.now < 3 && !address.marked)
                .then_some(address.now + 1)).flatten() {
                enter(handle, next);
            }
        }
        '\u{8}' => {
            let (changed, back) = address(handle, |address| {
                let field = &mut address.fields[address.now];
                let had = !field.is_empty();
                if core::mem::take(&mut address.marked) { field.clear() } else { field.pop(); }
                (had, (!had && address.now > 0).then(|| address.now - 1))
            }).unwrap_or((false, None));
            repaint(handle);
            if changed {
                command(handle, CHANGED);
            }
            if let Some(back) = back {
                enter(handle, back);
            }
        }
        '\u{3}' => copy(&address(handle, |address| address.text()).unwrap_or_default(), handle),
        '\u{16}' => {
            // Nur eine ganze Adresse, sonst bleibt alles, wie es ist.
            if let Some(new) = pasted(handle).and_then(|text| text.trim().parse().ok()) {
                set_address(handle, Some(new));
            }
        }
        _ => {}
    }
}
const UNICODE: u32 = 13;
unsafe fn copy(text: &str, handle: u64) {
    let text = wide(text);
    if OpenClipboard(handle) == 0 {
        return;
    }
    EmptyClipboard();
    let block = GlobalAlloc(2, 2 * text.len());
    if block != 0 {
        core::ptr::copy_nonoverlapping(text.as_ptr(), GlobalLock(block).cast(), text.len());
        GlobalUnlock(block);
        SetClipboardData(UNICODE, block);
    }
    CloseClipboard();
}
unsafe fn pasted(handle: u64) -> Option<String> {
    if IsClipboardFormatAvailable(UNICODE) == 0 || OpenClipboard(handle) == 0 {
        return None;
    }
    let block = GetClipboardData(UNICODE);
    let text = (block != 0).then(|| {
        let units = core::slice::from_raw_parts(GlobalLock(block).cast::<u16>(), GlobalSize(block) / 2);
        let text = char::decode_utf16(units.iter().copied().take_while(|&unit| unit != 0).take(40)).map(|c| c.unwrap_or('?')).collect();
        GlobalUnlock(block);
        text
    });
    CloseClipboard();
    text
}
#[bridge::callback]
pub unsafe extern "system" fn ip(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            ADDRESSES.add(handle, Address { fields: Default::default(), ranges: [(0, 255); 4], now: 0, marked: true, font: GetStockObject(17) });
            drop_border(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            ADDRESSES.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint_address(handle),
        0x14 => return 1,
        5 | 0xa => repaint(handle),
        7 => {
            let height = measure(address(handle, |address| address.font).unwrap_or(0), &[0x30])[1];
            CreateCaret(handle, 0, 1, height);
            address(handle, |address| (address.now, address.marked) = (address.now, true));
            repaint(handle);
            ShowCaret(handle);
            command(handle, FOCUSED);
        }
        8 => {
            DestroyCaret();
            settle(handle);
            command(handle, LEFT);
        }
        0x30 => {
            address(handle, |address| address.font = if first == 0 { GetStockObject(17) } else { first });
            repaint(handle);
        }
        0x31 => return address(handle, |address| address.font as i64).unwrap_or(0),
        0xd | 0xe => {
            let text: Vec<u16> = address(handle, |address| address.text()).unwrap_or_default().encode_utf16().collect();
            return if message == 0xe { text.len() as i64 } else { write_text(&text, second as u64, first as usize, true) as i64 };
        }
        0xc => {
            let text: String = char::decode_utf16(read_text(second as u64, true)).map(|c| c.unwrap_or('?')).collect();
            let new = text.trim().parse().ok();
            if new.is_none() && !text.is_empty() {
                return 0;
            }
            set_address(handle, new);
            return 1;
        }
        0x87 => return 0x81,
        0x100 => {
            let Some((now, marked)) = address(handle, |address| (address.now, address.marked)) else { return 0 };
            match first {
                0x25 | 0x26 if now > 0 => enter(handle, now - 1),
                0x27 | 0x28 if now < 3 => enter(handle, now + 1),
                0x24 => enter(handle, 0),
                0x23 => enter(handle, 3),
                0x2e if marked => digit(handle, 8),
                _ => {}
            }
        }
        0x102 => digit(handle, first as u16),
        0x201 | 0x203 => {
            SetFocus(handle);
            let at = (0..4).find(|&at| low(second) < part(handle, at).right).unwrap_or(3);
            enter(handle, at);
        }
        0x20 if first == handle && second as u16 == 1 => {
            SetCursor(LoadCursorW(0, 32513 as *const u16));
            return 1;
        }
        // IPM_…
        0x464 => set_address(handle, None),
        0x465 => set_address(handle, Some(Ipv4Addr::from(second as u32))),
        0x466 => {
            let Some(fields) = address(handle, |address| address.fields.clone()) else { return 0 };
            let parts = fields.each_ref().map(|field| field.parse::<u32>().unwrap_or(0).min(255));
            if second != 0 {
                (second as *mut u32).write(parts.iter().fold(0, |all, part| all << 8 | part));
            }
            return fields.iter().filter(|field| !field.is_empty()).count() as i64;
        }
        0x467 => {
            let (least, most) = (second as u8, (second >> 8) as u8);
            if first > 3 || least > most {
                return 0;
            }
            address(handle, |address| address.ranges[first as usize] = (least, most));
            return 1;
        }
        // Außerhalb kommt der erste leere Teil dran.
        0x468 => {
            let empty = address(handle, |address| address.fields.iter().position(String::is_empty)).flatten().unwrap_or(0);
            enter(handle, if first < 4 { first as usize } else { empty });
            SetFocus(handle);
        }
        0x469 => return address(handle, |address| address.fields.iter().all(String::is_empty).into()).unwrap_or(1),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}

// ---- Tastenkürzel ----

const SHIFT: u8 = 1;
const CONTROL: u8 = 2;
const ALT: u8 = 4;
const EXTENDED: u8 = 8;

#[derive(Default)]
struct Shortcut {
    key: u8,
    with: u8,
    /// Welche Kombinationen nicht gehen (HKCOMB_…) und was dann dazukommt
    refused: u32,
    instead: u8,
    /// Gerade hält jemand nur Umschalt, Strg oder Alt.
    held: bool,
    font: u64,
}
static SHORTCUTS: Store<Shortcut> = Store::new();
fn shortcut<T>(handle: u64, work: impl FnOnce(&mut Shortcut) -> T) -> Option<T> {
    SHORTCUTS.with(handle, work)
}
unsafe fn shortcut_text(handle: u64) -> Vec<u16> {
    let Some((key, with)) = shortcut(handle, |shortcut| (shortcut.key, shortcut.with)) else { return Vec::new() };
    let mut text = Vec::new();
    for (bit, name) in [(CONTROL, "Strg + "), (SHIFT, "Umschalt + "), (ALT, "Alt + ")] {
        if with & bit != 0 {
            text.extend(name.encode_utf16());
        }
    }
    if key == 0 {
        if text.is_empty() {
            text.extend("Keine".encode_utf16());
        }
        return text;
    }
    let details = MapVirtualKeyW(key.into(), 0) << 16 | u32::from(with & EXTENDED != 0) << 24;
    let mut buffer = [0u16; 40];
    let length = GetKeyNameTextW(details as i32, buffer.as_mut_ptr(), 40);
    text.extend(&buffer[..length.max(0) as usize]);
    text
}
unsafe fn paint_shortcut(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (area, focus, enabled) = (size(handle), GetFocus() == handle, IsWindowEnabled(handle) != 0);
    let text = shortcut_text(handle);
    if let Some((font, empty)) = shortcut(handle, |shortcut| (shortcut.font, shortcut.key == 0 && shortcut.with == 0)) {
        frame(dc, &area, 8.min(area.height() / 2), color(theme::SURFACE), focus && enabled);
        SetBkMode(dc, 1);
        let old = SelectObject(dc, font);
        SetTextColor(dc, color(if !enabled { theme::FAINT } else if empty { theme::MUTED } else { theme::INK }));
        DrawTextW(dc, text.as_ptr(), text.len() as i32, &mut Rect { left: 10, right: area.right - 6, ..area }, 0x8824);
        if focus {
            let [width, height] = measure(font, &text);
            SetCaretPos(10 + if empty { 0 } else { width }, (area.height() - height) / 2);
        }
        SelectObject(dc, old);
    }
    EndPaint(handle, &info);
}
unsafe fn set_shortcut(handle: u64, key: u8, with: u8, held: bool) {
    let changed = shortcut(handle, |shortcut| {
        let old = (shortcut.key, shortcut.with);
        (shortcut.key, shortcut.with, shortcut.held) = (key, with, held);
        old != (key, with)
    });
    repaint(handle);
    if changed == Some(true) {
        command(handle, CHANGED);
    }
}
unsafe fn pressed(handle: u64, key: u8, extended: bool) {
    let down = |key: i32| GetKeyState(key) < 0;
    let mut with = u8::from(down(0x10)) * SHIFT | u8::from(down(0x11)) * CONTROL | u8::from(down(0x12)) * ALT;
    match key {
        0x10..=0x12 => return set_shortcut(handle, 0, with, true),
        // Allein löschen diese Tasten das Kürzel.
        8 | 0x1b | 0x20 | 0x2e if with == 0 => return set_shortcut(handle, 0, 0, false),
        9 | 13 | 0x5b | 0x5c => return,
        _ => {}
    }
    let Some((refused, instead)) = shortcut(handle, |shortcut| (shortcut.refused, shortcut.instead)) else { return };
    // Reihenfolge der Bits: keine, Umschalt, Strg, Alt, dann die Paare und alle drei
    let which = match with {
        0 => 0,
        SHIFT => 1,
        CONTROL => 2,
        ALT => 3,
        3 => 4,
        5 => 5,
        6 => 6,
        _ => 7,
    };
    if refused >> which & 1 != 0 {
        with = instead & 7;
    }
    set_shortcut(handle, key, with | u8::from(extended) * EXTENDED, false);
}
#[bridge::callback]
pub unsafe extern "system" fn hotkey(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            SHORTCUTS.add(handle, Shortcut { font: GetStockObject(17), ..Shortcut::default() });
            drop_border(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            SHORTCUTS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint_shortcut(handle),
        0x14 => return 1,
        5 | 0xa => repaint(handle),
        7 => {
            let height = measure(shortcut(handle, |shortcut| shortcut.font).unwrap_or(0), &[0x30])[1];
            CreateCaret(handle, 0, 1, height);
            repaint(handle);
            ShowCaret(handle);
        }
        8 => {
            DestroyCaret();
            if shortcut(handle, |shortcut| shortcut.held) == Some(true) {
                set_shortcut(handle, 0, 0, false);
            }
            repaint(handle);
        }
        0x30 => {
            shortcut(handle, |shortcut| shortcut.font = if first == 0 { GetStockObject(17) } else { first });
            repaint(handle);
        }
        0x31 => return shortcut(handle, |shortcut| shortcut.font as i64).unwrap_or(0),
        0xd | 0xe => {
            let text = shortcut_text(handle);
            return if message == 0xe { text.len() as i64 } else { write_text(&text, second as u64, first as usize, true) as i64 };
        }
        0x87 => return 0x81,
        0x100 | 0x104 => pressed(handle, first as u8, second >> 24 & 1 != 0),
        // Losgelassen, ohne dass eine richtige Taste dazukam
        0x101 | 0x105 if matches!(first, 0x10..=0x12) => {
            if shortcut(handle, |shortcut| shortcut.held) == Some(true) {
                pressed(handle, first as u8, false);
                if shortcut(handle, |shortcut| shortcut.with) == Some(0) {
                    shortcut(handle, |shortcut| shortcut.held = false);
                }
            }
        }
        0x102 | 0x106 => {}
        0x201 => drop(SetFocus(handle)),
        // HKM_SETHOTKEY, HKM_GETHOTKEY, HKM_SETRULES
        0x401 => {
            shortcut(handle, |shortcut| (shortcut.key, shortcut.with, shortcut.held) = (first as u8, (first >> 8) as u8 & 15, false));
            repaint(handle);
        }
        0x402 => return shortcut(handle, |shortcut| i64::from(shortcut.key) | i64::from(shortcut.with) << 8).unwrap_or(0),
        0x403 => drop(shortcut(handle, |shortcut| (shortcut.refused, shortcut.instead) = (first as u32, second as u8))),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
