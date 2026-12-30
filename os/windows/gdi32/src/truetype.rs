// SPDX-License-Identifier: GPL-2.0-or-later
//! Unsere Schriften als TrueType, für Programme, die Text selbst setzen und zeichnen
use crate::{text::Font, *};
use crate::{curves::{self, Outline, CURVE, LINE, MOVE}, space::{floor, round}, text::{measure, metrics, Metrics}};
use ::truetype::{Font as TrueType, Pen};
use client::Mutex;

static NORMAL: &[u8] = include_bytes!("../../../grafik/schrift/UwUSans-Regular.ttf");
static BOLD: &[u8] = include_bytes!("../../../grafik/schrift/UwUSans-Bold.ttf");
static CONSOLE: &[u8] = include_bytes!("../../../grafik/schrift/UwUConsole-Regular.ttf");
static CONSOLE_BOLD: &[u8] = include_bytes!("../../../grafik/schrift/UwUConsole-Bold.ttf");
const ERROR: u32 = u32::MAX;

pub fn file(font: &Font) -> &'static [u8] {
    match (font.console, font.weight >= 600) {
        (false, false) => NORMAL,
        (false, true) => BOLD,
        (true, false) => CONSOLE,
        (true, true) => CONSOLE_BOLD,
    }
}
fn open(font: &Font) -> Option<TrueType<'static>> {
    TrueType::new(file(font), 0)
}

/// Einen fehlenden DC nennt Windows hier nicht als Fehler.
fn font_of(dc: u64) -> Option<Font> {
    gdi().measure(dc).map(|measure| measure.font)
}
/// Zu jeder Nummer das erste Zeichen, das so aussieht, je Datei
static CHARS: Mutex<[Vec<u16>; 4]> = Mutex::new([const { Vec::new() }; 4]);
pub fn char_of(font: &Font, number: u16) -> char {
    let mut chars = CHARS.lock();
    let list = &mut chars[2 * usize::from(font.console) + usize::from(font.weight >= 600)];
    if let (true, Some(open)) = (list.is_empty(), open(font)) {
        list.resize(open.glyphs().into(), 0);
        for code in open.ranges().into_iter().flat_map(|(first, last)| first..=last.min(0xfffe)) {
            if let Some(place) = list.get_mut(usize::from(open.glyph(code))).filter(|place| **place == 0) {
                *place = code as u16;
            }
        }
    }
    list.get(usize::from(number)).filter(|&&code| code != 0).and_then(|&code| char::from_u32(code.into())).unwrap_or('\u{fffd}')
}
pub fn number_of(font: &Font, c: char) -> u16 {
    open(font).map_or(0, |open| open.glyph(c.into()))
}
/// FONTSIGNATURE: Welche Zeichen es gibt, steht in der Schrift.
pub fn signature(font: &Font) -> [u32; 6] {
    let table = open(font).and_then(|open| open.table(b"OS/2")).unwrap_or_default();
    let word = |at: usize| table.get(at..at + 4).map_or(0, |bytes| u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]));
    [42, 46, 50, 54, 78, 82].map(word)
}
/// Für die Liste der Schriften: Schalter, Geviert, Höhe der Zelle, mittlere Breite, dann `signature`
pub fn listed(font: &Font) -> ([u32; 4], [u32; 6]) {
    let more = open(font).map_or([0; 4], |open| {
        let metrics = open.metrics();
        let flag = if font.weight >= 600 { 0x20 } else { 0x40 };
        [flag, metrics.units.into(), u32::from(metrics.ascent) + u32::from(metrics.descent), open.step(open.glyph('x'.into())).0.into()]
    });
    (more, signature(font))
}

