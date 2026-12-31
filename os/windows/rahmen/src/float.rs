// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Fenster ohne Rahmen, die vor allem anderen schweben und an jeder Stelle verschieden durchsichtig sein dürfen
use crate::{optional, Host};
use alloc::{boxed::Box, vec, vec::Vec};
use client::kernel32::*;
use core::ptr::{null, null_mut};
use grafik::{Point, Rect, Scale};
use gui::{high, low, wide, *};

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn UpdateLayeredWindow(window: u64, screen: u64, place: *const Point, extent: *const Point, source: u64, start: *const Point, key: u32, blend: *const [u8; 4], flags: u32) -> i32;
    fn SetLayeredWindowAttributes(window: u64, key: u32, alpha: u8, flags: u32) -> i32;
    fn SetWindowDisplayAffinity(window: u64, how: u32) -> i32;
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn GetStockObject(number: i32) -> u64;
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Event {
    Moved(i32, i32),
    Left,
    Pressed(i32, i32),
    Released(i32, i32),
}
/// Verschwindet mit diesem Wert.
pub struct Float {
    pub window: u64,
    pub place: Rect,
    host: Host,
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let Some(events) = (GetWindowLongPtrW(window, -21) as *mut Vec<Event>).as_mut() else { return DefWindowProcW(window, message, first, second) };
    let at = (low(second), high(second));
    match message {
        // WM_MOUSEACTIVATE: Wer gerade tippt, tippt weiter.
        0x21 => return 3,
        0x82 => {
            drop(Box::from_raw(SetWindowLongPtrW(window, -21, 0) as *mut Vec<Event>));
            return DefWindowProcW(window, message, first, second);
        }
        // WM_MOUSEMOVE, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSELEAVE
        0x200 => {
            TrackMouseEvent(&Track { size: size_of::<Track>() as u32, flags: 2, window, time: 0 });
            if matches!(events.last(), Some(Event::Moved(..))) {
                events.pop();
            }
            events.push(Event::Moved(at.0, at.1));
        }
        0x201 => {
            SetCapture(window);
            events.push(Event::Pressed(at.0, at.1));
        }
        0x202 => {
            ReleaseCapture();
            events.push(Event::Released(at.0, at.1));
        }
        0x2a3 => events.push(Event::Left),
        _ => return DefWindowProcW(window, message, first, second),
    }
    0
}
impl Float {
    /// `style`: weitere Merkmale, etwa 0x20 = die Maus geht hindurch
    pub unsafe fn new(host: Host, style: u32, white: bool) -> Option<Float> {
        let (class, module) = (wide(if white { "NyuSchwebeWeiss" } else { "NyuSchwebe" }), GetModuleHandleW(null()));
        let new = Class { size: size_of::<Class>() as u32, style: 0, proc, class_extra: 0, window_extra: 0, instance: module, icon: 0, cursor: LoadCursorW(0, 32512 as *const u16),
            background: if white { GetStockObject(0) } else { 0 }, menu: null(), name: class.as_ptr(), small_icon: 0 };
        RegisterClassExW(&new);
        // WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP
        let window = CreateWindowExW(0x808_0088 | style, class.as_ptr(), null(), 0x8000_0000, 0, 0, 1, 1, 0, 0, module, 0);
        if window == 0 {
            return None;
        }
        SetWindowLongPtrW(window, -21, Box::into_raw(Box::<Vec<Event>>::default()) as i64);
        Some(Float { window, place: Rect::default(), host })
    }
    /// So fein zeichnet man für dieses Fenster.
    pub unsafe fn scale(&self) -> Scale {
        let dc = GetDC(self.window);
        let percent = self.host.percent(dc) * self.host.window_percent() / 100;
        ReleaseDC(self.window, dc);
        Scale::small(percent)
    }
    /// Auf Aufnahmen des Bildschirms fehlt es.
    pub unsafe fn hide_from_shots(&self) {
        SetWindowDisplayAffinity(self.window, 0x11);
    }
    /// So viele Punkte des Fensters sind `size` echte.
    pub unsafe fn extent(&self, size: (i32, i32)) -> (i32, i32) {
        let percent = self.scale().percent() * 100 / self.host.window_percent();
        let side = |value: i32| (value * 100 + percent - 1) / percent;
        (side(size.0), side(size.1))
    }
    /// Zeigt `pixels`, die mit ihrer Deckkraft schon malgenommen sind, mit der linken oberen Ecke in `corner`.
    pub unsafe fn show(&mut self, corner: (i32, i32), size: (i32, i32), pixels: &[u32]) {
        let extent = self.extent(size);
        let first = self.place.is_empty();
        self.place = Rect::sized(corner.0, corner.1, extent.0, extent.1);
        if let Some(own) = optional::<unsafe extern "system" fn(u64, *const Rect, *const u32) -> i32>("user32.dll", c"NyuShowPixels") {
            let scale = Scale::small(self.scale().percent());
            let whole = (scale.to(extent.0), scale.to(extent.1));
            let mut all = vec![0u32; whole.0 as usize * whole.1 as usize];
            for (to, from) in all.chunks_mut(whole.0 as usize).zip(pixels.chunks(size.0 as usize)) {
                let long = to.len().min(from.len());
                to[..long].copy_from_slice(&from[..long]);
            }
            own(self.window, &self.place, all.as_ptr());
        } else {
            let (mut bits, info) = (null_mut(), [40, size.0 as u32, -size.1 as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0]);
            let (dc, bitmap) = (CreateCompatibleDC(0), CreateDIBSection(0, &info, 0, &mut bits, 0, 0));
            if !bits.is_null() {
                bits.copy_from_nonoverlapping(pixels.as_ptr(), pixels.len());
                let old = SelectObject(dc, bitmap);
                let (place, extent, start) = (Point { x: corner.0, y: corner.1 }, Point { x: size.0, y: size.1 }, Point { x: 0, y: 0 });
                UpdateLayeredWindow(self.window, 0, &place, &extent, dc, &start, 0, &[0, 0, 255, 1], 2);
                SelectObject(dc, old);
            }
            DeleteObject(bitmap);
            DeleteDC(dc);
        }
        if first {
            // SW_SHOWNOACTIVATE
            ShowWindow(self.window, 4);
        }
    }
    /// Eine einfarbige Fläche, überall gleich durchsichtig
    pub unsafe fn cover(&mut self, area: &Rect, alpha: u8) {
        // LWA_ALPHA
        SetLayeredWindowAttributes(self.window, 0, alpha, 2);
        if self.place != *area {
            self.place = *area;
            SetWindowPos(self.window, -1i64 as u64, area.left, area.top, area.width(), area.height(), 0x10);
            ShowWindow(self.window, 4);
        }
    }
    pub unsafe fn move_to(&mut self, corner: (i32, i32)) {
        self.place = Rect::sized(corner.0, corner.1, self.place.width(), self.place.height());
        // SWP_NOSIZE, SWP_NOZORDER, SWP_NOACTIVATE
        SetWindowPos(self.window, 0, corner.0, corner.1, 0, 0, 0x15);
    }
    /// Was seit dem letzten Mal geschah, in echten Punkten
    pub unsafe fn events(&mut self) -> Vec<Event> {
        let Some(events) = (GetWindowLongPtrW(self.window, -21) as *mut Vec<Event>).as_mut() else { return Vec::new() };
        let found = core::mem::take(events);
        if found.is_empty() {
            return found;
        }
        let percent = self.scale().percent() * 100 / self.host.window_percent();
        let real = |value: i32| value * percent / 100;
        found.into_iter().map(|event| match event {
            Event::Moved(x, y) => Event::Moved(real(x), real(y)),
            Event::Pressed(x, y) => Event::Pressed(real(x), real(y)),
            Event::Released(x, y) => Event::Released(real(x), real(y)),
            Event::Left => Event::Left,
        }).collect()
    }
}
impl Drop for Float {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.window) };
    }
}
