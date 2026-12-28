// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Stifte, Pinsel und Farbtafeln über sich sagen, der mitlaufende Umriss (`GetBoundsRect`) und der Ausschnitt bei gespiegelter
//! Zeichenfläche. Läuft genauso auf echtem Windows, `objects.txt` stammt von dort.
use alloc::{format, string::String, vec::Vec};
use core::{mem::size_of, ptr::{null, null_mut}};

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const u32, usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u8) -> u64;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn UnrealizeObject(object: u64) -> i32;
    fn GetObjectType(object: u64) -> u32;
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn GetCurrentObject(dc: u64, kind: u32) -> u64;
    fn GetStockObject(index: i32) -> u64;
    fn ExtCreatePen(style: u32, width: u32, brush: *const LogBrush, count: u32, lengths: *const u32) -> u64;
    fn CreatePen(style: i32, width: i32, color: u32) -> u64;
    fn CreateBrushIndirect(brush: *const LogBrush) -> u64;
    fn CreateDIBPatternBrushPt(info: *const u32, usage: u32) -> u64;
    fn CreatePalette(palette: *const u16) -> u64;
    fn SelectPalette(dc: u64, palette: u64, background: i32) -> u64;
    fn GetPaletteEntries(palette: u64, start: u32, count: u32, colors: *mut u32) -> u32;
    fn SetPaletteEntries(palette: u64, start: u32, count: u32, colors: *const u32) -> u32;
    fn GetSystemPaletteEntries(dc: u64, start: u32, count: u32, colors: *mut u32) -> u32;
    fn CreateHalftonePalette(dc: u64) -> u64;
    fn GetNearestPaletteIndex(palette: u64, color: u32) -> u32;
    fn GetNearestColor(dc: u64, color: u32) -> u32;
    fn GetDIBColorTable(dc: u64, start: u32, count: u32, to: *mut u32) -> u32;
    fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32;
    fn SetPixel(dc: u64, x: i32, y: i32, color: u32) -> u32;
    fn GetPixel(dc: u64, x: i32, y: i32) -> u32;
    fn SetTextColor(dc: u64, color: u32) -> u32;
    fn GetTextColor(dc: u64) -> u32;
    fn CreateSolidBrush(color: u32) -> u64;
    fn MoveToEx(dc: u64, x: i32, y: i32, old: *mut [i32; 2]) -> i32;
    fn LineTo(dc: u64, x: i32, y: i32) -> i32;
    fn Rectangle(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn Ellipse(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn Polyline(dc: u64, points: *const [i32; 2], count: i32) -> i32;
    fn PolyBezier(dc: u64, points: *const [i32; 2], count: u32) -> i32;
    fn SetBoundsRect(dc: u64, area: *const [i32; 4], flags: u32) -> u32;
    fn GetBoundsRect(dc: u64, area: *mut [i32; 4], flags: u32) -> u32;
    fn SetMapMode(dc: u64, mode: i32) -> i32;
    fn GetMapMode(dc: u64) -> i32;
    fn SetViewportExtEx(dc: u64, x: i32, y: i32, old: *mut [i32; 2]) -> i32;
    fn SetViewportOrgEx(dc: u64, x: i32, y: i32, old: *mut [i32; 2]) -> i32;
    fn SetLayout(dc: u64, layout: u32) -> u32;
    fn SaveDC(dc: u64) -> i32;
    fn RestoreDC(dc: u64, level: i32) -> i32;
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn SetRectRgn(region: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn ExtCreateRegion(transform: *const f32, size: u32, data: *const u32) -> u64;
    fn IntersectClipRect(dc: u64, left: i32, top: i32, right: i32, bottom: i32) -> i32;
    fn ExtSelectClipRgn(dc: u64, region: u64, mode: i32) -> i32;
    fn OffsetClipRgn(dc: u64, x: i32, y: i32) -> i32;
    fn GetClipRgn(dc: u64, region: u64) -> i32;
    fn GetRandomRgn(dc: u64, region: u64, which: i32) -> i32;
    fn GetRgnBox(region: u64, area: *mut [i32; 4]) -> i32;
    fn GetClipBox(dc: u64, area: *mut [i32; 4]) -> i32;
    fn GetTextCharacterExtra(dc: u64) -> i32;
    fn SetTextCharacterExtra(dc: u64, extra: i32) -> i32;
    fn CreateMetaFileW(name: *const u16) -> u64;
    fn CloseMetaFile(dc: u64) -> u64;
    fn DeleteMetaFile(picture: u64) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GlobalAlloc(flags: u32, size: usize) -> *mut u8;
    fn GlobalLock(memory: u64) -> *mut u8;
    fn GlobalFree(memory: u64) -> u64;
}
#[repr(C)]
struct LogBrush {
    style: u32,
    color: u32,
    hatch: nt::Word,
}
const COPY: u32 = 0xf0_0021;
const UNSET: u32 = 77;

/// Ergebnis mit dem Fehler dazu
unsafe fn tried<T>(work: impl FnOnce() -> T) -> (T, u32) {
    SetLastError(UNSET);
    let done = work();
    (done, GetLastError())
}
/// Bild von oben nach unten, die Farbtafel folgt auf den Kopf.
fn header(width: u32, height: u32, depth: u32) -> Vec<u32> {
    let mut all = alloc::vec![40, width, height.wrapping_neg(), depth << 16 | 1];
    all.resize(10 + 256 + 64, 0);
    all
}

/// Größen, die `GetObject` liefert, und die Felder ohne den Verweis
unsafe fn pen(name: &str, (pen, error): (u64, u32), hatch: u64) -> String {
    if pen == 0 {
        return format!("Stift {name}: keiner, Fehler {error}\n");
    }
    let word = size_of::<nt::Word>();
    let head = 20 + word;
    let mut out = format!("Stift {name}: Art {} vorbereitet {} Größe {}\n", GetObjectType(pen), pen == GetStockObject(8), size(GetObjectW(pen, 0, null_mut()), head));
    for room in [4, 15, 16, 17, head, head + 4, head + 8, 120] {
        let mut data = [0xaau8; 128];
        let done = GetObjectW(pen, room as i32, data.as_mut_ptr());
        let at = |at: usize| u32::from_ne_bytes([data[at], data[at + 1], data[at + 2], data[at + 3]]);
        out += &format!("  {}: {}", size(room as i32, head), size(done, head));
        if done == 16 {
            out += &format!(" {:x?}", [at(0), at(4), at(8), at(12)]);
        } else if done != 0 {
            let same = at(16) == hatch as u32;
            out += &format!(" {:x?} Verweis {same} {:x?}", [at(0), at(4), at(8), at(12)], (0..1 + at(16 + word).min(16) as usize).map(|i| at(16 + word + 4 * i)).collect::<Vec<_>>());
        }
        out += "\n";
    }
    DeleteObject(pen);
    out
}
/// Die Länge des Kopfs hängt davon ab, wie breit ein Verweis ist.
fn size(size: i32, head: usize) -> String {
    if size >= head as i32 && size < 120 { format!("Kopf+{}", size - head as i32) } else { format!("{size}") }
}
unsafe fn brush(name: &str, (brush, error): (u64, u32), hatch: u64) -> String {
    if brush == 0 {
        return format!("Pinsel {name}: keiner, Fehler {error}\n");
    }
    let mut log = LogBrush { style: 99, color: 99, hatch: 99 };
    let done = GetObjectW(brush, size_of::<LogBrush>() as i32, (&raw mut log).cast()) as usize == size_of::<LogBrush>();
    DeleteObject(brush);
    format!("Pinsel {name}: {done} {} {:x} Verweis {}\n", log.style, log.color, log.hatch == hatch as nt::Word)
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let mono = CreateBitmap(8, 8, 1, 1, null());
    let info = header(8, 8, 32);
    let memory = GlobalAlloc(2, 4 * info.len()) as usize as u64;
    core::ptr::copy_nonoverlapping(info.as_ptr().cast(), GlobalLock(memory), 4 * info.len());
    let given = info.as_ptr() as usize as u64;

    // Stifte
    for style in 0..=9 {
        let lengths = [0xabc, 0xdef];
        let own = if style == 7 { lengths.as_ptr() } else { null() };
        let solid = LogBrush { style: 0, color: 0x563412, hatch: 4 };
        for (kind, width) in [(0x1_0000, 0), (0x1_0000, 12), (0, 0), (0, 1), (0, 5)] {
            out += &pen(&format!("{:x} {width}", kind | style), tried(|| ExtCreatePen(kind | style, width, &solid, if style == 7 { 2 } else { 0 }, own)), 4);
        }
    }
    for (style, width) in [(0x1_0000, -12), (0x1_0002, -12), (0, -1), (5, -12), (0x1_0005, i32::MIN), (0x1_0000, i32::MIN)] {
        let solid = LogBrush { style: 0, color: 0x563412, hatch: 4 };
        out += &pen(&format!("{style:x} {width}"), tried(|| ExtCreatePen(style, width as u32, &solid, 0, null())), 4);
    }
    out += &pen("5 aus CreatePen", tried(|| CreatePen(5, 12, 0x563412)), 0);
    out += &pen("5 vorbereitet", tried(|| GetStockObject(8)), 0);
    for style in 0..=10 {
        for usage in [0x563412, 0, 1, 2, 3] {
            let hatch = match style { 3 | 7 => mono, 5 | 8 => memory, 6 => given, _ => 4 };
            let log = LogBrush { style, color: usage, hatch: hatch as nt::Word };
            out += &pen(&format!("mit Pinsel {style} {usage:x}"), tried(|| ExtCreatePen(0x1_0002, 3, &log, 0, null())), hatch);
            if usage == 1 {
                out += &pen(&format!("dünn mit Pinsel {style}"), tried(|| ExtCreatePen(2, 1, &log, 0, null())), hatch);
            }
        }
    }
    let solid = LogBrush { style: 0, color: 0, hatch: 0 };
    let lengths = [3u32; 20];
    for (count, own) in [(0, false), (0, true), (1, false), (1, true), (16, true), (17, true), (u32::MAX, true), (u32::MAX, false), (1 << 30, true)] {
        out += &pen(&format!("eigenes Muster {count} {own}"), tried(|| ExtCreatePen(0x1_0007, 50, &solid, count, if own { lengths.as_ptr() } else { null() })), 0);
    }

    // Pinsel
    for style in 0..=10 {
        for usage in 0..=4 {
            let hatch = match style { 3 | 7 => mono, 5 | 8 => memory, 6 => given, _ => 4 };
            let log = LogBrush { style, color: usage, hatch: hatch as nt::Word };
            let locked = GlobalLock(memory) as usize as u64;
            out += &brush(&format!("{style} {usage}"), tried(|| CreateBrushIndirect(&log)), if style == 5 { locked } else { hatch });
        }
    }
    GlobalFree(memory);

    // Farbtafeln
    let mut entries = [0x5555_5555u32; 300];
    out += &format!("vorgegeben {} {:x?}\n", GetPaletteEntries(GetStockObject(15), 0, 300, entries.as_mut_ptr()), &entries[..21]);
    out += &format!("ändern {} ", SetPaletteEntries(GetStockObject(15), 0, 1, &0x30201));
    out += &format!("löschen {}\n", DeleteObject(GetStockObject(15)));
    let halftone = CreateHalftonePalette(0);
    out += &format!("Raster {} {:x?} {:x?}\n", GetPaletteEntries(halftone, 0, 300, entries.as_mut_ptr()), &entries[..10], &entries[246..257]);
    DeleteObject(halftone);
    let dc = CreateCompatibleDC(0);
    for (dc, start, count) in [(dc, 0, 256), (dc, 10, 246), (dc, 250, 20), (dc, 300, 5), (0, 0, 12), (1, 5, 4)] {
        entries.fill(0x5555_5555);
        let done = tried(|| GetSystemPaletteEntries(dc, start, count, entries.as_mut_ptr()));
        out += &format!("System {start} {count} {done:?} {:x?}\n", &entries[..count as usize + 1]);
    }
    let table: Vec<u16> = [0x300, 8].into_iter().chain((0..8u16).flat_map(|i| [i * 0x1011, i * 3])).collect();
    let palette = CreatePalette(table.as_ptr());
    out += &format!("wählen {} {} ", SelectPalette(dc, palette, 0) == GetStockObject(15), GetCurrentObject(dc, 5) == palette);
    out += &format!("{:?} {:?}\n", tried(|| SelectPalette(dc, mono, 0)), tried(|| SelectPalette(1, palette, 0)));

    // Farben über die Farbtafel
    let mut indexed = header(4, 1, 8);
    indexed[8] = 10;
    let names = indexed.as_mut_ptr().add(10).cast::<u16>();
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 19].iter().enumerate().for_each(|(i, &index)| names.add(i).write(index));
    let mut bits = null_mut();
    for usage in 0..=3 {
        out += &format!("Bild {usage} {:?}\n", { let (bitmap, error) = tried(|| CreateDIBSection(dc, indexed.as_ptr(), usage, &mut bits, 0, 0)); DeleteObject(bitmap); (bitmap != 0, error) });
    }
    let bitmap = CreateDIBSection(dc, indexed.as_ptr(), 1, &mut bits, 0, 0);
    let old = SelectObject(dc, bitmap);
    entries.fill(0x5555_5555);
    out += &format!("Tafel {} {:x?}\n", GetDIBColorTable(dc, 0, 256, entries.as_mut_ptr()), &entries[..12]);
    let colors = [0x31011, 0x10ff_0002, 0x10ff_0009, 0x10ff_000c, 0x100_0003, 0x100_0009, 0x203_1011, 0x212_3456, 0x300_0001, 0x1000_0004, 0xff31_0110];
    for color in colors {
        let set = SetPixel(dc, 0, 0, color);
        out += &format!("Punkt {color:x} {set:x} {:x}", GetPixel(dc, 0, 0));
        let brush = CreateSolidBrush(color);
        let before = SelectObject(dc, brush);
        PatBlt(dc, 0, 0, 1, 1, COPY);
        SetTextColor(dc, color);
        let mut log = LogBrush { style: 0, color: 0, hatch: 0 };
        GetObjectW(brush, size_of::<LogBrush>() as i32, (&raw mut log).cast());
        out += &format!(" Pinsel {:x} {:x} Text {:x} ähnlich {:x} {}\n", GetPixel(dc, 0, 0), log.color, GetTextColor(dc), GetNearestColor(dc, color), GetNearestPaletteIndex(palette, color));
        DeleteObject(SelectObject(dc, before));
    }
    SelectObject(dc, old);
    DeleteObject(bitmap);
    // Dasselbe auf einem Bild mit allen Farben
    let bitmap = CreateDIBSection(dc, header(16, 16, 32).as_ptr(), 0, &mut bits, 0, 0);
    SelectObject(dc, bitmap);
    for color in colors {
        out += &format!("bunt {color:x} {:x}", SetPixel(dc, 0, 0, color));
        let brush = CreateSolidBrush(color);
        let before = SelectObject(dc, brush);
        PatBlt(dc, 1, 0, 1, 1, COPY);
        DeleteObject(SelectObject(dc, before));
        let line = CreatePen(0, 1, color);
        let before = SelectObject(dc, line);
        MoveToEx(dc, 2, 0, null_mut());
        LineTo(dc, 3, 0);
        DeleteObject(SelectObject(dc, before));
        out += &format!(" {:x?}\n", [0, 1, 2].map(|x| GetPixel(dc, x, 0)));
    }
    // Muster, das seine Farben erst beim Zeichnen nachschlägt
    let mut pattern = header(4, 4, 8);
    let start = pattern.as_mut_ptr().add(10).cast::<u16>();
    (0..256).for_each(|i| start.add(i).write(255 - i as u16));
    let cells = start.add(256).cast::<u8>();
    (0..16).for_each(|i| cells.add(i).write(255 - i as u8));
    for usage in [1] {
        let brush = CreateDIBPatternBrushPt(pattern.as_ptr(), usage);
        let before = SelectObject(dc, brush);
        for chosen in [GetStockObject(15), palette] {
            SelectPalette(dc, chosen, 0);
            PatBlt(dc, 0, 0, 4, 4, COPY);
            out += &format!("Muster {usage} {:x?}\n", (0..16).map(|i| GetPixel(dc, i % 4, i / 4)).collect::<Vec<_>>());
        }
        DeleteObject(SelectObject(dc, before));
    }
    SelectPalette(dc, GetStockObject(15), 0);
    DeleteObject(palette);
    SelectObject(dc, old);
    DeleteObject(bitmap);

    // Umriss
    let bitmap = CreateDIBSection(dc, header(256, 256, 32).as_ptr(), 0, &mut bits, 0, 0);
    SelectObject(dc, bitmap);
    macro_rules! bounds {
        ($name:expr, $flags:expr) => {{
            let mut area = [9; 4];
            out += &format!("{} {} {area:?}\n", $name, { let done = GetBoundsRect(dc, &mut area, $flags); done });
        }};
    }
    macro_rules! set {
        ($area:expr, $flags:expr) => {{
            let area: [i32; 4] = $area;
            out += &format!("SetBoundsRect {area:?} {}: {}, ", $flags, SetBoundsRect(dc, &area, $flags));
            bounds!("danach", 0);
        }};
    }
    set!([10, 20, 40, 50], 3);
    set!([12, 5, 13, 300], 3);
    set!([12, 5, 13, 300], 2);
    set!([20, 20, 10, 10], 2);
    set!([20, 20, 20, 30], 2);
    set!([20, 20, 10, 10], 3);
    set!([-5, -7, 10, 10], 3);
    out += &format!("ohne Ziel {}\n", GetBoundsRect(dc, null_mut(), 1));
    set!([30, 20, 40, 50], 2);
    set!([10, 20, 40, 50], 3);
    SetMapMode(dc, 8);
    SetViewportExtEx(dc, 2, 2, null_mut());
    bounds!("doppelt", 0);
    SetViewportOrgEx(dc, 20, 30, null_mut());
    bounds!("verschoben", 0);
    set!([10, 20, 40, 50], 3);
    SetMapMode(dc, 1);
    SetViewportOrgEx(dc, 0, 0, null_mut());
    bounds!("zurück", 0);
    SetLayout(dc, 1);
    bounds!("gespiegelt", 0);
    set!([50, 25, 30, 35], 3);
    set!([30, 25, 50, 35], 3);
    SetLayout(dc, 0);
    SetMapMode(dc, 1);
    set!([50, 25, 30, 35], 3);
    let one = SelectObject(dc, CreateBitmap(20, 20, 1, 1, null()));
    set!([5, 6, 40, 50], 3);
    let small = SelectObject(dc, one);
    bounds!("anderes Bild", 0);
    SelectObject(dc, small);
    SetBoundsRect(dc, null(), 5);
    MoveToEx(dc, 3, 3, null_mut());
    LineTo(dc, 60, 70);
    bounds!("Linie", 0);
    DeleteObject(SelectObject(dc, one));
    bounds!("Linie", 0);
    IntersectClipRect(dc, 10, 10, 30, 30);
    SetBoundsRect(dc, null(), 5);
    LineTo(dc, 0, 5);
    bounds!("mit Ausschnitt", 1);
    PatBlt(dc, 5, 5, 100, 100, COPY);
    bounds!("mit Ausschnitt", 1);
    PatBlt(dc, 50, 50, 100, 100, COPY);
    bounds!("daneben", 1);
    ExtSelectClipRgn(dc, 0, 5);
    let level = SaveDC(dc);
    PatBlt(dc, 5, 5, 6, 7, COPY);
    SetBoundsRect(dc, null(), 8);
    RestoreDC(dc, level);
    PatBlt(dc, 5, 5, 60, 70, COPY);
    bounds!("nach RestoreDC", 1);
    SetBoundsRect(dc, null(), 5);
    let bend = [[100, 100], [110, 60], [150, 170], [160, 100]];
    for which in 0..24u32 {
        let new = match which {
            0 => GetStockObject(7),
            1 => GetStockObject(8),
            2 => CreatePen(0, 2, 0),
            3 => CreatePen(0, 7, 0),
            4 => CreatePen(6, 7, 0),
            5 => ExtCreatePen(0, 1, &solid, 0, null()),
            which => {
                let (join, cap, width) = ((which - 6) % 3, (which - 6) / 3 % 3, if which < 15 { 1 } else { 9 });
                ExtCreatePen(0x1_0000 | join << 12 | cap << 8, width, &solid, 0, null())
            }
        };
        let before = SelectObject(dc, new);
        MoveToEx(dc, 100, 100, null_mut());
        LineTo(dc, 160, 120);
        bounds!(format!("Stift {which} Linie"), 1);
        Polyline(dc, bend.as_ptr(), 4);
        bounds!("  Zug", 1);
        PolyBezier(dc, bend.as_ptr(), 4);
        bounds!("  Kurve", 1);
        PatBlt(dc, 0, 0, 256, 256, 0xff_0062);
        SetBoundsRect(dc, null(), 1);
        Rectangle(dc, 100, 100, 160, 120);
        bounds!("  Rechteck", 1);
        if which == 3 {
            out += &format!("  Ecken {:x?}\n", [[97, 97], [98, 98], [162, 122]].map(|[x, y]| GetPixel(dc, x, y)));
        }
        Ellipse(dc, 100, 100, 160, 120);
        bounds!("  Ellipse", 1);
        DeleteObject(SelectObject(dc, before));
    }

    // Ausschnitt, wenn die Zeichenfläche von rechts nach links zählt
    let region = CreateRectRgn(0, 0, 0, 0);
    macro_rules! clip {
        ($name:expr) => {{
            let (mut areas, mut found) = ([[0; 4]; 3], [0; 3]);
            found[0] = GetClipRgn(dc, region);
            GetRgnBox(region, &mut areas[0]);
            found[1] = GetClipBox(dc, &mut areas[1]);
            found[2] = GetRandomRgn(dc, region, 1);
            GetRgnBox(region, &mut areas[2]);
            out += &format!("{} {found:?} {areas:?} Modus {}\n", $name, GetMapMode(dc));
        }};
    }
    SetLayout(dc, 1);
    clip!("ohne");
    IntersectClipRect(dc, 10, 10, 20, 20);
    clip!("geschnitten");
    SetLayout(dc, 0);
    clip!("links");
    IntersectClipRect(dc, 236, 10, 241, 20);
    SetLayout(dc, 1);
    clip!("rechts");
    SetRectRgn(region, 60, 10, 80, 20);
    ExtSelectClipRgn(dc, region, 2);
    clip!("dazu");
    OffsetClipRgn(dc, 5, 5);
    clip!("verschoben");
    for mode in [2, 1, 8] {
        out += &format!("Modus {mode}: {} {}\n", SetMapMode(dc, mode), GetMapMode(dc));
    }
    SetLayout(dc, 0);
    clip!("zurück");
    out += &format!("Modus {} {}\n", SetMapMode(dc, 1), GetMapMode(dc));

    // Fehler
    out += &format!("{:?} {:?} {:?} {:?} {:?}\n", tried(|| GetTextCharacterExtra(1)), tried(|| SetTextCharacterExtra(1, 3)), tried(|| SaveDC(1)), tried(|| RestoreDC(1, 1)), tried(|| UnrealizeObject(0)));
    out += &format!("ohne DC {:?} {:?} {:?}\n", tried(|| GetNearestColor(1, 5)), tried(|| GetPixel(1, 0, 0)), tried(|| SetTextColor(1, 0)));
    out += &format!("{:?} {:?}\n", tried(|| GetCurrentObject(dc, 11) == GetStockObject(7)), tried(|| GetCurrentObject(dc, 5) == GetStockObject(15)));
    for depth in [1, 2, 3, 4, 5, 8, 9, 15, 16, 17, 24, 25, 32, 33] {
        let (odd, error) = tried(|| CreateBitmap(4, 4, 1, depth, null()));
        out += &format!("{depth} Bit {} {error} {}\n", odd != 0, { let old = SelectObject(dc, odd); if old != 0 { SelectObject(dc, old); } old != 0 });
        DeleteObject(odd);
    }
    let mut data = [0u32; 16];
    for (head, kind, count, room) in [(0, 0, 0, 64), (31, 1, 0, 64), (32, 0, 0, 64), (32, 2, 0, 64), (32, 1, 0, 32), (32, 1, 0, 31), (32, 1, 2, 63), (32, 1, 2, 64), (33, 1, 0, 64)] {
        data[..3].copy_from_slice(&[head, kind, count]);
        let (region, error) = tried(|| ExtCreateRegion(null(), room, data.as_ptr()));
        out += &format!("ExtCreateRegion {head} {kind} {count} {room}: {} {error}\n", region != 0);
        DeleteObject(region);
    }
    let meta = CreateMetaFileW(null());
    let mut area = [9; 4];
    out += &format!("WMF {:?} {:?} ", tried(|| CreateCompatibleDC(meta) != 0), tried(|| GetClipBox(meta, &mut area)));
    out += &format!("{:?} {:?} {area:?}\n", tried(|| SetBoundsRect(meta, null(), 5)), tried(|| GetBoundsRect(meta, &mut area, 0)));
    DeleteMetaFile(CloseMetaFile(meta));
    DeleteObject(region);
    DeleteObject(mono);
    SelectObject(dc, old);
    DeleteObject(bitmap);
    DeleteDC(dc);
    out
}