/// Ein Stück eines Umrisses in Punkten ab der Grundlinie, y zeigt nach oben.
#[derive(Clone, Copy)]
enum Piece {
    Go((f64, f64)),
    Line((f64, f64)),
    Quad((f64, f64), (f64, f64)),
    Curve((f64, f64), (f64, f64), (f64, f64)),
    Close,
}
/// Umriss eines Zeichens
pub struct Letter {
    pieces: Vec<Piece>,
    by: f64,
    slant: f64,
}
impl Letter {
    fn at(&self, (x, y): (f32, f32)) -> (f64, f64) {
        ((f64::from(x) + f64::from(y) * self.slant) * self.by, f64::from(y) * self.by)
    }
    /// Mit einer Umrechnung wie MAT2: x' = a·x + c·y, y' = b·x + d·y
    fn turned(mut self, [a, b, c, d]: [f64; 4]) -> Self {
        let turn = |(x, y): (f64, f64)| (a * x + c * y, b * x + d * y);
        for piece in &mut self.pieces {
            *piece = match *piece {
                Piece::Go(end) => Piece::Go(turn(end)),
                Piece::Line(end) => Piece::Line(turn(end)),
                Piece::Quad(a, end) => Piece::Quad(turn(a), turn(end)),
                Piece::Curve(a, b, end) => Piece::Curve(turn(a), turn(b), turn(end)),
                Piece::Close => Piece::Close,
            };
        }
        self
    }
    /// Links, unten, rechts und oben, so weit außen, dass alles darin liegt
    fn bounds(&self) -> Option<[i32; 4]> {
        let ends = self.pieces.iter().flat_map(|piece| match *piece {
            Piece::Go(end) | Piece::Line(end) => vec![end],
            Piece::Quad(a, end) => vec![a, end],
            Piece::Curve(a, b, end) => vec![a, b, end],
            Piece::Close => Vec::new(),
        });
        ends.fold(None, |all: Option<[f64; 4]>, (x, y)| {
            let [l, b, r, t] = all.unwrap_or([x, y, x, y]);
            Some([l.min(x), b.min(y), r.max(x), t.max(y)])
        }).map(|[l, b, r, t]| [floor(l), floor(b), -floor(-r), -floor(-t)])
    }
    /// Als Teil eines Pfads, die Grundlinie beginnt bei `start`.
    pub fn outline(&self, start: (f64, f64)) -> Outline {
        let mut outline = Outline::default();
        let place = |(x, y): (f64, f64)| (start.0 + x, start.1 - y);
        let mut last = (0.0, 0.0);
        for piece in &self.pieces {
            match *piece {
                Piece::Go(end) => outline.add(MOVE, place(end)),
                Piece::Line(end) => outline.add(LINE, place(end)),
                Piece::Quad(a, end) => {
                    let toward = |from: (f64, f64)| (from.0 + (a.0 - from.0) * 2.0 / 3.0, from.1 + (a.1 - from.1) * 2.0 / 3.0);
                    [toward(last), toward(end), end].into_iter().for_each(|point| outline.add(CURVE, place(point)));
                }
                Piece::Curve(a, b, end) => [a, b, end].into_iter().for_each(|point| outline.add(CURVE, place(point))),
                Piece::Close => outline.close(),
            }
            if let Piece::Go(end) | Piece::Line(end) | Piece::Quad(_, end) | Piece::Curve(_, _, end) = *piece {
                last = end;
            }
        }
        outline
    }
}
impl Pen for Letter {
    fn go(&mut self, x: f32, y: f32) {
        self.pieces.push(Piece::Go(self.at((x, y))));
    }
    fn line(&mut self, x: f32, y: f32) {
        self.pieces.push(Piece::Line(self.at((x, y))));
    }
    fn quad(&mut self, a: (f32, f32), end: (f32, f32)) {
        self.pieces.push(Piece::Quad(self.at(a), self.at(end)));
    }
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        self.pieces.push(Piece::Curve(self.at(a), self.at(b), self.at(end)));
    }
    fn close(&mut self) {
        self.pieces.push(Piece::Close);
    }
}
pub fn letter(font: &Font, number: u16) -> Letter {
    let mut letter = Letter { pieces: Vec::new(), by: 0.0, slant: if font.italic { 0.2 } else { 0.0 } };
    if let Some(open) = open(font) {
        letter.by = f64::from(font.size) / f64::from(open.units());
        open.outline(number, &mut letter);
    }
    letter
}

