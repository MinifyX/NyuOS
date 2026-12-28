// SPDX-License-Identifier: GPL-2.0-or-later
//! Abbildungsmodi der gdi32: vom Koordinatensystem des Programms zu den Punkten des Bilds. Läuft genauso auf echtem Windows,
//! `mapping.txt` stammt von dort.
use alloc::{format, string::String};
use core::ptr::{null, null_mut};

type Pair = [i32; 2];
#[repr(C)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u32) -> u64;
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn GdiFlush() -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn SetMapMode(dc: u64, mode: i32) -> i32;
    fn GetMapMode(dc: u64) -> i32;
    fn SetGraphicsMode(dc: u64, mode: i32) -> i32;
    fn GetGraphicsMode(dc: u64) -> i32;
    fn SetWorldTransform(dc: u64, change: *const [f32; 6]) -> i32;
    fn GetWorldTransform(dc: u64, change: *mut [f32; 6]) -> i32;
    fn ModifyWorldTransform(dc: u64, change: *const [f32; 6], mode: u32) -> i32;
    fn SetViewportExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetWindowExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetWindowOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn OffsetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn OffsetWindowOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn ScaleViewportExtEx(dc: u64, a: i32, b: i32, c: i32, d: i32, old: *mut Pair) -> i32;
    fn ScaleWindowExtEx(dc: u64, a: i32, b: i32, c: i32, d: i32, old: *mut Pair) -> i32;
    fn GetViewportExtEx(dc: u64, size: *mut Pair) -> i32;
    fn GetWindowExtEx(dc: u64, size: *mut Pair) -> i32;
    fn GetViewportOrgEx(dc: u64, size: *mut Pair) -> i32;
    fn GetWindowOrgEx(dc: u64, size: *mut Pair) -> i32;
    fn LPtoDP(dc: u64, points: *mut Pair, count: i32) -> i32;
    fn DPtoLP(dc: u64, points: *mut Pair, count: i32) -> i32;
    fn SetLayout(dc: u64, layout: u32) -> u32;
    fn GetLayout(dc: u64) -> u32;
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    fn SetPixel(dc: u64, x: i32, y: i32, color: u32) -> u32;
    fn SetStretchBltMode(dc: u64, mode: i32) -> i32;
    fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, from_width: i32, from_height: i32, code: u32) -> i32;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
    fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn GetClipBox(dc: u64, area: *mut Rect) -> i32;
    fn GetClipRgn(dc: u64, region: u64) -> i32;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn GetRgnBox(region: u64, area: *mut [i32; 4]) -> i32;
    fn OffsetClipRgn(dc: u64, x: i32, y: i32) -> i32;
    fn SelectClipRgn(dc: u64, region: u64) -> i32;
    fn GetStockObject(index: i32) -> u64;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}

unsafe fn state(dc: u64) -> String {
    let mut all = [[7; 2]; 4];
    GetWindowOrgEx(dc, &mut all[0]);
    GetWindowExtEx(dc, &mut all[1]);
    GetViewportOrgEx(dc, &mut all[2]);
    GetViewportExtEx(dc, &mut all[3]);
    format!("{} F{:?}{:?} B{:?}{:?}", GetMapMode(dc), all[0], all[1], all[2], all[3])
}
unsafe fn there(dc: u64, x: i32, y: i32) -> String {
    let mut to = [[x, y], [-x, -y], [3, 5]];
    let done = LPtoDP(dc, to.as_mut_ptr(), 3);
    let mut back = [[x, y], [-x, -y], [3, 5]];
    DPtoLP(dc, back.as_mut_ptr(), 3);
    format!("{done} hin {to:?} zurück {back:?}")
}
/// Umriss aller Punkte in dieser Farbe, danach ist das Bild wieder weiß.
unsafe fn drawn(bits: *mut u32, color: u32) -> String {
    GdiFlush();
    let (mut area, mut count) = ([99, 99, -1, -1], 0);
    for (at, pixel) in core::slice::from_raw_parts_mut(bits, 6000).iter_mut().enumerate() {
        let (x, y) = (at as i32 % 100, at as i32 / 100);
        if core::mem::replace(pixel, 0xff_ffff) == color {
            area = [area[0].min(x), area[1].min(y), area[2].max(x), area[3].max(y)];
            count += 1;
        }
    }
    format!("{area:?} {count}")
}

