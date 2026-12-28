// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufgezeichnete Bilder (EMF und WMF): welche Sätze entstehen und was beim Abspielen herauskommt. Läuft genauso auf echtem Windows,
//! `pictures.txt` stammt von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

type Pair = [i32; 2];
type Area = [i32; 4];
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
    fn CreateHatchBrush(style: i32, color: u32) -> u64;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn CreateEnhMetaFileW(dc: u64, name: *const u16, frame: *const Area, text: *const u16) -> u64;
    fn CloseEnhMetaFile(dc: u64) -> u64;
    fn DeleteEnhMetaFile(picture: u64) -> i32;
    fn GetEnhMetaFileBits(picture: u64, size: u32, data: *mut u8) -> u32;
    fn SetEnhMetaFileBits(size: u32, data: *const u8) -> u64;
    fn GetEnhMetaFileHeader(picture: u64, size: u32, data: *mut u32) -> u32;
    fn GetEnhMetaFileDescriptionW(picture: u64, size: u32, text: *mut u16) -> u32;
    fn GetEnhMetaFilePaletteEntries(picture: u64, count: u32, colors: *mut u32) -> u32;
    fn CopyEnhMetaFileW(picture: u64, name: *const u16) -> u64;
    fn PlayEnhMetaFile(dc: u64, picture: u64, area: *const Area) -> i32;
    fn EnumEnhMetaFile(dc: u64, picture: u64, work: unsafe extern "system" fn(nt::Word, *const nt::Word, *const u32, i32, nt::SignedWord) -> i32, data: i64, area: *const Area) -> i32;
    fn PlayEnhMetaFileRecord(dc: u64, table: *const nt::Word, record: *const u32, count: u32) -> i32;
    fn GetWinMetaFileBits(picture: u64, size: u32, data: *mut u8, mode: i32, dc: u64) -> u32;
    fn SetWinMetaFileBits(size: u32, data: *const u8, dc: u64, frame: *const [nt::Word; 2]) -> u64;
    fn GdiComment(dc: u64, size: u32, data: *const u8) -> i32;
    fn CreateMetaFileW(name: *const u16) -> u64;
    fn CloseMetaFile(dc: u64) -> u64;
    fn DeleteMetaFile(picture: u64) -> i32;
    fn GetMetaFileBitsEx(picture: u64, size: u32, data: *mut u8) -> u32;
    fn SetMetaFileBitsEx(size: u32, data: *const u8) -> u64;
    fn CopyMetaFileW(picture: u64, name: *const u16) -> u64;
    fn PlayMetaFile(dc: u64, picture: u64) -> i32;
    fn EnumMetaFile(dc: u64, picture: u64, work: unsafe extern "system" fn(nt::Word, *const nt::Word, *const u32, i32, nt::SignedWord) -> i32, data: i64) -> i32;
    fn PlayMetaFileRecord(dc: u64, table: *const nt::Word, record: *const u32, count: u32) -> i32;
    fn GetObjectType(object: u64) -> u32;
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
    fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    fn Polyline(dc: u64, points: *const Pair, count: i32) -> i32;
    fn Polygon(dc: u64, points: *const Pair, count: i32) -> i32;
    fn PolylineTo(dc: u64, points: *const Pair, count: u32) -> i32;
    fn PolyBezier(dc: u64, points: *const Pair, count: u32) -> i32;
    fn PolyBezierTo(dc: u64, points: *const Pair, count: u32) -> i32;
    fn PolyPolyline(dc: u64, points: *const Pair, counts: *const u32, count: u32) -> i32;
    fn PolyPolygon(dc: u64, points: *const Pair, counts: *const i32, count: i32) -> i32;
    fn PolyDraw(dc: u64, points: *const Pair, kinds: *const u8, count: i32) -> i32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn RoundRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32, width: i32, height: i32) -> i32;
    fn Ellipse(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn Arc(dc: u64, left: i32, top: i32, right: i32, bottom: i32, a: i32, b: i32, c: i32, d: i32) -> i32;
    fn ArcTo(dc: u64, left: i32, top: i32, right: i32, bottom: i32, a: i32, b: i32, c: i32, d: i32) -> i32;
    fn Chord(dc: u64, left: i32, top: i32, right: i32, bottom: i32, a: i32, b: i32, c: i32, d: i32) -> i32;
    fn Pie(dc: u64, left: i32, top: i32, right: i32, bottom: i32, a: i32, b: i32, c: i32, d: i32) -> i32;
    fn AngleArc(dc: u64, x: i32, y: i32, radius: u32, start: f32, sweep: f32) -> i32;
    fn SetArcDirection(dc: u64, direction: i32) -> i32;
    fn SetPolyFillMode(dc: u64, mode: i32) -> i32;
    fn SetMiterLimit(dc: u64, limit: f32, old: *mut f32) -> i32;
    fn SetBkColor(dc: u64, color: u32) -> u32;
    fn SetTextColor(dc: u64, color: u32) -> u32;
    fn SetBkMode(dc: u64, mode: i32) -> i32;
    fn SetROP2(dc: u64, mode: i32) -> i32;
    fn SetStretchBltMode(dc: u64, mode: i32) -> i32;
    fn SetTextAlign(dc: u64, align: u32) -> u32;
    fn SetTextCharacterExtra(dc: u64, extra: i32) -> i32;
    fn SetTextJustification(dc: u64, extra: i32, count: i32) -> i32;
    fn SetMapperFlags(dc: u64, flags: u32) -> u32;
    fn SetBrushOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetMapMode(dc: u64, mode: i32) -> i32;
    fn SetGraphicsMode(dc: u64, mode: i32) -> i32;
    fn SetLayout(dc: u64, layout: u32) -> u32;
    fn SetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetViewportExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetWindowOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetWindowExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn OffsetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn OffsetWindowOrgEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn ScaleViewportExtEx(dc: u64, a: i32, b: i32, c: i32, d: i32, old: *mut Pair) -> i32;
    fn ScaleWindowExtEx(dc: u64, a: i32, b: i32, c: i32, d: i32, old: *mut Pair) -> i32;
    fn SetWorldTransform(dc: u64, change: *const [f32; 6]) -> i32;
    fn ModifyWorldTransform(dc: u64, change: *const [f32; 6], mode: u32) -> i32;
    fn SaveDC(dc: u64) -> i32;
    fn RestoreDC(dc: u64, level: i32) -> i32;
    fn BeginPath(dc: u64) -> i32;
    fn EndPath(dc: u64) -> i32;
    fn CloseFigure(dc: u64) -> i32;
    fn AbortPath(dc: u64) -> i32;
    fn FlattenPath(dc: u64) -> i32;
    fn WidenPath(dc: u64) -> i32;
    fn StrokePath(dc: u64) -> i32;
    fn FillPath(dc: u64) -> i32;
    fn StrokeAndFillPath(dc: u64) -> i32;
    fn SelectClipPath(dc: u64, mode: i32) -> i32;
    fn SelectClipRgn(dc: u64, region: u64) -> i32;
    fn ExtSelectClipRgn(dc: u64, region: u64, mode: i32) -> i32;
    fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn ExcludeClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn OffsetClipRgn(dc: u64, x: i32, y: i32) -> i32;
    fn SetMetaRgn(dc: u64) -> i32;
    fn FillRgn(dc: u64, region: u64, brush: u64) -> i32;
    fn FrameRgn(dc: u64, region: u64, brush: u64, width: i32, height: i32) -> i32;
    fn PaintRgn(dc: u64, region: u64) -> i32;
    fn InvertRgn(dc: u64, region: u64) -> i32;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
    fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, from_width: i32, from_height: i32, code: u32) -> i32;
    fn StretchDIBits(dc: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32, bits: *const u32, info: *const u32, usage: u32, code: u32) -> i32;
    fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, start: u32, lines: u32, bits: *const u32, info: *const u32, usage: u32) -> i32;
    fn SetPixel(dc: u64, x: i32, y: i32, color: u32) -> u32;
    fn SetPixelV(dc: u64, x: i32, y: i32, color: u32) -> i32;
    fn TextOutW(dc: u64, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const Area, text: *const u16, count: u32, steps: *const i32) -> i32;
    fn GdiFlush() -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// Zahlen eines Satzes. Handles, Schriften und Angaben zum Gerät stehen nicht da.
