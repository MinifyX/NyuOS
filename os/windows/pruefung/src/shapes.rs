// SPDX-License-Identifier: GPL-2.0-or-later
//! Formen, Verläufe und Bilder von GDI+. Läuft genauso auf echtem Windows, `shapes.txt` stammt von dort.
use alloc::{format, string::String, vec::Vec};
use core::ptr::null;
use nt::Word;

#[bridge::import]
#[link(name = "gdiplus", kind = "raw-dylib")]
extern "system" {
    fn GdiplusStartup(token: *mut u64, input: *const Start, output: *mut u8) -> i32;
    fn GdiplusShutdown(token: u64);
    fn GdipCreatePath(mode: i32, path: *mut u64) -> i32;
    fn GdipDeletePath(path: u64) -> i32;
    fn GdipClosePathFigure(path: u64) -> i32;
    fn GdipAddPathLineI(path: u64, x1: i32, y1: i32, x2: i32, y2: i32) -> i32;
    fn GdipAddPathArc(path: u64, x: f32, y: f32, width: f32, height: f32, start: f32, sweep: f32) -> i32;
    fn GdipAddPathBezier(path: u64, x1: f32, y1: f32, x2: f32, y2: f32, x3: f32, y3: f32, x4: f32, y4: f32) -> i32;
    fn GdipCreateMatrix2(m11: f32, m12: f32, m21: f32, m22: f32, dx: f32, dy: f32, matrix: *mut u64) -> i32;
    fn GdipDeleteMatrix(matrix: u64) -> i32;
    fn GdipTransformPath(path: u64, matrix: u64) -> i32;
    fn GdipCreateSolidFill(color: u32, brush: *mut u64) -> i32;
    fn GdipCreateLineBrushI(from: *const [i32; 2], to: *const [i32; 2], first: u32, second: u32, wrap: i32, brush: *mut u64) -> i32;
    fn GdipCloneBrush(brush: u64, clone: *mut u64) -> i32;
    fn GdipDeleteBrush(brush: u64) -> i32;
    fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut u64) -> i32;
    fn GdipDeletePen(pen: u64) -> i32;
    fn GdipGetImageGraphicsContext(image: u64, graphics: *mut u64) -> i32;
    fn GdipCreateFromHDC(dc: u64, graphics: *mut u64) -> i32;
    fn GdipDeleteGraphics(graphics: u64) -> i32;
    fn GdipSetSmoothingMode(graphics: u64, mode: i32) -> i32;
    fn GdipSetPixelOffsetMode(graphics: u64, mode: i32) -> i32;
    fn GdipSetPageUnit(graphics: u64, unit: i32) -> i32;
    fn GdipFillPath(graphics: u64, brush: u64, path: u64) -> i32;
    fn GdipDrawPath(graphics: u64, pen: u64, path: u64) -> i32;
    fn GdipFillRectangle(graphics: u64, brush: u64, x: f32, y: f32, width: f32, height: f32) -> i32;
    fn GdipFillEllipse(graphics: u64, brush: u64, x: f32, y: f32, width: f32, height: f32) -> i32;
    fn GdipDrawEllipse(graphics: u64, pen: u64, x: f32, y: f32, width: f32, height: f32) -> i32;
    fn GdipDrawLine(graphics: u64, pen: u64, x1: f32, y1: f32, x2: f32, y2: f32) -> i32;
    fn GdipFillRectangleI(graphics: u64, brush: u64, x: i32, y: i32, width: i32, height: i32) -> i32;
    fn GdipAddPathArcI(path: u64, x: i32, y: i32, width: i32, height: i32, start: f32, sweep: f32) -> i32;
    fn GdipResetPath(path: u64) -> i32;
    fn GdipSetPenMode(pen: u64, mode: i32) -> i32;
    fn GdipSetPenStartCap(pen: u64, cap: i32) -> i32;
    fn GdipSetPenEndCap(pen: u64, cap: i32) -> i32;
    fn GdipSetCompositingMode(graphics: u64, mode: i32) -> i32;
    fn GdipSetCompositingQuality(graphics: u64, mode: i32) -> i32;
    fn GdipSetInterpolationMode(graphics: u64, mode: i32) -> i32;
    fn GdipGetImageWidth(image: u64, width: *mut u32) -> i32;
    fn GdipGetImageHeight(image: u64, height: *mut u32) -> i32;
    fn GdipDrawImageRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32) -> i32;
    fn GdipCreateBitmapFromScan0(width: i32, height: i32, stride: i32, format: i32, bits: *mut u8, bitmap: *mut u64) -> i32;
    fn GdipCreateBitmapFromFile(name: *const u16, bitmap: *mut u64) -> i32;
    fn GdipCloneImage(image: u64, clone: *mut u64) -> i32;
    fn GdipDisposeImage(image: u64) -> i32;
    fn GdipBitmapLockBits(bitmap: u64, area: *const [i32; 4], flags: u32, format: i32, data: *mut Data) -> i32;
    fn GdipBitmapUnlockBits(bitmap: u64, data: *mut Data) -> i32;
    fn GdipImageRotateFlip(image: u64, kind: i32) -> i32;
    fn GdipCreateRegionPath(path: u64, region: *mut u64) -> i32;
    fn GdipDeleteRegion(region: u64) -> i32;
    fn GdipGetRegionHRgn(region: u64, graphics: u64, handle: *mut u64) -> i32;
    fn GdipCreatePathGradientFromPath(path: u64, brush: *mut u64) -> i32;
    fn GdipSetPathGradientCenterColor(brush: u64, color: u32) -> i32;
    fn GdipSetPathGradientSurroundColorsWithCount(brush: u64, colors: *const u32, count: *mut i32) -> i32;
    fn GdipSetPathGradientFocusScales(brush: u64, x: f32, y: f32) -> i32;
    fn GdipNewPrivateFontCollection(collection: *mut u64) -> i32;
    fn GdipDeletePrivateFontCollection(collection: *mut u64) -> i32;
    fn GdipPrivateAddMemoryFont(collection: u64, file: *const u8, length: i32) -> i32;
    fn GdipCreateFontFamilyFromName(name: *const u16, collection: u64, family: *mut u64) -> i32;
    fn GdipDeleteFontFamily(family: u64) -> i32;
    fn GdipGetFamilyName(family: u64, name: *mut u16, language: u16) -> i32;
    fn GdipIsStyleAvailable(family: u64, style: i32, result: *mut i32) -> i32;
    fn GdipGetEmHeight(family: u64, style: i32, result: *mut u16) -> i32;
    fn GdipGetCellAscent(family: u64, style: i32, result: *mut u16) -> i32;
    fn GdipGetCellDescent(family: u64, style: i32, result: *mut u16) -> i32;
    fn GdipGetLineSpacing(family: u64, style: i32, result: *mut u16) -> i32;
    fn GdipCreateFont(family: u64, size: f32, style: i32, unit: i32, font: *mut u64) -> i32;
    fn GdipDeleteFont(font: u64) -> i32;
    fn GdipAddPathString(path: u64, text: *const u16, length: i32, family: u64, style: i32, size: f32, area: *const [f32; 4], format: u64) -> i32;
    fn GdipGetPathWorldBounds(path: u64, bounds: *mut [f32; 4], matrix: u64, pen: u64) -> i32;
    fn GdipCreateHBITMAPFromBitmap(bitmap: u64, handle: *mut u64, background: u32) -> i32;
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn DeleteObject(object: u64) -> i32;
    fn GetRgnBox(region: u64, area: *mut [i32; 4]) -> i32;
    fn PtInRegion(region: u64, x: i32, y: i32) -> i32;
}
#[repr(C)]
struct Start {
    version: u32,
    debug: Word,
    no_thread: i32,
    no_codecs: i32,
}
#[repr(C)]
#[derive(Default)]
struct Data {
    width: u32,
    height: u32,
    stride: i32,
    format: i32,
    first: Word,
    reserved: Word,
}
const ARGB: i32 = 0x26_200a;
const PARGB: i32 = 0xe_200b;
const RGB24: i32 = 0x2_1808;
const RGB32: i32 = 0x2_2009;
const SIDE: i32 = 16;

