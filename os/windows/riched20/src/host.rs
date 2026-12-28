// SPDX-License-Identifier: GPL-2.0-or-later
//! Wo ein Feld steckt: in einem Fenster, oder ohne eigenes in einem Programm (`ITextHost`).
//!
//! Felder ohne Fenster haben eine Nummer, die kein Fenster haben kann. Für alle anderen rufen die Funktionen hier
//! einfach Windows. Die Methoden eines Programms laufen nie, während Daten gesperrt sind.
use crate::control::with;
use alloc::collections::BTreeMap;
use client::Mutex;
use com::{guid, query, release, Guid};
use grafik::{Point, Rect};
use gui::*;

const MARK: u64 = 1 << 63;
const HOST2: Guid = guid(0x13e6_70f5, 0x1a5a, 0x11cf, [0xab, 0xeb, 0, 0xaa, 0, 0xb6, 0x5e, 0xa1]);

// Eigenschaften eines Felds (TXTBIT_)
pub const RICH: u32 = 1;
pub const MULTI: u32 = 2;
pub const READONLY: u32 = 4;
pub const PASSWORD: u32 = 0x10;
pub const HIDE_SELECTION: u32 = 0x20;
pub const UPRIGHT: u32 = 0x100;
pub const WRAP: u32 = 0x400;
pub const BEEP: u32 = 0x800;

/// Ein Rollbalken, wie das Programm ihn kennt: zu sehen, Länge, Stelle
type Bar = (bool, i32, i32);
/// Zustand eines Felds ohne Fenster
pub struct State {
    /// `ITextHost`. Er gehört dem Programm und wird wie bei Windows nicht festgehalten.
    host: u64,
    pub focus: bool,
    pub capture: bool,
    pub bits: u32,
    pub opaque: bool,
    /// Das Feld kennt die Nachricht nicht.
    pub foreign: bool,
    bars: [Bar; 2],
}
static HOSTS: Mutex<BTreeMap<u64, State>> = Mutex::new(BTreeMap::new());

pub fn hosted(handle: u64) -> bool {
    handle & MARK != 0
}
/// Nummer für ein neues Feld. `object` unterscheidet es von allen anderen.
pub fn add(object: u64, host: u64, bits: u32) -> u64 {
    let handle = object | MARK;
    HOSTS.lock().insert(handle, State { host, focus: false, capture: false, bits, opaque: true, foreign: false, bars: [(false, 0, 0); 2] });
    handle
}
pub fn remove(handle: u64) {
    HOSTS.lock().remove(&handle);
}
pub fn state<R>(handle: u64, work: impl FnOnce(&mut State) -> R) -> Option<R> {
    HOSTS.lock().get_mut(&handle).map(work)
}
/// Ruft eine Methode des Programms, solange es das Feld gibt.
macro_rules! ask {
    ($handle:expr, $number:literal, fn($($kind:ty),*) -> $result:ty, $($value:expr),*) => {
        state($handle, |state| state.host).map(|host| {
            bridge::call!(com::address(host, $number); unsafe extern "thiscall" fn(u64 $(, $kind)*) -> $result; host $(, $value)*)
        })
    };
}
/// Fragt nach einem Wert. `None`: Das Programm hat keinen.
unsafe fn value<T: Copy + Default>(handle: u64, number: usize) -> Option<T> {
    let host = state(handle, |state| state.host)?;
    let mut value = T::default();
    let answer = bridge::call!(com::address(host, number); unsafe extern "thiscall" fn(u64, *mut T) -> u32; host, &mut value);
    (answer == com::OK).then_some(value)
}
pub unsafe fn client(handle: u64) -> Option<Rect> {
    value(handle, 24)
}
/// Ränder in Hundertsteln eines Millimeters
pub unsafe fn inset(handle: u64) -> Rect {
    value(handle, 25).unwrap_or_default()
}
/// CHARFORMATW und PARAFORMAT gehören dem Programm.
pub unsafe fn char_format(handle: u64) -> Option<u64> {
    value(handle, 26).filter(|&place| place != 0)
}
pub unsafe fn para_format(handle: u64) -> Option<u64> {
    value(handle, 27).filter(|&place| place != 0)
}
pub unsafe fn opaque(handle: u64) -> bool {
    value::<u32>(handle, 29) != Some(0)
}
pub unsafe fn most(handle: u64) -> Option<u32> {
    value(handle, 30)
}
pub unsafe fn bars(handle: u64) -> u32 {
    value(handle, 31).unwrap_or(0)
}
pub unsafe fn password(handle: u64) -> Option<u16> {
    value(handle, 32)
}
pub unsafe fn bits(handle: u64, mask: u32) -> u32 {
    let mut bits = 0u32;
    ask!(handle, 37, fn(u32, *mut u32) -> u32, mask, &mut bits);
    bits & mask
}
pub unsafe fn system_color(handle: u64, index: i32) -> u32 {
    ask!(handle, 28, fn(i32) -> u32, index).unwrap_or(0)
}
/// Meldung an das Programm. 0 heißt einverstanden.
pub unsafe fn tell(handle: u64, code: u32, data: u64) -> i64 {
    ask!(handle, 38, fn(u32, u64) -> u32, code, data).unwrap_or(0).into()
}

