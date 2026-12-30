// SPDX-License-Identifier: GPL-2.0-or-later
//! Blättern durch ein Fenster, das länger ist als der Platz dafür (SysPager)
//!
//! Die beiden Knöpfe sind kleine Fenster über dem Kind. Sie sind nur da, wenn es in ihre Richtung weitergeht.
use crate::{common::*, field::chevron};
use alloc::vec::Vec;
use grafik::{theme, Point, Rect};
use gui::*;
use gui::own_color as color;

const ACROSS: u32 = 1;
const AUTO: u32 = 2;
/// Kleiner werden die Knöpfe nicht.
const LEAST: i32 = 12;

/// NMPGSCROLL
#[repr(C, packed)]
struct Step {
    header: Header,
    keys: u16,
    area: Rect,
    direction: i32,
    place: [i32; 2],
    amount: i32,
}
/// NMPGCALCSIZE
#[repr(C)]
struct Extent {
    header: Header,
    which: u32,
    size: [i32; 2],
}
/// NMPGHOTITEM
#[repr(C)]
struct Hot {
    header: Header,
    old: i32,
    new: i32,
    flags: u32,
}
struct Pager {
    child: u64,
    /// So viel vom Anfang ist nicht zu sehen.
    at: i32,
    most: i32,
    length: i32,
    button: i32,
    border: i32,
    back: Option<u32>,
    forward: bool,
    /// Knöpfe für zurück und weiter
    buttons: [u64; 2],
    shown: [bool; 2],
    hot: Option<usize>,
    pressed: Option<usize>,
}
static ALL: Store<Pager> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Pager) -> T) -> Option<T> {
    ALL.with(handle, work)
}

/// Fragt nach der Länge und legt das Kind und die Knöpfe zurecht.
unsafe fn arrange(handle: u64) {
    let (all, across) = (size(handle), style(handle) & ACROSS != 0);
    let Some(child) = with(handle, |pager| pager.child).filter(|&child| IsWindow(child) != 0) else { return };
    let mut entry = Extent { header: Header::default(), which: if across { 1 } else { 2 }, size: [all.right, all.bottom] };
    notify(handle, -902, &mut entry);
    let room = if across { all.right } else { all.bottom };
    let Some((start, length, border, button, buttons, shown)) = with(handle, |pager| {
        let length = entry.size[usize::from(!across)].clamp(0, 1_000_000) + 2 * pager.border;
        pager.length = length;
        pager.most = if length > room { length - (room - pager.button).max(1) } else { 0 };
        pager.at = pager.at.clamp(0, pager.most);
        pager.shown = [pager.at > 0, pager.at < pager.most];
        let start = if pager.shown[0] { pager.button } else { 0 } - pager.at;
        (start, length.max(room), pager.border, pager.button, pager.buttons, pager.shown)
    }) else {
        return;
    };
    let place = |from: i32, length: i32, edge: i32| if across {
        Rect { left: from + edge, right: from + length - edge, top: edge, bottom: (all.bottom - edge).max(edge) }
    } else {
        Rect { left: edge, right: (all.right - edge).max(edge), top: from + edge, bottom: from + length - edge }
    };
    let area = place(start, length, border);
    SetWindowPos(child, 0, area.left, area.top, area.width(), area.height(), 0x14);
    for (which, window) in buttons.into_iter().enumerate() {
        let area = place(if which == 0 { 0 } else { room - button }, button, 0);
        SetWindowPos(window, 0, area.left, area.top, area.width(), area.height(), if shown[which] { 0x50 } else { 0x90 });
    }
}
unsafe fn go(handle: u64, to: i32) {
    if with(handle, |pager| core::mem::replace(&mut pager.at, to.clamp(0, pager.most)) != pager.at) == Some(true) {
        arrange(handle);
    }
}
/// Eine Seite weiter, das Programm darf eine andere Strecke nennen.
unsafe fn turn(handle: u64, which: usize) {
    let (area, across) = (size(handle), style(handle) & ACROSS != 0);
    let Some((at, page)) = with(handle, |pager| {
        let room = if across { area.right } else { area.bottom };
        (pager.at, room - pager.button * pager.shown.iter().filter(|shown| **shown).count() as i32)
    }) else {
        return;
    };
    let keys = [0x10, 0x11, 0x12].into_iter().enumerate().map(|(bit, key)| u16::from(GetKeyState(key) < 0) << bit).sum();
    let mut entry = Step { header: Header::default(), keys, area, direction: (if across { 4 } else { 1 }) << which,
        place: if across { [at, 0] } else { [0, at] }, amount: page.max(1) };
    notify(handle, -901, &mut entry);
    let amount = entry.amount.clamp(0, 1_000_000);
    go(handle, if which == 0 { at - amount } else { at + amount });
}

