// SPDX-License-Identifier: GPL-2.0-or-later
//! Spielt aufgezeichnete Bilder ab. Jeder Satz ruft dieselbe Funktion auf, die auch das Programm genommen hätte. Die Sätze können
//! aus fremden Dateien kommen: Jede Länge wird geprüft, was fehlt, ist 0.
use crate::{bitmap::{Info, Source}, curves::*, dc::*, object::*, region::*, space::*, text::*, *};
use core::ptr::null_mut;
use grafik::Point;
use nt::{SignedWord, Word};

/// Ein Satz einer EMF ohne Nummer und Länge
struct Words<'a>(&'a [u8]);
impl Words<'_> {
    fn at(&self, i: usize) -> i32 {
        self.0.get(8 + 4 * i..12 + 4 * i).map_or(0, |part| i32::from_le_bytes([part[0], part[1], part[2], part[3]]))
    }
    fn four(&self, i: usize) -> [i32; 4] {
        [0, 1, 2, 3].map(|more| self.at(i + more))
    }
    fn float(&self, i: usize) -> f32 {
        f32::from_bits(self.at(i) as u32)
    }
    fn change(&self) -> [f32; 6] {
        [0, 1, 2, 3, 4, 5].map(|i| self.float(i))
    }
    /// So viele Einträge zu je `size` Bytes passen ab dem Wort `at` höchstens noch hinein.
    fn most(&self, at: usize, count: i32, size: usize) -> usize {
        (count.max(0) as usize).min(self.0.len().saturating_sub(8 + 4 * at) / size)
    }
    fn points(&self, at: usize, count: i32, short: bool) -> Vec<Point> {
        let count = self.most(at, count, if short { 4 } else { 8 });
        (0..count).map(|i| if short { half(self.at(at + i)) } else { Point { x: self.at(at + 2 * i), y: self.at(at + 2 * i + 1) } }).collect()
    }
    fn part(&self, start: i32, size: i32) -> &[u8] {
        let start = start.max(0) as usize;
        self.0.get(start..start.saturating_add(size.max(0) as usize).min(self.0.len())).unwrap_or(&[])
    }
    /// Vier Zahlen: wo der Kopf steht, seine Länge, dasselbe für die Punkte
    fn image(&self, i: usize) -> Option<Image> {
        let [head, head_size, bits, bits_size] = self.four(i);
        Image::new(self.part(head, head_size), self.part(bits, bits_size))
    }
    /// RGNDATA ab dem Wort `at`
    fn rects(&self, at: usize) -> Vec<Rect> {
        let count = self.most(at + 8, self.at(at + 2), 16);
        (0..count).map(|i| rect(self.four(at + 8 + 4 * i))).collect()
    }
}
fn half(value: i32) -> Point {
    Point { x: i32::from(value as i16), y: value >> 16 }
}
fn rect([left, top, right, bottom]: [i32; 4]) -> Rect {
    Rect::new(left, top, right, bottom)
}
/// Bild aus einem Satz. Kopf und Punkte sind so lang, wie der Kopf es sagt, was fehlt, ist schwarz.
struct Image {
    head: Vec<u8>,
    bits: Vec<u8>,
}
impl Image {
    fn new(head: &[u8], bits: &[u8]) -> Option<Self> {
        const MOST: u64 = 1 << 28;
        let word = |at: usize| head.get(at..at + 4).map_or(0, |part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
        let (size, width, height, depth, packed) = (word(0), word(4), (word(8) as i32).unsigned_abs(), word(12) >> 16, word(16));
        if !(40..1024).contains(&size) || width >= 1 << 16 || height >= 1 << 16 || depth > 32 {
            return None;
        }
        let need = (u64::from(width) * u64::from(depth)).div_ceil(32) * 4 * u64::from(height);
        if need > MOST {
            return None;
        }
        let (mut head, mut bits) = (head.to_vec(), bits.to_vec());
        head.resize(head.len().max(size as usize + 1024 + 12), 0);
        if matches!(packed, 1 | 2) {
            head[20..24].copy_from_slice(&(bits.len() as u32).to_le_bytes());
        } else {
            bits.resize(bits.len().max(need as usize), 0);
        }
        Some(Image { head, bits })
    }
    /// Kopf, Farbtafel und Punkte hintereinander wie in einer WMF
    fn joined(data: &[u8], usage: i32) -> Option<Self> {
        let word = |at: usize| data.get(at..at + 4).map_or(0, |part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]));
        let (size, depth) = (word(0) as usize, word(12) >> 16);
        let colors = match depth {
            1 | 4 | 8 => if word(32) == 0 { 1 << depth } else { word(32).min(1 << depth) as usize },
            16 | 32 if word(16) == 3 && size == 40 => 3,
            _ => 0,
        };
        let start = size.checked_add(colors * if usage == 1 && depth <= 8 { 2 } else { 4 })?;
        Self::new(data.get(..start)?, &data[start..])
    }
    fn info(&self) -> *const Info {
        self.head.as_ptr().cast()
    }
    unsafe fn draw(&self, dc: u64, to: [i32; 4], from: [i32; 4], usage: i32, code: i32) -> i32 {
        StretchDIBits(dc, to[0], to[1], to[2], to[3], from[0], from[1], from[2], from[3], self.bits.as_ptr(), self.info(), usage as u32, code as u32)
    }
    unsafe fn pixels(&self) -> Option<((i32, i32), Vec<u32>)> {
        let source = Source::new(self.bits.as_ptr(), self.info())?;
        let size = (source.width, source.height);
        Some((size, (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y))).map(|(x, y)| source.at(x, y)).collect()))
    }
    unsafe fn brush(&self, ink: Ink) -> u64 {
        self.pixels().map_or(0, |(size, pixels)| gdi().add(Object::Brush(Brush::Pattern(Pattern { pixels, size, ink, log: (3, 0, 0) }))))
    }
    /// Als Zeichenfläche. `clear`: Das oberste Byte ist die Deckkraft.
    unsafe fn canvas(&self, clear: bool, work: impl FnOnce(u64) -> i32) -> i32 {
        let Some(((width, height), pixels)) = self.pixels() else { return 0 };
        let Some(mut bitmap) = Bitmap::new(width, height) else { return 0 };
        for y in 0..height {
            let row = &pixels[(y * width) as usize..][..width as usize];
            bitmap.line(y).copy_from_slice(row);
            let bottom_up = i32::from_le_bytes([self.head[8], self.head[9], self.head[10], self.head[11]]) > 0;
            if clear && self.head[14] == 32 {
                let from = (if bottom_up { height - 1 - y } else { y } * width) as usize * 4;
                bitmap.line(y).iter_mut().zip(self.bits[from..].chunks(4)).for_each(|(pixel, raw)| *pixel |= u32::from(raw[3]) << 24);
            }
        }
        let bitmap = gdi().add(Object::Bitmap(bitmap));
        let dc = CreateCompatibleDC(0);
        SelectObject(dc, bitmap);
        let done = work(dc);
        DeleteDC(dc);
        DeleteObject(bitmap);
        done
    }
}

