// SPDX-License-Identifier: GPL-2.0-or-later
//! Haken in selbst gezeichneten Kästchen. Wer einen setzt, sagt `write_tick`, dann schreibt er sich wie mit einem Stift.
use crate::{InvalidateRect, KillTimer, NyuDrawPixels, SetTimer};
use client::kernel32::GetTickCount64;
use core::sync::atomic::{AtomicI32, AtomicU64, Ordering::Relaxed};
use grafik::{motion::WHOLE, Rect};
use nt::{option::BAR_CALM, window::INFO_WORDS};

const NUMBER: u64 = 0x4e79_7532;
/// So lange darf es dauern, bis der Haken das erste Mal zu sehen ist. 0 = es schreibt sich keiner
static UNTIL: AtomicU64 = AtomicU64::new(0);
/// Seit wann er sich schreibt, 0 = noch nicht zu sehen
static BEGAN: AtomicU64 = AtomicU64::new(0);
/// Darin liegt sein Kästchen.
static AREA: [AtomicI32; 4] = [const { AtomicI32::new(0) }; 4];

unsafe fn now() -> u64 {
    GetTickCount64() as u64
}
fn place() -> Rect {
    let [left, top, right, bottom] = AREA.each_ref().map(|side| side.load(Relaxed));
    Rect { left, top, right, bottom }
}
/// In `area` wurde gerade ein Kästchen angeklickt. Kommt dort in den nächsten `patience` Millisekunden ein Haken, schreibt er sich.
///
/// # Safety
/// `window` muss dem aufrufenden Thread gehören.
pub unsafe fn write_tick(window: u64, area: &Rect, patience: u64) {
    let mut info = [0; INFO_WORDS];
    let _ = client::ntdll::NtUserGetDesktopInfo(&mut info);
    if info[23] & BAR_CALM != 0 {
        return;
    }
    for (side, value) in AREA.iter().zip([area.left, area.top, area.right, area.bottom]) {
        side.store(value, Relaxed);
    }
    BEGAN.store(0, Relaxed);
    UNTIL.store(now() + patience, Relaxed);
    SetTimer(window, NUMBER, 16, step as *const () as u64);
}
unsafe extern "system" fn step(window: nt::Word, _: u32, _: nt::Word, _: u32) {
    let (began, now) = (BEGAN.load(Relaxed), now());
    let end = if began == 0 { UNTIL.load(Relaxed) } else { began + grafik::TICK_LONG };
    if now >= end {
        UNTIL.store(0, Relaxed);
        KillTimer(window as u64, NUMBER);
    }
    // Vorher gibt es nichts Neues zu sehen.
    if began != 0 {
        InvalidateRect(window as u64, &place(), 0);
    }
}
/// Der Haken in einem Kästchen, `area` ist das ganze Kästchen.
///
/// # Safety
/// `dc` muss gültig sein.
pub unsafe fn tick(dc: u64, area: &Rect, ink: u32) {
    let mut done = WHOLE;
    if UNTIL.load(Relaxed) != 0 && place().contains((area.left + area.right) / 2, (area.top + area.bottom) / 2) {
        if BEGAN.load(Relaxed) == 0 {
            BEGAN.store(now(), Relaxed);
        }
        done = grafik::written(now().saturating_sub(BEGAN.load(Relaxed)));
    }
    NyuDrawPixels(dc, area, grafik::tick(done, ink).as_ptr(), grafik::TICK, grafik::TICK);
}
