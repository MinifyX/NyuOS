// SPDX-License-Identifier: GPL-2.0-or-later
//! Was alle Steuerelemente brauchen: ihre Daten, Texte in beiden Zeichenarten und Meldungen an
//! das Fenster darüber (WM_NOTIFY).
use alloc::{collections::BTreeMap, vec::Vec};
use base::text::{from_utf16, from_ansi, slice, utf16, utf8};
use client::Mutex;
use grafik::Rect;
use gui::*;

/// Daten aller Fenster einer Klasse. Sie sind nie gesperrt, während ein Programm eine Nachricht
/// bekommt: `work` schickt keine.
pub struct Store<T>(Mutex<BTreeMap<u64, T>>);
impl<T> Store<T> {
    pub const fn new() -> Self {
        Store(Mutex::new(BTreeMap::new()))
    }
    pub fn with<R>(&self, handle: u64, work: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.0.lock().get_mut(&handle).map(work)
    }
    pub fn add(&self, handle: u64, value: T) {
        self.0.lock().insert(handle, value);
    }
    pub fn remove(&self, handle: u64) -> Option<T> {
        self.0.lock().remove(&handle)
    }
}

/// Beim Text: Das Programm wird gefragt.
pub const ASK: u64 = u64::MAX;
pub unsafe fn read_text(text: u64, wide: bool) -> Vec<u16> {
    match (text, wide) {
        (0 | ASK, _) => Vec::new(),
        (_, true) => slice(text as *const u16).to_vec(),
        (_, false) => utf16(from_ansi(slice(text as *const u8))).collect(),
    }
}
/// Schreibt höchstens `size` Zeichen, die 0 am Ende zählt mit. Liefert, wie viele es ohne sie sind.
pub unsafe fn write_text(text: &[u16], target: u64, size: usize, wide: bool) -> usize {
    if target == 0 || size == 0 {
        return 0;
    }
    if wide {
        let count = text.len().min(size - 1);
        core::ptr::copy_nonoverlapping(text.as_ptr(), target as *mut u16, count);
        (target as *mut u16).add(count).write(0);
        return count;
    }
    let text: Vec<u8> = utf8(from_utf16(text)).collect();
    // Nicht mitten in einem Zeichen aufhören
    let mut count = text.len().min(size - 1);
    while count > 0 && count < text.len() && text[count] & 0xc0 == 0x80 {
        count -= 1;
    }
    core::ptr::copy_nonoverlapping(text.as_ptr(), target as *mut u8, count);
    (target as *mut u8).add(count).write(0);
    count
}
/// Länge eines Texts, wie das Programm ihn zählt
pub fn text_length(text: &[u16], wide: bool) -> usize {
    if wide { text.len() } else { utf8(from_utf16(text)).count() }
}
pub fn lower(unit: u16) -> impl Iterator<Item = u16> {
    utf16(char::from_u32(unit.into()).unwrap_or('\u{fffd}').to_lowercase())
}
/// Ändert die Höhe des Inhalts, der Rahmen kommt dazu. Ohne `place` bleibt der Rest, sonst sind das
/// Stelle und Breite des ganzen Fensters.
pub unsafe fn set_height(handle: u64, height: i32, place: Option<(i32, i32, i32)>) {
    let (mut outside, inside) = (Rect::default(), size(handle));
    GetWindowRect(handle, &mut outside);
    let height = height + outside.height() - inside.bottom;
    let (x, y, width) = place.unwrap_or((0, 0, outside.width()));
    if height != outside.height() || place.is_some() {
        SetWindowPos(handle, 0, x, y, width, height, if place.is_some() { 0x14 } else { 0x16 });
    }
}
/// Setzt nur die Bits aus `mask` und liefert den alten Wert.
pub fn replace_bits(place: &mut u32, new: u32, mask: u32) -> u32 {
    let old = *place;
    *place = old & !mask | new & mask;
    old
}
/// Nummer des Steuerelements in seinem Fenster
pub unsafe fn number(handle: u64) -> u32 {
    GetWindowLongPtrW(handle, -12) as u32
}

const WM_NOTIFY: u32 = 0x4e;
const WM_NOTIFYFORMAT: u32 = 0x55;

/// NMHDR
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Header {
    window: nt::Word,
    number: nt::Word,
    code: i32,
}
impl Header {
    /// Kopf für ein Fenster ohne eigene Nummer
    pub fn from(window: u64, code: i32) -> Self {
        Header { window: window as nt::Word, number: 0, code }
    }
    /// Kopf für einen Teil, der seine Nummer selbst festlegt
    pub fn about_part(window: u64, number: u64, code: i32) -> Self {
        Header { window: window as nt::Word, number: number as nt::Word, code }
    }
    pub fn set_code(&mut self, code: i32) {
        self.code = code;
    }
    /// Absender und Meldung
    pub fn about(&self) -> (u64, i32) {
        (client::sign(self.window), self.code)
    }
}
/// Will das Fenster darüber Texte in UTF-16?
pub unsafe fn wants_wide(handle: u64) -> bool {
    let parent = GetParent(handle);
    match SendMessageW(parent, WM_NOTIFYFORMAT, handle, 3) {
        1 => false,
        2 => true,
        _ => IsWindowUnicode(parent) != 0,
    }
}
/// `entry` beginnt mit einem `Header`, der hier ausgefüllt wird.
pub unsafe fn notify<T>(handle: u64, code: i32, entry: &mut T) -> i64 {
    let number = GetWindowLongPtrW(handle, -12) as u32;
    (entry as *mut T).cast::<Header>().write(Header { window: handle as nt::Word, number: number.into(), code });
    SendMessageW(GetParent(handle), WM_NOTIFY, number.into(), entry as *mut T as i64)
}
/// Nur der Kopf, etwa für NM_CLICK
pub unsafe fn simple(handle: u64, code: i32) -> i64 {
    notify(handle, code, &mut Header::default())
}