pub unsafe fn size(handle: u64) -> Rect {
    if hosted(handle) { with(handle, |control| control.size).unwrap_or_default() } else { gui::size(handle) }
}
pub unsafe fn style(handle: u64) -> u32 {
    if !hosted(handle) {
        return gui::style(handle);
    }
    let bits = state(handle, |state| state.bits).unwrap_or(0);
    [(MULTI, 4), (READONLY, 0x800)].into_iter().filter(|(bit, _)| bits & bit != 0).fold(if bits & HIDE_SELECTION == 0 { 0x100 } else { 0 }, |all, (_, style)| all | style)
}
/// Fenster, das zum Feld gehört. Neuere Programme nennen ihres (`ITextHost2`), sonst ist es 0.
pub unsafe fn window(handle: u64) -> u64 {
    if !hosted(handle) {
        return handle;
    }
    let (mut newer, mut window) = (0, 0u64);
    let Some(host) = state(handle, |state| state.host) else { return 0 };
    if query(host, &HOST2, &mut newer) != com::OK || newer == 0 {
        return 0;
    }
    let answer = bridge::call!(com::address(newer, 43); unsafe extern "thiscall" fn(u64, *mut u64) -> u32; newer, &mut window);
    release(newer);
    if answer == com::OK { window } else { 0 }
}
pub unsafe fn repaint(handle: u64) {
    if !hosted(handle) {
        return gui::repaint(handle);
    }
    let (area, opaque) = (size(handle), state(handle, |state| state.opaque) == Some(true));
    ask!(handle, 9, fn(*const Rect, i32) -> (), &area, i32::from(!opaque));
}
/// Neu zeichnen und Bescheid sagen. `now`: Es soll gleich zu sehen sein.
pub unsafe fn changed(handle: u64, now: bool) {
    repaint(handle);
    ask!(handle, 10, fn(i32) -> (), now.into());
}