pub fn records(data: &[u8]) -> Vec<&[u8]> {
    let (mut all, mut rest) = (Vec::new(), data);
    while let Some(size) = rest.get(4..8).map(|size| u32::from_le_bytes([size[0], size[1], size[2], size[3]]) as usize) {
        if size < 8 || size > rest.len() {
            break;
        }
        all.push(&rest[..size]);
        rest = &rest[size..];
    }
    all
}
fn records_old(data: &[u8]) -> Vec<&[u8]> {
    let (mut all, mut rest) = (Vec::new(), data.get(18..).unwrap_or(&[]));
    while let Some(head) = rest.get(..6) {
        let size = (u32::from_le_bytes([head[0], head[1], head[2], head[3]]) as usize).saturating_mul(2);
        if size < 6 || size > rest.len() || (head[4], head[5]) == (0, 0) {
            break;
        }
        all.push(&rest[..size]);
        rest = &rest[size..];
    }
    all
}
fn made(table: &mut [Word], seat: i32, handle: u64) -> i32 {
    let Some(place) = table.get_mut(seat.max(0) as usize).filter(|_| seat > 0 && handle != 0) else {
        DeleteObject(handle);
        return 0;
    };
    *place = handle as Word;
    1
}
fn found(table: &[Word], seat: i32) -> u64 {
    if seat < 0 {
        return stock((seat as usize & 0xff).min(STOCK - 1));
    }
    table.get(seat as usize).filter(|_| seat > 0).map_or(0, |&handle| client::sign(handle))
}
/// Geht nur so weit zurück, wie das Bild selbst gesichert hat.
fn restore(dc: u64, level: i32) -> i32 {
    let inside = gdi().dc(dc).is_some_and(|dc| {
        let count = dc.saved.len() as i32;
        let level = if level < 0 { count.saturating_add(level) } else { level - 1 };
        level >= dc.floor as i32 && level < count
    });
    if inside { RestoreDC(dc, level) } else { 0 }
}
fn region(rects: &[Rect]) -> u64 {
    gdi().add(Object::Region(united(rects)))
}
fn with_region(rects: &[Rect], work: impl FnOnce(u64) -> i32) -> i32 {
    let region = region(rects);
    let done = work(region);
    DeleteObject(region);
    done
}

