// SPDX-License-Identifier: GPL-2.0-or-later
//! Bereiche, Ausschnitte, Bilder und kleine Einstellungen der gdi32. Läuft genauso auf echtem Windows, `regions.txt` stammt von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

type Pair = [i32; 2];
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
const NONE: Rect = Rect { left: 7, top: 7, right: 7, bottom: 7 };
const fn rect(left: i32, top: i32, right: i32, bottom: i32) -> Rect {
    Rect { left, top, right, bottom }
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u32) -> u64;
    fn CreateDIBSection(dc: u64, info: *const u8, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn GetStockObject(index: i32) -> u64;
    fn CreateSolidBrush(color: u32) -> u64;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn CreateEllipticRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn CreateEllipticRgnIndirect(area: *const Rect) -> u64;
    fn CreateRoundRectRgn(left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> u64;
    fn CreatePolyPolygonRgn(points: *const Pair, counts: *const i32, count: i32, mode: i32) -> u64;
    fn CombineRgn(target: u64, one: u64, two: u64, mode: i32) -> i32;
    fn EqualRgn(one: u64, two: u64) -> i32;
    fn RectInRegion(region: u64, area: *const Rect) -> i32;
    fn GetRegionData(region: u64, size: u32, data: *mut u8) -> u32;
    fn GetRgnBox(region: u64, area: *mut [i32; 4]) -> i32;
    fn OffsetClipRgn(dc: u64, x: i32, y: i32) -> i32;
    fn SetMetaRgn(dc: u64) -> i32;
    fn GetMetaRgn(dc: u64, region: u64) -> i32;
    fn GetRandomRgn(dc: u64, region: u64, which: i32) -> i32;
    fn GetClipRgn(dc: u64, region: u64) -> i32;
    fn SelectClipRgn(dc: u64, region: u64) -> i32;
    fn ExtSelectClipRgn(dc: u64, region: u64, mode: i32) -> i32;
    fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn ExcludeClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn GetClipBox(dc: u64, area: *mut Rect) -> i32;
    fn PaintRgn(dc: u64, region: u64) -> i32;
    fn InvertRgn(dc: u64, region: u64) -> i32;
    fn LineDDA(x: i32, y: i32, to_x: i32, to_y: i32, work: unsafe extern "system" fn(i32, i32, nt::SignedWord), data: i64) -> i32;
    fn GetBitmapBits(bitmap: u64, size: i32, bits: *mut u8) -> i32;
    fn SetBitmapBits(bitmap: u64, size: u32, bits: *const u8) -> i32;
    fn CreateBitmapIndirect(bitmap: *const u8) -> u64;
    fn CreateDiscardableBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
    fn CreateDIBPatternBrushPt(dib: *const u8, usage: u32) -> u64;
    fn MaskBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, mask: u64, mask_x: i32, mask_y: i32, code: u32) -> i32;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn SetPixel(dc: u64, x: i32, y: i32, color: u32) -> u32;
    fn ExtFloodFill(dc: u64, x: i32, y: i32, color: u32, kind: u32) -> i32;
    fn SetBoundsRect(dc: u64, area: *const Rect, flags: u32) -> u32;
    fn GetBoundsRect(dc: u64, area: *mut Rect, flags: u32) -> u32;
    fn GetBrushOrgEx(dc: u64, point: *mut Pair) -> i32;
    fn SetBrushOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn FixBrushOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn GetDCOrgEx(dc: u64, point: *mut Pair) -> i32;
    fn SetTextJustification(dc: u64, extra: i32, count: i32) -> i32;
    fn SetTextCharacterExtra(dc: u64, extra: i32) -> i32;
    fn GetTextCharacterExtra(dc: u64) -> i32;
    fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut Pair) -> i32;
    fn SetBitmapDimensionEx(bitmap: u64, width: i32, height: i32, old: *mut Pair) -> i32;
    fn GetBitmapDimensionEx(bitmap: u64, size: *mut Pair) -> i32;
    fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, from_width: i32, from_height: i32, code: u32) -> i32;
    fn SetStretchBltMode(dc: u64, mode: i32) -> i32;
    fn GetStretchBltMode(dc: u64) -> i32;
    fn SetMapperFlags(dc: u64, flags: u32) -> u32;
    fn SetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn CreateHatchBrush(style: i32, color: u32) -> u64;
    fn CreatePatternBrush(bitmap: u64) -> u64;
    fn SetTextColor(dc: u64, color: u32) -> u32;
    fn GetTextColor(dc: u64) -> u32;
    fn SetBkColor(dc: u64, color: u32) -> u32;
    fn SetBkMode(dc: u64, mode: i32) -> i32;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
    fn PlgBlt(to: u64, points: *const Pair, from: u64, x: i32, y: i32, width: i32, height: i32, mask: u64, mask_x: i32, mask_y: i32) -> i32;
    fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64;
    fn GdiFlush() -> i32;
    fn GetObjectType(object: u64) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}

