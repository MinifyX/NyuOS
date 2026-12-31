// SPDX-License-Identifier: GPL-2.0-or-later
//! Holt die Bilder der Bildschirme, unter NyuOS vom Kernel und unter Windows über GDI, und sagt, wo gerade welches Fenster liegt.
use alloc::{vec, vec::Vec};
use core::ptr::null_mut;
use grafik::{Pixels, Rect, Surface};
use gui::*;
use rahmen::optional;

#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn EnumDisplayMonitors(dc: u64, clip: *const Rect, work: unsafe extern "system" fn(u64, u64, *mut Rect, i64) -> i32, parameter: i64) -> i32;
    fn EnumWindows(work: unsafe extern "system" fn(u64, i64) -> i32, parameter: i64) -> i32;
    fn IsWindowVisible(window: u64) -> i32;
    fn IsIconic(window: u64) -> i32;
    fn GetClassNameW(window: u64, name: *mut u16, count: i32) -> i32;
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn BitBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCurrentProcessId() -> u32;
}
pub struct Shot {
    /// Wo der Bildschirm steht, in Punkten der Fenster
    pub area: Rect,
    pub image: Surface,
    pub pointer: Option<((i32, i32), Surface)>,
}
#[bridge::callback]
unsafe extern "system" fn screen(_monitor: u64, _dc: u64, area: *mut Rect, list: i64) -> i32 {
    (*(list as *mut Vec<Rect>)).push(area.read());
    1
}
pub unsafe fn screens() -> Vec<Rect> {
    let mut list: Vec<Rect> = Vec::new();
    EnumDisplayMonitors(0, core::ptr::null(), screen, &raw mut list as i64);
    list
}
type Capture = unsafe extern "system" fn(u32, u32, *mut u32, u64, *mut [i32; 4]) -> u32;

/// Eines der Bilder vom Kernel
unsafe fn fetch(call: Capture, action: u32, screen: u32) -> Option<((i32, i32), Surface)> {
    let mut area = [0; 4];
    if call(action, screen, null_mut(), 0, &mut area) != 0 {
        return None;
    }
    let mut pixels = Vec::new();
    let count = area[2] as usize * area[3] as usize;
    pixels.try_reserve_exact(count).ok()?;
    pixels.resize(count, 0);
    if call(action, screen, pixels.as_mut_ptr(), count as u64, &mut area) != 0 {
        return None;
    }
    let mut image = Surface::new(area[2], area[3], 0)?;
    (0..).zip(pixels.chunks(area[2].max(1) as usize)).for_each(|(y, line)| image.row(y).copy_from_slice(line));
    Some(((area[0], area[1]), image))
}
unsafe fn copy(area: &Rect) -> Option<Surface> {
    let (width, height) = (area.width(), area.height());
    let (mut bits, info) = (null_mut(), [40, width as u32, -height as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0]);
    let from = GetDC(0);
    let (dc, bitmap) = (CreateCompatibleDC(from), CreateDIBSection(from, &info, 0, &mut bits, 0, 0));
    let mut image = None;
    if !bits.is_null() {
        let old = SelectObject(dc, bitmap);
        // SRCCOPY
        if BitBlt(dc, 0, 0, width, height, from, area.left, area.top, 0xcc_0020) != 0 {
            image = Surface::new(width, height, 0);
            if let Some(image) = &mut image {
                let all = core::slice::from_raw_parts(bits, width as usize * height as usize);
                (0..).zip(all.chunks(width as usize)).for_each(|(y, line)| image.row(y).iter_mut().zip(line).for_each(|(to, &from)| *to = from & 0xff_ffff));
            }
        }
        SelectObject(dc, old);
    }
    DeleteObject(bitmap);
    DeleteDC(dc);
    ReleaseDC(0, from);
    image
}
/// Alle Bildschirme. Mit `pressed` gern so, wie sie beim Druck auf die Taste aussahen.
pub unsafe fn shoot(pressed: bool) -> Option<Vec<Shot>> {
    let areas = screens();
    let Some(call) = optional::<Capture>("ntdll.dll", c"NyuCapture") else {
        return areas.into_iter().map(|area| Some(Shot { image: copy(&area)?, area, pointer: None })).collect();
    };
    let mut count = [0; 4];
    if call(if pressed { nt::window::CAPTURE_PRESSED } else { nt::window::CAPTURE_TAKE }, 0, null_mut(), 0, &mut count) != 0 {
        return None;
    }
    let shots = (0..).zip(areas).take(count[0] as usize)
        .map(|(at, area)| Some(Shot { area, image: fetch(call, nt::window::CAPTURE_READ, at)?.1, pointer: fetch(call, nt::window::CAPTURE_POINTER, at) })).collect();
    call(nt::window::CAPTURE_FORGET, 0, null_mut(), 0, &mut count);
    shots
}
#[bridge::callback]
unsafe extern "system" fn window(window: u64, list: i64) -> i32 {
    let (mut area, mut process, mut name) = (Rect::default(), 0, [0u16; 32]);
    GetWindowThreadProcessId(window, &mut process);
    if IsWindowVisible(window) == 0 || IsIconic(window) != 0 || process == GetCurrentProcessId() || GetWindowRect(window, &mut area) == 0 {
        return 1;
    }
    // Der Schreibtisch von Windows ist auch ein Fenster.
    let length = GetClassNameW(window, name.as_mut_ptr(), 32).max(0) as usize;
    if ["Progman", "WorkerW"].iter().any(|other| name[..length].iter().copied().eq(other.encode_utf16())) {
        return 1;
    }
    if let Some(ask) = rahmen::library::<unsafe extern "system" fn(u64, u32, *mut u8, u32) -> i32>("dwmapi.dll", c"DwmGetWindowAttribute") {
        // DWMWA_CLOAKED und DWMWA_EXTENDED_FRAME_BOUNDS, das ist ohne den unsichtbaren Rand von Windows.
        let (mut hidden, mut frame) = (0u32, Rect::default());
        if ask(window, 14, (&raw mut hidden).cast(), 4) == 0 && hidden != 0 {
            return 1;
        }
        if ask(window, 9, (&raw mut frame).cast(), 16) == 0 && !frame.is_empty() {
            area = frame;
        }
    }
    if area.width() > 40 && area.height() > 30 {
        (*(list as *mut Vec<Rect>)).push(area);
    }
    1
}
/// Alle Fenster, die man sieht, das vorderste zuerst
pub unsafe fn windows() -> Vec<Rect> {
    let mut list: Vec<Rect> = vec![];
    EnumWindows(window, &raw mut list as i64);
    list
}
impl Shot {
    /// Ein Bereich in Punkten der Fenster in den echten Punkten dieses Bilds
    pub fn real(&self, area: &Rect) -> Rect {
        let (own, bounds) = (self.area, self.image.bounds());
        let side = |value: i32, from: i32, own: i32, real: i32| (i64::from(value - from) * i64::from(real) / i64::from(own.max(1))) as i32;
        Rect::new(side(area.left, own.left, own.width(), bounds.right), side(area.top, own.top, own.height(), bounds.bottom), side(area.right, own.left, own.width(), bounds.right),
            side(area.bottom, own.top, own.height(), bounds.bottom)).meet(&bounds)
    }
    pub fn percent(&self) -> i32 {
        (self.image.bounds().width() * 100 / self.area.width().max(1)).max(25)
    }
}