/// Kopiert eine Tabelle der Schrift, bei 0 die ganze Datei. Ohne Puffer kommt die Länge.
#[bridge::export]
pub unsafe extern "system" fn GetFontData(dc: u64, name: u32, offset: u32, buffer: *mut u8, length: u32) -> u32 {
    let Some(font) = font_of(dc) else { return ERROR };
    let data = if name == 0 { Some(file(&font)) } else { open(&font).and_then(|font| font.table(&name.to_le_bytes())) };
    let Some(data) = data.and_then(|data| data.get(offset as usize..)) else { return ERROR };
    if buffer.is_null() || length == 0 {
        return data.len() as u32;
    }
    let count = data.len().min(length as usize);
    core::ptr::copy_nonoverlapping(data.as_ptr(), buffer, count);
    count as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetGlyphIndicesW(dc: u64, text: *const u16, count: i32, target: *mut u16, flags: u32) -> u32 {
    const MARK_MISSING: u32 = 1;
    let Some(font) = font_of(dc).and_then(|font| open(&font)) else { return ERROR };
    for i in 0..count.max(0) as usize {
        let found = font.glyph(text.add(i).read().into());
        target.add(i).write(if found == 0 && flags & MARK_MISSING != 0 { 0xffff } else { found });
    }
    count.max(0) as u32
}
/// GLYPHSET: Größe, Schalter, Anzahl der Zeichen und Bereiche, dann je Bereich Anfang und Länge
#[bridge::export]
pub unsafe extern "system" fn GetFontUnicodeRanges(dc: u64, target: *mut u32) -> u32 {
    let Some(font) = font_of(dc).and_then(|font| open(&font)) else { return 0 };
    let ranges: Vec<(u32, u32)> = font.ranges().into_iter().filter(|range| range.1 < 0xffff).map(|(first, last)| (first, last - first + 1)).collect();
    let size = 16 + 4 * ranges.len() as u32;
    if !target.is_null() {
        let all = ranges.iter().map(|range| range.1).sum();
        [size, 0, all, ranges.len() as u32].iter().enumerate().for_each(|(i, &value)| target.add(i).write(value));
        ranges.iter().enumerate().for_each(|(i, &(first, count))| target.add(4 + i).write(first | count << 16));
    }
    size
}
#[bridge::export]
pub unsafe extern "system" fn GetGlyphIndicesA(dc: u64, text: *const u8, count: i32, target: *mut u16, flags: u32) -> u32 {
    let text: Vec<u16> = base::text::utf16(base::text::from_ansi(curves::list(text, count.max(0) as usize))).collect();
    GetGlyphIndicesW(dc, text.as_ptr(), text.len().min(count.max(0) as usize) as i32, target, flags)
}
/// GLYPHMETRICS: Breite und Höhe, linke obere Ecke, Schritt zum nächsten
#[repr(C)]
pub struct GlyphMetrics {
    size: [u32; 2],
    origin: [i32; 2],
    step: [i16; 2],
}
/// 0 nur die Maße, 1 Bild mit einem Bit je Punkt, 2 Umriss wie in der Schrift, 3 Umriss mit Bézierkurven, 4 bis 6 Bild mit 5, 17 oder
/// 65 Graustufen. Ohne Platz kommt die nötige Größe.
#[bridge::export]
pub unsafe extern "system" fn GetGlyphOutlineW(dc: u64, unit: u32, format: u32, target: *mut GlyphMetrics, length: u32, buffer: *mut u8,
    transform: *const [i32; 4]) -> u32 {
    const BY_NUMBER: u32 = 0x80;
    const UNHINTED: u32 = 0x100;
    const HEAD: u32 = 24;
    let kind = format & !(BY_NUMBER | UNHINTED);
    let Some(font) = font_of(dc) else { return ERROR };
    if kind > 6 || target.is_null() || transform.is_null() {
        curves::wrong();
        return ERROR;
    }
    let number = if format & BY_NUMBER != 0 { unit as u16 } else { open(&font).map_or(0, |open| open.glyph(unit & 0xffff)) };
    let change = transform.read_unaligned().map(|value| f64::from(value) / 65536.0);
    let step = f64::from(font.face().advance(char_of(&font, number), font.size));
    let letter = letter(&font, number).turned(change);
    let step = [round(step * change[0]) as i16, round(step * -change[1]) as i16];
    // Auch ein leeres Zeichen misst mindestens einen Punkt.
    let Some([left, bottom, right, top]) = letter.bounds() else {
        target.write(GlyphMetrics { size: [1, 1], origin: [0, 0], step });
        return if kind == 0 { HEAD } else { 0 };
    };
    let (width, height) = ((right - left).max(1), (top - bottom).max(1));
    target.write(GlyphMetrics { size: [width as u32, height as u32], origin: [left, top], step });
    let data = match kind {
        // Auch ohne Bild kommt eine Größe, nur ist sie nirgends erklärt.
        0 => return HEAD + described(&letter, false).len() as u32,
        2 | 3 => described(&letter, kind == 3),
        _ => {
            let mask = letter.outline((-f64::from(left), f64::from(top))).smooth().fill_by(&Rect::new(0, 0, width, height), false);
            let cover = |x: i32, y: i32| if mask.bounds.contains(x, y) { u32::from(mask.row(y)[(x - mask.bounds.left) as usize]) } else { 0 };
            let levels = match kind {
                1 => 1,
                4 => 4,
                5 => 16,
                _ => 64,
            };
            let stride = if kind == 1 { (width as usize).div_ceil(32) * 4 } else { (width as usize).next_multiple_of(4) };
            let mut data = vec![0u8; stride * height as usize];
            for (x, y) in (0..height).flat_map(|y| (0..width).map(move |x| (x, y))) {
                let (row, x, level) = (y as usize * stride, x as usize, (cover(x, y) * levels + 127) / 255);
                if kind == 1 { data[row + x / 8] |= (level as u8) << (7 - x % 8) } else { data[row + x] = level as u8 }
            }
            data
        }
    };
    if buffer.is_null() || length == 0 {
        return data.len() as u32;
    }
    if (length as usize) < data.len() {
        return ERROR;
    }
    core::ptr::copy_nonoverlapping(data.as_ptr(), buffer, data.len());
    data.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetGlyphOutlineA(dc: u64, unit: u32, format: u32, target: *mut GlyphMetrics, length: u32, buffer: *mut u8,
    transform: *const [i32; 4]) -> u32 {
    let byte = [unit as u8];
    let wide = if format & 0x80 != 0 { unit } else { base::text::from_ansi(&byte).next().map_or(0, u32::from) };
    GetGlyphOutlineW(dc, wide, format, target, length, buffer, transform)
}
/// TTPOLYGONHEADER mit seinen TTPOLYCURVE: Längen, Anfang, dann je Linie oder Kurve Art, Anzahl und Punkte in 1/65536
fn described(letter: &Letter, cubic: bool) -> Vec<u8> {
    const POLYGON: u32 = 24;
    let mut all: Vec<u8> = Vec::new();
    let mut start = 0;
    let fixed = |all: &mut Vec<u8>, (x, y): (f64, f64)| [x, y].iter().for_each(|&value| all.extend(round(value * 65536.0).to_le_bytes()));
    // Mehrere gleiche hintereinander stehen in einem Stück.
    let mut open: Option<(u16, usize)> = None;
    let mut last = (0.0, 0.0);
    for piece in &letter.pieces {
        let (kind, points) = match *piece {
            Piece::Go(end) => {
                (start, open, last) = (all.len(), None, end);
                all.extend([0, POLYGON].map(u32::to_le_bytes).concat());
                fixed(&mut all, end);
                continue;
            }
            Piece::Close => {
                let size = (all.len() - start) as u32;
                if let Some(place) = all.get_mut(start..start + 4) {
                    place.copy_from_slice(&size.to_le_bytes());
                }
                continue;
            }
            Piece::Line(end) => (1, vec![end]),
            Piece::Quad(a, end) if cubic => {
                let toward = |from: (f64, f64)| (from.0 + (a.0 - from.0) * 2.0 / 3.0, from.1 + (a.1 - from.1) * 2.0 / 3.0);
                (3, vec![toward(last), toward(end), end])
            }
            Piece::Quad(a, end) => (2, vec![a, end]),
            Piece::Curve(a, b, end) => (3, vec![a, b, end]),
        };
        last = *points.last().unwrap_or(&last);
        let at = match open {
            Some((before, at)) if before == kind && kind != 2 => at,
            _ => {
                all.extend(kind.to_le_bytes());
                all.extend(0u16.to_le_bytes());
                all.len() - 2
            }
        };
        open = Some((kind, at));
        let count = u16::from_le_bytes([all[at], all[at + 1]]) + points.len() as u16;
        all[at..at + 2].copy_from_slice(&count.to_le_bytes());
        points.into_iter().for_each(|point| fixed(&mut all, point));
    }
    all
}
/// Unsere Schriften haben keine Paare, die enger stehen.
#[bridge::export]
pub extern "system" fn GetKerningPairsW(dc: u64, _count: u32, _pairs: u64) -> u32 {
    let _ = dc;
    0
}
#[bridge::export]
pub extern "system" fn GetKerningPairsA(dc: u64, count: u32, pairs: u64) -> u32 {
    GetKerningPairsW(dc, count, pairs)
}
/// RASTERIZER_STATUS: Größe, TrueType geht und ist an, Sprache
#[bridge::export]
pub unsafe extern "system" fn GetRasterizerCaps(target: *mut [u16; 3], size: u32) -> i32 {
    let value = [6u16, 3, 0x409];
    core::ptr::copy_nonoverlapping(value.as_ptr().cast::<u8>(), target.cast(), (size as usize).min(6));
    1
}
/// OUTLINETEXTMETRIC, die Namen stehen dahinter und sind Abstände vom Anfang.
#[repr(C)]
pub struct Outlined<T> {
    size: u32,
    metrics: Metrics<T>,
    filler: u8,
    panose: [u8; 10],
    selection: u32,
    kind: u32,
    /// Neigung der Schreibmarke (hoch, weit), Winkel, Geviert, Ober- und Unterlänge, Abstand, Versalhöhe, Mittellänge
    slope: [i32; 3],
    em: u32,
    ascent: i32,
    descent: i32,
    gap: u32,
    capital: u32,
    small: u32,
    /// Kasten um alle Zeichen, dann Ober- und Unterlänge sowie Abstand für den Mac
    around: [i32; 4],
    mac: [i32; 3],
    least: u32,
    sub: [i32; 4],
    sup: [i32; 4],
    strike: [i32; 2],
    underline: [i32; 2],
    names: [nt::Word; 4],
}
unsafe fn outlined<T: Copy>(dc: u64, size: u32, target: *mut u8, chars: [T; 4], letter: impl Fn(u8) -> T) -> u32 {
    let (Some(measure), Some(metrics)) = (measure(dc), metrics(dc, chars)) else { return 0 };
    let font = measure.font;
    let Some(open) = open(&font) else { return 0 };
    let found = open.metrics();
    let bold = font.weight >= 600;
    let family = font.name();
    let style = if bold { "Bold" } else { "Regular" };
    let full = alloc::format!("{family}{}", if bold { " Bold" } else { "" });
    let head = core::mem::size_of::<Outlined<T>>();
    let mut names = Vec::new();
    let places = [family, &full, style, &full].map(|name| {
        let at = head + names.len() * core::mem::size_of::<T>();
        names.extend(name.bytes().chain([0]).map(&letter));
        at as nt::Word
    });
    let all = head + names.len() * core::mem::size_of::<T>();
    if target.is_null() {
        return all as u32;
    }
    let to = |value: i32, by: f64| round(f64::from(value) * f64::from(font.size) / f64::from(found.units) / by);
    let (across, down) = (|value: i16| to(value.into(), measure.scale().0), |value: i32| to(value, measure.scale().1));
    let pairs = |all: [i16; 4]| [across(all[0]), down(all[1].into()), across(all[2]), down(all[3].into())];
    let (ascent, descent) = if found.is_typographic || found.typographic[0] != 0 { (found.typographic[0].into(), found.typographic[1].into()) } else { (i32::from(found.ascent), -i32::from(found.descent)) };
    let caret = open.caret();
    let value = Outlined {
        size: (size as usize).min(all) as u32, filler: 0, panose: open.panose(), selection: match (bold, font.italic) { (false, false) => 0x40, (bold, italic) => u32::from(bold) << 5 | u32::from(italic) }, kind: 0,
        slope: [caret[0].into(), caret[1].into(), if font.italic { -113 } else { 0 }], em: found.units.into(), ascent: down(ascent), descent: down(descent),
        gap: down(found.typographic[2].into()) as u32, capital: down(found.capital.into()) as u32, small: down(found.small.into()) as u32,
        // Rechteck: links, oben, rechts, unten
        around: [across(found.around[0]), down(found.around[3].into()), across(found.around[2]), down(found.around[1].into())],
        mac: [metrics.numbers[1], -metrics.numbers[2], 0], least: 9, sub: pairs(found.sub), sup: pairs(found.sup),
        strike: [down(found.strike.1.into()), down(found.strike.0.into())], underline: [down(found.underline.1.into()), down(found.underline.0.into())],
        names: places, metrics,
    };
    let count = (size as usize).min(head);
    core::ptr::copy_nonoverlapping((&raw const value).cast::<u8>(), target, count);
    if size as usize >= all {
        core::ptr::copy_nonoverlapping(names.as_ptr().cast::<u8>(), target.add(head), all - head);
    }
    (size as usize).min(all) as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetOutlineTextMetricsW(dc: u64, size: u32, target: *mut u8) -> u32 {
    outlined(dc, size, target, [32, 0x2193, 0xfffd, 32], u16::from)
}
#[bridge::export]
pub unsafe extern "system" fn GetOutlineTextMetricsA(dc: u64, size: u32, target: *mut u8) -> u32 {
    outlined(dc, size, target, [32, 126, b'?', 32], |c| c)
}