unsafe fn run(dc: u64, table: &mut [Word], record: &[u8]) -> i32 {
    let kind = u32::from_le_bytes([record[0], record[1], record[2], record[3]]);
    let r = Words(record);
    let at = |i: usize| r.at(i);
    let none = null_mut();
    match kind {
        2..=6 | 85..=89 => {
            let points = r.points(5, at(4), kind > 6);
            let (list, count) = (points.as_ptr(), points.len() as i32);
            match kind {
                2 | 85 => PolyBezier(dc, list, count as u32),
                3 | 86 => Polygon(dc, list, count),
                4 | 87 => Polyline(dc, list, count),
                5 | 88 => PolyBezierTo(dc, list, count as u32),
                _ => PolylineTo(dc, list, count as u32),
            }
        }
        7 | 8 | 90 | 91 => {
            let figures = r.most(6, at(4), 4);
            let points = r.points(6 + figures, at(5), kind > 8);
            let mut left = points.len() as i32;
            let counts: Vec<i32> = (0..figures).map(|i| at(6 + i)).take_while(|&count| {
                left = left.saturating_sub(count.max(0));
                left >= 0
            }).collect();
            if matches!(kind, 7 | 90) { PolyPolyline(dc, points.as_ptr(), counts.as_ptr().cast(), counts.len() as u32) } else { PolyPolygon(dc, points.as_ptr(), counts.as_ptr(), counts.len() as i32) }
        }
        56 | 92 => {
            let points = r.points(5, at(4), kind == 92);
            let kinds = r.part((28 + points.len() * if kind == 92 { 4 } else { 8 }) as i32, points.len() as i32);
            PolyDraw(dc, points.as_ptr(), kinds.as_ptr(), kinds.len().min(points.len()) as i32)
        }
        9 => SetWindowExtEx(dc, at(0), at(1), none),
        10 => SetWindowOrgEx(dc, at(0), at(1), none),
        11 => SetViewportExtEx(dc, at(0), at(1), none),
        12 => SetViewportOrgEx(dc, at(0), at(1), none),
        13 => SetBrushOrgEx(dc, at(0), at(1), none),
        15 => SetPixelV(dc, at(0), at(1), at(2) as u32),
        16 => i32::from(SetMapperFlags(dc, at(0) as u32) != u32::MAX),
        17 => SetMapMode(dc, at(0)),
        18 => SetBkMode(dc, at(0)),
        19 => SetPolyFillMode(dc, at(0)),
        20 => SetROP2(dc, at(0)),
        21 => SetStretchBltMode(dc, at(0)),
        22 => i32::from(SetTextAlign(dc, at(0) as u32) != u32::MAX),
        24 => i32::from(SetTextColor(dc, at(0) as u32) != u32::MAX),
        25 => i32::from(SetBkColor(dc, at(0) as u32) != u32::MAX),
        26 => OffsetClipRgn(dc, at(0), at(1)),
        27 => MoveToEx(dc, at(0), at(1), none),
        28 => SetMetaRgn(dc),
        29 => ExcludeClipRect(dc, at(0), at(1), at(2), at(3)),
        30 => IntersectClipRect(dc, at(0), at(1), at(2), at(3)),
        31 => ScaleViewportExtEx(dc, at(0), at(1), at(2), at(3), none),
        32 => ScaleWindowExtEx(dc, at(0), at(1), at(2), at(3), none),
        33 => SaveDC(dc),
        34 => restore(dc, at(0)),
        35 => SetWorldTransform(dc, &r.change()),
        36 => ModifyWorldTransform(dc, &r.change(), at(6) as u32),
        37 => i32::from(SelectObject(dc, found(table, at(0))) != 0),
        38 => made(table, at(0), CreatePen(at(1), at(2), at(4) as u32)),
        // Ein Bild als Pinsel kommt in einem eigenen Satz, hier wäre es eine Adresse.
        39 => made(table, at(0), if (0..=2).contains(&at(1)) { CreateBrushIndirect(&LogBrush { style: at(1) as u32, color: at(2) as u32, hatch: at(3) as u32 as Word }) } else { 0 }),
        40 => match table.get_mut(at(0).max(0) as usize).filter(|_| at(0) > 0) {
            Some(place) => DeleteObject(client::sign(core::mem::take(place))),
            None => 0,
        },
        41 => AngleArc(dc, at(0), at(1), at(2) as u32, r.float(3), r.float(4)),
        42 => Ellipse(dc, at(0), at(1), at(2), at(3)),
        43 => Rectangle(dc, at(0), at(1), at(2), at(3)),
        44 => RoundRect(dc, at(0), at(1), at(2), at(3), at(4), at(5)),
        45 => Arc(dc, at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7)),
        46 => Chord(dc, at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7)),
        47 => Pie(dc, at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7)),
        55 => ArcTo(dc, at(0), at(1), at(2), at(3), at(4), at(5), at(6), at(7)),
        48 => i32::from(palette::SelectPalette(dc, found(table, at(0)), 1) != 0),
        49 => {
            let colors: Vec<u32> = (0..r.most(2, at(1) >> 16 & 0xffff, 4)).map(|i| at(2 + i) as u32).collect();
            let palette = gdi().add(Object::Palette(colors));
            made(table, at(0), palette)
        }
        50 => {
            let colors: Vec<u32> = (0..r.most(3, at(2), 4)).map(|i| at(3 + i) as u32).collect();
            i32::from(palette::SetPaletteEntries(found(table, at(0)), at(1) as u32, colors.len() as u32, colors.as_ptr()) != 0)
        }
        51 => palette::ResizePalette(found(table, at(0)), at(1) as u32),
        52 => 1,
        53 => ExtFloodFill(dc, at(0), at(1), at(2) as u32, at(3) as u32),
        54 => LineTo(dc, at(0), at(1)),
        57 => SetArcDirection(dc, at(0)),
        58 => SetMiterLimit(dc, at(0) as f32, none.cast()),
        59 => BeginPath(dc),
        60 => EndPath(dc),
        61 => CloseFigure(dc),
        62 => FillPath(dc),
        63 => StrokeAndFillPath(dc),
        64 => StrokePath(dc),
        65 => FlattenPath(dc),
        66 => WidenPath(dc),
        67 => SelectClipPath(dc, at(0)),
        68 => AbortPath(dc),
        71 => with_region(&r.rects(6), |region| FillRgn(dc, region, found(table, at(5)))),
        72 => with_region(&r.rects(8), |region| FrameRgn(dc, region, found(table, at(5)), at(6), at(7))),
        73 => with_region(&r.rects(5), |region| InvertRgn(dc, region)),
        74 => with_region(&r.rects(5), |region| PaintRgn(dc, region)),
        75 if at(0) == 0 => i32::from(ExtSelectClipRgn(dc, 0, at(1)) != 0),
        75 => {
            // Die Punkte des Bilds liegen hier woanders.
            let base = gdi().dc(dc).and_then(|dc| dc.state.space.base).unwrap_or(Change::NONE);
            let place = |x: i32, y: i32| base.of((x.into(), y.into()));
            let rects: Vec<Rect> = r.rects(2).iter().map(|r| {
                let (a, b) = (place(r.left, r.top), place(r.right, r.bottom));
                Rect::new(round(a.0.min(b.0)), round(a.1.min(b.1)), round(a.0.max(b.0)), round(a.1.max(b.1)))
            }).collect();
            with_region(&rects, |region| i32::from(ExtSelectClipRgn(dc, region, at(1)) != 0))
        }
        76..=78 | 114 | 116 => {
            let (to, code, usage) = (r.four(4), at(8), at(18));
            // Die Umrechnung der Quelle, wenn sie nur streckt und schiebt
            let (x, y) = (round(f64::from(at(9)) * f64::from(r.float(11)) + f64::from(r.float(15))), round(f64::from(at(10)) * f64::from(r.float(14)) + f64::from(r.float(16))));
            let from = if matches!(kind, 76 | 78) { [x, y, to[2], to[3]] } else { [x, y, at(23), at(24)] };
            let Some(image) = r.image(19) else { return if kind == 76 { PatBlt(dc, to[0], to[1], to[2], to[3], code as u32) } else { 0 } };
            match kind {
                78 => {
                    let mask = r.image(26);
                    let mask = mask.as_ref().and_then(|mask| mask.pixels()).and_then(|((width, height), pixels)| {
                        let mut bitmap = Bitmap::plain(width, height, 1)?;
                        (0..height).for_each(|y| bitmap.line(y).copy_from_slice(&pixels[(y * width) as usize..][..width as usize]));
                        Some(gdi().add(Object::Bitmap(bitmap)))
                    }).unwrap_or(0);
                    let done = image.canvas(false, |source| MaskBlt(dc, to[0], to[1], to[2], to[3], source, from[0], from[1], mask, at(23), at(24), code as u32));
                    DeleteObject(mask);
                    done
                }
                114 => image.canvas(true, |source| GdiAlphaBlend(dc, to[0], to[1], to[2], to[3], source, from[0], from[1], from[2], from[3], code as u32)),
                116 => image.canvas(false, |source| GdiTransparentBlt(dc, to[0], to[1], to[2], to[3], source, from[0], from[1], from[2], from[3], code as u32)),
                _ => i32::from(image.draw(dc, to, from, usage, code) != 0),
            }
        }
        79 => {
            let corners = r.points(4, 3, false);
            let Some(image) = r.image(22).filter(|_| corners.len() == 3) else { return 0 };
            image.canvas(false, |source| PlgBlt(dc, corners.as_ptr(), source, at(10), at(11), at(12), at(13), 0, 0, 0))
        }
        80 | 81 => {
            let Some(image) = r.image(10) else { return 0 };
            let (to, from) = ((at(4), at(5)), r.four(6));
            if kind == 81 {
                return i32::from(image.draw(dc, [to.0, to.1, at(16), at(17)], from, at(14), at(15)) != 0);
            }
            SetDIBitsToDevice(dc, to.0, to.1, from[2].max(0) as u32, from[3].max(0) as u32, from[0], from[1], at(15) as u32, at(16) as u32, image.bits.as_ptr(), image.info(), at(14) as u32)
        }
        82 => {
            let mut font = LogFontW { sizes: [1, 2, 3, 4, 5].map(at), flags: [0; 8], name: [0; 32] };
            font.flags.iter_mut().zip(r.part(32, 8)).for_each(|(to, from)| *to = *from);
            font.name.iter_mut().zip(r.part(40, 64).chunks_exact(2)).for_each(|(to, from)| *to = u16::from_le_bytes([from[0], from[1]]));
            made(table, at(0), CreateFontIndirectW(&font))
        }
        83 | 84 => {
            let size = if kind == 84 { 2 } else { 1 };
            let text = r.part(at(10), at(9).max(0).saturating_mul(size));
            let text: Vec<u16> = if kind == 84 { text.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect() } else { letters(text) };
            let options = at(11) as u32;
            let need = text.len() * if options & PAIRS != 0 { 2 } else { 1 };
            let steps: Vec<i32> = if at(16) <= 0 { Vec::new() } else { r.part(at(16), need as i32 * 4).chunks_exact(4).map(|step| i32::from_le_bytes([step[0], step[1], step[2], step[3]])).collect() };
            let steps = if steps.len() == need && need != 0 { steps.as_ptr() } else { core::ptr::null() };
            ExtTextOutW(dc, at(7), at(8), options, &rect(r.four(12)), text.as_ptr(), text.len() as u32, steps)
        }
        93 | 94 => {
            let brush = r.image(2).map_or(0, |image| image.brush(if kind == 93 { Ink::Text } else { Ink::Own }));
            made(table, at(0), brush)
        }
        95 => {
            let lengths: Vec<u32> = (0..r.most(11, at(10), 4)).map(|i| at(11 + i) as u32).collect();
            let style = if (0..=2).contains(&at(7)) { at(7) as u32 } else { 0 };
            let brush = LogBrush { style, color: at(8) as u32, hatch: at(9) as u32 as Word };
            made(table, at(0), ExtCreatePen(at(5) as u32, at(6) as u32, &brush, lengths.len() as u32, if lengths.is_empty() { core::ptr::null() } else { lengths.as_ptr() }))
        }
        // Kurzer Text: 0x100 ohne Rechteck, 0x200 mit einem Byte je Zeichen
        108 => {
            let options = at(3) as u32;
            let start = 36 + if options & 0x100 != 0 { 0 } else { 16 };
            let text = r.part(start, at(2).max(0).saturating_mul(if options & 0x200 != 0 { 1 } else { 2 }));
            let text: Vec<u16> = if options & 0x200 != 0 { text.iter().map(|&byte| byte.into()).collect() } else { text.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect() };
            ExtTextOutW(dc, at(0), at(1), options & !0x300, &rect(r.four(7)), text.as_ptr(), text.len() as u32, core::ptr::null())
        }
        118 => {
            let (count, meshes) = (r.most(7, at(4), 16), at(5));
            let corners: Vec<Corner> = (0..count).map(|i| Corner { x: at(7 + 4 * i), y: at(8 + 4 * i), color: [at(9 + 4 * i), at(9 + 4 * i) >> 16, at(10 + 4 * i), at(10 + 4 * i) >> 16].map(|v| v as u16) }).collect();
            let size = if at(6) == 2 { 3 } else { 2 };
            let meshes = r.most(7 + 4 * count, meshes, 4 * size);
            let mesh: Vec<u32> = (0..meshes * size).map(|i| at(7 + 4 * count + i) as u32).collect();
            GdiGradientFill(dc, corners.as_ptr(), count as u32, mesh.as_ptr(), meshes as u32, at(6) as u32)
        }
        // Kopf, Schluss, Bemerkungen und alles für Farbprofile und Drucker
        _ => 1,
    }
}
/// Text aus einer WMF. Alte Bilder haben ein Byte je Zeichen, das kein UTF-8 ist.
fn letters(text: &[u8]) -> Vec<u16> {
    match core::str::from_utf8(text) {
        Ok(text) => text.encode_utf16().collect(),
        Err(_) => text.iter().map(|&byte| byte.into()).collect(),
    }
}