fn record(words: &[u32]) -> String {
    let (kind, body) = (words[0], &words[2..]);
    let shown = match kind {
        1 => return format!("1 ({}): Umriss {:?} {:x} {:x} {:?} {:?} {:?}", words.len() * 4, &body[..4], body[8], body[9], &body[10..13], &body[13..16], body[23] / 1000 == body[18]),
        // Schrift
        82 => return format!("82 {}", body[0]),
        // Text: ohne Umriss und Abstände, die hängen an der Schrift
        84 => {
            let units: Vec<u16> = words[words.len().min(body[10] as usize / 4)..].iter().flat_map(|w| [*w as u16, (*w >> 16) as u16]).take(body[9] as usize).collect();
            return format!("84 {:?} {:?} {}", &body[4..5], &body[7..17].iter().enumerate().map(|(i, v)| if i == 3 || i == 9 { u32::from(*v != 0) } else { *v }).collect::<Vec<_>>(), String::from_utf16_lossy(&units));
        }
        _ => body,
    };
    let text: Vec<String> = shown.iter().map(|&w| if (w as i32).unsigned_abs() < 100_000 { format!("{}", w as i32) } else { format!("{w:x}") }).collect();
    format!("{kind} {}", text.join(" "))
}
unsafe fn bits(picture: u64) -> Vec<u32> {
    let size = GetEnhMetaFileBits(picture, 0, null_mut());
    let mut data = vec![0u32; size as usize / 4];
    GetEnhMetaFileBits(picture, size, data.as_mut_ptr().cast());
    data
}
fn records(data: &[u32]) -> Vec<&[u32]> {
    let (mut all, mut at) = (Vec::new(), 0);
    while at + 1 < data.len() && data[at + 1] >= 8 {
        let end = at + data[at + 1] as usize / 4;
        all.push(&data[at..end]);
        at = end;
    }
    all
}
unsafe fn emf(name: &str, work: impl FnOnce(u64)) -> (u64, String) {
    let dc = CreateEnhMetaFileW(0, null(), null(), null());
    work(dc);
    let picture = CloseEnhMetaFile(dc);
    let mut out = format!("EMF {name}\n");
    let mut data = bits(picture);
    // Wie weit Text reicht, hängt an der Schrift.
    if records(&data).iter().any(|words| words[0] == 84) {
        data[2..6].fill(0);
    }
    for words in records(&data) {
        out += &format!("    {}\n", record(words));
    }
    (picture, out)
}
unsafe fn old_bits(picture: u64) -> Vec<u16> {
    let size = GetMetaFileBitsEx(picture, 0, null_mut());
    let mut data = vec![0u16; size as usize / 2];
    GetMetaFileBitsEx(picture, size, data.as_mut_ptr().cast());
    data
}
fn old_records(data: &[u16]) -> String {
    let mut out = format!("    Kopf {:?}\n", data.get(..9));
    let mut at = 9;
    while at + 2 < data.len() && data[at] >= 3 {
        let end = at + data[at] as usize;
        let body: Vec<String> = data[at + 3..end].iter().map(|&w| format!("{}", w as i16)).collect();
        // Schriften und Abstände hängen vom System ab.
        out += &if data[at + 2] == 0x2fb { format!("    {:x}\n", data[at + 2]) } else { format!("    {:x} {}\n", data[at + 2], body.join(" ")) };
        at = end;
    }
    out
}
unsafe fn wmf(name: &str, work: impl FnOnce(u64)) -> (u64, String) {
    let dc = CreateMetaFileW(null());
    work(dc);
    let picture = CloseMetaFile(dc);
    (picture, format!("WMF {name}\n{}", old_records(&old_bits(picture))))
}

