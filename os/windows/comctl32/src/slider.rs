// SPDX-License-Identifier: GPL-2.0-or-later
//! Schieberegler (msctls_trackbar32)
use crate::common::*;
use alloc::vec::Vec;
use grafik::{slide::{self, Ink, Skin, Slide, EDGE}, theme, Canvas, Rect, Scale, Surface};
use gui::*;
use nt::{option::BAR_CALM, window::{INFO_WORDS, TINTED}};

const AUTO_TICKS: u32 = 1;
const UPRIGHT: u32 = 2;
const NO_TICKS: u32 = 0x10;
const NO_THUMB: u32 = 0x80;
/// Halbe Breite des Griffs quer zur Schiene
const HALF: i32 = slide::HALF.1;
/// Zeitgeber, solange sich etwas bewegt
const MOVE: u64 = 1;

struct Slider {
    range: (i32, i32),
    now: i32,
    page: Option<i32>,
    line: i32,
    every: i32,
    ticks: Vec<i32>,
    tips: u64,
    buddies: [u64; 2],
    /// Gepackt: so weit neben der Mitte des Griffs, und wo er da stand
    dragging: Option<(i32, i32)>,
    touch: Slide,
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
        let way = i64::from((length - 2 * EDGE).max(0));
        EDGE + ((i64::from(value) - i64::from(self.range.0)) * way / self.span().max(1)) as i32
    }
    fn value(&self, at: i32, length: i32) -> i64 {
        let way = i64::from((length - 2 * EDGE).max(1));
        i64::from(self.range.0) + (i64::from(at - EDGE).clamp(0, way) * self.span() + way / 2) / way
    }
    /// Wie weit ein Wert von einem anderen weg ist, in Tausendsteln der Schiene
    fn change(&self, from: i32) -> i32 {
        ((i64::from(self.now) - i64::from(from)) * 1000 / self.span().max(1)) as i32
    }
    /// Gleich bewegt sich etwas. Er beginnt dort, wo er zu sehen ist.
    fn wake(&mut self, length: i32) {
        if !self.touch.is_moving() {
            self.touch = Slide::at(self.at(self.now, length) * 256);
        }
    }
}
/// Zeit in Nanosekunden
unsafe fn now() -> u64 {
    client::kernel32::GetTickCount64() as u64 * 1_000_000
}
/// Will der Benutzer es ruhig, und welche Farbe hat er gewählt?
unsafe fn wishes() -> (bool, Option<u32>) {
    let mut info = [0; INFO_WORDS];
    let _ = client::ntdll::NtUserGetDesktopInfo(&mut info);
    (info[23] & BAR_CALM != 0, (info[19] & TINTED != 0).then_some(info[19] & 0xff_ffff))
}
/// Rechnet die Bewegung weiter. Ruht alles, ist auch der Zeitgeber weg.
unsafe fn step(handle: u64) {
    let (length, calm, time) = (sides(handle).0, wishes().0, now());
    let Some((changed, moves)) = with(handle, |slider| {
        let to = slider.at(slider.now, length) * 256;
        (slider.touch.advance(time, to, length, calm), slider.touch.is_moving())
    }) else { return };
    if moves { SetTimer(handle, MOVE, 15, 0); } else { KillTimer(handle, MOVE); }
    if changed {
        repaint(handle);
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
    turn(style(handle) & UPRIGHT != 0, Rect::sized(at - slide::HALF.0, middle(handle, width) - HALF, 2 * slide::HALF.0, 2 * HALF))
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
    let Some(mut image) = Surface::scaled(length, width, Scale::new(NyuPercent(dc)), own(theme::CANVAS)) else {
        EndPaint(handle, &info);
        return;
    };
    let canvas = &mut Canvas::new(&mut image);
    if let Some((touch, ticks)) = with(handle, |slider| {
        let mut ticks: Vec<i32> = Vec::new();
        if style & NO_TICKS == 0 {
            ticks.extend([slider.range.0, slider.range.1].iter().chain(&slider.ticks));
            let every = i64::from(slider.every.max(1));
            // Mehr Striche als Bildpunkte wären nur eine Fläche.
            if style & AUTO_TICKS != 0 && slider.span() / every <= i64::from(length / 2) {
                ticks.extend((1..slider.span() / every + 1).map(|i| (i64::from(slider.range.0) + i * every) as i32));
            }
        }
        (if slider.touch.is_moving() { slider.touch.clone() } else { Slide::at(slider.at(slider.now, length) * 256) }, ticks.iter().map(|&tick| slider.at(tick, length)).collect::<Vec<_>>())
    }) {
        for tick in ticks {
            canvas.fill(&Rect::sized(tick, middle + HALF + 4, 1, 4), own(theme::CONTROL));
        }
        let ink = if enabled { Ink::Bright(wishes().1) } else { Ink::One(own(theme::CONTROL)) };
        let area = Rect::new(0, middle - HALF, length, middle + HALF);
        if style & NO_THUMB == 0 {
            slide::draw(canvas, &area, &touch, &Skin { ink, empty: (own(theme::BORDER), 255), body: 0xff_ffff });
        } else {
            canvas.pill(&Rect::new(0, middle - 2, length, middle + 2), own(theme::BORDER));
            canvas.pill(&Rect::new(0, middle - 2, touch.place() / 256, middle + 2), gui::color(crate::accent()));
        }
    }
    let all = image.bounds();
    // Steht er, liegt das Bild auf der Seite: links wird oben.
    let pixels: Vec<u32> = if upright {
        (0..all.right).flat_map(|x| (0..all.bottom).map(move |y| (x, y))).map(|(x, y)| image.read(y)[x as usize]).collect()
    } else { (0..all.bottom).flat_map(|y| image.read(y)).copied().collect() };
    let pixels: Vec<u32> = pixels.into_iter().map(|pixel| pixel | 0xff00_0000).collect();
    let (wide, high) = if upright { (all.bottom, all.right) } else { (all.right, all.bottom) };
    NyuDrawPixels(dc, &size(handle), pixels.as_ptr(), wide, high);
    EndPaint(handle, &info);
}
/// Meldet den neuen Stand wie eine Bildlaufleiste.
unsafe fn report(handle: u64, code: u32) {
    let now = with(handle, |slider| slider.now).unwrap_or(0);
    let message = if style(handle) & UPRIGHT != 0 { 0x115 } else { 0x114 };
    let place = if code == 4 || code == 5 { now as u32 & 0xffff } else { 0 };
    SendMessageW(GetParent(handle), message, u64::from(code | place << 16), handle as i64);
}
/// Losgelassen: Die Welle läuft weiter. Liefert, ob er gepackt war.
unsafe fn let_go(handle: u64) -> bool {
    let time = now();
    let was = with(handle, |slider| {
        let (_, from) = slider.dragging.take()?;
        let change = slider.change(from);
        slider.touch.release(time, change);
        Some(())
    });
    step(handle);
    was.flatten().is_some()
}
/// Mit Tasten oder Rad: Der Griff gleitet hin.
unsafe fn glide(handle: u64, to: i64, code: u32) {
    let (length, time) = (sides(handle).0, now());
    let from = with(handle, |slider| {
        slider.wake(length);
        slider.now
    });
    go(handle, to, code);
    with(handle, |slider| {
        let change = slider.change(from.unwrap_or(slider.now));
        if change != 0 {
            slider.touch.step(time, change);
        }
    });
    step(handle);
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
                dragging: None, touch: Slide::default() });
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
            let (length, time) = (sides(handle).0, now());
            let at = if style(handle) & UPRIGHT != 0 { high(second) } else { low(second) };
            let to = with(handle, |slider| {
                let beside = at - slider.at(slider.now, length);
                let hit = beside.abs() <= slide::HALF.0;
                slider.wake(length);
                slider.dragging = Some((if hit { beside } else { 0 }, slider.now));
                slider.touch.press(time, !hit);
                if hit { slider.now.into() } else { slider.value(at, length) }
            });
            // Neben dem Griff fährt er gleich dorthin und hängt dann an der Maus.
            go(handle, to.unwrap_or(0), 5);
            step(handle);
        }
        0x113 if first == MOVE => step(handle),
        0x200 => {
            if let Some((beside, _)) = with(handle, |slider| slider.dragging).flatten() {
                let at = -beside + if style(handle) & UPRIGHT != 0 { high(second) } else { low(second) };
                let length = sides(handle).0;
                go(handle, with(handle, |slider| slider.value(at, length)).unwrap_or(0), 5);
                step(handle);
            }
        }
        0x202 => {
            if GetCapture() == handle {
                let dragged = let_go(handle);
                ReleaseCapture();
                if dragged {
                    report(handle, 4);
                }
                report(handle, 8);
            }
        }
        0x215 => {
            let_go(handle);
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
            glide(handle, to, code);
        }
        0x101 if (0x21..=0x28).contains(&first) => report(handle, 8),
        0x20a => {
            let to = with(handle, |slider| i64::from(slider.now) + i64::from((first as u32 as i32 >> 16) / 120) * i64::from(slider.line));
            glide(handle, to.unwrap_or(0), 5);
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
            (second as *mut Rect).write(Rect::sized(EDGE, middle(handle, width) - 2, length - 2 * EDGE, 4));
        }
        0x41c => return (2 * slide::HALF.0).into(),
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