unsafe fn paint_button(button: u64, pager: u64, which: usize) {
    let mut info = Paint::default();
    let dc = BeginPaint(button, &mut info);
    let (area, across) = (size(button), style(pager) & ACROSS != 0);
    let (back, hot, pressed) = with(pager, |pager| (pager.back, pager.hot == Some(which), pager.pressed == Some(which)))
        .unwrap_or_default();
    fill(dc, &area, back.unwrap_or(color(theme::CANVAS)));
    if hot || pressed {
        let mark = color(theme::HAIRLINE);
        round(dc, &area.grown(-1), 4, mark, mark);
    }
    let points: &[(i32, i32)] = match (across, which) {
        (true, 0) => &[(2, -4), (-2, 0), (2, 4)],
        (true, _) => &[(-2, -4), (2, 0), (-2, 4)],
        (_, 0) => &[(-4, 2), (0, -2), (4, 2)],
        _ => &[(-4, -2), (0, 2), (4, -2)],
    };
    chevron(dc, area.width() / 2, area.height() / 2, points, if pressed { theme::INK } else { theme::MUTED });
    EndPaint(button, &info);
}
unsafe fn set_hot(button: u64, pager: u64, which: usize, on: bool) {
    if with(pager, |pager| pager.hot == Some(which)) != Some(!on) {
        return;
    }
    let mut entry = Hot { header: Header::default(), old: which as i32, new: which as i32, flags: if on { 0x11 } else { 0x21 } };
    // Beim Betreten darf das Programm es ablehnen.
    if notify(pager, -903, &mut entry) == 0 || !on {
        with(pager, |pager| pager.hot = on.then_some(which));
        repaint(button);
    }
}
unsafe fn release(button: u64, pager: u64) {
    KillTimer(button, 1);
    if with(pager, |pager| pager.pressed.take()).flatten().is_some() {
        if GetCapture() == button {
            ReleaseCapture();
        }
        repaint(button);
        simple(pager, -16);
    }
}
#[bridge::callback]
pub unsafe extern "system" fn button(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let pager = GetParent(handle);
    let Some(which) = with(pager, |pager| pager.buttons.iter().position(|&button| button == handle)).flatten()
        else { return DefWindowProcW(handle, message, first, second) };
    match message {
        0xf => paint_button(handle, pager, which),
        0x14 => return 1,
        0x200 => {
            let inside = size(handle).contains(low(second), high(second));
            if inside && with(pager, |pager| pager.hot.is_none()) == Some(true) {
                TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window: handle as nt::Word, time: 0 });
                // Mit PGS_AUTOSCROLL reicht es, die Maus darauf zu lassen.
                if style(pager) & AUTO != 0 {
                    SetTimer(handle, 1, 400, 0);
                }
            }
            set_hot(handle, pager, which, inside);
        }
        0x2a3 => {
            set_hot(handle, pager, which, false);
            KillTimer(handle, 1);
        }
        0x201 | 0x203 => {
            with(pager, |pager| pager.pressed = Some(which));
            SetCapture(handle);
            repaint(handle);
            SetTimer(handle, 1, 400, 0);
            turn(pager, which);
        }
        0x202 | 0x215 => release(handle, pager),
        0x113 => {
            let Some((active, there)) = with(pager, |pager| (pager.pressed.or(pager.hot) == Some(which), pager.shown[which])) else { return 0 };
            if active && there {
                SetTimer(handle, 1, 150, 0);
                turn(pager, which);
            } else {
                // Am Ende ist der Knopf weg, dann hält ihn auch niemand mehr.
                release(handle, pager);
                set_hot(handle, pager, which, false);
            }
        }
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
pub const BUTTON_CLASS: &str = "NyuPagerButton";

