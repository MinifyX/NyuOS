// SPDX-License-Identifier: GPL-2.0-or-later
//! Schrift und Text der `gdi32`. Unsere Schriften sind andere als bei Windows, deshalb steht hier nur, wie die Ergebnisse zueinander
//! passen, und keine Größe. Läuft genauso auf echtem Windows, `lettering.txt` stammt von dort.
use alloc::{format, string::String, vec, vec::Vec};
use core::ptr::{null, null_mut};

type Pair = [i32; 2];
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const u32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn GdiFlush() -> i32;
    fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32, underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64;
    fn CreateFontIndirectExW(font: *const u8) -> u64;
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn SetMapMode(dc: u64, mode: i32) -> i32;
    fn SetWindowExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn SetViewportExtEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut Pair) -> i32;
    fn GetCurrentPositionEx(dc: u64, point: *mut Pair) -> i32;
    fn SetTextAlign(dc: u64, align: u32) -> u32;
    fn SetBkMode(dc: u64, mode: i32) -> i32;
    fn SetTextCharacterExtra(dc: u64, extra: i32) -> i32;
    fn SetTextJustification(dc: u64, extra: i32, count: i32) -> i32;
    fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut Pair) -> i32;
    fn GetTextExtentExPointW(dc: u64, text: *const u16, count: i32, limit: i32, fits: *mut i32, sums: *mut i32, size: *mut Pair) -> i32;
    fn GetTextExtentExPointI(dc: u64, numbers: *const u16, count: i32, limit: i32, fits: *mut i32, sums: *mut i32, size: *mut Pair) -> i32;
    fn GetTextExtentPointI(dc: u64, numbers: *const u16, count: i32, size: *mut Pair) -> i32;
    fn GetCharWidth32W(dc: u64, first: u32, last: u32, target: *mut i32) -> i32;
    fn GetCharWidthFloatW(dc: u64, first: u32, last: u32, target: *mut f32) -> i32;
    fn GetCharABCWidthsW(dc: u64, first: u32, last: u32, target: *mut [i32; 3]) -> i32;
    fn GetCharABCWidthsI(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut [i32; 3]) -> i32;
    fn GetCharWidthI(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut i32) -> i32;
    fn GetGlyphIndicesW(dc: u64, text: *const u16, count: i32, target: *mut u16, flags: u32) -> u32;
    fn GetGlyphIndicesA(dc: u64, text: *const u8, count: i32, target: *mut u16, flags: u32) -> u32;
    fn GetGlyphOutlineW(dc: u64, unit: u32, format: u32, target: *mut Glyph, length: u32, buffer: *mut u8, change: *const [i32; 4]) -> u32;
    fn GetCharacterPlacementW(dc: u64, text: *const u16, count: i32, limit: i32, result: *mut Placement, flags: u32) -> u32;
    fn GetKerningPairsW(dc: u64, count: u32, pairs: *mut u8) -> u32;
    fn GetFontLanguageInfo(dc: u64) -> u32;
    fn GetTextCharset(dc: u64) -> i32;
    fn GetTextCharsetInfo(dc: u64, signature: *mut [u32; 6], flags: u32) -> i32;
    fn GetTextExtentPointA(dc: u64, text: *const u8, count: i32, size: *mut Pair) -> i32;
    fn GetTextExtentPoint32A(dc: u64, text: *const u8, count: i32, size: *mut Pair) -> i32;
    fn GetTextExtentPointW(dc: u64, text: *const u16, count: i32, size: *mut Pair) -> i32;
    fn GetTextExtentExPointA(dc: u64, text: *const u8, count: i32, limit: i32, fits: *mut i32, sums: *mut i32, size: *mut Pair) -> i32;
    fn GetCharABCWidthsA(dc: u64, first: u32, last: u32, target: *mut [i32; 3]) -> i32;
    fn GetCharWidth32A(dc: u64, first: u32, last: u32, target: *mut i32) -> i32;
    fn TranslateCharsetInfo(source: nt::Word, target: *mut [u32; 8], kind: u32) -> i32;
    fn GetOutlineTextMetricsW(dc: u64, size: u32, target: *mut u32) -> u32;
    fn GetTextMetricsW(dc: u64, target: *mut i32) -> i32;
    fn GetTextFaceA(dc: u64, count: i32, name: *mut u8) -> i32;
    fn GetTextFaceW(dc: u64, count: i32, name: *mut u16) -> i32;
    fn EnumFontFamiliesExW(dc: u64, wanted: *const LogFont, work: unsafe extern "system" fn(*const LogFont, *const i32, u32, nt::SignedWord) -> i32, data: i64, flags: u32) -> i32;
    fn EnumFontFamiliesW(dc: u64, family: *const u16, work: unsafe extern "system" fn(*const LogFont, *const i32, u32, nt::SignedWord) -> i32, data: i64) -> i32;
    fn TextOutW(dc: u64, x: i32, y: i32, text: *const u16, count: i32) -> i32;
    fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const [i32; 4], text: *const u16, count: u32, steps: *const i32) -> i32;
    fn PolyTextOutW(dc: u64, pieces: *const Piece, count: i32) -> i32;
    fn BeginPath(dc: u64) -> i32;
    fn EndPath(dc: u64) -> i32;
    fn AbortPath(dc: u64) -> i32;
    fn GetPath(dc: u64, points: *mut Pair, kinds: *mut u8, count: i32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
}
#[repr(C)]
struct LogFont {
    sizes: [i32; 5],
    flags: [u8; 8],
    name: [u16; 32],
}
#[repr(C)]
#[derive(Default, Clone, Copy, PartialEq)]
struct Glyph {
    size: [u32; 2],
    origin: [i32; 2],
    step: [i16; 2],
}
#[repr(C)]
struct Placement {
    size: u32,
    text: *mut u16,
    order: *mut u32,
    steps: *mut i32,
    carets: *mut i32,
    class: *mut u8,
    glyphs: *mut u16,
    count: u32,
    fits: i32,
}
#[repr(C)]
struct Piece {
    place: Pair,
    count: u32,
    text: nt::Word,
    options: u32,
    area: [i32; 4],
    steps: nt::Word,
}
static mut SEEN: u32 = 0;
/// Hört nach `data` Schriften auf.
#[bridge::callback]
unsafe extern "system" fn seen(font: *const LogFont, metrics: *const i32, _kind: u32, data: i64) -> i32 {
    SEEN += 1;
    if (*font).name[0] == 0 || metrics.read() <= 0 {
        return -5;
    }
    if i64::from(SEEN) == data { 0 } else { 40 + SEEN.min(2) as i32 }
}