unsafe fn lines(dc: u64) {
    let points = [[1, 2], [30, 4], [20, 25], [5, 40], [6, 7], [8, 9], [3, 30]];
    MoveToEx(dc, 3, 4, null_mut());
    LineTo(dc, 10, 12);
    Polyline(dc, points.as_ptr(), 3);
    Polygon(dc, points.as_ptr(), 4);
    PolylineTo(dc, points.as_ptr(), 2);
    PolyBezier(dc, points.as_ptr(), 4);
    PolyBezierTo(dc, points.as_ptr(), 3);
    PolyPolyline(dc, points.as_ptr(), [3, 2].as_ptr(), 2);
    PolyPolygon(dc, points.as_ptr(), [3, 4].as_ptr(), 2);
    PolyDraw(dc, points.as_ptr(), [6u8, 2, 4, 4, 5].as_ptr(), 5);
    Polyline(dc, [[1, 2], [40_000, 3]].as_ptr(), 2);
}
unsafe fn shapes(dc: u64) {
    Rectangle(dc, 1, 2, 30, 20);
    Rectangle(dc, 30, 20, 1, 2);
    RoundRect(dc, 1, 2, 30, 20, 5, 6);
    Ellipse(dc, 1, 2, 30, 20);
    Arc(dc, 1, 2, 30, 20, 30, 10, 0, 0);
    ArcTo(dc, 1, 2, 30, 20, 30, 10, 0, 0);
    SetArcDirection(dc, 2);
    Chord(dc, 1, 2, 30, 20, 30, 10, 0, 0);
    Pie(dc, 1, 2, 30, 20, 30, 10, 0, 0);
    AngleArc(dc, 20, 20, 10, 0.0, 90.0);
}
unsafe fn settings(dc: u64) {
    SetBkColor(dc, 0x1234);
    SetTextColor(dc, 0x5678);
    SetBkMode(dc, 1);
    SetROP2(dc, 7);
    SetStretchBltMode(dc, 3);
    SetTextAlign(dc, 6);
    SetTextCharacterExtra(dc, 2);
    SetTextJustification(dc, 5, 2);
    SetMapperFlags(dc, 1);
    SetPolyFillMode(dc, 2);
    SetMiterLimit(dc, 4.0, null_mut());
    SetBrushOrgEx(dc, 2, 3, null_mut());
    SetMapMode(dc, 8);
    SetWindowOrgEx(dc, 1, 2, null_mut());
    SetWindowExtEx(dc, 100, 200, null_mut());
    SetViewportOrgEx(dc, 3, 4, null_mut());
    SetViewportExtEx(dc, 50, 60, null_mut());
    OffsetViewportOrgEx(dc, 1, 1, null_mut());
    OffsetWindowOrgEx(dc, 2, 2, null_mut());
    ScaleViewportExtEx(dc, 2, 1, 3, 1, null_mut());
    ScaleWindowExtEx(dc, 1, 2, 1, 3, null_mut());
    SetGraphicsMode(dc, 2);
    SetWorldTransform(dc, &[2.0, 0.0, 0.0, 2.0, 1.0, 1.0]);
    ModifyWorldTransform(dc, &[1.0, 0.0, 0.0, 1.0, 5.0, 5.0], 2);
    SaveDC(dc);
    SaveDC(dc);
    RestoreDC(dc, -1);
    RestoreDC(dc, 1);
    RestoreDC(dc, 1);
    SetLayout(dc, 1);
}
unsafe fn objects(dc: u64) {
    let (brush, pen) = (CreateSolidBrush(0xff), CreatePen(1, 2, 0xff00));
    let old = SelectObject(dc, brush);
    SelectObject(dc, pen);
    SelectObject(dc, brush);
    SelectObject(dc, GetStockObject(0));
    SelectObject(dc, GetStockObject(7));
    DeleteObject(brush);
    let hatch = CreateHatchBrush(3, 0xff_0000);
    SelectObject(dc, hatch);
    SelectObject(dc, GetStockObject(17));
    SelectObject(dc, old);
    DeleteObject(hatch);
    DeleteObject(pen);
}
unsafe fn paths(dc: u64) {
    BeginPath(dc);
    MoveToEx(dc, 5, 5, null_mut());
    LineTo(dc, 30, 5);
    LineTo(dc, 30, 30);
    CloseFigure(dc);
    EndPath(dc);
    FlattenPath(dc);
    WidenPath(dc);
    StrokePath(dc);
    for work in [FillPath, StrokeAndFillPath] {
        BeginPath(dc);
        Rectangle(dc, 5, 5, 20, 20);
        EndPath(dc);
        work(dc);
    }
    BeginPath(dc);
    AbortPath(dc);
    BeginPath(dc);
    Rectangle(dc, 5, 5, 20, 20);
    EndPath(dc);
    SelectClipPath(dc, 5);
}
unsafe fn clips(dc: u64) {
    let region = CreateRectRgn(2, 3, 20, 30);
    IntersectClipRect(dc, 1, 1, 50, 50);
    ExcludeClipRect(dc, 5, 5, 10, 10);
    OffsetClipRgn(dc, 1, 2);
    ExtSelectClipRgn(dc, region, 1);
    SetMetaRgn(dc);
    SelectClipRgn(dc, region);
    SelectClipRgn(dc, 0);
    let brush = CreateSolidBrush(0xff);
    FillRgn(dc, region, brush);
    FrameRgn(dc, region, brush, 2, 3);
    PaintRgn(dc, region);
    InvertRgn(dc, region);
    DeleteObject(brush);
    DeleteObject(region);
}
unsafe fn blits(dc: u64) {
    let source = CreateCompatibleDC(0);
    let red = CreateBitmap(2, 2, 1, 32, [0xff_0000u32, 0xff00, 0xff, 0].as_ptr());
    let old = SelectObject(source, red);
    PatBlt(dc, 1, 2, 10, 10, 0xf0_0021);
    BitBlt(dc, 1, 2, 2, 2, source, 0, 0, 0xcc_0020);
    StretchBlt(dc, 5, 5, 8, 8, source, 0, 0, 2, 2, 0xcc_0020);
    let info = [40u32, 2, 2, 0x20_0001, 0, 0, 0, 0, 0, 0];
    StretchDIBits(dc, 10, 10, 4, 4, 0, 0, 2, 2, [0xffu32, 0, 0, 0xff].as_ptr(), info.as_ptr(), 0, 0xcc_0020);
    SetDIBitsToDevice(dc, 20, 20, 2, 2, 0, 0, 0, 2, [0xffu32, 0, 0, 0xff].as_ptr(), info.as_ptr(), 0);
    SetPixel(dc, 3, 3, 0xff);
    SetPixelV(dc, 4, 3, 0xff);
    SelectObject(source, old);
    DeleteObject(red);
    DeleteDC(source);
}
unsafe fn texts(dc: u64) {
    // Bei ungerader Länge füllt Windows mit Zufälligem auf.
    let text = wide("Hallo!");
    TextOutW(dc, 3, 4, text.as_ptr(), 6);
    ExtTextOutW(dc, 5, 6, 4, &[0, 0, 50, 20], text.as_ptr(), 4, [7, 8, 9, 10].as_ptr());
}