#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            ALL.add(handle, Pager { child: 0, at: 0, most: 0, length: 0, button: LEAST, border: 0, back: None, forward: false, buttons: [0; 2],
                shown: [false; 2], hot: None, pressed: None });
            return DefWindowProcW(handle, message, first, second);
        }
        1 => {
            let name = wide(BUTTON_CLASS);
            let made: Vec<u64> = (0..2).map(|_| CreateWindowExW(0, name.as_ptr(), core::ptr::null(), 0x4400_0000, 0, 0, 0, 0, handle, 0, 0, 0)).collect();
            with(handle, |pager| pager.buttons = [made[0], made[1]]);
        }
        0x82 => {
            ALL.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        5 => arrange(handle),
        0xf => {
            let mut info = Paint::default();
            let dc = BeginPaint(handle, &mut info);
            fill(dc, &size(handle), with(handle, |pager| pager.back).flatten().unwrap_or(color(theme::CANVAS)));
            EndPaint(handle, &info);
        }
        0x14 => return 1,
        // Meldungen des Kinds gehen an das Fenster darüber, auch die Frage nach der Zeichenart.
        0x4e | 0x111 | 0x2b | 0x2c | 0x55 if second != 0 || message == 0x55 => return SendMessageW(GetParent(handle), message, first, second),
        0x200 => {
            if let Some((child, true)) = with(handle, |pager| (pager.child, pager.forward)) {
                let (mut from, mut to) = (Rect::default(), Rect::default());
                GetWindowRect(handle, &mut from);
                GetWindowRect(child, &mut to);
                let place = Point { x: low(second) + from.left - to.left, y: high(second) + from.top - to.top };
                SendMessageW(child, 0x200, first, i64::from(place.y as u16) << 16 | i64::from(place.x as u16));
            }
        }
        // PGM_SETCHILD: Wem das Fenster gehört, bleibt, wie es ist.
        0x1401 => {
            let child = second as u64;
            with(handle, |pager| (pager.child, pager.at) = (child, 0));
            if IsWindow(child) != 0 {
                // Es darf nicht über die Knöpfe zeichnen.
                SetWindowLongPtrW(child, -16, i64::from(style(child) | 0x0400_0000));
            }
            arrange(handle);
        }
        0x1402 => arrange(handle),
        0x1403 => drop(with(handle, |pager| pager.forward = first != 0)),
        0x1404 => {
            let old = with(handle, |pager| pager.back.replace(second as u32)).flatten();
            repaint(handle);
            with(handle, |pager| pager.buttons).unwrap_or_default().into_iter().for_each(|button| repaint(button));
            return old.unwrap_or(color(theme::CANVAS)).into();
        }
        0x1405 => return with(handle, |pager| pager.back).flatten().unwrap_or(color(theme::CANVAS)).into(),
        0x1406 | 0x140a => {
            let old = with(handle, |pager| {
                let new = (second as i32).clamp(0, 1000);
                if message == 0x1406 { core::mem::replace(&mut pager.border, new) } else { core::mem::replace(&mut pager.button, new.max(LEAST)) }
            });
            arrange(handle);
            return old.unwrap_or(0).into();
        }
        0x1407 => return with(handle, |pager| pager.border.into()).unwrap_or(0),
        0x1408 => {
            arrange(handle); // Die Länge kann sich geändert haben.
            // Hinter dem Ende des Inhalts übergeht Windows die Stelle, bis dahin rückt es sie zurecht.
            if with(handle, |pager| second as i32 <= pager.length) == Some(true) {
                go(handle, second as i32);
            }
        }
        0x1409 => return with(handle, |pager| pager.at.into()).unwrap_or(0),
        0x140b => return with(handle, |pager| pager.button.into()).unwrap_or(0),
        // PGM_GETBUTTONSTATE: unsichtbar, gewöhnlich, gedrückt oder unter der Maus
        0x140c => return with(handle, |pager| {
            let which = usize::from(second != 0);
            match () {
                _ if !pager.shown[which] => 0,
                _ if pager.pressed == Some(which) => 4,
                _ if pager.hot == Some(which) => 8,
                _ => 1,
            }
        }).unwrap_or(0),
        // PGM_GETDROPTARGET: Ein Ziel zum Ablegen haben wir nicht.
        0x2004 if second != 0 => (second as *mut nt::Word).write(0),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