const WIDTH: usize = 200;
const HEIGHT: usize = 60;
struct Canvas {
    bits: *mut u32,
}
impl Canvas {
    /// Kasten um alles, was nicht weiß ist, danach ist wieder alles weiß.
    unsafe fn found(&self) -> [i32; 4] {
        GdiFlush();
        let mut all = [i32::MAX, i32::MAX, 0, 0];
        for (x, y) in (0..HEIGHT).flat_map(|y| (0..WIDTH).map(move |x| (x, y))) {
            let pixel = self.bits.add(y * WIDTH + x);
            if pixel.read() & 0xff_ffff != 0xff_ffff {
                let (x, y) = (x as i32, y as i32);
                all = [all[0].min(x), all[1].min(y), all[2].max(x + 1), all[3].max(y + 1)];
            }
            pixel.write(0xff_ffff);
        }
        all
    }
}
fn near(a: i32, b: i32, by: i32) -> bool {
    (a - b).abs() <= by
}

pub unsafe fn run() -> String {
    let mut out = String::from("Schrift\n");
    macro_rules! put {
        ($name:literal $($value:expr),*) => { out += &format!("{} {:?}\n", $name, ($($value,)*)) };
    }
    let dc = CreateCompatibleDC(0);
    let mut bits = null_mut::<u32>();
    let bitmap = CreateDIBSection(dc, [40u32, WIDTH as u32, (HEIGHT as i32).wrapping_neg() as u32, 0x20_0001, 0, 0, 0, 0, 0, 0, 0].as_ptr(), 0, &mut bits, 0, 0);
    SelectObject(dc, bitmap);
    let canvas = Canvas { bits };
    canvas.found();
    let name = crate::wide("Arial");
    let font = CreateFontW(-20, 0, 0, 0, 400, 0, 0, 0, 0, 0, 0, 0, 0, name.as_ptr());
    let first = SelectObject(dc, font);
    let text = crate::wide("Zwei alte Hunde");
    let (count, mut size, mut plain) = (15, [0; 2], [0; 2]);
    let extent = |count: i32| {
        let mut size = [0; 2];
        GetTextExtentPoint32W(dc, text.as_ptr(), count, &mut size);
        size
    };

    // Was das Programm verlangt hat, steht auch wieder da.
    let mut log = LogFont { sizes: [0; 5], flags: [0; 8], name: [0; 32] };
    put!("GetObject" GetObjectW(font, 92, (&raw mut log).cast()), log.sizes, log.flags, String::from_utf16_lossy(&log.name[..6]));
    // ENUMLOGFONTEXDV
    let mut long = [0u32; 105];
    core::ptr::copy_nonoverlapping((&raw const log).cast::<u8>(), long.as_mut_ptr().cast(), 92);
    let again = CreateFontIndirectExW(long.as_ptr().cast());
    put!("CreateFontIndirectEx" again != 0, GetObjectW(again, 92, (&raw mut log).cast()), log.sizes);
    DeleteObject(again);

    // Breiten
    plain = if plain[0] == 0 { extent(count) } else { plain };
    put!("mehr Abstand" SetTextCharacterExtra(dc, 5), extent(count)[0] - plain[0], extent(0)[0], SetTextCharacterExtra(dc, 0));
    put!("Blocksatz" SetTextJustification(dc, 11, 2), extent(count)[0] - plain[0], extent(count)[0] - plain[0], extent(5)[0] >= extent(4)[0] + 5, SetTextJustification(dc, 0, 0), extent(count) == plain);
    let (mut fits, mut sums) = (0, [0; 15]);
    put!("passt" GetTextExtentExPointW(dc, text.as_ptr(), count, plain[0], &mut fits, sums.as_mut_ptr(), &mut size), fits, size == plain, sums[14] == plain[0], sums[3] == extent(4)[0]);
    let limit = sums[4];
    sums = [-1; 15];
    put!("passt zum Teil" GetTextExtentExPointW(dc, text.as_ptr(), count, limit, &mut fits, sums.as_mut_ptr(), &mut size), fits, size == plain, sums[4] == limit, sums[5] == -1);
    put!("passt nichts" GetTextExtentExPointW(dc, text.as_ptr(), count, 0, &mut fits, null_mut(), &mut size), fits, size == plain);
    let (mut wide, mut exact, mut abc) = ([0; 3], [0f32; 3], [[0; 3]; 3]);
    put!("Zeichen" GetCharWidth32W(dc, 65, 67, wide.as_mut_ptr()), GetCharWidthFloatW(dc, 65, 67, exact.as_mut_ptr()), GetCharABCWidthsW(dc, 65, 67, abc.as_mut_ptr()));
    put!("gleich" (0..3).all(|i| near((exact[i] * 16.0) as i32, wide[i], 1)), (0..3).all(|i| near(abc[i].iter().sum(), wide[i], 0)));
    let mut numbers = [0u16; 15];
    put!("Nummern" GetGlyphIndicesW(dc, text.as_ptr(), count, numbers.as_mut_ptr(), 0), numbers.iter().all(|&number| number != 0), numbers[4] == numbers[9]);
    let mut others = [7u16; 3];
    put!("Nummern A" GetGlyphIndicesA(dc, b"Zwe".as_ptr(), 3, others.as_mut_ptr(), 0), others[..] == numbers[..3]);
    let missing = [0xe123u16, 0x5a];
    put!("fehlt" GetGlyphIndicesW(dc, missing.as_ptr(), 2, others.as_mut_ptr(), 1), others[0], others[1] == numbers[0]);
    let mut same = ([0; 3], [[0; 3]; 3]);
    put!("über Nummern" GetCharWidthI(dc, 0, 3, numbers.as_ptr(), same.0.as_mut_ptr()), GetCharABCWidthsI(dc, 0, 3, numbers.as_ptr(), same.1.as_mut_ptr()), GetTextExtentPointI(dc, numbers.as_ptr(), count, &mut size), size == plain,
        same.0.iter().sum::<i32>() == extent(3)[0], same.1.iter().flatten().sum::<i32>() == extent(3)[0]);
    put!("ExPointI" GetTextExtentExPointI(dc, numbers.as_ptr(), count, limit, &mut fits, sums.as_mut_ptr(), &mut size), fits, sums[4] == limit);

    // Umrechnung
    SetMapMode(dc, 8);
    SetWindowExtEx(dc, 100, 100, null_mut());
    SetViewportExtEx(dc, 200, 200, null_mut());
    put!("doppelt so groß" near(extent(count)[0], plain[0], 6), near(extent(count)[1], plain[1], 1), extent(count)[0] * 2 > plain[0]);
    TextOutW(dc, 5, 5, text.as_ptr(), 2);
    let big = canvas.found();
    SetViewportExtEx(dc, 100, 100, null_mut());
    TextOutW(dc, 5, 5, text.as_ptr(), 2);
    let small = canvas.found();
    put!("gezeichnet" near(big[2] - big[0], 2 * (small[2] - small[0]), 4), near(big[3] - big[1], 2 * (small[3] - small[1]), 4), near(big[0], 2 * small[0], 3), near(big[1], 2 * small[1], 4));
    SetMapMode(dc, 1);

    // Lage
    SetBkMode(dc, 1);
    let at = |align: u32| {
        SetTextAlign(dc, align);
        TextOutW(dc, 100, 30, text.as_ptr(), 4);
        let found = canvas.found();
        [found[0] >= 99, found[2] <= 101, found[1] >= 30, found[3] <= 31, near(found[0] + found[2], 200, 6)]
    };
    for align in [0, 2, 6, 8, 24] {
        put!("Lage" align, at(align));
    }
    for align in [1, 3, 7] {
        SetTextAlign(dc, align);
        MoveToEx(dc, 90, 10, null_mut());
        TextOutW(dc, 5, 5, text.as_ptr(), 4);
        let mut place = [0; 2];
        GetCurrentPositionEx(dc, &mut place);
        let found = canvas.found();
        put!("mit Stelle" align, (place[0] - 90).signum(), (place[0] - 90).abs() == extent(4)[0], place[1], found[1] >= 10);
    }
    SetTextAlign(dc, 0);
    // Eigene Abstände, auch nach unten, und Nummern statt Zeichen
    ExtTextOutW(dc, 10, 5, 0, null(), crate::wide("II").as_ptr(), 2, [50, 5].as_ptr());
    let two = canvas.found();
    ExtTextOutW(dc, 10, 5, 0x2000, null(), crate::wide("II").as_ptr(), 2, [50, -20, 5, 0].as_ptr());
    let lower = canvas.found();
    put!("Abstände" near(two[2] - two[0], 53, 3), lower[2] == two[2], lower[1] - two[1], lower[3] - two[3]);
    ExtTextOutW(dc, 10, 5, 0x10, null(), numbers.as_ptr(), 4, null());
    let by_number = canvas.found();
    ExtTextOutW(dc, 10, 5, 0, null(), text.as_ptr(), 4, null());
    put!("gezeichnete Nummern" by_number == canvas.found());
    SetBkMode(dc, 2);
    // Der Hintergrund füllt das Rechteck, abgeschnitten wird daran nur mit 4.
    let black = |options: u32, count: u32| {
        ExtTextOutW(dc, 10, 5, options, &[12, 8, 40, 14], text.as_ptr(), count, null());
        canvas.found()
    };
    let (free, clipped) = (black(0, 6), black(4, 6));
    put!("abgeschnitten" free[2] > 41, clipped[0] >= 12, clipped[1] >= 8, clipped[2] <= 40, clipped[3] <= 14);
    // Mehrere auf einmal
    let piece = |x: i32| Piece { place: [x, 5], count: 1, text: text.as_ptr() as usize as nt::Word, options: 0, area: [0; 4], steps: 0 };
    put!("PolyTextOut" PolyTextOutW(dc, [piece(10), piece(100)].as_ptr(), 2), { let found = canvas.found(); near(found[2] - found[0], 90 + 13, 4) });

    // Text im Pfad
    let one = extent(1);
    let path = |mode: i32, options: u32| {
        // Welches Rechteck zuerst kommt
        let [left, top, right, bottom] = if options & 2 != 0 { [12, 8, 40, 14] } else { [10, 5, 10 + one[0], 5 + one[1]] };
        SetBkMode(dc, mode);
        BeginPath(dc);
        let done = ExtTextOutW(dc, 10, 5, options, &[12, 8, 40, 14], text.as_ptr(), 1, null());
        EndPath(dc);
        let count = GetPath(dc, null_mut(), null_mut(), 0);
        let (mut points, mut kinds) = (vec![[0; 2]; count.max(0) as usize], vec![0u8; count.max(0) as usize]);
        GetPath(dc, points.as_mut_ptr(), kinds.as_mut_ptr(), count);
        AbortPath(dc);
        // Das Z hat einen Umriss aus geraden Linien.
        (done, count > 4, kinds.first().copied(), kinds.last().copied(), kinds.iter().filter(|&&kind| kind == 6).count(), { let mut first = points[..4.min(points.len())].to_vec(); first.sort_unstable(); mode == 1 && options == 0 || first == [[left, top], [left, bottom], [right, top], [right, bottom]] }, points.iter().all(|p| p[0] >= 9 && p[0] <= 40 && p[1] >= 5 && p[1] < 40))
    };
    put!("Pfad" path(1, 0));
    put!("Pfad mit Hintergrund" path(2, 0));
    put!("Pfad mit Rechteck" path(1, 2), path(2, 2));
    put!("nichts gezeichnet" canvas.found()[2]);

    // Einzelne Zeichen
    let (one, mut glyph, mut data) = ([0x1_0000, 0, 0, 0x1_0000], Glyph::default(), vec![0u8; 20_000]);
    let mut outline = |unit: u32, format: u32, length: u32, change: *const [i32; 4]| {
        SetLastError(77);
        glyph = Glyph::default();
        data.fill(0xaa);
        let size = GetGlyphOutlineW(dc, unit, format, &mut glyph, length, if length == 0 { null_mut() } else { data.as_mut_ptr() }, change);
        (size, glyph, GetLastError(), data.clone())
    };
    let (none, about, ..) = outline(90, 0, 0, &one);
    put!("Umriss, nur Maße" none > 0, about.size[0] > 5, about.origin[1] > 10, i32::from(about.step[0]) == extent(1)[0], about.step[1]);
    let (width, height) = (about.size[0], about.size[1]);
    for (format, stride) in [(1, width.div_ceil(32) * 4), (4, width.next_multiple_of(4)), (5, width.next_multiple_of(4)), (6, width.next_multiple_of(4))] {
        let (size, same, error, data) = outline(90, format, 20_000, &one);
        let most = data[..size.min(20_000) as usize].iter().max().copied().unwrap_or(0);
        put!("Bild" format, size == stride * height, same.step == about.step, error, if format == 1 { 0 } else { most }, outline(90, format, 0, &one).0 == size);
        put!("zu klein" outline(90, format, 3, &one).0);
    }
    for (format, unit) in [(2, 83), (3, 83)] {
        let (size, .., data) = outline(unit, format, 20_000, &one);
        let word = |at: usize| u32::from_le_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        let (mut at, mut kinds) = (16, Vec::new());
        while at < word(0) as usize {
            kinds.push(word(at) & 0xffff);
            at += 4 + 8 * (word(at) >> 16) as usize;
        }
        kinds.sort_unstable();
        kinds.dedup();
        put!("Umriss" format, unit, word(0) == size, word(4), at == word(0) as usize, kinds.iter().any(|&kind| kind == format));
    }
    put!("Leerzeichen" { let found = outline(32, 0, 0, &one); (found.0 > 0, found.1.size, i32::from(found.1.step[0]) == extent(5)[0] - extent(4)[0]) }, outline(32, 1, 0, &one).0, outline(32, 6, 0, &one).0, outline(32, 2, 0, &one).0);
    put!("falsch" outline(90, 7, 0, &one).0, outline(90, 0x80, 0, &one).0 > 0);
    put!("nach Nummer" outline(numbers[0].into(), 0x80, 0, &one).1 == about);
    let turned = outline(90, 0, 0, &[0, 0x1_0000, -0x1_0000, 0]).1;
    put!("gedreht" near(turned.size[0] as i32, height as i32, 1), near(turned.size[1] as i32, width as i32, 1), turned.step[0], turned.step[1].signum(), turned.origin.map(i32::signum), near(i32::from(turned.step[1]).abs(), about.step[0].into(), 1));
    let doubled = outline(90, 0, 0, &[0x2_0000, 0, 0, 0x2_0000]).1;
    put!("verdoppelt" near(doubled.size[0] as i32, 2 * width as i32, 3), near(doubled.size[1] as i32, 2 * height as i32, 3), near(doubled.step[0].into(), 2 * i32::from(about.step[0]), 2));

    // Setzen
    let (mut order, mut steps, mut carets, mut glyphs, mut found) = ([9u32; 15], [0; 15], [0; 15], [0u16; 15], [0u16; 16]);
    let mut result = Placement { size: core::mem::size_of::<Placement>() as u32, text: found.as_mut_ptr(), order: order.as_mut_ptr(), steps: steps.as_mut_ptr(), carets: carets.as_mut_ptr(), class: null_mut(), glyphs: glyphs.as_mut_ptr(), count: 15, fits: 0 };
    let placed = GetCharacterPlacementW(dc, text.as_ptr(), count, 0, &mut result, 0);
    put!("Setzen" placed == (plain[1] << 16 | plain[0]) as u32, result.count, result.fits, order, steps.iter().sum::<i32>() == plain[0], carets[0], carets[3] == extent(3)[0], glyphs == numbers, found[..15] == text[..15]);
    (result.count, result.fits) = (15, 0);
    let placed = GetCharacterPlacementW(dc, text.as_ptr(), count, limit, &mut result, 0x10_0000);
    put!("Setzen mit Grenze" (placed & 0xffff) as i32 == limit, result.count, result.fits);
    result.count = 3;
    let placed = GetCharacterPlacementW(dc, text.as_ptr(), count, 0, &mut result, 0);
    put!("Setzen mit wenig Platz" (placed & 0xffff) as i32 == extent(3)[0], result.count, result.fits);
    put!("nur Größe" GetCharacterPlacementW(dc, text.as_ptr(), count, 0, null_mut(), 0) == (plain[1] << 16 | plain[0]) as u32);

    // Angaben zur Schrift
    let mut signature = [9; 6];
    put!("Zeichensatz" GetTextCharset(dc), GetTextCharsetInfo(dc, &mut signature, 0), signature[0] & 3, signature[4] & 1, GetTextCharsetInfo(dc, null_mut(), 0));
    put!("Paare zu wenig" GetKerningPairsW(dc, 0, data.as_mut_ptr()), GetFontLanguageInfo(dc) & 0x8000_0000);
    let need = GetOutlineTextMetricsW(dc, 0, null_mut());
    let (mut whole, mut metrics) = (vec![0u32; need as usize / 4 + 1], [0; 20]);
    put!("Maße" need > 212, GetOutlineTextMetricsW(dc, need, whole.as_mut_ptr()) == need, whole[0] == need, GetTextMetricsW(dc, metrics.as_mut_ptr()), whole[1..12] == metrics[..11].iter().map(|&v| v as u32).collect::<Vec<_>>()[..]);
    put!("passen" metrics[0] == metrics[1] + metrics[2], metrics[0] == plain[1], metrics[3] == metrics[0] - 20);
    let mut face = [0u16; 40];
    let length = GetTextFaceW(dc, 40, face.as_mut_ptr());
    put!("Name" length == GetTextFaceW(dc, 0, null_mut()), face[length as usize - 1], face[length as usize - 2] != 0, GetTextFaceW(dc, 3, face.as_mut_ptr()), face[2]);
    let mut thin = [9u8; 40];
    put!("Name A" GetTextFaceA(dc, 40, thin.as_mut_ptr()) == length, thin[length as usize - 1], GetTextFaceA(dc, 0, null_mut()) == length, GetTextFaceA(dc, 3, thin.as_mut_ptr()), thin[2], GetTextFaceW(dc, 0, face.as_mut_ptr()), GetTextFaceA(dc, 0, thin.as_mut_ptr()));

    // Liste
    let mut all = LogFont { sizes: [0; 5], flags: [0, 0, 0, 1, 0, 0, 0, 0], name: [0; 32] };
    let mut list = |name: &str, most: i64| {
        SEEN = 0;
        all.name = [0; 32];
        name.encode_utf16().zip(&mut all.name).for_each(|(unit, to)| *to = unit);
        let done = EnumFontFamiliesExW(dc, &all, seen, most, 0);
        (done, SEEN.min(3))
    };
    put!("Liste" list("", 2), list("", 1), list("Gibt es nicht", 9));
    let own: String = { GetTextFaceW(dc, 40, face.as_mut_ptr()); String::from_utf16_lossy(&face[..length as usize - 1]) };
    put!("Liste mit Namen" list(&own, 1), list(&own, 99).1 > 1);
    SEEN = 0;
    put!("alte Liste" EnumFontFamiliesW(dc, null(), seen, 2), SEEN, { SEEN = 0; EnumFontFamiliesW(dc, crate::wide("Gibt es nicht").as_ptr(), seen, 2) }, SEEN);

    // Gezeichneter Text löscht den gemerkten Fehler, kein Text lässt ihn stehen.
    for count in [0, 2] {
        let mut after = [0; 4];
        SetLastError(77);
        GetTextExtentPoint32W(dc, text.as_ptr(), count, &mut size);
        after[0] = GetLastError();
        SetLastError(77);
        GetTextExtentPointW(dc, text.as_ptr(), count, &mut size);
        after[1] = GetLastError();
        SetLastError(77);
        ExtTextOutW(dc, 0, 0, 0, core::ptr::null(), text.as_ptr(), count as u32, core::ptr::null());
        after[2] = GetLastError();
        SetLastError(77);
        TextOutW(dc, 0, 0, text.as_ptr(), count);
        after[3] = GetLastError();
        put!("Fehler nach Text" count, after);
    }
    // Ohne DC
    macro_rules! gone {
        ($($name:literal $value:expr;)*) => { $(
            SetLastError(77);
            let value = $value as i64;
            put!($name value, GetLastError());
        )* };
    }
    gone! {
        "ohne DC GetTextExtentPoint32" GetTextExtentPoint32W(0, text.as_ptr(), 3, &mut size);
        "ohne DC GetCharWidth32" GetCharWidth32W(0, 65, 67, wide.as_mut_ptr());
        "ohne DC GetGlyphIndices" GetGlyphIndicesW(0, text.as_ptr(), 3, others.as_mut_ptr(), 0);
        "ohne DC GetGlyphOutline" GetGlyphOutlineW(0, 90, 0, &mut glyph, 0, null_mut(), &one);
        "ohne DC GetTextCharset" GetTextCharset(0);
        "ohne DC GetFontLanguageInfo" GetFontLanguageInfo(0);
        "ohne DC GetKerningPairs" GetKerningPairsW(0, 0, null_mut());
        "ohne DC GetOutlineTextMetrics" GetOutlineTextMetricsW(0, 0, null_mut());
        "ohne DC TextOut" TextOutW(0, 1, 1, text.as_ptr(), 3);
        "ohne DC GetCharacterPlacement" GetCharacterPlacementW(0, text.as_ptr(), 3, 0, &mut result, 0);
        "falsch herum" GetCharWidth32W(dc, 67, 65, wide.as_mut_ptr());
    }

    // Längen, die keine sind, und Grenzen für die Breite
    for count in [0, -1, -2] {
        let mut sizes = [[7i32; 2]; 6];
        let latin = b"One\0";
        let done = [GetTextExtentPointA(dc, latin.as_ptr(), count, &mut sizes[0]), GetTextExtentPoint32A(dc, latin.as_ptr(), count, &mut sizes[1]),
            GetTextExtentPointW(dc, text.as_ptr(), count, &mut sizes[2]), GetTextExtentPoint32W(dc, text.as_ptr(), count, &mut sizes[3]),
            GetTextExtentExPointA(dc, latin.as_ptr(), count, 0, null_mut(), null_mut(), &mut sizes[4]), GetTextExtentExPointW(dc, text.as_ptr(), count, 0, null_mut(), null_mut(), &mut sizes[5])];
        put!("Länge" count, done, sizes.map(|size| (size == [0; 2], size == [7; 2])));
    }
    for limit in [0, -1, -2, -100] {
        let (mut fits, mut sizes) = ([-215; 2], [[7i32; 2]; 2]);
        let done = [GetTextExtentExPointA(dc, b"One".as_ptr(), 3, limit, &mut fits[0], null_mut(), &mut sizes[0]), GetTextExtentExPointW(dc, text.as_ptr(), 3, limit, &mut fits[1], null_mut(), &mut sizes[1])];
        put!("Grenze" limit, done, fits, sizes.map(|size| size == [7; 2]));
    }
    let mut boxes = [[0i32; 3]; 300];
    let mut widths = [0i32; 300];
    for (first, last) in [(65, 65), (0, 255), (255, 256), (256, 256), (0x4141, 0x4142), (67, 65), (0x1_0041, 0x1_0041)] {
        put!("Zeichen" first, last, GetCharABCWidthsA(dc, first, last, boxes.as_mut_ptr()), GetCharWidth32A(dc, first, last, widths.as_mut_ptr()));
    }
    for (kind, most) in [(1, 300), (2, 66000), (0, 3), (4, 3)] {
        for source in 0..most {
            let mut about = [7u32; 8];
            if TranslateCharsetInfo(source, &mut about, kind) != 0 {
                put!("Zeichensatz" kind, source, about);
            }
        }
    }
    let mut about = [7u32; 8];
    for signature in [[0u32, 0, 0, 0, 2, 0], [0, 0, 0, 0, 3, 0], [0, 0, 0, 0, 0, 0], [1, 0, 0, 0, 0x8000_0000, 0]] {
        put!("Zeichensatz nach Schrift" TranslateCharsetInfo(signature[4..].as_ptr() as usize as nt::Word, &mut about, 3), about);
    }
    // Zeichen, die in der gewählten Schrift fehlen, kommen aus anderen. Ein Kasten sähe für jedes gleich aus.
    canvas.found();
    let picture = |text: &str| {
        let text = crate::wide(text);
        TextOutW(dc, 10, 10, text.as_ptr(), text.len() as i32 - 1);
        GdiFlush();
        let seen = core::slice::from_raw_parts(canvas.bits, WIDTH * HEIGHT).to_vec();
        canvas.found();
        seen
    };
    let pictures = ["", "\u{4e2d}", "\u{9f8d}", "\u{d55c}", "\u{af43}", "\u{1f600}", "\u{1f98a}"].map(picture);
    put!("Aus anderen Schriften" pictures.iter().enumerate().all(|(at, one)| pictures[..at].iter().all(|other| other != one)));
    SelectObject(dc, first);
    DeleteObject(font);
    DeleteDC(dc);
    DeleteObject(bitmap);
    out
}