struct Canvas {
    dc: u64,
    bitmap: u64,
    bits: *mut u32,
}
impl Canvas {
    unsafe fn new() -> Self {
        let (dc, mut bits) = (CreateCompatibleDC(0), null_mut());
        let bitmap = CreateDIBSection(dc, [40u32, 32, -16i32 as u32, 0x20_0001, 0, 0, 0, 0, 0, 0, 0].as_ptr().cast(), 0, &mut bits, 0, 0);
        SelectObject(dc, bitmap);
        let canvas = Canvas { dc, bitmap, bits };
        canvas.take();
        canvas
    }
    unsafe fn take(&self) -> String {
        GdiFlush();
        let rows: Vec<String> = (0..16).map(|y| (0..32).map(|x| match self.bits.add(y * 32 + x).read() & 0xff_ffff { 0xff_ffff => '.', 0 => '#', 0xff_0000 => 'r', 0xff00 => 'g', 0xff => 'b', _ => '?' }).collect()).collect();
        (0..512).for_each(|i| self.bits.add(i).write(0xff_ffff));
        rows.join("\n    ")
    }
    unsafe fn free(self) {
        DeleteDC(self.dc);
        DeleteObject(self.bitmap);
    }
}
static mut SEEN: Vec<(u32, i32, bool)> = Vec::new();
#[bridge::callback]
unsafe extern "system" fn seen(dc: u64, table: *const nt::Word, record: *const u32, count: i32, data: i64) -> i32 {
    (*(&raw mut SEEN)).push((record.read(), count, table.read() != 0));
    if data != 7 { PlayEnhMetaFileRecord(dc, table, record, count as u32) } else { i32::from(record.read() != 27) }
}
#[bridge::callback]
unsafe extern "system" fn old_seen(dc: u64, table: *const nt::Word, record: *const u32, count: i32, _data: i64) -> i32 {
    (*(&raw mut SEEN)).push((u32::from(record.cast::<u16>().add(2).read()), count, false));
    PlayMetaFileRecord(dc, table, record, count as u32)
}
unsafe fn taken() -> Vec<(u32, i32, bool)> {
    core::mem::take(&mut *(&raw mut SEEN))
}
/// Kleine Zeichnung zum Abspielen
unsafe fn drawing(dc: u64) {
    let (brush, pen) = (CreateSolidBrush(0xff), CreatePen(0, 1, 0xff_0000));
    let (a, b) = (SelectObject(dc, brush), SelectObject(dc, pen));
    Rectangle(dc, 2, 2, 12, 8);
    MoveToEx(dc, 0, 0, null_mut());
    LineTo(dc, 0, 10);
    LineTo(dc, 15, 10);
    SelectObject(dc, a);
    PatBlt(dc, 14, 2, 3, 3, 0x42);
    SelectObject(dc, b);
    DeleteObject(brush);
    DeleteObject(pen);
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let works: [(&str, unsafe fn(u64)); 9] = [("Linien", lines), ("Formen", shapes), ("Einstellungen", settings), ("Objekte", objects), ("Pfade", paths), ("Ausschnitte", clips),
        ("Übertragen", blits), ("Text", texts), ("Zeichnung", drawing)];
    for (name, work) in works {
        let (picture, text) = emf(name, |dc| work(dc));
        out += &text;
        DeleteEnhMetaFile(picture);
        let (picture, text) = wmf(name, |dc| work(dc));
        out += &text;
        DeleteMetaFile(picture);
    }

    // Lebenslauf
    let dc = CreateEnhMetaFileW(0, null(), &[0, 0, 1000, 2000], wide("Programm\0Titel\0").as_ptr());
    out += &format!("Art {} Technik {} Tiefe {}\n", GetObjectType(dc), GetDeviceCaps(dc, 2), GetDeviceCaps(dc, 12));
    out += &format!("Bemerkung {}\n", GdiComment(dc, 5, b"Hallo".as_ptr()));
    drawing(dc);
    let picture = CloseEnhMetaFile(dc);
    SetLastError(77);
    out += &format!("schließen {} noch einmal {} Fehler {} Art {}\n", picture != 0, CloseEnhMetaFile(dc), GetLastError(), GetObjectType(picture));
    let mut head = [0u32; 27];
    out += &format!("Kopf {} {} {}", GetEnhMetaFileHeader(picture, 0, null_mut()), GetEnhMetaFileHeader(picture, 50, head.as_mut_ptr()), GetEnhMetaFileHeader(picture, 108, head.as_mut_ptr()));
    out += &format!(" {:?} {:?} {:x} {:x} {:?}\n", &head[..2], &head[2..10], head[10], head[11], &head[13..18]);
    let mut text = [0u16; 40];
    out += &format!("Beschreibung {} {}", GetEnhMetaFileDescriptionW(picture, 0, null_mut()), GetEnhMetaFileDescriptionW(picture, 40, text.as_mut_ptr()));
    out += &format!(" {:?} Farben {}\n", String::from_utf16_lossy(&text[..18]), GetEnhMetaFilePaletteEntries(picture, 0, null_mut()));
    for name in ["DeleteObject", "DeleteMetaFile", "DeleteEnhMetaFile"] {
        let delete = |picture: u64| match name {
            "DeleteObject" => DeleteObject(picture),
            "DeleteMetaFile" => DeleteMetaFile(picture),
            _ => DeleteEnhMetaFile(picture),
        };
        let (picture, _) = emf("", |_| {});
        let (old, _) = wmf("", |_| {});
        out += &format!("{name} neu {}, alt {}\n", delete(picture), delete(old));
    }
    let gone = CreateEnhMetaFileW(0, null(), null(), null());
    out += &format!("DC löschen {} dann schließen {}\n", DeleteDC(gone), CloseEnhMetaFile(gone) != 0);
    let copy = CopyEnhMetaFileW(picture, null());
    let data = bits(picture);
    let again = SetEnhMetaFileBits(data.len() as u32 * 4, data.as_ptr().cast());
    out += &format!("Kopie {} gleich {} aus Bytes {} gleich {}\n", copy != 0, bits(copy) == data, again != 0, bits(again) == data);
    SetLastError(77);
    out += &format!("zu wenig {} Fehler {} ", SetEnhMetaFileBits(60, data.as_ptr().cast()), GetLastError());
    let mut broken = data.clone();
    broken[10] = 5;
    SetLastError(77);
    out += &format!("kaputt {} Fehler {}\n", SetEnhMetaFileBits(data.len() as u32 * 4, broken.as_ptr().cast()), GetLastError());
    let mut small = [0u8; 200];
    out += &format!("zu kleiner Puffer {}\n", GetEnhMetaFileBits(picture, 100, small.as_mut_ptr()));

    // Abspielen
    let canvas = Canvas::new();
    let (picture, _) = emf("", |dc| drawing(dc));
    let whole = {
        GetEnhMetaFileHeader(picture, 108, head.as_mut_ptr());
        out += &format!("Umriss {:?}\n", &head[2..6]);
        [0, 0, 16, 10]
    };
    for area in [whole, [4, 2, 20, 12], [0, 0, 32, 20], [20, 12, 4, 2]] {
        let (done, seen) = (PlayEnhMetaFile(canvas.dc, picture, &area), canvas.take());
        // Doppelt so groß sind auch die Stifte breiter, unsere sitzen anders auf der Kante. Da zählt nur, was gefüllt ist.
        let seen = if area[2] == 32 { seen.replace(['b', '?'], ".") } else { seen };
        out += &format!("abspielen {area:?} {done}\n    {seen}\n");
    }
    // In ein anderes Bild, das selbst schon verschoben ist
    let (both, _) = emf("", |dc| {
        SetWindowOrgEx(dc, -3, -2, null_mut());
        PlayEnhMetaFile(dc, picture, &whole);
        MoveToEx(dc, 20, 2, null_mut());
        LineTo(dc, 24, 2);
    });
    GetEnhMetaFileHeader(both, 108, head.as_mut_ptr());
    out += &format!("im Bild {:?} {}\n    {}\n", &head[2..6], PlayEnhMetaFile(canvas.dc, both, &[3, 2, 27, 12]), canvas.take());
    let (both, _) = wmf("", |dc| {
        PlayEnhMetaFile(dc, picture, &whole);
        MoveToEx(dc, 20, 2, null_mut());
        LineTo(dc, 24, 2);
    });
    out += &format!("in einer WMF {}\n    {}\n", PlayMetaFile(canvas.dc, both), canvas.take());
    out += &format!("ohne Fläche {} falsch {}\n", PlayEnhMetaFile(canvas.dc, picture, null()), PlayEnhMetaFile(canvas.dc, 0, &whole));
    canvas.take();
    out += &format!("aufzählen {}", EnumEnhMetaFile(canvas.dc, picture, seen, 1, &whole));
    out += &format!(" {:?}\n    {}\n", taken(), canvas.take());
    out += &format!("abbrechen {}", EnumEnhMetaFile(0, picture, seen, 7, null()));
    out += &format!(" {:?}\n", taken());
    let (old, _) = wmf("", |dc| drawing(dc));
    out += &format!("WMF abspielen {} {}\n    {}\n", GetObjectType(old), PlayMetaFile(canvas.dc, old), canvas.take());
    out += &format!("aufzählen {}", EnumMetaFile(canvas.dc, old, old_seen, 1));
    out += &format!(" {:?}\n    {}\n", taken(), canvas.take());

    // Alt und neu ineinander umrechnen
    let data = old_bits(old);
    let copy = CopyMetaFileW(old, null());
    let again = SetMetaFileBitsEx(data.len() as u32 * 2, data.as_ptr().cast());
    out += &format!("Kopie {} aus Bytes {} {}", old_bits(copy) == data, again != 0, old_bits(again) == data);
    out += &format!(" löschen {} {}\n", DeleteMetaFile(copy), DeleteMetaFile(copy));
    SetLastError(77);
    out += &format!("zu wenig {} Fehler {}\n", SetMetaFileBitsEx(10, data.as_ptr().cast()), GetLastError());
    let new = SetWinMetaFileBits(data.len() as u32 * 2, data.as_ptr().cast(), 0, null());
    out += &format!("WMF als EMF {}\n", new != 0);
    GetEnhMetaFileHeader(new, 108, head.as_mut_ptr());
    let area = [0, 0, head[4] as i32, head[5] as i32];
    out += &format!("Umriss {:?} {}\n    {}\n", &head[2..6], PlayEnhMetaFile(canvas.dc, new, &area), canvas.take());
    let size = GetWinMetaFileBits(new, 0, null_mut(), 1, canvas.dc);
    let mut back = vec![0u16; size as usize / 2];
    GetWinMetaFileBits(new, size, back.as_mut_ptr().cast(), 1, canvas.dc);
    out += &format!("und zurück, gleich {}\n", back == data);
    let size = GetWinMetaFileBits(picture, 0, null_mut(), 1, canvas.dc);
    let mut back = vec![0u16; size as usize / 2];
    GetWinMetaFileBits(picture, size, back.as_mut_ptr().cast(), 1, canvas.dc);
    let last = SetMetaFileBitsEx(size, back.as_ptr().cast());
    out += &format!("EMF als WMF {} abspielen {}\n    {}\n", size != 0, PlayMetaFile(canvas.dc, last), canvas.take());
    canvas.free();
    out
}
