// SPDX-License-Identifier: GPL-2.0-or-later
//! Schieberegler (msctls_trackbar32)
use crate::common::*;
use alloc::vec::Vec;
use grafik::{theme, Rect};
use gui::*;

const AUTO_TICKS: u32 = 1;
const UPRIGHT: u32 = 2;
const NO_TICKS: u32 = 0x10;
const NO_THUMB: u32 = 0x80;
/// Halbe Breite des Griffs, so viel Rand bleibt an beiden Enden
const HALF: i32 = 8;

struct Slider {
    range: (i32, i32),
    now: i32,
    page: Option<i32>,
    line: i32,
    every: i32,
    ticks: Vec<i32>,
    tips: u64,
    buddies: [u64; 2],
    dragging: bool,
}
static ALL: Store<Slider> = Store::new();
fn with<T>(handle: u64, work: impl FnOnce(&mut Slider) -> T) -> Option<T> {
    ALL.with(handle, work)
}
impl Slider {
    fn span(&self) -> i64 {
        (i64::from(self.range.1) - i64::from(self.range.0)).max(0)
    }
    fn set(&mut self, to: i64) {
        self.now = to.clamp(self.range.0.into(), i64::from(self.range.1).max(self.range.0.into())) as i32;
    }
    fn page(&self) -> i32 {
        self.page.unwrap_or((self.span() / 5).clamp(1, i32::MAX.into()) as i32)
    }
    /// Stelle eines Werts auf einem Weg dieser Länge
    fn at(&self, value: i32, length: i32) -> i32 {
        let way = i64::from((length - 2 * HALF).max(0));
        HALF + ((i64::from(value) - i64::from(self.range.0)) * way / self.span().max(1)) as i32
    }
    fn value(&self, at: i32, length: i32) -> i64 {
        let way = i64::from((length - 2 * HALF).max(1));
        i64::from(self.range.0) + (i64::from(at - HALF).clamp(0, way) * self.span() + way / 2) / way
    }
}
/// Länge und Breite, egal in welche Richtung er zeigt
unsafe fn sides(handle: u64) -> (i32, i32) {
    let all = size(handle);
    if style(handle) & UPRIGHT != 0 { (all.bottom, all.right) } else { (all.right, all.bottom) }
}
fn turn(upright: bool, area: Rect) -> Rect {
    if upright { Rect::new(area.top, area.left, area.bottom, area.right) } else { area }
}
unsafe fn thumb(handle: u64) -> Rect {
    let (length, width) = sides(handle);
    let at = with(handle, |slider| slider.at(slider.now, length)).unwrap_or(0);
    turn(style(handle) & UPRIGHT != 0, Rect::sized(at - HALF, middle(handle, width) - HALF, 2 * HALF, 2 * HALF))
}
/// Mitte der Schiene, bei Strichen darunter etwas weiter oben
unsafe fn middle(handle: u64, width: i32) -> i32 {
    if style(handle) & NO_TICKS != 0 { width / 2 } else { (width / 2 - 3).max(HALF) }
}
unsafe fn paint(handle: u64) {
    let mut info = Paint::default();
    let dc = BeginPaint(handle, &mut info);
    let ((length, width), style) = (sides(handle), style(handle));
    let (upright, middle, enabled) = (style & UPRIGHT != 0, middle(handle, width), IsWindowEnabled(handle) != 0);
    fill(dc, &size(handle), color(theme::CANVAS));
    if let Some((at, ticks)) = with(handle, |slider| {
        let mut ticks: Vec<i32> = Vec::new();
        if style & NO_TICKS == 0 {
            ticks.extend([slider.range.0, slider.range.1].iter().chain(&slider.ticks));
            let every = i64::from(slider.every.max(1));
            // Mehr Striche als Bildpunkte wären nur eine Fläche.
            if style & AUTO_TICKS != 0 && slider.span() / every <= i64::from(length / 2) {
                ticks.extend((1..slider.span() / every + 1).map(|i| (i64::from(slider.range.0) + i * every) as i32));
            }
        }
        (slider.at(slider.now, length), ticks.iter().map(|&tick| slider.at(tick, length)).collect::<Vec<_>>())
    }) {
        for tick in ticks {
            fill(dc, &turn(upright, Rect::sized(tick, middle + HALF + 3, 1, 4)), color(theme::CONTROL));
        }
        let ink = color(if enabled { crate::accent() } else { theme::BORDER });
        let rail = |from: i32, to: i32| turn(upright, Rect::sized(from, middle - 2, to - from, 4));
        pill(dc, &rail(HALF, length - HALF), color(theme::BORDER));
        if at > HALF + 2 {
            pill(dc, &rail(HALF, at), ink);
        }
        if style & NO_THUMB == 0 {
            round(dc, &thumb(handle), HALF, color(theme::SURFACE), ink);
            round(dc, &thumb(handle).grown(-4), HALF - 4, ink, ink);
        }
    }
    EndPaint(handle, &info);
}
/// Meldet den neuen Stand wie eine Bildlaufleiste.
unsafe fn report(handle: u64, code: u32) {
    let now = with(handle, |slider| slider.now).unwrap_or(0);
    let message = if style(handle) & UPRIGHT != 0 { 0x115 } else { 0x114 };
    let place = if code == 4 || code == 5 { now as u32 & 0xffff } else { 0 };
    SendMessageW(GetParent(handle), message, u64::from(code | place << 16), handle as i64);
}
unsafe fn go(handle: u64, to: i64, code: u32) {
    let changed = with(handle, |slider| {
        let old = slider.now;
        slider.set(to);
        slider.now != old
    });
    if changed == Some(true) || code >= 6 {
        repaint(handle);
        report(handle, code);
    }
}
#[bridge::callback]
pub unsafe extern "system" fn proc(handle: u64, message: u32, first: u64, second: i64) -> i64 {
    let number = |value: Option<i32>| i64::from(value.unwrap_or(0));
    match message {
        0x81 => {
            ALL.add(handle, Slider { range: (0, 100), now: 0, page: None, line: 1, every: 1, ticks: Vec::new(), tips: 0, buddies: [0; 2],
                dragging: false });
            return DefWindowProcW(handle, message, first, second);
        }
        0x82 => {
            ALL.remove(handle);
            return DefWindowProcW(handle, message, first, second);
        }
        0xf => paint(handle),
        0x14 => return 1,
        5 | 7 | 8 | 0xa => repaint(handle),
        0x87 => return 1, // Pfeiltasten
        0x201 | 0x203 => {
            SetFocus(handle);
            SetCapture(handle);
            let place = thumb(handle);
            if place.contains(low(second), high(second)) {
                with(handle, |slider| slider.dragging = true);
                return 0;
            }
            let upright = style(handle) & UPRIGHT != 0;
            let before = if upright { high(second) < place.top } else { low(second) < place.left };
            let (now, page) = with(handle, |slider| (i64::from(slider.now), i64::from(slider.page()))).unwrap_or((0, 0));
            go(handle, if before { now - page } else { now + page }, if before { 2 } else { 3 });
        }
        0x200 => {
            if with(handle, |slider| slider.dragging) == Some(true) {
                let at = if style(handle) & UPRIGHT != 0 { high(second) } else { low(second) };
                let length = sides(handle).0;
                go(handle, with(handle, |slider| slider.value(at, length)).unwrap_or(0), 5);
            }
        }
        0x202 => {
            if GetCapture() == handle {
                let dragged = with(handle, |slider| core::mem::take(&mut slider.dragging)) == Some(true);
                ReleaseCapture();
                if dragged {
                    report(handle, 4);
                }
                report(handle, 8);
            }
        }
        0x215 => {
            with(handle, |slider| slider.dragging = false);
        }
        0x100 => {
            let Some((now, line, page, range)) = with(handle, |slider| {
                (i64::from(slider.now), i64::from(slider.line), i64::from(slider.page()), slider.range)
            }) else { return 0 };
            let (to, code) = match first {
                0x25 | 0x26 => (now - line, 0),
                0x27 | 0x28 => (now + line, 1),
                0x21 => (now - page, 2),
                0x22 => (now + page, 3),
                0x24 => (range.0.into(), 6),
                0x23 => (range.1.into(), 7),
                _ => return 0,
            };
            go(handle, to, code);
        }
        0x101 if (0x21..=0x28).contains(&first) => report(handle, 8),
        0x20a => {
            let step = with(handle, |slider| i64::from(slider.now) + i64::from((first as u32 as i32 >> 16) / 120) * i64::from(slider.line));
            go(handle, step.unwrap_or(0), 5);
        }
        0x400 => return number(with(handle, |slider| slider.now)),
        0x401 => return number(with(handle, |slider| slider.range.0)),
        0x402 => return number(with(handle, |slider| slider.range.1)),
        0x403 => return with(handle, |slider| slider.ticks.get(first as usize).copied()).flatten().unwrap_or(-1).into(),
        0x404 => return with(handle, |slider| {
            let inside = (slider.range.0..=slider.range.1).contains(&(second as i32));
            if inside && !slider.ticks.contains(&(second as i32)) {
                slider.ticks.push(second as i32);
            }
            inside.into()
        }).unwrap_or(0),
        // TBM_SETPOS, TBM_SETPOSNOTIFY
        0x405 | 0x422 => {
            with(handle, |slider| slider.set(second as i32 as i64));
            repaint(handle);
            if message == 0x422 {
                report(handle, 5);
            }
        }
        0x406..=0x408 => {
            with(handle, |slider| {
                match message {
                    0x406 => slider.range = (low(second), high(second)),
                    0x407 => slider.range.0 = second as i32,
                    _ => slider.range.1 = second as i32,
                }
                slider.set(slider.now.into());
            });
            repaint(handle);
        }
        0x409 => {
            with(handle, |slider| slider.ticks.clear());
            repaint(handle);
        }
        0x410 => return with(handle, |slider| slider.ticks.len() as i64 + 2).unwrap_or(0),
        0x414 => {
            with(handle, |slider| slider.every = first as i32);
            repaint(handle);
        }
        0x415 => return number(with(handle, |slider| core::mem::replace(&mut slider.page, Some(second as i32)).unwrap_or(slider.page()))),
        0x416 => return number(with(handle, |slider| slider.page())),
        0x417 => return number(with(handle, |slider| core::mem::replace(&mut slider.line, second as i32))),
        0x418 => return number(with(handle, |slider| slider.line)),
        0x419 => (second as *mut Rect).write(thumb(handle)),
        0x41a => {
            let (length, width) = sides(handle);
            (second as *mut Rect).write(Rect::sized(HALF, middle(handle, width) - 2, length - 2 * HALF, 4));
        }
        0x41c => return (2 * HALF).into(),
        0x41d => {
            with(handle, |slider| slider.tips = first);
        }
        0x41e => return with(handle, |slider| slider.tips as i64).unwrap_or(0),
        0x420 => return with(handle, |slider| core::mem::replace(&mut slider.buddies[usize::from(first == 0)], second as u64) as i64).unwrap_or(0),
        0x421 => return with(handle, |slider| slider.buddies[usize::from(first == 0)] as i64).unwrap_or(0),
        _ => return DefWindowProcW(handle, message, first, second),
    }
    0
}