/// Von wo bis wo ist diese Spalte schwarz? Danach ist das Bild wieder weiß.
unsafe fn column(bits: *mut u32, x: usize) -> (Option<usize>, Option<usize>) {
    GdiFlush();
    let dark = || (0..60).filter(|y| bits.add(y * 100 + x).read() == 0);
    let found = (dark().min(), dark().max());
    drawn(bits, 0);
    found
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let dc = CreateCompatibleDC(0);
    let mut bits = null_mut();
    SelectObject(dc, CreateDIBSection(dc, [40u32, 100, -60i32 as u32, 0x20_0001, 0, 0, 0, 0, 0, 0, 0].as_ptr().cast(), 0, &mut bits, 0, 0));
    drawn(bits, 0);
    // Die festen Modi hängen vom Bildschirm ab.
    let [width, height, across, down] = [4, 6, 8, 10].map(|index| GetDeviceCaps(dc, index));
    let near = |a: i32, b: i32| (a - b).abs() <= 1;
    for (mode, more, of) in [(2, 10, 1), (3, 100, 1), (4, 1000, 254), (5, 10000, 254), (6, 14400, 254), (7, 10, 1)] {
        let old = SetMapMode(dc, mode);
        let (mut window, mut view) = ([0; 2], [0; 2]);
        GetWindowExtEx(dc, &mut window);
        GetViewportExtEx(dc, &mut view);
        let right = near(window[0], (width * more + of / 2) / of) && near(window[1], (height * more + of / 2) / of);
        out += &format!("Modus {mode}: {old} {right} {}\n", near(view[0], across) && near(view[1], -down));
    }
    for mode in [0, 1, 9] {
        SetLastError(77);
        let old = SetMapMode(dc, mode);
        out += &format!("Modus {mode}: {} Fehler {}\n", old != 0, GetLastError());
    }
    for mode in [1, 8, 7] {
        SetMapMode(dc, mode);
        if mode != 1 {
            SetWindowExtEx(dc, 10, 20, null_mut());
            SetViewportExtEx(dc, 30, 20, null_mut());
        }
        out += &format!("ab {mode}\n");
        for (kind, x, y) in [(0, 10, 20), (1, 30, 20), (0, 0, 5), (1, 0, 0), (0, -7, 3), (1, 5, 9), (0, 5, -9), (0, 100, 100), (1, 1, 1000), (1, 3, 2), (0, 7, 5)] {
            let mut old = [7; 2];
            SetLastError(77);
            let done = if kind == 0 { SetWindowExtEx(dc, x, y, &mut old) } else { SetViewportExtEx(dc, x, y, &mut old) };
            out += &format!("{} {x},{y}: {done} vorher {old:?} Fehler {} {} {}\n", if kind == 0 { "Fenster" } else { "Bild" }, GetLastError(), state(dc), there(dc, 100, 77));
        }
        for (kind, a, b, c, d) in [(0, 2, 3, 5, 7), (1, 1, 2, 3, 4), (0, 0, 1, 1, 1), (1, 1, 0, 1, 1), (0, -3, 2, 1, 1), (1, 1, 100, 1, 1)] {
            let mut old = [7; 2];
            let done = if kind == 0 { ScaleWindowExtEx(dc, a, b, c, d, &mut old) } else { ScaleViewportExtEx(dc, a, b, c, d, &mut old) };
            out += &format!("Anteil {kind} {a}/{b} {c}/{d}: {done} vorher {old:?} {}\n", state(dc));
        }
        SetViewportOrgEx(dc, 11, -13, null_mut());
        SetWindowOrgEx(dc, 5, 8, null_mut());
        let mut old = [[7; 2]; 2];
        OffsetViewportOrgEx(dc, 1, 1, &mut old[0]);
        OffsetWindowOrgEx(dc, 2, 2, &mut old[1]);
        out += &format!("versetzt {old:?} {} {}\n", state(dc), there(dc, 100, 77));
        SetViewportOrgEx(dc, 0, 0, null_mut());
        SetWindowOrgEx(dc, 0, 0, null_mut());
    }
    // Zeichnen
    SetMapMode(dc, 8);
    let thick = CreatePen(0, 3, 0);
    for (wx, wy, vx, vy, ox, oy) in [(1, 1, 2, 3, 0, 0), (1, 1, 1, 1, 7, 9), (3, 3, 1, 1, 0, 0), (2, 2, 3, 3, 1, 1), (1, 1, -2, -1, 90, 50), (10, 10, 25, 25, 0, 0)] {
        SetWindowExtEx(dc, wx, wy, null_mut());
        SetViewportExtEx(dc, vx, vy, null_mut());
        SetViewportOrgEx(dc, ox, oy, null_mut());
        out += &format!("Zeichnen {wx},{wy} auf {vx},{vy} ab {ox},{oy}\n");
        PatBlt(dc, 3, 4, 7, 6, 0x42);
        out += &format!("  Fläche {}\n", drawn(bits, 0));
        PatBlt(dc, 10, 10, -7, -6, 0x42);
        out += &format!("  Fläche rückwärts {}\n", drawn(bits, 0));
        SelectObject(dc, GetStockObject(4));
        let black = SelectObject(dc, GetStockObject(8));
        Rectangle(dc, 3, 4, 12, 15);
        out += &format!("  Rechteck ohne Stift {}\n", drawn(bits, 0));
        SelectObject(dc, black);
        Rectangle(dc, 3, 4, 12, 15);
        out += &format!("  Rechteck {}\n", drawn(bits, 0));
        MoveToEx(dc, 3, 4, null_mut());
        LineTo(dc, 12, 4);
        out += &format!("  Linie {}\n", drawn(bits, 0));
        SelectObject(dc, thick);
        MoveToEx(dc, 5, 8, null_mut());
        LineTo(dc, 12, 8);
        out += &format!("  dicke Linie {:?}\n", column(bits, (ox + 17 * vx / wx / 2) as usize));
        SelectObject(dc, black);
        SetPixel(dc, 7, 5, 0);
        out += &format!("  Punkt {}\n", drawn(bits, 0));
        IntersectClipRect(dc, 2, 3, 9, 11);
        let (mut area, region, mut raw) = (Rect { left: 0, top: 0, right: 0, bottom: 0 }, CreateRectRgn(0, 0, 0, 0), [0; 4]);
        let kind = GetClipBox(dc, &mut area);
        GetClipRgn(dc, region);
        GetRgnBox(region, &mut raw);
        OffsetClipRgn(dc, 1, 2);
        out += &format!("  Ausschnitt {kind} {:?} {raw:?}", [area.left, area.top, area.right, area.bottom]);
        GetClipRgn(dc, region);
        GetRgnBox(region, &mut raw);
        out += &format!(" versetzt {raw:?}\n");
        SelectClipRgn(dc, 0);
        DeleteObject(region);
        let source = CreateCompatibleDC(0);
        SelectObject(source, CreateBitmap(4, 1, 1, 32, [0u32, 0x11_1111, 0x22_2222, 0x33_3333].as_ptr().cast()));
        SetStretchBltMode(dc, 3);
        StretchBlt(dc, 3, 4, 8, 6, source, 0, 0, 4, 1, 0xcc_0020);
        out += &format!("  gestreckt {}\n", drawn(bits, 0));
        StretchBlt(dc, 11, 4, -8, 6, source, 0, 0, 4, 1, 0xcc_0020);
        out += &format!("  gespiegelt {}\n", drawn(bits, 0));
        BitBlt(dc, 3, 4, 4, 1, source, 0, 0, 0xcc_0020);
        out += &format!("  Bild {}\n", drawn(bits, 0x22_2222));
        DeleteDC(source);
    }
    SetViewportOrgEx(dc, 0, 0, null_mut());
    SetMapMode(dc, 1);
    // Von rechts nach links
    out += &format!("Leserichtung {:x} {:x}", GetLayout(dc), SetLayout(dc, 1));
    out += &format!(" {:x} {} {}\n", GetLayout(dc), state(dc), there(dc, 10, 20));
    PatBlt(dc, 3, 4, 7, 6, 0x42);
    out += &format!("  Fläche {}\n", drawn(bits, 0));
    SetPixel(dc, 7, 5, 0);
    out += &format!("  Punkt {}\n", drawn(bits, 0));
    Rectangle(dc, 3, 4, 12, 15);
    out += &format!("  Rechteck {}\n", drawn(bits, 0));
    MoveToEx(dc, 3, 4, null_mut());
    LineTo(dc, 12, 4);
    out += &format!("  Linie {}\n", drawn(bits, 0));
    out += &format!("  {:x} {:x} {:x}\n", SetLayout(dc, 8), SetLayout(dc, 0x77), SetLayout(dc, 0));
    SetMapMode(dc, 1);
    // Mit eigener Umrechnung
    let change = |values: [f32; 6]| {
        SetLastError(77);
        let done = SetWorldTransform(dc, &values);
        let mut now = [0.0; 6];
        GetWorldTransform(dc, &mut now);
        format!("{values:?}: {done} Fehler {} {now:?} {}\n", GetLastError(), there(dc, 10, 21))
    };
    out += &change([2.0, 0.0, 0.0, 2.0, 0.0, 0.0]);
    out += &format!("{} {} {}\n", SetGraphicsMode(dc, 2), GetGraphicsMode(dc), SetGraphicsMode(dc, 3));
    out += &change([1.0, 1.0, 1.0, 1.0, 0.0, 0.0]);
    out += &change([1.5, 0.0, 0.0, 2.5, 3.0, 4.25]);
    out += &change([1.5, 0.0, 0.0, 2.5, 3.0, 4.0]);
    PatBlt(dc, 3, 4, 7, 6, 0x42);
    out += &format!("  Fläche {}\n", drawn(bits, 0));
    SelectObject(dc, GetStockObject(4));
    let black = SelectObject(dc, GetStockObject(8));
    Rectangle(dc, 4, 4, 12, 16);
    out += &format!("  Rechteck ohne Stift {}\n", drawn(bits, 0));
    SelectObject(dc, black);
    Rectangle(dc, 4, 4, 12, 16);
    out += &format!("  Rechteck {}\n", drawn(bits, 0));
    for mode in 0..6 {
        let done = ModifyWorldTransform(dc, &[1.0, 0.0, 0.0, 2.0, 1.0, 1.0], mode);
        let mut now = [0.0; 6];
        GetWorldTransform(dc, &mut now);
        out += &format!("ändern {mode}: {done} {now:?} ohne {}\n", ModifyWorldTransform(dc, null(), mode));
    }
    SetWorldTransform(dc, &[1.5, 0.0, 0.0, 1.0, 0.0, 0.0]);
    SetLastError(77);
    out += &format!("zurück {} {} {}", SetGraphicsMode(dc, 1), GetGraphicsMode(dc), GetLastError());
    ModifyWorldTransform(dc, null(), 1);
    out += &format!(" {} {}\n", SetGraphicsMode(dc, 1), GetGraphicsMode(dc));
    DeleteDC(dc);
    out
}