pub fn focused(handle: u64) -> bool {
    if hosted(handle) { state(handle, |state| state.focus) == Some(true) } else { unsafe { GetFocus() == handle } }
}
pub unsafe fn SetFocus(handle: u64) {
    if !hosted(handle) {
        gui::SetFocus(handle);
    } else if !focused(handle) {
        ask!(handle, 18, fn() -> (),);
    }
}
pub fn captured(handle: u64) -> bool {
    if hosted(handle) { state(handle, |state| state.capture) == Some(true) } else { unsafe { GetCapture() == handle } }
}
pub unsafe fn SetCapture(handle: u64) {
    if !hosted(handle) {
        gui::SetCapture(handle);
        return;
    }
    state(handle, |state| state.capture = true);
    ask!(handle, 17, fn(i32) -> (), 1);
}
pub unsafe fn release_capture(handle: u64) {
    if !hosted(handle) {
        ReleaseCapture();
        return;
    }
    state(handle, |state| state.capture = false);
    ask!(handle, 17, fn(i32) -> (), 0);
    // Ein Fenster erfährt das über WM_CAPTURECHANGED.
    if with(handle, |control| control.grip.take()).flatten().is_some() {
        repaint(handle);
    }
}
/// `text`: Es ist der Zeiger, der über Text üblich ist.
pub unsafe fn set_cursor(handle: u64, cursor: u64, text: bool) {
    if hosted(handle) {
        ask!(handle, 19, fn(u64, i32) -> (), cursor, text.into());
    } else {
        SetCursor(cursor);
    }
}
pub unsafe fn to_client(handle: u64, place: &mut Point) {
    if !hosted(handle) {
        gui::ScreenToClient(handle, place);
        return;
    }
    ask!(handle, 20, fn(*mut Point) -> i32, place);
}
pub unsafe fn to_screen(handle: u64, place: &mut Point) {
    if !hosted(handle) {
        ClientToScreen(handle, place);
        return;
    }
    ask!(handle, 21, fn(*mut Point) -> i32, place);
}
pub fn may_beep(handle: u64) -> bool {
    !hosted(handle) || state(handle, |state| state.bits & BEEP != 0) == Some(true)
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn ClientToScreen(window: u64, place: *mut Point) -> i32;
}
/// Was das Feld nicht selbst beantwortet
pub unsafe fn rest(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    if !hosted(handle) {
        return DefWindowProcW(handle, message, first, second);
    }
    state(handle, |state| state.foreign = true);
    0
}

/// Schreibmarke. Was davon über den Rand ragt, fehlt.
pub unsafe fn show_caret(handle: u64) {
    let Some((x, y, height)) = with(handle, |control| {
        let (area, (x, y, height)) = (control.area(), control.place(control.caret));
        let x = if control.wrap { x.min(area.right) } else { x };
        // Neben einer Auswahl steht sie bei Windows etwas weiter links.
        let x = if control.selection().is_empty() { x } else { (x - 2).max(area.left) };
        let (top, bottom) = (y.max(area.top), y.saturating_add(height).min(area.bottom));
        if top < bottom && (area.left..=area.right).contains(&x) { (x, top, bottom - top) } else { (0, -32000, 1) }
    }) else { return };
    ask!(handle, 12, fn(i32) -> i32, 0);
    ask!(handle, 11, fn(u64, i32, i32) -> i32, 0, 1, height);
    ask!(handle, 13, fn(i32, i32) -> i32, x, y);
    ask!(handle, 12, fn(i32) -> i32, 1);
}
/// Länge, Stelle, Seite und ob es etwas zu rollen gibt
pub fn scrolling(handle: u64, down: bool) -> Option<(i32, i32, i32, bool)> {
    with(handle, |control| {
        let (area, far) = (control.area(), control.far());
        let (length, at, page, far) = if down { (control.frame.height, control.scroll.1, area.height(), far.1) } else { (control.frame.wide, control.scroll.0, area.width(), far.0) };
        (if far > 0 { length } else { 0 }, at, page.max(0), far > 0)
    })
}
/// Sagt dem Programm, was sich an den Rollbalken geändert hat.
pub unsafe fn show_bars(handle: u64) {
    let Some(style) = with(handle, |control| control.bars) else { return };
    for (bar, bit) in [(0, 0x10_0000), (1, 0x20_0000)] {
        let Some((length, at, _, needed)) = scrolling(handle, bar == 1).filter(|_| style & bit != 0) else { continue };
        let Some(old) = state(handle, |state| core::mem::replace(&mut state.bars[bar as usize], (needed, length, at))) else { return };
        if old.0 != needed {
            ask!(handle, 5, fn(i32, i32) -> i32, bar, needed.into());
        }
        if needed && (old.0, old.1) != (needed, length) {
            ask!(handle, 7, fn(i32, i32, i32, i32) -> i32, bar, 0, length, 0);
        }
        if needed && old != (needed, length, at) {
            ask!(handle, 8, fn(i32, i32, i32) -> i32, bar, at, 1);
        }
    }
}