/// Bild und alles, was man zum Malen darauf braucht
struct Sheet {
    image: u64,
    graphics: u64,
    brush: u64,
}
impl Sheet {
    unsafe fn new(smooth: bool, from_edge: bool) -> Self {
        let mut sheet = Sheet { image: 0, graphics: 0, brush: 0 };
        GdipCreateBitmapFromScan0(SIDE, SIDE, 0, PARGB, core::ptr::null_mut(), &mut sheet.image);
        GdipGetImageGraphicsContext(sheet.image, &mut sheet.graphics);
        GdipSetSmoothingMode(sheet.graphics, if smooth { 4 } else { 3 });
        GdipSetPixelOffsetMode(sheet.graphics, if from_edge { 4 } else { 3 });
        GdipCreateSolidFill(0xffff_ffff, &mut sheet.brush);
        sheet
    }
    unsafe fn pixels(&self) -> Vec<u32> {
        pixels(self.image, ARGB, SIDE, SIDE)
    }
    /// Zeilen mit einem Zeichen je Punkt
    unsafe fn drawn(&self) -> String {
        self.pixels().chunks(SIDE as usize).map(|row| row.iter().map(|&pixel| if pixel >> 24 >= 128 { '#' } else { '.' }).chain(['\n']).collect::<String>()).collect()
    }
    /// Wie viele Punkte zusammen bedeckt sind, in Hundertsteln
    unsafe fn covered(&self) -> u32 {
        self.pixels().iter().map(|pixel| pixel >> 24).sum::<u32>() * 100 / 255
    }
}
impl Drop for Sheet {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteBrush(self.brush);
            GdipDeleteGraphics(self.graphics);
            GdipDisposeImage(self.image);
        }
    }
}
unsafe fn pixels(image: u64, format: i32, width: i32, height: i32) -> Vec<u32> {
    let mut data = Data::default();
    if GdipBitmapLockBits(image, &[0, 0, width, height], 1, format, &mut data) != 0 {
        return Vec::new();
    }
    let at = |i: i32| (data.first as *const u8).offset((i / width) as isize * data.stride as isize).cast::<u32>().add((i % width) as usize).read_unaligned();
    let all = (0..width * height).map(at).collect();
    GdipBitmapUnlockBits(image, &mut data);
    all
}
/// Liegt der Wert höchstens so weit daneben? Windows teilt Kurven grob auf, darum sind sie dort bis zu 5 % kleiner als bei uns.
fn near(value: u32, wanted: u32, by: u32) -> &'static str {
    if value.abs_diff(wanted) <= by { "passt" } else { "daneben" }
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mut token = 0;
    let mut path = 0;
    out += &format!("vor dem Start {}\n", GdipCreatePath(0, &mut path));
    let mut start = Start { version: 9, debug: 0, no_thread: 0, no_codecs: 0 };
    out += &format!("Fassung 9: {}\n", GdiplusStartup(&mut token, &start, core::ptr::null_mut()));
    start.version = 1;
    out += &format!("Fassung 1: {}\n", GdiplusStartup(&mut token, &start, core::ptr::null_mut()));
    shapes(&mut out);
    strokes(&mut out);
    ends(&mut out);
    focus(&mut out);
    colors(&mut out);
    fonts(&mut out);
    images(&mut out);
    refusals(&mut out);
    GdiplusShutdown(token);
    out
}
unsafe fn shapes(out: &mut String) {
    for from_edge in [false, true] {
        for (name, x, y, width, height) in [("ganz", 2.0, 3.0, 5.0, 4.0), ("halb", 2.5, 3.5, 5.0, 4.0), ("viertel", 2.25, 3.75, 4.5, 4.5), ("außen", -3.0, -2.0, 6.0, 40.0)] {
            let sheet = Sheet::new(false, from_edge);
            let status = GdipFillRectangle(sheet.graphics, sheet.brush, x, y, width, height);
            let all = sheet.pixels();
            let count = all.iter().filter(|&&pixel| pixel != 0).count();
            let first = all.iter().position(|&pixel| pixel != 0).unwrap_or(999);
            *out += &format!("Rechteck {name}, vom Rand {from_edge}: {status}, {count} ab {first}\n");
        }
        let sheet = Sheet::new(true, from_edge);
        GdipFillRectangle(sheet.graphics, sheet.brush, 2.0, 3.0, 5.0, 4.0);
        let all = sheet.pixels();
        let corner = |x: usize, y: usize| near(all[y * SIDE as usize + x] >> 24, if from_edge { 255 } else { 64 }, 12);
        *out += &format!("weiches Rechteck, vom Rand {from_edge}: Ecke {}, {}\n", corner(2, 3), near(sheet.covered(), 2000, 30));
        let sheet = Sheet::new(true, from_edge);
        let status = GdipFillEllipse(sheet.graphics, sheet.brush, 2.0, 2.0, 11.0, 9.0);
        *out += &format!("weiche Ellipse {status}: {}\n", near(sheet.covered(), 7660, 150));
        let (sheet, mut pen) = (Sheet::new(true, from_edge), 0);
        GdipCreatePen1(0xffff_ffff, 2.0, 2, &mut pen);
        let status = GdipDrawEllipse(sheet.graphics, pen, 2.0, 2.0, 10.0, 10.0);
        *out += &format!("weicher Kreis {status}: {}\n", near(sheet.covered(), 6283, 90));
        GdipDeletePen(pen);
    }
    // Rundes Rechteck, wie es Installer malen
    for (name, start, sweep, wanted, by) in [("Viertel", 0.0f32, 90.0f32, 970, 45), ("zurück", 90.0, -90.0, 970, 45), ("drei Viertel", 45.0, 270.0, 9240, 120), ("mehr als rund", 10.0, 400.0, 10860, 170)] {
        let (sheet, mut path) = (Sheet::new(true, true), 0);
        GdipCreatePath(0, &mut path);
        let status = GdipAddPathArc(path, 1.0, 3.0, 14.0, 10.0, start, sweep);
        GdipClosePathFigure(path);
        GdipFillPath(sheet.graphics, sheet.brush, path);
        *out += &format!("Bogen {name} {status}: {}\n", near(sheet.covered(), wanted, by));
        GdipDeletePath(path);
    }
    // Zwei Rechtecke übereinander: mit Loch oder ohne
    for mode in [0, 1] {
        let (sheet, mut path) = (Sheet::new(false, true), 0);
        GdipCreatePath(mode, &mut path);
        for (near, far) in [(1, 13), (4, 9)] {
            GdipAddPathLineI(path, near, near, far, near);
            GdipAddPathLineI(path, far, far, near, far);
            GdipClosePathFigure(path);
        }
        GdipFillPath(sheet.graphics, sheet.brush, path);
        *out += &format!("Füllung {mode}:\n{}", sheet.drawn());
        let (mut region, mut handle, mut area) = (0, 0, [0; 4]);
        let made = GdipCreateRegionPath(path, &mut region);
        let status = GdipGetRegionHRgn(region, sheet.graphics, &mut handle);
        GetRgnBox(handle, &mut area);
        *out += &format!("Bereich {made} {status}: {area:?}, Mitte {}, Rand {}\n", PtInRegion(handle, 6, 6), PtInRegion(handle, 2, 2));
        DeleteObject(handle);
        GdipDeleteRegion(region);
        GdipDeletePath(path);
    }
    // Verzerrt und mit spitzer Ecke
    let (sheet, mut path, mut matrix, mut pen) = (Sheet::new(true, true), 0, 0, 0);
    GdipCreatePath(1, &mut path);
    GdipAddPathLineI(path, 1, 1, 5, 1);
    GdipAddPathLineI(path, 5, 5, 1, 5);
    GdipClosePathFigure(path);
    GdipCreateMatrix2(2.0, 0.0, 0.0, 1.5, 1.0, 2.0, &mut matrix);
    let status = GdipTransformPath(path, matrix);
    GdipCreatePen1(0xffff_ffff, 2.0, 2, &mut pen);
    let drawn = GdipDrawPath(sheet.graphics, pen, path);
    *out += &format!("verzerrt {status} {drawn}: {}\n{}", near(sheet.covered(), 5600, 40), sheet.drawn());
    let sheet = Sheet::new(true, true);
    GdipFillPath(sheet.graphics, sheet.brush, path);
    *out += &format!("gefüllt {}\n", near(sheet.covered(), 4800, 30));
    GdipDeletePen(pen);
    GdipDeleteMatrix(matrix);
    GdipDeletePath(path);
    let (sheet, mut path) = (Sheet::new(true, true), 0);
    GdipCreatePath(0, &mut path);
    let status = GdipAddPathBezier(path, 1.0, 14.0, 1.0, 1.0, 14.0, 1.0, 14.0, 14.0);
    GdipFillPath(sheet.graphics, sheet.brush, path);
    *out += &format!("Kurve {status}: {}\n", near(sheet.covered(), 9910, 260));
    GdipDeletePath(path);
    for unit in 0..8 {
        let sheet = Sheet::new(false, true);
        let status = GdipSetPageUnit(sheet.graphics, unit);
        let size = match unit { 3 => 9.0, 4 => 0.125, 5 => 37.5, 6 => 3.175, _ => 12.0 };
        GdipFillRectangle(sheet.graphics, sheet.brush, 0.0, 0.0, size, size);
        *out += &format!("Einheit {unit}: {status}, {}\n", sheet.pixels().iter().filter(|&&pixel| pixel != 0).count());
    }
}
unsafe fn strokes(out: &mut String) {
    // Enden: gerade, eckig, rund, spitz. Von Mitte zu Mitte, damit nichts an einer Kante hängt.
    for (cap, wanted) in [(0, 2800), (1, 4400), (2, 3990), (3, 3600)] {
        let (sheet, mut pen) = (Sheet::new(true, true), 0);
        GdipCreatePen1(u32::MAX, 4.0, 2, &mut pen);
        let set = (GdipSetPenStartCap(pen, cap), GdipSetPenEndCap(pen, cap));
        let status = GdipDrawLine(sheet.graphics, pen, 4.0, 8.0, 11.0, 8.0);
        *out += &format!("Linie mit Ende {cap}: {set:?} {status}, {}\n{}", near(sheet.covered(), wanted, 110), sheet.drawn());
        GdipDeletePen(pen);
    }
    // Vorn rund, hinten gerade, und schräg
    let (sheet, mut pen) = (Sheet::new(true, true), 0);
    GdipCreatePen1(u32::MAX, 4.0, 2, &mut pen);
    GdipSetPenStartCap(pen, 2);
    GdipDrawLine(sheet.graphics, pen, 4.0, 4.0, 11.0, 11.0);
    *out += &format!("schräg: {}\n", near(sheet.covered(), 4588, 110));
    *out += &format!("ohne Länge: {}\n", GdipDrawLine(sheet.graphics, pen, 4.0, 4.0, 4.0, 4.0));
    GdipDeletePen(pen);
    // Der Strich liegt auf dem Umriss oder ganz darin.
    for (mode, wanted) in [(0, 6400), (1, 4800)] {
        let (sheet, mut pen, mut path) = (Sheet::new(true, true), 0, 0);
        GdipCreatePen1(u32::MAX, 2.0, 2, &mut pen);
        GdipCreatePath(0, &mut path);
        GdipAddPathLineI(path, 4, 4, 12, 4);
        GdipAddPathLineI(path, 12, 12, 4, 12);
        GdipClosePathFigure(path);
        let set = GdipSetPenMode(pen, mode);
        let status = GdipDrawPath(sheet.graphics, pen, path);
        *out += &format!("Stift {mode}: {set} {status} {}\n", near(sheet.covered(), wanted, 60));
        // Geleert ist er wie neu.
        let reset = GdipResetPath(path);
        let arc = GdipAddPathArcI(path, 1, 3, 14, 10, 45.0, 270.0);
        GdipClosePathFigure(path);
        let sheet = Sheet::new(true, true);
        GdipFillPath(sheet.graphics, sheet.brush, path);
        *out += &format!("geleert {reset}, Bogen {arc}: {}\n", near(sheet.covered(), 9240, 120));
        GdipDeletePath(path);
        GdipDeletePen(pen);
    }
    // Ersetzen statt mischen
    for mode in [0, 1] {
        let (sheet, mut brush) = (Sheet::new(true, true), 0);
        GdipFillRectangleI(sheet.graphics, sheet.brush, 0, 0, 16, 16);
        GdipCreateSolidFill(0x4000_0000, &mut brush);
        let set = GdipSetCompositingMode(sheet.graphics, mode);
        let status = GdipFillRectangle(sheet.graphics, brush, 4.0, 4.0, 4.5, 4.0);
        let all = sheet.pixels();
        let like = |at: usize, wanted: u32| [24, 16, 8, 0].iter().all(|shift| (all[at] >> shift & 255).abs_diff(wanted >> shift & 255) <= 3);
        let (inside, edge) = if mode == 0 { (0xffbf_bfbf, 0xffdf_dfdf) } else { (0x4000_0000, 0x2000_0000) };
        *out += &format!("Mischen {mode}: {set} {status}, innen {}, Kante {}, außen {:08x}\n", like(5 * 16 + 5, inside), like(5 * 16 + 8, edge), all[0]);
        GdipDeleteBrush(brush);
    }
    let (sheet, mut pen, mut width, mut height) = (Sheet::new(false, false), 0, 0, 0);
    GdipCreatePen1(u32::MAX, 2.0, 2, &mut pen);
    let measured = (GdipGetImageWidth(sheet.image, &mut width), GdipGetImageHeight(sheet.image, &mut height));
    *out += &format!("Größe {measured:?}: {width}x{height}\n");
    for value in [-2, -1, 0, 1, 2, 3, 4, 5, 6, 7, 8, 16, 17, 18, 19, 20, 21, 255] {
        *out += &format!("Wert {value}: Enden {} {}, Stift {}, Mischen {}, Güte {}, Vergrößern {}\n", GdipSetPenStartCap(pen, value), GdipSetPenEndCap(pen, value),
            GdipSetPenMode(pen, value), GdipSetCompositingMode(sheet.graphics, value), GdipSetCompositingQuality(sheet.graphics, value),
            GdipSetInterpolationMode(sheet.graphics, value));
    }
    GdipDeletePen(pen);
}
unsafe fn colors(out: &mut String) {
    // Halb durchsichtig über halb durchsichtig
    let (sheet, mut brush) = (Sheet::new(false, true), 0);
    GdipCreateSolidFill(0x8000_64c8, &mut brush);
    GdipFillRectangle(sheet.graphics, brush, 0.0, 0.0, 8.0, 16.0);
    GdipFillRectangle(sheet.graphics, brush, 0.0, 0.0, 16.0, 8.0);
    let all = sheet.pixels();
    for (name, at, wanted) in [("einmal", 9, 0x8000_64c8u32), ("zweimal", 0, 0xc000_64c8)] {
        let good = [24, 16, 8, 0].iter().all(|shift| (all[at] >> shift & 255).abs_diff(wanted >> shift & 255) <= 2);
        *out += &format!("durchsichtig {name}: {good}\n");
    }
    GdipDeleteBrush(brush);
    for wrap in 0..5 {
        let (sheet, mut brush, mut clone) = (Sheet::new(false, true), 0, 0);
        let status = GdipCreateLineBrushI(&[4, 0], &[12, 0], 0xff00_0000, 0xffff_ffff, wrap, &mut brush);
        if status != 0 {
            *out += &format!("Verlauf {wrap}: {status}\n");
            continue;
        }
        GdipCloneBrush(brush, &mut clone);
        GdipDeleteBrush(brush);
        GdipFillRectangle(sheet.graphics, clone, 0.0, 0.0, 16.0, 16.0);
        // Ganz grob, auf welcher Seite es hell ist
        let row: String = sheet.pixels()[..16].iter().map(|pixel| if pixel & 255 > 127 { '#' } else { '.' }).collect();
        *out += &format!("Verlauf {wrap}: {status} {row}\n");
        GdipDeleteBrush(clone);
    }
    let mut brush = 0;
    *out += &format!("leerer Verlauf: {}\n", GdipCreateLineBrushI(&[4, 4], &[4, 4], 0, 1, 0, &mut brush));
}
unsafe fn images(out: &mut String) {
    let source: [u32; 6] = [0xff00_0001, 0x8000_0002, 0x0000_0003, 0xff10_2030, 0xff40_5060, 0xffff_fefd];
    for kind in 0..9 {
        let (mut bits, mut image, mut clone) = (source, 0, 0);
        let made = GdipCreateBitmapFromScan0(3, 2, 12, ARGB, bits.as_mut_ptr().cast(), &mut image);
        let copied = GdipCloneImage(image, &mut clone);
        let status = GdipImageRotateFlip(clone, kind);
        let (width, height) = if kind % 2 == 0 { (3, 2) } else { (2, 3) };
        *out += &format!("gedreht {kind}: {made} {copied} {status}");
        pixels(clone, ARGB, width, height).iter().for_each(|pixel| *out += &format!(" {pixel:08x}"));
        *out += "\n";
        GdipDisposeImage(clone);
        GdipDisposeImage(image);
    }
    for format in [ARGB, PARGB, RGB24, RGB32] {
        let (mut bits, mut image, mut data) = (source, 0, Data::default());
        GdipCreateBitmapFromScan0(3, 2, 12, ARGB, bits.as_mut_ptr().cast(), &mut image);
        let status = GdipBitmapLockBits(image, null(), 3, format, &mut data);
        let own = data.first == bits.as_ptr() as Word;
        *out += &format!("gesperrt {format:x}: {status} {}x{} {} {:x} selbst {own}", data.width, data.height, data.stride, data.format);
        *out += &format!(", nochmal {}, malen {}", GdipBitmapLockBits(image, null(), 1, format, &mut Data::default()), paint_over(image));
        (data.first as *mut u8).write(0x77);
        *out += &format!(", frei {} {}, danach {:02x}\n", GdipBitmapUnlockBits(image, &mut data), GdipBitmapUnlockBits(image, &mut data), bits[0] & 255);
        GdipDisposeImage(image);
    }
    // Auf ein Bild gezeichnet, gleich groß und doppelt
    let (mut bits, mut image) = (source, 0);
    GdipCreateBitmapFromScan0(3, 2, 12, ARGB, bits.as_mut_ptr().cast(), &mut image);
    let sheet = Sheet::new(false, false);
    let status = GdipDrawImageRectI(sheet.graphics, image, 2, 1, 3, 2);
    let all = sheet.pixels();
    *out += &format!("Bild {status}: {:08x} {:08x} {:08x} {:08x}\n", all[18], all[34], all[35], all[36]);
    let mut handle = 0;
    *out += &format!("für GDI {}", GdipCreateHBITMAPFromBitmap(image, &mut handle, 0xffff_ffff));
    *out += &format!(" {}\n", handle != 0);
    DeleteObject(handle);
    GdipDisposeImage(image);
}
unsafe fn paint_over(image: u64) -> i32 {
    let (mut graphics, mut brush) = (0, 0);
    let status = GdipGetImageGraphicsContext(image, &mut graphics);
    if status != 0 {
        return 100 + status;
    }
    GdipCreateSolidFill(u32::MAX, &mut brush);
    let status = GdipFillRectangle(graphics, brush, 0.0, 0.0, 9.0, 9.0);
    GdipDeleteBrush(brush);
    GdipDeleteGraphics(graphics);
    status
}
/// Anker an den Enden: Quadrat, Kreis, Raute und Pfeil. Die Linie ist 6 lang und 3 breit.
unsafe fn ends(out: &mut String) {
    for (cap, wanted) in [(0x10, 1800), (0x11, 2960), (0x12, 3740), (0x13, 2925), (0x14, 1810)] {
        let (sheet, mut pen) = (Sheet::new(true, true), 0);
        GdipCreatePen1(0xffff_ffff, 3.0, 2, &mut pen);
        let status = GdipSetPenEndCap(pen, cap);
        GdipDrawLine(sheet.graphics, pen, 3.0, 8.0, 9.0, 8.0);
        *out += &format!("Ende {cap:x} {status}: {}\n", near(sheet.covered(), wanted, 60));
        GdipDeletePen(pen);
    }
}
/// In der Mitte liegt ein Kern ohne Verlauf.
unsafe fn focus(out: &mut String) {
    for (x, y) in [(0.0, 0.0), (0.5, 0.5), (0.5, 0.25), (0.5, 0.0), (1.0, 1.0)] {
        let (sheet, mut path, mut brush, mut count) = (Sheet::new(false, true), 0, 0, 1);
        GdipCreatePath(0, &mut path);
        for [x1, y1, x2, y2] in [[0, 0, 16, 0], [16, 0, 16, 16], [16, 16, 0, 16]] {
            GdipAddPathLineI(path, x1, y1, x2, y2);
        }
        GdipClosePathFigure(path);
        GdipCreatePathGradientFromPath(path, &mut brush);
        GdipSetPathGradientCenterColor(brush, 0xff00_0000);
        GdipSetPathGradientSurroundColorsWithCount(brush, &0xffff_ffff, &mut count);
        let status = GdipSetPathGradientFocusScales(brush, x, y);
        GdipFillRectangle(sheet.graphics, brush, 0.0, 0.0, 16.0, 16.0);
        let all = sheet.pixels();
        *out += &format!("Kern {x} {y} {status}:");
        for (column, row) in [(1, 8), (3, 8), (6, 8), (8, 1), (8, 3), (8, 6), (2, 2), (12, 5)] {
            // Auf Achtel genau, Windows rundet anders.
            *out += &format!(" {}", ((all[row * 16 + column] & 255) + 16) / 32);
        }
        *out += "\n";
        GdipDeleteBrush(brush);
        GdipDeletePath(path);
    }
}
/// Eine Schrift aus dem Speicher: Ihre Maße und Umrisse zählen, nicht die einer anderen.
unsafe fn fonts(out: &mut String) {
    let file = include_bytes!("../../../grafik/schrift/UwUSans-Regular.ttf");
    let (mut all, mut family, mut other) = (0, 0, 0);
    GdipNewPrivateFontCollection(&mut all);
    *out += &format!("keine Schrift: {}\n", GdipPrivateAddMemoryFont(all, [0u8; 64].as_ptr(), 64));
    *out += &format!("Schrift: {}\n", GdipPrivateAddMemoryFont(all, file.as_ptr(), file.len() as i32));
    *out += &format!("andere darin: {}\n", GdipCreateFontFamilyFromName(crate::wide("Arial").as_ptr(), all, &mut other));
    *out += &format!("unbekannt: {}\n", GdipCreateFontFamilyFromName(crate::wide("Gibt es nicht").as_ptr(), 0, &mut other));
    *out += &format!("eigene: {}\n", GdipCreateFontFamilyFromName(crate::wide("uwu sans").as_ptr(), all, &mut family));
    let mut name = [0u16; 32];
    *out += &format!("Name {}: {}\n", GdipGetFamilyName(family, name.as_mut_ptr(), 0), String::from_utf16_lossy(&name[..name.iter().position(|&unit| unit == 0).unwrap_or(32)]));
    for style in 0..4 {
        let (mut is_there, mut font) = (0, 0);
        GdipIsStyleAvailable(family, style, &mut is_there);
        *out += &format!("Schnitt {style}: {is_there} {}", GdipCreateFont(family, 12.0, style, 2, &mut font));
        GdipDeleteFont(font);
        for read in [GdipGetEmHeight, GdipGetCellAscent, GdipGetCellDescent, GdipGetLineSpacing] {
            let mut value = 0;
            read(family, style, &mut value);
            *out += &format!(" {value}");
        }
        *out += "\n";
    }
    let mut path = 0;
    GdipCreatePath(0, &mut path);
    let mut bounds = [0f32; 4];
    let status = GdipAddPathString(path, crate::wide("H").as_ptr(), 1, family, 0, 100.0, &[0.0; 4], 0);
    GdipGetPathWorldBounds(path, &mut bounds, 0, 0);
    *out += &format!("H {status}: {} {}\n", near(bounds[2] as u32, WIDE_H.0, 2), near(bounds[3] as u32, WIDE_H.1, 2));
    GdipDeletePath(path);
    GdipDeleteFontFamily(family);
    GdipDeletePrivateFontCollection(&mut all);
}
/// So breit und hoch ist ein H dieser Schrift bei Größe 100.
const WIDE_H: (u32, u32) = (54, 67);
unsafe fn refusals(out: &mut String) {
    let (sheet, mut new, mut path) = (Sheet::new(false, false), 0, 0);
    GdipCreatePath(0, &mut path);
    let mut say = |name: &str, status: i32| *out += &format!("{name}: {status}\n");
    say("Bogen ohne Breite", GdipAddPathArc(path, 0.0, 0.0, 0.0, 5.0, 0.0, 90.0));
    say("Bogen ins Minus", GdipAddPathArc(path, 0.0, 0.0, -5.0, 5.0, 0.0, 90.0));
    say("schließen ohne Umriss", GdipClosePathFigure(path));
    say("ohne Pfad", GdipClosePathFigure(0));
    say("leer füllen", GdipFillPath(sheet.graphics, sheet.brush, path));
    say("ohne Pinsel", GdipFillPath(sheet.graphics, 0, path));
    say("Rechteck ohne Breite", GdipFillRectangle(sheet.graphics, sheet.brush, 0.0, 0.0, 0.0, 5.0));
    say("Rechteck ins Minus", GdipFillRectangle(sheet.graphics, sheet.brush, 5.0, 5.0, -5.0, 5.0));
    say("Ellipse ohne Breite", GdipFillEllipse(sheet.graphics, sheet.brush, 0.0, 0.0, 0.0, 5.0));
    say("ohne DC", GdipCreateFromHDC(0, &mut new));
    for mode in [-1, 0, 5, 6] {
        say(&format!("Glätten {mode}"), GdipSetSmoothingMode(sheet.graphics, mode));
        say(&format!("Versatz {mode}"), GdipSetPixelOffsetMode(sheet.graphics, mode));
    }
    for unit in [0, 1, 2, 7] {
        let mut pen = 0;
        say(&format!("Stift {unit}"), GdipCreatePen1(u32::MAX, 1.0, unit, &mut pen));
        if pen != 0 {
            GdipDeletePen(pen);
        }
    }
    say("Bild ohne Breite", GdipCreateBitmapFromScan0(0, 5, 0, ARGB, core::ptr::null_mut(), &mut new));
    let mut bits = [0u32; 8];
    say("Zeilen zu kurz", GdipCreateBitmapFromScan0(4, 2, 8, ARGB, bits.as_mut_ptr().cast(), &mut new));
    say("Zeilen krumm", GdipCreateBitmapFromScan0(2, 2, 10, ARGB, bits.as_mut_ptr().cast(), &mut new));
    say("Bild fehlt", GdipCreateBitmapFromFile(crate::wide("C:\\gibt es nicht.png").as_ptr(), &mut new));
    say("Ordner als Bild", GdipCreateBitmapFromFile(crate::wide("C:\\Windows").as_ptr(), &mut new));
    for (name, area, flags) in [("außerhalb", [10, 10, 10, 10], 1), ("leer", [0, 0, 0, 5], 1), ("minus", [-1, 0, 5, 5], 1), ("ohne Zweck", [0, 0, 5, 5], 0), ("unbekannt", [0, 0, 5, 5], 16)] {
        let mut data = Data::default();
        let status = GdipBitmapLockBits(sheet.image, &area, flags, ARGB, &mut data);
        say(&format!("Sperre {name}"), status);
        if status == 0 {
            GdipBitmapUnlockBits(sheet.image, &mut data);
        }
    }
    GdipDeletePath(path);
}