unsafe fn run_old(dc: u64, table: &mut [Word], record: &[u8]) -> i32 {
    let half = |i: usize| record.get(2 * i..2 * i + 2).map_or(0, |part| u16::from_le_bytes([part[0], part[1]]));
    let at = |i: usize| i32::from(half(3 + i) as i16);
    let color = |i: usize| u32::from(half(3 + i)) | u32::from(half(4 + i)) << 16;
    let rest = |i: usize| record.get(6 + 2 * i..).unwrap_or(&[]);
    let points = |i: usize, count: i32| -> Vec<Point> { (0..(count.max(0) as usize).min(rest(i).len() / 4)).map(|n| Point { x: at(i + 2 * n), y: at(i + 2 * n + 1) }).collect() };
    let mut put = |handle: u64| {
        let seat = table.iter().position(|&handle| handle == 0);
        match seat {
            Some(seat) if handle != 0 => {
                table[seat] = handle as Word;
                1
            }
            _ => DeleteObject(handle),
        }
    };
    let none = null_mut();
    // Vier Zahlen stehen immer verkehrt herum: unten, rechts, oben, links.
    let area = |i: usize| [at(i + 3), at(i + 2), at(i + 1), at(i)];
    let get = |table: &[Word], i: i32| table.get(i.max(0) as usize).map_or(0, |&handle| client::sign(handle));
    match half(2) {
        0x1e => SaveDC(dc),
        0x35 => 1,
        0x37 => 1,
        0xf7 => {
            let colors: Vec<u32> = (0..usize::from(half(4)).min(rest(2).len() / 4)).map(|i| color(2 + 2 * i)).collect();
            let palette = gdi().add(Object::Palette(colors));
            put(palette)
        }
        0x102 => SetBkMode(dc, at(0)),
        0x103 => SetMapMode(dc, at(0)),
        0x104 => SetROP2(dc, at(0)),
        0x106 => SetPolyFillMode(dc, at(0)),
        0x107 => SetStretchBltMode(dc, at(0)),
        0x108 => SetTextCharacterExtra(dc, at(0)),
        0x127 => restore(dc, at(0)),
        0x12a => InvertRgn(dc, get(table, at(0))),
        0x12b => PaintRgn(dc, get(table, at(0))),
        0x12c => SelectClipRgn(dc, get(table, at(0))),
        0x12d => i32::from(SelectObject(dc, get(table, at(0))) != 0),
        0x12e => i32::from(SetTextAlign(dc, at(0) as u32) != u32::MAX),
        0x142 => {
            let ink = if at(0) == 3 { Ink::Text } else { Ink::Own };
            put(Image::joined(rest(2), at(1)).map_or(0, |image| image.brush(ink)))
        }
        0x149 => i32::from(SetLayout(dc, color(0)) != u32::MAX),
        0x1f0 => match table.get_mut(at(0).max(0) as usize) {
            Some(place) => DeleteObject(client::sign(core::mem::take(place))),
            None => 0,
        },
        0x201 => i32::from(SetBkColor(dc, color(0)) != u32::MAX),
        0x209 => i32::from(SetTextColor(dc, color(0)) != u32::MAX),
        0x20a => SetTextJustification(dc, at(1), at(0)),
        0x20b => SetWindowOrgEx(dc, at(1), at(0), none),
        0x20c => SetWindowExtEx(dc, at(1), at(0), none),
        0x20d => SetViewportOrgEx(dc, at(1), at(0), none),
        0x20e => SetViewportExtEx(dc, at(1), at(0), none),
        0x20f => OffsetWindowOrgEx(dc, at(1), at(0), none),
        0x211 => OffsetViewportOrgEx(dc, at(1), at(0), none),
        0x213 => LineTo(dc, at(1), at(0)),
        0x214 => MoveToEx(dc, at(1), at(0), none),
        0x220 => OffsetClipRgn(dc, at(1), at(0)),
        0x228 => FillRgn(dc, get(table, at(0)), get(table, at(1))),
        0x231 => i32::from(SetMapperFlags(dc, color(0)) != u32::MAX),
        0x234 => i32::from(palette::SelectPalette(dc, get(table, at(0)), 1) != 0),
        0x2fa => put(CreatePen(at(0), at(1), color(3))),
        0x2fb => {
            let mut font = LogFontA { sizes: [0, 1, 2, 3, 4].map(at), flags: [0; 8], name: [0; 32] };
            font.flags.iter_mut().zip(rest(5)).for_each(|(to, from)| *to = *from);
            font.name.iter_mut().zip(rest(9)).for_each(|(to, from)| *to = *from);
            put(CreateFontIndirectA(&font))
        }
        0x2fc => put(if (0..=2).contains(&at(0)) { CreateBrushIndirect(&LogBrush { style: at(0) as u32, color: color(1), hatch: half(6).into() }) } else { 0 }),
        0x324 | 0x325 => {
            let points = points(1, half(3).into());
            if half(2) == 0x324 { Polygon(dc, points.as_ptr(), points.len() as i32) } else { Polyline(dc, points.as_ptr(), points.len() as i32) }
        }
        0x538 => {
            let figures = usize::from(half(3)).min(record.len() / 2);
            let points = points(1 + figures, i32::MAX);
            let mut left = points.len() as i32;
            let counts: Vec<i32> = (0..figures).map(|i| half(4 + i).into()).take_while(|&count: &i32| {
                left -= count;
                left >= 0
            }).collect();
            PolyPolygon(dc, points.as_ptr(), counts.as_ptr(), counts.len() as i32)
        }
        0x410 => ScaleWindowExtEx(dc, at(3), at(2), at(1), at(0), none),
        0x412 => ScaleViewportExtEx(dc, at(3), at(2), at(1), at(0), none),
        0x415 => ExcludeClipRect(dc, at(3), at(2), at(1), at(0)),
        0x416 => IntersectClipRect(dc, at(3), at(2), at(1), at(0)),
        0x418 => Ellipse(dc, at(3), at(2), at(1), at(0)),
        0x419 => ExtFloodFill(dc, at(3), at(2), color(0), 0),
        0x41b => Rectangle(dc, at(3), at(2), at(1), at(0)),
        0x41f => i32::from(SetPixel(dc, at(3), at(2), color(0)) != u32::MAX),
        0x429 => FrameRgn(dc, get(table, at(0)), get(table, at(1)), at(3), at(2)),
        0x548 => ExtFloodFill(dc, at(4), at(3), color(1), at(0) as u32),
        0x61c => RoundRect(dc, at(5), at(4), at(3), at(2), at(1), at(0)),
        0x61d => PatBlt(dc, at(5), at(4), at(3), at(2), color(0)),
        0x6ff => {
            let (mut rects, mut start) = (Vec::new(), 11);
            for _ in 0..half(8) {
                let count = usize::from(half(3 + start)).min(rest(start).len() / 2) / 2;
                rects.extend((0..count).map(|i| Rect::new(at(start + 3 + 2 * i), at(start + 1), at(start + 4 + 2 * i), at(start + 2))));
                start += 4 + 2 * count;
            }
            put(region(&rects))
        }
        0x817 => Arc(dc, at(7), at(6), at(5), at(4), at(3), at(2), at(1), at(0)),
        0x81a => Pie(dc, at(7), at(6), at(5), at(4), at(3), at(2), at(1), at(0)),
        0x830 => Chord(dc, at(7), at(6), at(5), at(4), at(3), at(2), at(1), at(0)),
        kind @ (0x521 | 0xa32) => {
            let (count, start) = if kind == 0x521 { (half(3), 1) } else { (half(5), if at(3) & 6 != 0 { 8 } else { 4 }) };
            let bytes = usize::from(count).min(rest(start).len());
            let text = letters(&rest(start)[..bytes]);
            let after = start + bytes.div_ceil(2);
            if kind == 0x521 {
                return ExtTextOutW(dc, at(after + 1), at(after), 0, core::ptr::null(), text.as_ptr(), text.len() as u32, core::ptr::null());
            }
            // Die Abstände gelten je Byte.
            let steps: Vec<i32> = (0..bytes).map(|i| at(after + i)).collect();
            let given = bytes != 0 && rest(after).len() >= 2 * bytes && text.len() == bytes;
            ExtTextOutW(dc, at(1), at(0), at(3) as u32, &rect([at(4), at(5), at(6), at(7)]), text.as_ptr(), text.len() as u32, if given { steps.as_ptr() } else { core::ptr::null() })
        }
        // Ohne Bild sind sie so kurz, wie ihre Nummer sagt.
        kind @ (0x940 | 0xb41 | 0x922 | 0xb23) if record.len() / 2 == usize::from(kind >> 8) + 3 => {
            let [x, y, width, height] = area(if matches!(kind, 0x940 | 0x922) { 5 } else { 7 });
            PatBlt(dc, x, y, width, height, color(0))
        }
        kind @ (0x940 | 0xb41 | 0xf43 | 0xd33) => {
            let (start, usage) = match kind {
                0x940 => (8, 0),
                0xb41 => (10, 0),
                0xf43 => (11, at(2)),
                _ => (9, at(0)),
            };
            let (Some(image), to) = (Image::joined(rest(start), usage), area(start - 4)) else { return 0 };
            match kind {
                0x940 => image.draw(dc, to, [at(3), at(2), to[2], to[3]], usage, color(0) as i32),
                0xd33 => SetDIBitsToDevice(dc, to[0], to[1], to[2].max(0) as u32, to[3].max(0) as u32, at(4), at(3), at(2) as u32, at(1) as u32, image.bits.as_ptr(), image.info(), usage as u32),
                _ => image.draw(dc, to, area(start - 8), usage, color(0) as i32),
            }
        }
        _ => 1,
    }
}

