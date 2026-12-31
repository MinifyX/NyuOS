// SPDX-License-Identifier: GPL-2.0-or-later
//! Fortschrittsbalken (msctls_progress32) und Pfeile zum Hoch- und Runterzählen (msctls_updown32)
use crate::{common::*, field::chevron};
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;
use gui::own_color as color;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClassLongPtrW(window: u64, index: i32) -> u64;
}

struct Progress {
    range: (i32, i32),
    now: i32,
    step: i32,
    bar: Option<u32>,
    /// Läuft ohne bekanntes Ende, dann die Stelle
    running: Option<i32>,
    /// PBST_: 1 läuft, 2 Fehler, 3 angehalten
    state: u64,
    /// Pinsel für den Grund neben den runden Enden, sonst der des Fensters darunter
    ground: Option<u64>,
}
static BARS: Store<Progress> = Store::new();
fn bar<T>(handle: u64, work: impl FnOnce(&mut Progress) -> T) -> Option<T> {
    BARS.with(handle, work)
}
pub fn set_ground(handle: u64, brush: u64) {
    bar(handle, |bar| bar.ground = Some(brush));
}
unsafe fn paint_progress(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let all = size(handle);
    let upright = style(handle) & 4 != 0;
    let length = i64::from(if upright { all.bottom } else { all.right });
    let look = bar(handle, |bar| {
        let part = |bar: &Progress, to: i32| (i64::from(to) - i64::from(bar.range.0)).max(0) as u64;
        let (from, to) = match bar.running {
            // Am Rand wird er kürzer, seine Enden bleiben rund.
            Some(at) => ((length * i64::from(at) / 100).max(0) as i32, (length * i64::from(at + 30) / 100).min(length) as i32),
            None => grafik::spans(length as i32, if upright { all.right } else { all.bottom }, &[part(bar, bar.now)], part(bar, bar.range.1).max(1))[0],
        };
        (from, to, bar.bar.unwrap_or(color(match bar.state {
            2 => theme::CLOSE_COLOR,
            3 => theme::MINIMIZE_COLOR,
            _ => crate::accent(),
        })))
    });
    // Neben den runden Enden liegt das Fenster darunter.
    match bar(handle, |bar| bar.ground).flatten().unwrap_or_else(|| GetClassLongPtrW(GetParent(handle), -10)) {
        0 => fill(dc, &all, color(theme::CANVAS)),
        // Ein hohler Pinsel malt nichts.
        brush if brush == GetStockObject(5) => fill(dc, &all, color(theme::CANVAS)),
        brush => drop(FillRect(dc, &all, brush)),
    }
    pill(dc, &all, color(theme::HAIRLINE));
    if let Some((from, to, ink)) = look {
        pill(dc, &if upright { Rect { top: all.bottom - to, bottom: all.bottom - from, ..all } } else { Rect { left: from, right: to, ..all } }, ink);
    }
    EndPaint(handle, &info);
}
#[bridge::callback]
pub unsafe extern "system" fn progress(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let clamped = |bar: &mut Progress, to: i32| {
        core::mem::replace(&mut bar.now, to.clamp(bar.range.0, bar.range.1.max(bar.range.0)))
    };
    let result = match message {
        0x81 => {
            BARS.add(handle, Progress { range: (0, 100), now: 0, step: 10, bar: None, running: None, state: 1, ground: None });
            return DefWindowProcW(handle, message, first, second);
        }
        // Der Balken ist rund. Ein Rand, den das Programm verlangt (WS_BORDER, WS_EX_CLIENTEDGE, WS_EX_STATICEDGE), stünde eckig darum.
        1 => {
            let (style, extended) = (GetWindowLongPtrW(handle, -16) as u32, GetWindowLongPtrW(handle, -20) as u32);
            if style & 0x80_0000 != 0 || extended & 0x2_0200 != 0 {
                SetWindowLongPtrW(handle, -16, i64::from(style & !0x80_0000));
                SetWindowLongPtrW(handle, -20, i64::from(extended & !0x2_0200));
                SetWindowPos(handle, 0, 0, 0, 0, 0, 0x37); // nur den Rahmen neu berechnen
            }
            return 0;
        }
        0x82 => {
            BARS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => {
            paint_progress(handle);
            return 0;
        }
        0x14 => return 1,
        0x113 => bar(handle, |bar| {
            // Nach einem Fehler oder angehalten steht auch der laufende Balken still.
            if bar.state == 1 {
                bar.running = bar.running.map(|at| if at >= 100 { -30 } else { at + 3 });
            }
            0
        }),
        0x401 | 0x406 => bar(handle, |bar| {
            let old = bar.range;
            bar.range = if message == 0x401 { (low(second), high(second)) } else { (first as i32, second as i32) };
            clamped(bar, bar.now);
            i64::from(old.0 as u32 & 0xffff | (old.1 as u32) << 16)
        }),
        0x402 => bar(handle, |bar| clamped(bar, first as i32).into()),
        0x403 => bar(handle, |bar| clamped(bar, bar.now.saturating_add(first as i32)).into()),
        0x404 => bar(handle, |bar| core::mem::replace(&mut bar.step, first as i32).into()),
        // Hinter dem Ende geht es wieder vorn los.
        0x405 => bar(handle, |bar| {
            let next = bar.now.saturating_add(bar.step);
            clamped(bar, if next > bar.range.1 { bar.range.0 } else { next }).into()
        }),
        0x407 => return bar(handle, |bar| {
            if second != 0 {
                (second as *mut [i32; 2]).write([bar.range.0, bar.range.1]);
            }
            if first != 0 { bar.range.0 } else { bar.range.1 }.into()
        }).unwrap_or(0),
        0x408 => return bar(handle, |bar| bar.now.into()).unwrap_or(0),
        0x409 => bar(handle, |bar| {
            core::mem::replace(&mut bar.bar, (second as u32 != 0xff00_0000).then_some(second as u32)).unwrap_or(0xff00_0000).into()
        }),
        // PBM_SETSTATE, PBM_GETSTATE
        0x410 => bar(handle, |bar| if (1..=3).contains(&first) { core::mem::replace(&mut bar.state, first) as i64 } else { 0 }),
        0x411 => return bar(handle, |bar| bar.state as i64).unwrap_or(0),
        // PBM_SETMARQUEE
        0x40a => {
            if first != 0 {
                SetTimer(handle, 1, if second as u32 == 0 { 30 } else { second as u32 }, 0);
            } else {
                KillTimer(handle, 1);
            }
            bar(handle, |bar| bar.running = (first != 0).then_some(bar.running.unwrap_or(-30)));
            Some(1)
        }
        _ => return DefWindowProcW(handle, message, first, second),
    };
    repaint(handle);
    result.unwrap_or(0)
}

struct UpDown {
    range: (i32, i32),
    now: i32,
    buddy: u64,
    base: i32,
    /// Gedrückte Hälfte, 1 zählt hoch und -1 runter
    pressed: i32,
}
static PAIRS: Store<UpDown> = Store::new();
fn pair<T>(handle: u64, work: impl FnOnce(&mut UpDown) -> T) -> Option<T> {
    PAIRS.with(handle, work)
}
const WRAP: u32 = 1;
const SET_TEXT: u32 = 2;
const RIGHT: u32 = 4;
const LEFT: u32 = 8;
const AUTO: u32 = 0x10;
const FLAT: u32 = 0x40;
const NO_THOUSANDS: u32 = 0x80;

/// NMUPDOWN
#[repr(C)]
struct Step {
    header: Header,
    now: i32,
    change: i32,
}
/// Zahl im Feld daneben
unsafe fn show(handle: u64) {
    let style = style(handle);
    let Some((buddy, now, base)) = pair(handle, |pair| (pair.buddy, pair.now, pair.base)) else { return };
    if style & SET_TEXT == 0 || buddy == 0 {
        return;
    }
    let text = if base == 16 { alloc::format!("0x{:04X}", now) } else {
        let digits = alloc::format!("{}", now.unsigned_abs());
        let mut text = alloc::string::String::new();
        for (i, digit) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 && style & NO_THOUSANDS == 0 {
                text.push('.');
            }
            text.push(digit);
        }
        if now < 0 {
            text.insert(0, '-');
        }
        text
    };
    let text = wide(&text);
    // Sonst springt die Schreibmarke bei jedem gleichen Wert.
    if window_text(buddy) != text[..text.len() - 1] {
        SetWindowTextW(buddy, text.as_ptr());
    }
}
/// Übernimmt, was im Feld daneben getippt wurde.
unsafe fn take(handle: u64) -> bool {
    let style = style(handle);
    let Some((buddy, base, range)) = pair(handle, |pair| (pair.buddy, pair.base, pair.range)) else { return false };
    if style & SET_TEXT == 0 || buddy == 0 {
        return true;
    }
    let text: Vec<u8> = window_text(buddy).into_iter().filter(|&unit| unit != b'.'.into()).map(|unit| unit.min(255) as u8).collect();
    let text = core::str::from_utf8(&text).unwrap_or("").trim();
    let value = if base == 16 { i32::from_str_radix(text.trim_start_matches("0x"), 16) } else { text.parse() };
    let inside = |value: &i32| (range.0.min(range.1)..=range.0.max(range.1)).contains(value);
    match value.ok().filter(inside) {
        Some(value) => {
            pair(handle, |pair| pair.now = value);
            true
        }
        None => false,
    }
}
/// `by` in Richtung der oberen Grenze
unsafe fn step(handle: u64, by: i32) {
    take(handle);
    let wrap = style(handle) & WRAP != 0;
    let Some((now, (from, to))) = pair(handle, |pair| (pair.now, pair.range)) else { return };
    let mut entry = Step { header: Header::default(), now, change: if to >= from { by } else { -by } };
    if notify(handle, -722, &mut entry) != 0 {
        return;
    }
    let (least, most) = (from.min(to), from.max(to));
    let next = match now.saturating_add(entry.change) {
        next if next > most => if wrap { least } else { most },
        next if next < least => if wrap { most } else { least },
        next => next,
    };
    pair(handle, |pair| pair.now = next);
    show(handle);
    let message = if style(handle) & FLAT != 0 { 0x114 } else { 0x115 };
    SendMessageW(GetParent(handle), message, u64::from(4 | (next as u32) << 16), handle as i64);
}
/// Setzt sich an die Kante des Felds daneben und macht es schmaler.
unsafe fn attach(handle: u64, buddy: u64) -> u64 {
    let style = style(handle);
    let old = pair(handle, |pair| core::mem::replace(&mut pair.buddy, buddy)).unwrap_or(0);
    if buddy != 0 && style & (LEFT | RIGHT) != 0 {
        let (mut place, parent) = (Rect::default(), GetParent(handle));
        GetWindowRect(buddy, &mut place);
        let mut start = grafik::Point { x: place.left, y: place.top };
        ScreenToClient(parent, &mut start);
        let (width, height, own) = (place.width(), place.height(), 20);
        let (field, arrows) = if style & RIGHT != 0 { (start.x, start.x + width - own) } else { (start.x + own, start.x) };
        SetWindowPos(buddy, 0, field, start.y, width - own, height, 0x14);
        SetWindowPos(handle, 0, arrows, start.y, own, height, 0x14);
    }
    show(handle);
    old
}
unsafe fn paint_pair(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let (all, flat) = (size(handle), style(handle) & FLAT != 0);
    let pressed = pair(handle, |pair| pair.pressed).unwrap_or(0);
    let half = if flat { all.right / 2 } else { all.bottom / 2 };
    fill(dc, &all, color(theme::CANVAS));
    let ink = if IsWindowEnabled(handle) != 0 { theme::MUTED } else { theme::FAINT };
    for up in [false, true] {
        let place = match (flat, up) {
            (false, true) => Rect { bottom: half, ..all },
            (false, false) => Rect { top: half, ..all },
            (true, true) => Rect { left: half, ..all },
            (true, false) => Rect { right: half, ..all },
        };
        let back = if pressed == if up { 1 } else { -1 } { theme::HAIRLINE } else { theme::ELEVATED };
        round(dc, &place, 3, color(back), color(theme::BORDER));
        let (x, y) = ((place.left + place.right) / 2, (place.top + place.bottom) / 2);
        let tip = if up { -1 } else { 1 };
        let at = |along: i32, across: i32| if flat { (-across, along) } else { (along, across) };
        chevron(dc, x, y, &[at(-3, -tip), at(0, 2 * tip), at(3, -tip)], ink);
    }
    EndPaint(handle, &info);
}
#[bridge::callback]
pub unsafe extern "system" fn up_down(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    match message {
        0x81 => {
            PAIRS.add(handle, UpDown { range: (100, 0), now: 0, buddy: 0, base: 10, pressed: 0 });
            return DefWindowProcW(handle, message, first, second);
        }
        1 => {
            if style(handle) & AUTO != 0 {
                attach(handle, GetWindow(handle, 3)); // das Fenster davor
            }
        }
        0x82 => {
            PAIRS.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint_pair(handle),
        0x14 => return 1,
        0x201 | 0x203 => {
            let all = size(handle);
            let up = if style(handle) & FLAT != 0 { low(second) >= all.right / 2 } else { high(second) < all.bottom / 2 };
            let by = if up { 1 } else { -1 };
            pair(handle, |pair| pair.pressed = by);
            SetCapture(handle);
            SetTimer(handle, 1, 400, 0);
            repaint(handle);
            step(handle, by);
        }
        0x113 => {
            let by = pair(handle, |pair| pair.pressed).unwrap_or(0);
            if by != 0 {
                SetTimer(handle, 1, 60, 0);
                step(handle, by);
            }
        }
        0x202 | 0x215 => {
            KillTimer(handle, 1);
            if pair(handle, |pair| core::mem::take(&mut pair.pressed)).unwrap_or(0) != 0 && message == 0x202 {
                ReleaseCapture();
            }
            repaint(handle);
        }
        0x465 | 0x46f => {
            // UDM_SETRANGE hat die obere Grenze unten.
            let range = if message == 0x465 { (high(second), low(second)) } else { (first as i32, second as i32) };
            pair(handle, |pair| pair.range = range);
        }
        0x466 => return pair(handle, |pair| i64::from(pair.range.1 as u32 & 0xffff | (pair.range.0 as u32) << 16)).unwrap_or(0),
        0x470 => {
            if let Some(range) = pair(handle, |pair| pair.range) {
                if first != 0 {
                    (first as *mut i32).write(range.0);
                }
                if second != 0 {
                    (second as *mut i32).write(range.1);
                }
            }
        }
        0x467 | 0x471 => {
            let value = if message == 0x467 { low(second) } else { second as i32 };
            let old = pair(handle, |pair| {
                let (least, most) = (pair.range.0.min(pair.range.1), pair.range.0.max(pair.range.1));
                core::mem::replace(&mut pair.now, value.clamp(least, most))
            });
            show(handle);
            return old.unwrap_or(0).into();
        }
        0x468 => {
            let valid = take(handle);
            return pair(handle, |pair| i64::from(pair.now as u32 & 0xffff | u32::from(!valid) << 16)).unwrap_or(0);
        }
        0x472 => {
            let valid = take(handle);
            if second != 0 {
                (second as *mut i32).write((!valid).into());
            }
            return pair(handle, |pair| pair.now.into()).unwrap_or(0);
        }
        0x469 => return attach(handle, first) as i64,
        0x46a => return pair(handle, |pair| pair.buddy as i64).unwrap_or(0),
        0x46d if first == 10 || first == 16 => {
            let old = pair(handle, |pair| core::mem::replace(&mut pair.base, first as i32));
            show(handle);
            return old.unwrap_or(0).into();
        }
        0x46e => return pair(handle, |pair| pair.base.into()).unwrap_or(0),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}

/// Lädt ein Symbol in einer der beiden üblichen Größen, 0 = klein, 1 = groß.
#[bridge::export]
pub unsafe extern "system" fn LoadIconMetric(module: u64, name: *const u16, metric: i32, icon: *mut u64) -> u32 {
    icon.write(0);
    let size = match metric {
        0 => gui::GetSystemMetrics(49),
        1 => gui::GetSystemMetrics(11),
        _ => return 0x8007_0057,
    };
    LoadIconWithScaleDown(module, name, size, size, icon)
}
/// Lädt ein Symbol in genau der verlangten Größe.
#[bridge::export]
pub unsafe extern "system" fn LoadIconWithScaleDown(module: u64, name: *const u16, width: i32, height: i32, icon: *mut u64) -> u32 {
    icon.write(gui::LoadImageW(module, name, 1, width, height, 0));
    if icon.read() != 0 { 0 } else { 0x8007_0715 } // Diese Ressource gibt es nicht.
}