unsafe fn parts(region: u64) -> String {
    let size = GetRegionData(region, 0, null_mut()) as usize;
    let mut data = vec![0i32; size / 4 + 1];
    GetRegionData(region, size as u32, data.as_mut_ptr().cast());
    data.get(8..size / 4).unwrap_or(&[]).chunks(4).map(|r| format!("{},{},{},{}", r[0], r[1], r[2], r[3])).collect::<Vec<_>>().join(" ")
}
/// Aus einem Satz Rechtecke, je mit der Verknüpfung
unsafe fn made(parts: &[(i32, Rect)]) -> u64 {
    let all = CreateRectRgn(0, 0, 0, 0);
    for (mode, r) in parts {
        let one = CreateRectRgn(r.left, r.top, r.right, r.bottom);
        CombineRgn(all, all, one, *mode);
        DeleteObject(one);
    }
    all
}
static mut SEEN: Vec<(i32, i32)> = Vec::new();

unsafe extern "system" fn seen(x: i32, y: i32, data: nt::SignedWord) {
    (*(&raw mut SEEN)).push((x + data as i32, y));
}
unsafe fn clips(dc: u64) -> String {
    let probe = CreateRectRgn(9, 9, 10, 10);
    let mut out = String::new();
    for which in 1..=3 {
        out += &format!("{which}: {} {}; ", GetRandomRgn(dc, probe, which), parts(probe));
        let one = CreateRectRgn(9, 9, 10, 10);
        CombineRgn(probe, one, 0, 5);
        DeleteObject(one);
    }
    out += &format!("eigener {} ", GetClipRgn(dc, probe));
    let mut area = NONE;
    out += &format!("Meta {} Umriss {} {:?}", GetMetaRgn(dc, probe), GetClipBox(dc, &mut area), area);
    DeleteObject(probe);
    out
}
unsafe fn picture(bits: *mut u32) -> String {
    GdiFlush();
    let text = (0..8).map(|y| (0..16).map(|x| match bits.add(y * 16 + x).read() & 0xff_ffff { 0xff_ffff => '.', 0 => '#', 0xff_0000 => 'r', 0xff00 => 'g', 0xff => 'b', _ => '?' }).collect::<String>()).collect::<Vec<_>>().join("|");
    (0..128).for_each(|i| bits.add(i).write(0xff_ffff));
    text
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    // Zerlegung in Rechtecke, Zeile für Zeile
    let shapes: [&[(i32, Rect)]; 8] = [
        &[(2, rect(0, 0, 10, 10))],
        &[(2, rect(0, 0, 10, 10)), (2, rect(5, 5, 15, 15))],
        &[(2, rect(0, 0, 10, 10)), (4, rect(3, 3, 6, 6))],
        &[(2, rect(0, 0, 10, 10)), (2, rect(10, 0, 20, 10)), (2, rect(0, 10, 20, 20))],
        &[(2, rect(0, 0, 10, 10)), (3, rect(5, 5, 15, 15))],
        &[(2, rect(0, 0, 10, 10)), (2, rect(20, 20, 30, 30)), (2, rect(20, 0, 30, 5))],
        &[(2, rect(0, 0, 10, 10)), (1, rect(20, 20, 30, 30))],
        &[(2, rect(0, 0, 5, 20)), (2, rect(2, 5, 9, 9)), (4, rect(0, 7, 3, 12))],
    ];
    let regions = shapes.map(|shape| made(shape));
    for (i, &region) in regions.iter().enumerate() {
        let mut area = NONE;
        let kind = GetRgnBox(region, (&raw mut area).cast());
        out += &format!("Bereich {i}: {kind} {area:?} {}\n", parts(region));
        for r in [rect(0, 0, 1, 1), rect(4, 4, 5, 5), rect(10, 10, 5, 5), rect(12, 0, 14, 4), rect(0, 0, 0, 0), rect(30, 30, 40, 40), rect(5, 5, 5, 9), rect(10, 2, 12, 4), rect(-3, 2, 0, 4), rect(10, 10, 10, 10), rect(4, 5, 5, 5)] {
            out += &format!("{} ", RectInRegion(region, &r));
        }
        out += &format!("gleich {:?}\n", regions.map(|other| EqualRgn(region, other)));
    }
    let same = made(&[(2, rect(0, 10, 20, 20)), (2, rect(0, 0, 20, 10))]);
    out += &format!("gleich trotz anderer Reihenfolge {} mit nichts {} {}\n", EqualRgn(same, regions[3]), EqualRgn(same, 0), EqualRgn(0, 0));
    for (a, b, c, d) in [(0, 0, 7, 7), (0, 0, 8, 8), (3, 4, 33, 14), (20, 20, 0, 0), (0, 0, 1, 1), (0, 0, 2, 2), (0, 0, 3, 3)] {
        let (one, two) = (CreateEllipticRgn(a, b, c, d), CreateEllipticRgnIndirect(&rect(a, b, c, d)));
        out += &format!("Ellipse {a},{b},{c},{d}: {} {}\n", EqualRgn(one, two), parts(one));
    }
    for (c, d, w, h) in [(100, 50, 21, 11), (30, 30, 5, 5), (30, 30, 3, 3), (30, 30, 0, 9), (40, 30, -11, 9)] {
        out += &format!("rund {c},{d} mit {w},{h}: {}\n", parts(CreateRoundRectRgn(0, 0, c, d, w, h)));
    }
    let points = [[0, 0], [20, 0], [20, 20], [0, 20], [5, 5], [15, 5], [15, 15], [5, 15], [30, 0], [40, 10], [30, 10]];
    for (counts, mode) in [(&[4, 4, 3][..], 1), (&[4, 4, 3], 2), (&[4, 1], 1), (&[4, 0, 4], 1), (&[2, 2], 1), (&[4], 3), (&[], 1), (&[1], 1)] {
        SetLastError(77);
        let region = CreatePolyPolygonRgn(points.as_ptr(), counts.as_ptr(), counts.len() as i32, mode);
        out += &format!("Vielecke {counts:?} {mode}: {} {}\n", region != 0, parts(region));
    }

    // Ausschnitte
    let dc = CreateCompatibleDC(0);
    let mut bits = null_mut();
    let head = [40u32, 16, -8i32 as u32, 0x20_0001, 0, 0, 0, 0, 0, 0, 0];
    out += &format!("frisch {}\n", clips(dc));
    let bitmap = CreateDIBSection(dc, head.as_ptr().cast(), 0, &mut bits, 0, 0);
    let old = SelectObject(dc, bitmap);
    picture(bits);
    out += &format!("mit Bild {}\n", clips(dc));
    let inner = CreateRectRgn(2, 1, 12, 7);
    for mode in [2, 1, 3, 4, 5, 6] {
        SelectClipRgn(dc, 0);
        out += &format!("ExtSelectClipRgn {mode}: {} {}", ExtSelectClipRgn(dc, inner, mode), clips(dc));
        out += &format!(" ohne Bereich {}\n", ExtSelectClipRgn(dc, 0, mode));
    }
    SelectClipRgn(dc, 0);
    out += &format!("leer verschoben {} {}\n", OffsetClipRgn(dc, 3, 3), clips(dc));
    SelectClipRgn(dc, inner);
    out += &format!("verschoben {} {}\n", OffsetClipRgn(dc, 3, -2), clips(dc));
    out += &format!("SetMetaRgn {} {}\n", SetMetaRgn(dc), clips(dc));
    out += &format!("noch einmal {} {}\n", SetMetaRgn(dc), clips(dc));
    SelectClipRgn(dc, inner);
    out += &format!("beide {}\n", clips(dc));
    PatBlt(dc, 0, 0, 16, 8, 0x42);
    out += &format!("{}\n", picture(bits));
    out += &format!("ohne Ecke {} {}\n", ExcludeClipRect(dc, 0, 0, 7, 3), clips(dc));
    out += &format!("SetMetaRgn {} {}\n", SetMetaRgn(dc), clips(dc));
    out += &format!("Rechteck {} {}\n", IntersectClipRect(dc, 0, 0, 8, 4), clips(dc));
    DeleteDC(dc);
    let dc = CreateCompatibleDC(0);
    SelectObject(dc, bitmap);
    SelectObject(dc, GetStockObject(4));
    SetViewportOrgEx(dc, 1, 1, null_mut());
    out += &format!("PaintRgn {} {}\n", PaintRgn(dc, inner), picture(bits));
    out += &format!("InvertRgn {} {}\n", InvertRgn(dc, inner), picture(bits));
    SetViewportOrgEx(dc, 0, 0, null_mut());

    // Linien Punkt für Punkt
    for (x, y, to_x, to_y) in [(0, 0, 5, 2), (5, 2, 0, 0), (0, 0, 2, 5), (3, 3, 3, 3), (0, 0, -4, 3), (1, 1, 9, 2), (0, 0, 4, 4), (0, 0, 0, -3), (0, 0, 7, -3)] {
        let done = LineDDA(x, y, to_x, to_y, seen, 100);
        out += &format!("LineDDA {x},{y} bis {to_x},{to_y}: {done} {:?}\n", core::mem::take(&mut *(&raw mut SEEN)));
    }

    // Bilder
    for (width, height, depth) in [(5, 2, 1), (5, 2, 32), (3, 2, 4), (3, 2, 8), (3, 2, 16), (3, 2, 24)] {
        let bitmap = CreateBitmap(width, height, 1, depth, null());
        let from: [u8; 64] = core::array::from_fn(|i| (i * 7 + 1) as u8);
        let mut to = [0u8; 64];
        let needed = GetBitmapBits(bitmap, 0, null_mut());
        out += &format!("Bild {width}x{height}x{depth}: braucht {needed}, gesetzt {}, geholt {} {:?}", SetBitmapBits(bitmap, 13, from.as_ptr()), GetBitmapBits(bitmap, 60, to.as_mut_ptr()), &to[..42]);
        let mut info = [0u32; 8];
        let size = GetObjectW(bitmap, core::mem::size_of::<nt::Word>() as i32 + 24, info.as_mut_ptr().cast());
        out += &format!(" {} {:?}\n", size != 0, &info[..5]);
        DeleteObject(bitmap);
    }
    for (width, height, stride, planes, depth) in [(5, 3, 2, 1, 1), (5, 3, 0, 1, 1), (5, 3, 20, 1, 32), (5, 3, 3, 1, 1), (-5i32, 3i32, 2, 1, 1), (0, 0, 0, 1, 1), (5, 3, 2, 2, 1), (5, 3, 2, 1, 5)] {
        let given = [0u32, width as u32, height as u32, stride, planes | depth << 16, 0, 0, 0];
        SetLastError(77);
        let bitmap = CreateBitmapIndirect(given.as_ptr().cast());
        let mut info = [0u32; 8];
        GetObjectW(bitmap, core::mem::size_of::<nt::Word>() as i32 + 24, info.as_mut_ptr().cast());
        out += &format!("indirekt {width}x{height} {stride} {planes} {depth}: {} {:?} Fehler {}\n", bitmap != 0, &info[..5], GetLastError());
        DeleteObject(bitmap);
    }
    let screen = CreateDiscardableBitmap(dc, 4, 5);
    let mut size = [7; 2];
    out += &format!("verwerfbar {} Maße {} {size:?}", screen != 0, GetBitmapDimensionEx(screen, &mut size));
    out += &format!(" {} {size:?}", SetBitmapDimensionEx(screen, 30, 40, &mut size));
    out += &format!(" {} {size:?}\n", GetBitmapDimensionEx(screen, &mut size));
    DeleteObject(screen);

    // Muster aus einem Bild, und wo es beginnt
    let pattern = [40u32, 4, 2, 0x20_0001, 0, 0, 0, 0, 0, 0, 0xff_0000, 0, 0xff, 0xff_ffff, 0xff_ffff, 0xff_ffff, 0, 0];
    let brush = CreateDIBPatternBrushPt(pattern.as_ptr().cast(), 0);
    let mut at = [7; 2];
    out += &format!("Muster {} falsch {}\n", brush != 0, CreateDIBPatternBrushPt(pattern.as_ptr().cast(), 3));
    SelectObject(dc, brush);
    PatBlt(dc, 0, 0, 16, 4, 0xf0_0021);
    out += &format!("{}\n", picture(bits));
    out += &format!("Ursprung {} {at:?}", GetBrushOrgEx(dc, &mut at));
    out += &format!(" {} {at:?}", SetBrushOrgEx(dc, 1, 1, &mut at));
    out += &format!(" {} {at:?}", SetBrushOrgEx(dc, -9, 13, &mut at));
    out += &format!(" {} {at:?}", GetBrushOrgEx(dc, &mut at));
    out += &format!(" {} {at:?}\n", FixBrushOrgEx(dc, 5, 5, &mut at));
    PatBlt(dc, 0, 0, 16, 4, 0xf0_0021);
    out += &format!("{}\n", picture(bits));
    out += &format!("Ecke {} {at:?}\n", GetDCOrgEx(dc, &mut at));

    // Übertragen mit Maske
    let source = CreateCompatibleDC(0);
    let colors: [u32; 16] = [0xff_0000, 0xff00, 0xff, 0, 0xff_0000, 0xff00, 0xff, 0, 0xff_0000, 0xff00, 0xff, 0, 0xff_0000, 0xff00, 0xff, 0];
    let red = CreateBitmap(4, 4, 1, 32, colors.as_ptr());
    SelectObject(source, red);
    let mask = CreateBitmap(4, 4, 1, 1, [0x90_00a0u32, 0xf0_0000].as_ptr());
    for (x, width, code) in [(0, 4, 0xaacc_0020u32), (0, 4, 0xcc_0020), (1, 3, 0xaacc_0020), (0, 4, 0x3300_0000 | 0xcc_0020)] {
        SetLastError(77);
        let done = MaskBlt(dc, 1, 1, width, 4, source, x, 0, mask, x, 0, code);
        out += &format!("Maske {x} {width} {code:x}: {done} {}\n", picture(bits));
    }
    let done = MaskBlt(dc, 1, 1, 4, 4, source, 0, 0, 0, 0, 0, 0xcc_0020);
    out += &format!("ohne Maske {done} {}\n", picture(bits));
    let done = MaskBlt(dc, 1, 1, 6, 4, source, 0, 0, mask, 0, 0, 0xaacc_0020);
    out += &format!("zu kleine Maske {done} {}\n", picture(bits));
    let done = MaskBlt(dc, 1, 1, 4, 4, source, 0, 0, red, 0, 0, 0xaacc_0020);
    out += &format!("bunte Maske {done} {}\n", picture(bits));

    // Welcher Punkt der Quelle kommt wohin?
    let line: Vec<u32> = (1..=16).collect();
    let numbers = CreateBitmap(16, 1, 1, 32, line.as_ptr());
    SelectObject(source, numbers);
    let before = SetStretchBltMode(dc, 3);
    for (from, to) in [(4, 4), (4, 6), (4, 10), (4, 3), (5, 3), (8, 3), (3, 4), (7, 2), (15, 5), (5, 15), (4, 2), (2, 4)] {
        for (start, width) in [(0, to), (to, -to)] {
            for from_x in [0, from] {
                StretchBlt(dc, start, 0, width, 1, source, from_x, 0, if from_x == 0 { from } else { -from }, 1, 0xcc_0020);
                GdiFlush();
                let seen: Vec<(usize, u32)> = (0..16).map(|x| (x, bits.add(x).read() & 0xff_ffff)).filter(|(_, pixel)| *pixel != 0xff_ffff).collect();
                out += &format!("{from} auf {width} ab {from_x}: ab {:?} {:?}\n", seen.first().map(|(x, _)| x), seen.iter().map(|(_, pixel)| pixel).collect::<Vec<_>>());
                picture(bits);
            }
        }
    }
    SetStretchBltMode(dc, before);
    SelectObject(source, red);
    DeleteObject(numbers);

    // Schraffuren und Bilder mit nur zwei Farben: Die kommen vom Ziel
    SetTextColor(dc, 0xff);
    SetBkColor(dc, 0xff00);
    for style in 0..=12 {
        let brush = CreateHatchBrush(style, 0);
        let old = SelectObject(dc, brush);
        let mut info = [0u32; 6];
        let size = GetObjectW(brush, 24, info.as_mut_ptr().cast());
        PatBlt(dc, 0, 0, 16, 8, 0xf0_0021);
        out += &format!("Schraffur {style}: {} {} {:?} {}\n", brush != 0, size != 0, &info[..2], picture(bits));
        SetBkMode(dc, 1);
        PatBlt(dc, 0, 0, 16, 8, 0xf0_0021);
        out += &format!("    ohne Hintergrund {}\n", picture(bits));
        SetBkMode(dc, 2);
        SelectObject(dc, old);
        DeleteObject(brush);
    }
    let two = CreatePatternBrush(mask);
    let before = SelectObject(dc, two);
    PatBlt(dc, 0, 0, 16, 8, 0xf0_0021);
    out += &format!("Muster aus zwei Farben {}\n", picture(bits));
    SelectObject(dc, before);
    let mono = CreateCompatibleDC(0);
    let small = CreateCompatibleBitmap(mono, 16, 8);
    let mut info = [0u32; 8];
    GetObjectW(small, core::mem::size_of::<nt::Word>() as i32 + 24, info.as_mut_ptr().cast());
    out += &format!("passend zum leeren Speicher-DC {:?}\n", &info[..5]);
    SelectObject(mono, small);
    SetBkColor(source, 0xff_0000);
    PatBlt(mono, 0, 0, 16, 8, 0x42);
    out += &format!("in zwei Farben {}", BitBlt(mono, 1, 1, 4, 4, source, 0, 0, 0xcc_0020));
    BitBlt(dc, 0, 0, 16, 8, mono, 0, 0, 0xcc_0020);
    out += &format!(" {}\n", picture(bits));
    SetBkColor(source, 0xff);
    BitBlt(mono, 1, 1, 4, 4, source, 0, 0, 0xcc_0020);
    BitBlt(dc, 0, 0, 16, 8, mono, 0, 0, 0x88_00c6);
    out += &format!("noch einmal, mit und {}\n", picture(bits));
    for color in [0xffu32, 0x1234_5678, 0x0200_00ff] {
        SetTextColor(dc, color);
        out += &format!("Farbe {:x} ", GetTextColor(dc));
    }
    SetTextColor(dc, 0);
    SetBkColor(dc, 0xff_ffff);
    for points in [[[2, 1], [6, 1], [2, 5]], [[6, 1], [6, 5], [2, 1]], [[1, 1], [9, 1], [5, 5]]] {
        let done = PlgBlt(dc, points.as_ptr(), source, 0, 0, 4, 4, 0, 0, 0);
        out += &format!("\nschräg {points:?} {done} {}", picture(bits));
        let done = PlgBlt(dc, points.as_ptr(), source, 0, 0, 4, 4, mask, 0, 0);
        out += &format!(" mit Maske {done} {}", picture(bits));
    }
    out += "\n";
    DeleteDC(mono);

    // Ausmalen
    let green = CreateSolidBrush(0xff00);
    SelectObject(dc, green);
    for (x, y, color, kind) in [(0, 0, 0u32, 0u32), (5, 3, 0, 0), (5, 3, 0xff_ffff, 1), (3, 3, 0, 1), (4, 4, 0, 0), (50, 3, 0, 0), (5, 3, 0, 1)] {
        for i in 3..10 {
            for (x, y) in [(i, 2), (i, 6), (3, (i - 1).min(6)), (9, (i - 1).min(6))] {
                SetPixel(dc, x, y, 0);
            }
        }
        SetLastError(77);
        let done = ExtFloodFill(dc, x, y, color, kind);
        let error = GetLastError();
        out += &format!("Ausmalen {x},{y} {color:x} {kind}: {done} Fehler {error} {}\n", picture(bits));
    }

    // Was sich verändert hat
    macro_rules! bounds {
        ($flags:expr) => {{
            let mut area = NONE;
            let done = GetBoundsRect(dc, &mut area, $flags);
            out += &format!("Umriss {done} {area:?}\n");
        }};
    }
    bounds!(0);
    let area = rect(3, 2, 10, 5);
    for (given, flags) in [(null(), 0u32), (null(), 4), (&raw const area, 2), (&raw const area, 6), (null(), 0), (null(), 1), (null(), 8), (null(), 4)] {
        out += &format!("SetBoundsRect {} {flags}: {}, ", !given.is_null(), SetBoundsRect(dc, given, flags));
        bounds!(0);
    }
    PatBlt(dc, 3, 3, 2, 2, 0x42);
    bounds!(0);
    SetPixel(dc, 9, 6, 0);
    bounds!(0);
    PatBlt(dc, 14, 6, 9, 9, 0x42);
    bounds!(1);
    bounds!(0);
    PatBlt(dc, 1, 1, 1, 1, 0xaa_0029);
    bounds!(0);
    out += &format!("SetBoundsRect aus {}\n", SetBoundsRect(dc, null(), 8));
    picture(bits);

    // Abstände im Text
    let wide = |text: &str| text.encode_utf16().collect::<Vec<u16>>();
    let width = |text: &str| {
        let (mut size, text) = ([0; 2], wide(text));
        GetTextExtentPoint32W(dc, text.as_ptr(), text.len() as i32, &mut size);
        size[0]
    };
    let usual = [width("a b c"), width("abc"), width("")];
    let changed = || [width("a b c") - usual[0], width("abc") - usual[1], width("") - usual[2]];
    out += &format!("Abstand {}", GetTextCharacterExtra(dc));
    for extra in [3, -1, 0] {
        out += &format!(", {extra}: vorher {} {:?}", SetTextCharacterExtra(dc, extra), changed());
    }
    for (extra, count) in [(10, 2), (11, 2), (7, 5), (-3, 1), (5, 0), (0, 0)] {
        out += &format!(", {extra} auf {count}: {} {:?}", SetTextJustification(dc, extra, count), changed());
    }
    SetLastError(77);
    out += &format!("\nfalscher DC {:x} {:x}", GetTextCharacterExtra(0x1234), SetTextCharacterExtra(0x1234, 5));
    out += &format!(" {} {}\n", SetTextJustification(0x1234, 5, 5), GetStretchBltMode(0x1234));
    out += &format!("Strecken {}", GetStretchBltMode(dc));
    for mode in [3, 4, 9, 0, 1] {
        out += &format!(", {mode}: {} {}", SetStretchBltMode(dc, mode), GetStretchBltMode(dc));
    }
    out += &format!("\nMapper {} {}\n", SetMapperFlags(dc, 1), SetMapperFlags(dc, 0));
    out += &format!("Arten {:?}\n", [bitmap, inner, green, dc, GetStockObject(15), GetStockObject(7), GetStockObject(13)].map(|object| GetObjectType(object)));
    SelectObject(dc, old);
    DeleteDC(source);
    DeleteDC(dc);
    out
}