/// Bereitet eine Zeichenfläche für ein Bild vor: Alles ist wie bei einer neuen, nur der Ausschnitt gilt weiter als Rahmen. `base`
/// führt von den Punkten des Bilds zu ihren. Liefert die Stufe zum Zurückstellen.
fn prepare(handle: u64, data: &[u8], base: Change) -> Option<(i32, usize)> {
    let level = SaveDC(handle);
    if level == 0 {
        missing();
        return None;
    }
    let screen = [18, 19, 20, 21].map(|at| data.get(4 * at..4 * at + 4).map_or(0, |part| i32::from_le_bytes([part[0], part[1], part[2], part[3]])));
    let mut gdi = gdi();
    let dc = gdi.dc(handle)?;
    let frame = match (dc.state.clip.take(), dc.state.frame.take()) {
        (Some(clip), Some(frame)) => Some(region::combine(&clip, &frame, |a, b| a && b)),
        (clip, frame) => clip.or(frame),
    };
    dc.state = State::new();
    (dc.state.frame, dc.state.space) = (frame, Space::played(base, screen));
    let floor = core::mem::replace(&mut dc.floor, dc.saved.len());
    if gdi.is_recording(handle) {
        drop(gdi);
        [0, 7, 13].iter().for_each(|&index| _ = SelectObject(handle, stock(index)));
        (SetTextColor(handle, 0), SetBkColor(handle, 0xff_ffff), SetBkMode(handle, 2), SetROP2(handle, 13), SetTextAlign(handle, 0));
        // Von hier an ist nur noch die fertige Umrechnung zu sehen.
        meta::note(handle, 17, &[1]);
        [10, 12].iter().for_each(|&kind| _ = meta::note(handle, kind, &[0, 0]));
        self::gdi().note_space(handle, 35, &[], (0, &[]));
    }
    Some((level, floor))
}
fn finish(dc: u64, (level, floor): (i32, usize), table: Vec<Word>) {
    // Zurück um so viele Stufen, wie es jetzt mehr sind. So steht es auch richtig in einer WMF.
    let above = gdi().dc(dc).map_or(0, |dc| dc.saved.len() as i32);
    RestoreDC(dc, level - above - 1);
    if let Some(dc) = gdi().dc(dc) {
        dc.floor = floor;
    }
    table.into_iter().skip(1).filter(|&handle| handle != 0).for_each(|handle| _ = DeleteObject(client::sign(handle)));
}
fn table(data: &[u8], picture: u64) -> Vec<Word> {
    let count = data.get(56..58).map_or(1, |part| usize::from(u16::from_le_bytes([part[0], part[1]])).max(1));
    let mut table: Vec<Word> = vec![0; count];
    table[0] = picture as Word;
    table
}
/// Spielt eine EMF ab.
pub unsafe fn play(dc: u64, data: &[u8], base: Change) -> i32 {
    let Some(before) = prepare(dc, data, base) else { return 0 };
    let mut table = table(data, 0);
    let good = records(data).into_iter().fold(true, |good, record| run(dc, &mut table, record) != 0 && good);
    finish(dc, before, table);
    let _ = good; // Einzelne Fehler verrät Windows hier nicht.
    1
}
/// Der Rahmen des Bilds passt danach genau in `area`.
fn fitted(dc: u64, data: &[u8], area: &Rect) -> Option<Change> {
    let word = |at: usize| data.get(4 * at..4 * at + 4).map_or(0, |part| i32::from_le_bytes([part[0], part[1], part[2], part[3]]));
    let part = |low: usize, size: usize, from: i32, to: i32| {
        // 1/100 mm in Punkte
        let points = |value: i32| f64::from(value) * f64::from(word(size)) / (f64::from(word(size + 2).max(1)) * 100.0);
        let (start, length) = (points(word(low)), points(word(low + 2)) - points(word(low)));
        let wanted = f64::from(to) - f64::from(from);
        if length == 0.0 {
            return None;
        }
        // Passt es bis auf Bruchteile, bleibt jeder Punkt, wo er war.
        Some(if abs(length - wanted) < 1.0 { (1.0, f64::from(from) - f64::from(round(start))) } else { (wanted / length, f64::from(from) - start * wanted / length) })
    };
    let ((a, x), (d, y)) = (part(6, 18, area.left, area.right)?, part(7, 19, area.top, area.bottom)?);
    let change = *gdi().dc(dc)?.state.space.change();
    Some(Change([a, 0.0, 0.0, d, x, y]).then(&change))
}
#[bridge::export]
pub unsafe extern "system" fn PlayEnhMetaFile(dc: u64, picture: u64, area: *const Rect) -> i32 {
    let Some(data) = meta::data(picture, false).filter(|_| !area.is_null()) else { return 0 };
    if gdi().dc(dc).is_some_and(|dc| dc.record.as_ref().is_some_and(|record| record.is_old())) {
        return curves::wrong();
    }
    let Some(base) = fitted(dc, &data, &*area) else { return 0 };
    play(dc, &data, base)
}
type Work = unsafe extern "system" fn(Word, *mut Word, *const u8, i32, SignedWord) -> i32;
/// Ohne Zeichenfläche bekommt `work` die Sätze nur zu sehen.
#[bridge::export]
pub unsafe extern "system" fn EnumEnhMetaFile(dc: u64, picture: u64, work: Work, parameter: i64, area: *const Rect) -> i32 {
    let Some(data) = meta::data(picture, false) else { return 0 };
    let before = if dc == 0 { None } else {
        if area.is_null() {
            return wrong();
        }
        let Some(before) = fitted(dc, &data, &*area).and_then(|base| prepare(dc, &data, base)) else { return 0 };
        Some(before)
    };
    let mut table = table(&data, picture);
    let count = table.len() as i32;
    let mut result = 1;
    for record in records(&data) {
        result = work(dc as Word, table.as_mut_ptr(), record.as_ptr(), count, parameter as SignedWord);
        if result == 0 {
            break;
        }
    }
    if let Some(before) = before {
        finish(dc, before, table);
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn PlayEnhMetaFileRecord(dc: u64, table: *mut Word, record: *const u8, count: u32) -> i32 {
    if record.is_null() {
        return 0;
    }
    let size = record.add(4).cast::<u32>().read_unaligned() as usize;
    if size < 8 {
        return 0;
    }
    let table = if table.is_null() { &mut [] } else { core::slice::from_raw_parts_mut(table, count as usize) };
    run(dc, table, core::slice::from_raw_parts(record, size))
}
/// Ruft `each` für jeden Satz einer WMF. Danach sind Stift, Pinsel und Schrift wieder die alten, die Abbildung bleibt.
unsafe fn walk(dc: u64, picture: u64, mut each: impl FnMut(&mut Vec<Word>, &[u8]) -> i32) -> i32 {
    let Some(data) = meta::data(picture, true) else { return 0 };
    let before = [1, 2, 6].map(|kind| GetCurrentObject(dc, kind));
    let floor = gdi().dc(dc).map(|dc| core::mem::replace(&mut dc.floor, dc.saved.len()));
    let mut table: Vec<Word> = vec![0; usize::from(u16::from_le_bytes([data[10], data[11]]))];
    let mut result = 1;
    for record in records_old(&data) {
        result = each(&mut table, record);
        if result == 0 {
            break;
        }
    }
    if let (Some(dc), Some(floor)) = (gdi().dc(dc), floor) {
        dc.saved.truncate(dc.floor);
        dc.floor = floor;
    }
    before.into_iter().filter(|&object| object != 0).for_each(|object| _ = SelectObject(dc, object));
    table.into_iter().filter(|&handle| handle != 0).for_each(|handle| _ = DeleteObject(client::sign(handle)));
    result
}
#[bridge::export]
pub unsafe extern "system" fn PlayMetaFile(dc: u64, picture: u64) -> i32 {
    if gdi().dc(dc).is_none() {
        return missing();
    }
    walk(dc, picture, |table, record| {
        run_old(dc, table, record);
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn EnumMetaFile(dc: u64, picture: u64, work: Work, parameter: i64) -> i32 {
    walk(dc, picture, |table, record| work(dc as Word, table.as_mut_ptr(), record.as_ptr(), table.len() as i32, parameter as SignedWord))
}
#[bridge::export]
pub unsafe extern "system" fn PlayMetaFileRecord(dc: u64, table: *mut Word, record: *const u8, count: u32) -> i32 {
    if record.is_null() {
        return 0;
    }
    let size = (record.cast::<u32>().read_unaligned() as usize).saturating_mul(2);
    if size < 6 {
        return 0;
    }
    let table = if table.is_null() { &mut [] } else { core::slice::from_raw_parts_mut(table, count as usize) };
    run_old(dc, table, core::slice::from_raw_parts(record, size)).min(1)
}
