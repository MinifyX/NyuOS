// SPDX-License-Identifier: GPL-2.0-or-later
//! Funktionen von früher, die kaum noch ein Programm braucht. Verhalten auf echtem Windows gemessen (`pruefung/src/bygone.txt`).
use crate::{gdi::{width, SetRectRgn}, image::word, menu::Key, *};
use core::ptr::copy_nonoverlapping;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GlobalAlloc(flags: u32, size: nt::Word) -> u64;
    fn GlobalLock(memory: u64) -> *mut nt::Word;
    fn GlobalUnlock(memory: u64) -> i32;
    fn GlobalFree(memory: u64) -> u64;
}

// Auch die alte Konsolenschrift ist hier UTF-8, zwischen "A" und "Oem" gibt es nichts umzurechnen.
#[bridge::export]
pub unsafe extern "system" fn CharToOemW(from: *const u16, to: *mut u8) -> i32 {
    let mut text = narrow(slice(from));
    text.push(0);
    copy_nonoverlapping(text.as_ptr(), to, text.len());
    1
}
#[bridge::export]
pub unsafe extern "system" fn OemToCharW(from: *const u8, to: *mut u16) -> i32 {
    let text = zero(wide(from));
    copy_nonoverlapping(text.as_ptr(), to, text.len());
    1
}
/// Der Platz reicht nur für `count` Zeichen, mehr kommt nie hinein.
#[bridge::export]
pub unsafe extern "system" fn CharToOemBuffW(from: *const u16, to: *mut u8, count: u32) -> i32 {
    let text = narrow(core::slice::from_raw_parts(from, count as usize));
    copy_nonoverlapping(text.as_ptr(), to, text.len().min(count as usize));
    1
}
#[bridge::export]
pub unsafe extern "system" fn OemToCharBuffW(from: *const u8, to: *mut u16, count: u32) -> i32 {
    let text: Vec<u16> = utf16(from_ansi(core::slice::from_raw_parts(from, count as usize))).collect();
    copy_nonoverlapping(text.as_ptr(), to, text.len().min(count as usize));
    1
}
#[bridge::export]
pub unsafe extern "system" fn CharToOemBuffA(from: *const u8, to: *mut u8, count: u32) -> i32 {
    core::ptr::copy(from, to, count as usize);
    1
}
#[bridge::export]
pub unsafe extern "system" fn OemToCharBuffA(from: *const u8, to: *mut u8, count: u32) -> i32 {
    CharToOemBuffA(from, to, count)
}

const ERROR_INVALID_INDEX: u32 = 1413;
/// Eigene Bytes des Fensters. Dazu gehen nur Stil (schreiben) und eigene Zahl.
fn word_place(window: u64, index: i32, writing: bool) -> Option<usize> {
    let state = state();
    let Some(window) = state.windows.get(&window) else {
        fail(ERROR_INVALID_WINDOW);
        return None;
    };
    let fits = match index {
        0.. => index as usize + 2 <= window.extra.len(),
        _ => index == -21 || writing && index == -16,
    };
    if !fits {
        fail(ERROR_INVALID_INDEX);
    }
    fits.then_some(index.max(0) as usize)
}
#[bridge::export]
pub extern "system" fn GetWindowWord(window: u64, index: i32) -> u16 {
    let Some(place) = word_place(window, index, false) else { return 0 };
    let state = state();
    let Some(window) = state.windows.get(&window) else { return 0 };
    if index < 0 { window.user as u16 } else { u16::from_le_bytes([window.extra[place], window.extra[place + 1]]) }
}
#[bridge::export]
pub extern "system" fn SetWindowWord(handle: u64, index: i32, value: u16) -> u16 {
    let Some(place) = word_place(handle, index, true) else { return 0 };
    if index == -16 {
        let old = window::GetWindowLongW(handle, index);
        return window::SetWindowLongW(handle, index, old & !0xffff | i32::from(value)) as u16;
    }
    let old = GetWindowWord(handle, index);
    let mut state = state();
    let Some(window) = state.windows.get_mut(&handle) else { return 0 };
    match index {
        0.. => window.extra[place..place + 2].copy_from_slice(&value.to_le_bytes()),
        _ => window.user = window.user & !0xffff | i64::from(value),
    }
    old
}
/// Nur eigene Bytes der Klasse, ihre Nummer lässt sich nicht ändern.
#[bridge::export]
pub unsafe extern "system" fn SetClassWord(window: u64, index: i32, value: u16) -> u16 {
    if index < 0 && state().windows.contains_key(&window) {
        return fail(ERROR_INVALID_INDEX) as u16;
    }
    class::set_class_value(window, index, value.into(), 2) as u16
}
#[bridge::export]
pub unsafe extern "system" fn RealGetWindowClassW(window: u64, buffer: *mut u16, size: u32) -> u32 {
    class::GetClassNameW(window, buffer, size.min(i32::MAX as u32) as i32) as u32
}
#[bridge::export]
pub unsafe extern "system" fn RealGetWindowClassA(window: u64, buffer: *mut u8, size: u32) -> u32 {
    class::GetClassNameA(window, buffer, size.min(i32::MAX as u32) as i32) as u32
}

/// `from` ohne `other`, wenn dabei ein Rechteck übrig bleibt
#[bridge::export]
pub unsafe extern "system" fn SubtractRect(target: *mut Rect, from: *const Rect, other: *const Rect) -> i32 {
    let (mut left, other) = (from.read(), other.read());
    if left.is_empty() {
        target.write(left);
        return 0;
    }
    let cut = left.meet(&other);
    if !cut.is_empty() {
        let (wide, high) = ((cut.left, cut.right) == (left.left, left.right), (cut.top, cut.bottom) == (left.top, left.bottom));
        if wide && high {
            left = Rect::new(0, 0, 0, 0);
        } else if high && cut.left == left.left {
            left.left = cut.right;
        } else if high && cut.right == left.right {
            left.right = cut.left;
        } else if wide && cut.top == left.top {
            left.top = cut.bottom;
        } else if wide && cut.bottom == left.bottom {
            left.bottom = cut.top;
        }
    }
    target.write(left);
    (!left.is_empty()).into()
}

const DDE_EXECUTE: u32 = 0x3e8;
/// Bei diesen Nachrichten passen die zwei Werte nicht in einen und liegen in eigenem Speicher: WM_DDE_ADVISE, ACK, DATA, POKE
fn is_boxed(message: u32) -> bool {
    matches!(message, 0x3e2 | 0x3e4 | 0x3e5 | 0x3e7)
}
unsafe fn boxed(memory: u64) -> Option<[nt::Word; 2]> {
    let place = GlobalLock(memory);
    if place.is_null() {
        return None;
    }
    let values = [place.read(), place.add(1).read()];
    GlobalUnlock(memory);
    Some(values)
}
#[bridge::export]
pub unsafe extern "system" fn PackDDElParam(message: u32, low: nt::Word, high: nt::Word) -> i64 {
    if message == DDE_EXECUTE {
        return client::sign(high) as i64;
    }
    if !is_boxed(message) {
        return i64::from(low as u32 & 0xffff | (high as u32) << 16);
    }
    let memory = GlobalAlloc(2, 2 * size_of::<nt::Word>() as nt::Word);
    let place = if memory == 0 { core::ptr::null_mut() } else { GlobalLock(memory) };
    if place.is_null() {
        return 0;
    }
    place.write(low);
    place.add(1).write(high);
    GlobalUnlock(memory);
    memory as i64
}
#[bridge::export]
pub unsafe extern "system" fn UnpackDDElParam(message: u32, packed: i64, low: *mut nt::Word, high: *mut nt::Word) -> i32 {
    let values = if message == DDE_EXECUTE {
        Some([0, packed as nt::Word])
    } else if is_boxed(message) {
        boxed(packed as u64)
    } else {
        Some([packed as nt::Word & 0xffff, packed as nt::Word >> 16 & 0xffff])
    };
    let [first, second] = values.unwrap_or_default();
    if !low.is_null() {
        low.write(first);
    }
    if !high.is_null() {
        high.write(second);
    }
    values.is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn FreeDDElParam(message: u32, packed: i64) -> i32 {
    (!is_boxed(message) || GlobalFree(packed as u64) == 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn ReuseDDElParam(packed: i64, old: u32, new: u32, low: nt::Word, high: nt::Word) -> i64 {
    if is_boxed(old) && is_boxed(new) {
        let place = GlobalLock(packed as u64);
        if place.is_null() {
            return 0;
        }
        place.write(low);
        place.add(1).write(high);
        GlobalUnlock(packed as u64);
        return packed;
    }
    FreeDDElParam(old, packed);
    PackDDElParam(new, low, high)
}

/// Die Nummer des Bildes, das am besten passt. Vorn im Verzeichnis: 0, Art, Anzahl, dann je 14 Bytes.
#[bridge::export]
pub unsafe extern "system" fn LookupIconIdFromDirectoryEx(bytes: *const u8, icon: i32, width: i32, height: i32, flags: u32) -> i32 {
    let count = usize::from(bytes.add(4).cast::<u16>().read_unaligned());
    let entries = core::slice::from_raw_parts(bytes.add(6), 14 * count);
    let wanted = |size: i32| if size == 0 && flags & 0x40 != 0 { 32 } else { size };
    let far = |entry: &[u8]| {
        // Bei Zeigern stehen dort 16 Bit, und die Höhe zählt die Maske mit.
        let (across, down) = if icon != 0 {
            ((i32::from(entry[0]) + 255) % 256 + 1, (i32::from(entry[1]) + 255) % 256 + 1)
        } else {
            (word(entry, 0).unwrap_or(0) as i32, word(entry, 2).unwrap_or(0) as i32 / 2)
        };
        let bits = word(entry, 6).unwrap_or(0);
        ((across - wanted(width)).unsigned_abs() + (down - wanted(height)).unsigned_abs(), -across, u32::MAX - bits)
    };
    entries.chunks_exact(14).min_by_key(|entry| far(entry)).and_then(|entry| word(entry, 12)).unwrap_or(0) as i32
}
#[bridge::export]
pub unsafe extern "system" fn LookupIconIdFromDirectory(bytes: *const u8, icon: i32) -> i32 {
    LookupIconIdFromDirectoryEx(bytes, icon, 0, 0, 0)
}

#[bridge::export]
pub unsafe extern "system" fn CopyAcceleratorTableA(table: u64, target: *mut Key, count: i32) -> i32 {
    menu::CopyAcceleratorTableW(table, target, count)
}
#[bridge::export]
pub unsafe extern "system" fn DrawTextExA(dc: u64, text: *mut u8, count: i32, rect: *mut Rect, flags: u32, more: *mut [u32; 5]) -> i32 {
    let text = if count < 0 { slice(text) } else { core::slice::from_raw_parts(text, count as usize) };
    let mut text: Vec<u16> = utf16(from_ansi(text)).collect();
    about::DrawTextExW(dc, text.as_mut_ptr(), text.len() as i32, rect, flags, more)
}
/// Welcher Eintrag liegt unter diesem Punkt des Bildschirms? -1 = keiner
#[bridge::export]
pub unsafe extern "system" fn MenuItemFromPoint(window: u64, menu: u64, point: Point) -> i32 {
    let mut area = Rect::new(0, 0, 0, 0);
    let count = menu::GetMenuItemCount(menu);
    (0..count).find(|&item| menu::GetMenuItemRect(window, menu, item as u32, &mut area) != 0 && area.contains(point.x, point.y)).unwrap_or(-1)
}
#[bridge::export]
pub extern "system" fn GetClipboardViewer() -> u64 {
    clipboard::viewer()
}
/// Der Inhalt wird neu gezeichnet statt verschoben, deshalb ist danach die ganze Fläche ungültig.
#[bridge::export]
pub unsafe extern "system" fn ScrollWindowEx(window: u64, x: i32, y: i32, area: *const Rect, clip: *const Rect, region: u64,
    changed: *mut Rect, flags: u32) -> i32 {
    const CHILDREN: u32 = 1;
    const SIMPLE: i32 = 2;
    let Some(whole) = state().windows.get(&window).map(|window| window.size()) else { return fail(ERROR_INVALID_WINDOW) };
    if area.is_null() && flags & CHILDREN != 0 {
        paint::ScrollWindow(window, x, y, area, clip);
    } else {
        paint::InvalidateRect(window, area, 1);
    }
    let part = if area.is_null() { whole } else { whole.meet(&*area) };
    if region != 0 {
        SetRectRgn(region, part.left, part.top, part.right, part.bottom);
    }
    if !changed.is_null() {
        changed.write(part);
    }
    SIMPLE
}

/// Mit Tabulatoren: `stops` in Punkten, bei genau einem der Abstand für alle, ohne je acht Zeichen
unsafe fn tabbed(dc: u64, text: &[u16], stops: &[i32]) -> u32 {
    let step = match stops {
        [] => 8 * width(dc, &encode("x")),
        [one] => *one,
        _ => 0,
    }.max(0);
    let mut at = 0;
    for (number, part) in text.split(|&unit| unit == 9).enumerate() {
        if number > 0 {
            at = match stops.iter().find(|&&stop| stops.len() > 1 && stop > at) {
                Some(&stop) => stop,
                None if step > 0 => (at / step + 1) * step,
                None => at + 8 * width(dc, &encode("x")),
            };
        }
        at += width(dc, part);
    }
    at as u32 & 0xffff | (gdi::line_height(dc) as u32) << 16
}
unsafe fn places<'a>(count: i32, stops: *const i32) -> &'a [i32] {
    if stops.is_null() || count <= 0 { &[] } else { core::slice::from_raw_parts(stops, count as usize) }
}
#[bridge::export]
pub unsafe extern "system" fn GetTabbedTextExtentW(dc: u64, text: *const u16, count: i32, stops: i32, place: *const i32) -> u32 {
    tabbed(dc, core::slice::from_raw_parts(text, count.max(0) as usize), places(stops, place))
}
#[bridge::export]
pub unsafe extern "system" fn GetTabbedTextExtentA(dc: u64, text: *const u8, count: i32, stops: i32, place: *const i32) -> u32 {
    let text: Vec<u16> = utf16(from_ansi(core::slice::from_raw_parts(text, count.max(0) as usize))).collect();
    tabbed(dc, &text, places(stops, place))
}
