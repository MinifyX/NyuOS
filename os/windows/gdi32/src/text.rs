// SPDX-License-Identifier: GPL-2.0-or-later
//! Schriften und Text. Es gibt UwU Sans in zwei Stärken und die gleich breite UwU Console,
//! jede verlangte Schrift wird auf eine davon abgebildet.
use crate::*;
use base::text::{from_utf16, from_ansi, slice, utf16};
use core::ptr::null;

#[derive(Clone, Copy)]
pub struct Font {
    /// Geviert in Punkten
    pub size: i32,
    pub weight: i32,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub console: bool,
    /// Neigung der Zeile in Zehntelgrad gegen den Uhrzeigersinn
    pub angle: i32,
    /// So hat das Programm sie verlangt, `GetObject` nennt sie genau so wieder.
    pub given: Option<([i32; 5], [u8; 8], [u16; 32])>,
}
impl Font {
    pub const DEFAULT: Font =
        Font { size: 14, weight: 400, italic: false, underline: false, strike: false, console: false, angle: 0, given: None };

    pub fn face(&self) -> &'static grafik::Font {
        match (self.console, self.weight >= 600) {
            (true, _) => &grafik::CONSOLE,
            (_, true) => &grafik::BOLD,
            _ => &grafik::NORMAL,
        }
    }
    pub fn name(&self) -> &'static str {
        if self.console { "UwU Console" } else { "UwU Sans" }
    }
    fn new(sizes: [i32; 5], flags: [u8; 8], name: impl Iterator<Item = char>) -> Self {
        let name: alloc::string::String = name.collect();
        let mut given = [0; 32];
        given[..31].iter_mut().zip(name.encode_utf16()).for_each(|(to, unit)| *to = unit);
        let name = name.to_ascii_lowercase();
        let fixed = is_fixed(&name);
        // Negativ zählt das Geviert, positiv die ganze Zeile mit Abstand.
        let size = match sizes[0] {
            0 => Font::DEFAULT.size,
            size if size < 0 => size.saturating_neg(),
            line => (line.min(4096) * 10 + 6) / 13,
        };
        // Die Oberflächenschriften mit 8 oder 9 Punkt zeigen wir wie in Dialogen in der Größe des Systems.
        let old = ["shell dlg", "tahoma", "sans serif", "segoe ui", "uwu sans"].iter().any(|part| name.contains(part));
        let size = if old && (10..=12).contains(&size) { Font::DEFAULT.size } else { size };
        Font {
            size: size.clamp(1, 2048),
            weight: if sizes[4] == 0 { 400 } else { sizes[4].clamp(1, 1000) },
            italic: flags[0] != 0,
            underline: flags[1] != 0,
            strike: flags[2] != 0,
            console: fixed || flags[7] & 3 == 1,
            angle: sizes[2],
            given: Some((sizes, flags, given)),
        }
    }
    fn numbers(&self) -> ([i32; 5], [u8; 8]) {
        ([-self.size, 0, 0, 0, self.weight], [self.italic.into(), self.underline.into(), self.strike.into(), 1, 0, 0,
            5, if self.console { 0x31 } else { 0x22 }])
    }
    pub fn describe_wide(&self) -> LogFontW {
        if let Some((sizes, flags, name)) = self.given {
            return LogFontW { sizes, flags, name };
        }
        let ((sizes, flags), mut name) = (self.numbers(), [0; 32]);
        name.iter_mut().zip(self.name().bytes()).for_each(|(to, c)| *to = c.into());
        LogFontW { sizes, flags, name }
    }
    pub fn describe(&self) -> LogFontA {
        if let Some((sizes, flags, given)) = self.given {
            let mut name = [0; 32];
            name[..31].iter_mut().zip(narrow(until_zero(&given))).for_each(|(to, c)| *to = c);
            return LogFontA { sizes, flags, name };
        }
        let ((sizes, flags), mut name) = (self.numbers(), [0; 32]);
        name.iter_mut().zip(self.name().bytes()).for_each(|(to, c)| *to = c);
        LogFontA { sizes, flags, name }
    }
}

/// LOGFONT: Höhe, Breite, zwei Winkel, Stärke, dann kursiv, unterstrichen, durchgestrichen,
/// Zeichensatz, drei Angaben zur Güte, Familie
#[repr(C)]
pub struct LogFontW {
    pub sizes: [i32; 5],
    pub flags: [u8; 8],
    pub name: [u16; 32],
}
#[repr(C)]
pub struct LogFontA {
    pub sizes: [i32; 5],
    pub flags: [u8; 8],
    pub name: [u8; 32],
}
pub fn narrow(text: &[u16]) -> Vec<u8> {
    let mut all = Vec::new();
    for c in from_utf16(text) {
        all.extend_from_slice(c.encode_utf8(&mut [0; 4]).as_bytes());
    }
    all
}
fn until_zero<T: PartialEq + Default>(name: &[T]) -> &[T] {
    &name[..name.iter().position(|c| *c == T::default()).unwrap_or(name.len())]
}
#[bridge::export]
pub unsafe extern "system" fn CreateFontIndirectW(font: *const LogFontW) -> u64 {
    let font = font.read_unaligned();
    gdi().add(Object::Font(Font::new(font.sizes, font.flags, from_utf16(until_zero(&font.name)))))
}
#[bridge::export]
pub unsafe extern "system" fn CreateFontIndirectA(font: *const LogFontA) -> u64 {
    let font = font.read_unaligned();
    gdi().add(Object::Font(Font::new(font.sizes, font.flags, from_ansi(until_zero(&font.name)))))
}
#[bridge::export]
pub unsafe extern "system" fn CreateFontW(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32,
    underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u16) -> u64 {
    let flags = [italic, underline, strike, set, a, b, c, family].map(|flag| flag as u8);
    gdi().add(Object::Font(Font::new([height, width, angle, slope, weight], flags, from_utf16(slice(name)))))
}
#[bridge::export]
pub unsafe extern "system" fn CreateFontA(height: i32, width: i32, angle: i32, slope: i32, weight: i32, italic: u32,
    underline: u32, strike: u32, set: u32, a: u32, b: u32, c: u32, family: u32, name: *const u8) -> u64 {
    let flags = [italic, underline, strike, set, a, b, c, family].map(|flag| flag as u8);
    gdi().add(Object::Font(Font::new([height, width, angle, slope, weight], flags, from_ansi(slice(name)))))
}

/// Schrift, wie sie im Bild ankommt, und was jedes Zeichen darin breit ist
pub struct Measure {
    /// Mit der Größe in den Punkten des Bilds
    pub font: Font,
    /// Um so viel größer als beim Programm, waagerecht und senkrecht
    by: (f64, f64),
    extra: i32,
    justify: (i32, i32),
    spaces: i32,
}
impl Measure {
    /// Schritt zum nächsten Zeichen
    fn step(&mut self, c: char) -> i32 {
        let width = self.font.face().advance(c, self.font.size).saturating_add(self.extra);
        let (more, count) = self.justify;
        if c != ' ' || count == 0 {
            return width;
        }
        self.spaces += 1;
        width.saturating_add(space::share(self.spaces, more, count) - space::share(self.spaces - 1, more, count))
    }
    fn width(&mut self, text: impl Iterator<Item = char>) -> i32 {
        text.fold(0, |sum, c| sum.saturating_add(self.step(c)))
    }
    /// Zurück in die Einheiten des Programms
    pub fn across(&self, value: i32) -> i32 {
        if self.by.0 == 1.0 { value } else { space::round(f64::from(value) / self.by.0) }
    }
    pub fn down(&self, value: i32) -> i32 {
        if self.by.1 == 1.0 { value } else { space::round(f64::from(value) / self.by.1) }
    }
    pub fn scale(&self) -> (f64, f64) {
        self.by
    }
}
impl Gdi {
    pub fn measure(&mut self, dc: u64) -> Option<Measure> {
        let dc = self.dc(dc)?;
        let (by, state) = (dc.stretch(), &dc.state);
        let to = |value: i32| space::round(f64::from(value) * by.0);
        let (extra, justify, font) = (to(state.extra), (to(state.justify.0), state.justify.1), state.font);
        let mut font = self.font(font);
        font.size = space::round(f64::from(font.size) * by.1).clamp(1, 1 << 14);
        Some(Measure { font, by, extra, justify, spaces: 0 })
    }
}
/// Die Schrift des DC. Gibt es ihn nicht, kommt Fehler 6.
pub fn measure(dc: u64) -> Option<Measure> {
    let found = gdi().measure(dc);
    if found.is_none() {
        curves::missing();
    }
    found
}

/// `count` < 0 heißt: bis zur 0.
unsafe fn units<'a, T: Copy + Default + PartialEq>(text: *const T, count: i32) -> &'a [T] {
    match count {
        0 => &[],
        _ if text.is_null() => &[],
        1.. => core::slice::from_raw_parts(text, count as usize),
        _ => slice(text),
    }
}

const CLIPPED: u32 = 4;
const OPAQUE: u32 = 2;
/// Statt Zeichen stehen da Nummern aus der Schrift.
const NUMBERS: u32 = 0x10;
/// Zu jedem Abstand gehört auch einer nach unten.
pub const PAIRS: u32 = 0x2000;

/// Zeichnet eine Zeile. `steps` sind Abstände je UTF-16-Einheit.
unsafe fn draw(handle: u64, x: i32, y: i32, options: u32, area: *const Rect, text: &[u16], steps: *const i32) -> i32 {
    let mut gdi = gdi();
    let Some(mut measure) = gdi.measure(handle) else { return curves::missing() };
    let (font, by) = (measure.font, measure.by);
    let (face, given) = (font.face(), if options & PAIRS != 0 { 2 } else { 1 });
    let chars: Vec<char> = if options & NUMBERS != 0 { text.iter().map(|&number| crate::truetype::char_of(&font, number)).collect() } else { from_utf16(text).collect() };
    // Zeichen mit Breite und Versatz nach unten
    let (mut unit, mut sum, mut fall) = (0, 0i32, 0i32);
    let glyphs: Vec<(char, i32, i32)> = chars.into_iter().map(|c| {
        let units = if options & NUMBERS != 0 { 1 } else { c.len_utf16() };
        if steps.is_null() {
            return (c, measure.step(c), 0);
        }
        let at = |sum: i32| if by.0 == 1.0 { sum } else { space::round(f64::from(sum) * by.0) };
        let (before, lower) = (sum, fall);
        for i in unit..unit + units {
            sum = sum.saturating_add(steps.add(i * given).read());
            if given == 2 {
                fall = fall.saturating_sub(steps.add(i * 2 + 1).read());
            }
        }
        unit += units;
        (c, at(sum).saturating_sub(at(before)), lower)
    }).collect();
    let width = glyphs.iter().fold(0i32, |sum, glyph| sum.saturating_add(glyph.1));
    let logical = measure.across(width);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    if dc.record.is_some() && !dc.is_tracking() {
        let widths: Vec<i32> = glyphs.iter().flat_map(|glyph| core::iter::once(measure.across(glyph.1)).chain((1..if options & NUMBERS != 0 { 1 } else { glyph.0.len_utf16() }).map(|_| 0))).collect();
        if gdi.note_text(handle, (x, y), options & !PAIRS, (!area.is_null()).then(|| area.read()), text, &widths, !steps.is_null()) {
            return 1;
        }
    }
    let [color, back] = gdi.inks(handle);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let (align, opaque) = (dc.state.align, dc.is_opaque());
    let plain = (!area.is_null()).then(|| dc.area(&area.read()));
    let (scale, area) = (dc.scale, (!area.is_null()).then(|| dc.rect(&area.read())));
    let (x, y) = if align & 1 != 0 { dc.state.position } else { (x, y) };
    if align & 1 != 0 {
        dc.state.position = match align & 6 {
            2 => (x.saturating_sub(logical), y),
            6 => (x, y),
            _ => (x.saturating_add(logical), y),
        };
    }
    let start = dc.place(x, y);
    let start = (start.0 + dc.state.space.beyond(), start.1);
    let [a, b, c, d, ..] = dc.state.space.change().0;
    let mirrored = a < 0.0 && dc.state.space.is_mirrored();
    // Ecke der Zeile, gemessen ab der genannten Stelle entlang der Zeile und nach unten
    let along = match (align & 6, mirrored) {
        (6, _) => -(width / 2),
        (2, false) | (0, true) => width.saturating_neg(),
        _ => 0,
    };
    let down = match align & 24 {
        24 => -face.ascent(font.size),
        8 => -face.line(font.size),
        _ => 0,
    };
    // Gemessen wird wie auf einem groben Bildschirm, gezeichnet in der feinen Größe.
    let size = scale.size(font.size);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    if dc.is_tracking() {
        // Auch die Hintergründe gehören zum Pfad, zuerst das Rechteck, dann die Zeile.
        let line = Rect::sized(start.0.saturating_add(along), start.1.saturating_add(down), width, face.line(font.size));
        let mut outline = curves::Outline::default();
        for r in [plain.filter(|_| options & OPAQUE != 0), Some(line).filter(|_| opaque)].into_iter().flatten() {
            let r = r.moved(-dc.origin.0, -dc.origin.1);
            outline.append(curves::Outline::polygon([(r.left, r.top), (r.right, r.top), (r.right, r.bottom), (r.left, r.bottom)].map(|(x, y)| (x.into(), y.into())), true));
        }
        let mut x = start.0.saturating_sub(dc.origin.0).saturating_add(along);
        let base = start.1.saturating_sub(dc.origin.1).saturating_add(down).saturating_add(face.ascent(font.size));
        for &(c, width, lower) in &glyphs {
            outline.append(crate::truetype::letter(&font, crate::truetype::number_of(&font, c)).outline((x.into(), (base + lower).into())));
            x = x.saturating_add(width);
        }
        return gdi.remember(handle, outline);
    }
    if let Some(area) = area.filter(|_| options & OPAQUE != 0) {
        gdi.flood(handle, &area, &Brush::Solid(back), 13);
    }
    let straight = b == 0.0 && c == 0.0;
    if font.angle != 0 || !straight {
        let (cos, sin) = curves::direction(f64::from(font.angle) / 10.0);
        let (x, y) = if straight { (cos, -sin) } else { (a * cos - c * sin, b * cos - d * sin) };
        let length = space::sqrt(x * x + y * y);
        let (x, y) = (x / length, y / length);
        // Stelle in 1/256 echten Punkten aus einer entlang der Zeile und nach unten
        let first = (f64::from(scale.to(start.0)) * 256.0, f64::from(scale.to(start.1)) * 256.0);
        let turn = |along: f64, down: f64| (space::round(first.0 + along * x - down * y), space::round(first.1 + along * y + down * x));
        let fine = f64::from(scale.percent()) * 2.56;
        if opaque {
            let (l, t) = (f64::from(along) * fine, f64::from(down) * fine);
            let (r, b) = (l + f64::from(width) * fine, t + f64::from(face.line(font.size)) * fine);
            let mut path = grafik::Path::default();
            path.polygon([turn(l, t), turn(r, t), turn(r, b), turn(l, b)]);
            gdi.fill_shape(handle, path, &Brush::Solid(back), false);
        }
        let (mut at, base) = (along, down.saturating_add(face.ascent(font.size)));
        if gdi.is_paper(handle) {
            let start = turn(f64::from(at) * fine, f64::from(base) * fine);
            gdi.paper_text(handle, &font, (f64::from(start.0) / 256.0, f64::from(start.1) / 256.0), (x, y), &glyphs, color, None);
            return 1;
        }
        for &(c, width, lower) in &glyphs {
            let (left, base) = (f64::from(at) * fine, f64::from(base + lower) * fine);
            let path = face.outline(c, size, font.italic).mapped(|(x, y)| turn(left + f64::from(x), base + f64::from(y)));
            gdi.fill_shape(handle, path, &Brush::Solid(color), false);
            at = at.saturating_add(width);
        }
        return 1;
    }
    let (left, top) = (start.0.saturating_add(along), start.1.saturating_add(down));
    let line = scale.rect(&Rect::sized(left, top, width, face.line(font.size)));
    if gdi.is_paper(handle) {
        let clip = area.filter(|_| options & CLIPPED != 0);
        if opaque {
            gdi.flood(handle, &clip.map_or(line, |clip| line.meet(&clip)), &Brush::Solid(back), 13);
        }
        let base = top.saturating_add(face.ascent(font.size));
        gdi.paper_text(handle, &font, (left.into(), base.into()), (1.0, 0.0), &glyphs, color, clip.as_ref());
        let (thick, middle) = ((size / 14).max(1), base - size * 3 / 10);
        for (on, top) in [(font.underline, base + thick), (font.strike, middle)] {
            if on {
                gdi.flood(handle, &Rect { top, bottom: top + thick, ..line }, &Brush::Solid(color), 13);
            }
        }
        return 1;
    }
    // Kursives und überhängende Zeichen ragen seitlich etwas hinaus.
    let mut reach = line.grown(size);
    if let Some(area) = area.filter(|_| options & CLIPPED != 0) {
        reach = reach.meet(&area);
    }
    gdi.paint(handle, &reach, |canvas, cache| {
        if opaque {
            canvas.fill(&line, back);
        }
        let base = scale.to(top.saturating_add(face.ascent(font.size)));
        let mut put = |c: char, x: i32, base: i32| canvas.glyph(cache.glyph(face, size, font.italic, c), x, base, color);
        if steps.is_null() {
            face.spread(scale, left, glyphs.iter().map(|glyph| (glyph.0, glyph.1)), |c, x| put(c, x, base));
        } else {
            // Diese Abstände will das Programm genau so.
            glyphs.iter().fold(left, |x, &(c, width, lower)| {
                put(c, scale.to(x), base.saturating_add(scale.to(lower)));
                x.saturating_add(width)
            });
        }
        let thick = (size / 14).max(1);
        if font.underline {
            canvas.fill(&Rect { top: base + thick, bottom: base + 2 * thick, ..line }, color);
        }
        if font.strike {
            let middle = base - size * 3 / 10;
            canvas.fill(&Rect { top: middle, bottom: middle + thick, ..line }, color);
        }
    });
    1
}
/// Wer Text zeichnet, hat danach keinen alten Fehler mehr gemerkt, beim bloßen Messen bleibt er meist stehen. Der Installer von Chrome verlässt sich darauf.
fn clean(count: i32, result: i32) -> i32 {
    if count > 0 && result != 0 {
        client::set_last_error(0);
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn ExtTextOutW(dc: u64, x: i32, y: i32, options: u32, area: *const Rect,
    text: *const u16, count: u32, steps: *const i32) -> i32 {
    clean(count as i32, draw(dc, x, y, options, area, units(text, count as i32), steps))
}
#[bridge::export]
pub unsafe extern "system" fn ExtTextOutA(dc: u64, x: i32, y: i32, options: u32, area: *const Rect,
    text: *const u8, count: u32, steps: *const i32) -> i32 {
    let text: Vec<u16> = utf16(from_ansi(units(text, count as i32))).collect();
    // Die Abstände gelten je Byte und passen nur bei ASCII.
    clean(count as i32, draw(dc, x, y, options, area, &text, if text.len() == count as usize { steps } else { null() }))
}
#[bridge::export]
pub unsafe extern "system" fn TextOutW(dc: u64, x: i32, y: i32, text: *const u16, count: i32) -> i32 {
    clean(count, draw(dc, x, y, 0, null(), units(text, count), null()))
}
#[bridge::export]
pub unsafe extern "system" fn TextOutA(dc: u64, x: i32, y: i32, text: *const u8, count: i32) -> i32 {
    ExtTextOutA(dc, x, y, 0, null(), text, count as u32, null())
}

/// Wer nur nach Breiten fragt, bekommt ohne DC Fehler 87.
fn measured(dc: u64) -> Option<Measure> {
    let found = gdi().measure(dc);
    if found.is_none() {
        curves::wrong();
    }
    found
}
fn extent(dc: u64, text: impl Iterator<Item = char>) -> Option<[i32; 2]> {
    let mut measure = measured(dc)?;
    let width = measure.width(text);
    Some([measure.across(width), measure.down(measure.font.face().line(measure.font.size))])
}
/// Kein Text misst auch in der Höhe nichts, eine negative Länge gibt es nicht.
unsafe fn give_extent(count: i32, size: Option<[i32; 2]>, target: *mut [i32; 2]) -> i32 {
    size.filter(|_| count >= 0).map(|size| if count == 0 { [0; 2] } else { size }).map_or(0, |size| {
        target.write(size);
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentPoint32W(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32 {
    give_extent(count, extent(dc, from_utf16(units(text, count.max(0)))), size)
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentPoint32A(dc: u64, text: *const u8, count: i32, size: *mut [i32; 2]) -> i32 {
    give_extent(count, extent(dc, from_ansi(units(text, count.max(0)))), size)
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentPointW(dc: u64, text: *const u16, count: i32, size: *mut [i32; 2]) -> i32 {
    GetTextExtentPoint32W(dc, text, count, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentPointA(dc: u64, text: *const u8, count: i32, size: *mut [i32; 2]) -> i32 {
    GetTextExtentPoint32A(dc, text, count, size)
}
/// Zeichen mit der Zahl ihrer Einheiten: Wie viele passen in `limit`, und wie breit ist es bis dahin jeweils?
unsafe fn fitting(dc: u64, chars: impl Iterator<Item = (char, usize)>, limit: i32, fits: *mut i32, sums: *mut i32, size: *mut [i32; 2]) -> i32 {
    let Some(mut measure) = measure(dc) else { return 0 };
    // Negativ heißt ohne Grenze.
    let limit = if limit < 0 { i32::MAX } else { limit };
    let (mut sum, mut unit, mut full, mut empty) = (0i32, 0, false, true);
    for (c, units) in chars {
        empty = false;
        sum = sum.saturating_add(measure.step(c));
        let width = measure.across(sum);
        full |= !fits.is_null() && width > limit;
        if full {
            continue;
        }
        for _ in 0..units {
            if !sums.is_null() {
                sums.add(unit).write(width);
            }
            unit += 1;
        }
    }
    if !fits.is_null() {
        fits.write(unit as i32);
    }
    if !size.is_null() {
        size.write(if empty { [0; 2] } else { [measure.across(sum), measure.down(measure.font.face().line(measure.font.size))] });
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentExPointW(dc: u64, text: *const u16, count: i32, limit: i32,
    fits: *mut i32, sums: *mut i32, size: *mut [i32; 2]) -> i32 {
    if count < 0 {
        return 0;
    }
    clean(count, fitting(dc, from_utf16(units(text, count)).map(|c| (c, c.len_utf16())), limit, fits, sums, size))
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentExPointA(dc: u64, text: *const u8, count: i32, limit: i32,
    fits: *mut i32, sums: *mut i32, size: *mut [i32; 2]) -> i32 {
    // Unter -1 ist hier auch die Grenze falsch.
    if count < 0 || limit < -1 {
        return 0;
    }
    let mut left = units(text, count).len();
    let chars = from_ansi(units(text, count)).map(|c| {
        // Ein kaputtes Byte wird zu U+FFFD und zählt trotzdem nur einmal.
        let units = if c == '\u{fffd}' { 1 } else { c.len_utf8() }.min(left);
        left -= units;
        (c, units)
    });
    clean(count, fitting(dc, chars, limit, fits, sums, size))
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentExPointI(dc: u64, numbers: *const u16, count: i32, limit: i32,
    fits: *mut i32, sums: *mut i32, size: *mut [i32; 2]) -> i32 {
    let Some(Measure { font, .. }) = measure(dc) else { return 0 };
    fitting(dc, units(numbers, count.max(0)).iter().map(|&number| (crate::truetype::char_of(&font, number), 1)), limit, fits, sums, size)
}
#[bridge::export]
pub unsafe extern "system" fn GetTextExtentPointI(dc: u64, numbers: *const u16, count: i32, size: *mut [i32; 2]) -> i32 {
    GetTextExtentExPointI(dc, numbers, count, 0, core::ptr::null_mut(), core::ptr::null_mut(), size)
}
/// Breite jedes Zeichens, die Abstände davor und danach stecken bei uns darin.
unsafe fn each<T>(dc: u64, first: u32, last: u32, target: *mut T, work: impl Fn(&Measure, i32) -> T) -> i32 {
    let Some(measure) = measured(dc) else { return 0 };
    if first > last || target.is_null() {
        return curves::wrong();
    }
    for (i, c) in (first..=last.min(0xffff)).enumerate() {
        target.add(i).write(work(&measure, measure.font.face().advance(char::from_u32(c).unwrap_or('\u{fffd}'), measure.font.size)));
    }
    1
}
/// Dasselbe für Nummern aus der Schrift, ohne `numbers` ab `first` der Reihe nach
unsafe fn each_number<T>(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut T, work: impl Fn(&Measure, i32) -> T) -> i32 {
    let Some(measure) = measure(dc) else { return 0 };
    if target.is_null() {
        return 0;
    }
    for i in 0..count as usize {
        let number = if numbers.is_null() { (first as usize + i) as u16 } else { numbers.add(i).read() };
        let width = measure.font.face().advance(crate::truetype::char_of(&measure.font, number), measure.font.size);
        target.add(i).write(work(&measure, width));
    }
    1
}
fn exactly(measure: &Measure, width: i32) -> f32 {
    (f64::from(width) / measure.scale().0) as f32
}
macro_rules! widths {
    ($($wide:ident $narrow:ident: $kind:ty = |$measure:ident, $width:ident| $value:expr;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide(dc: u64, first: u32, last: u32, target: *mut $kind) -> i32 {
            each(dc, first, last, target, |$measure, $width| $value)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(dc: u64, first: u32, last: u32, target: *mut $kind) -> i32 {
            // Über 255 hinaus gibt es hier nichts.
            if last > 255 {
                return curves::wrong();
            }
            each(dc, first, last, target, |$measure, $width| $value)
        }
    )* };
}
widths! {
    GetCharWidth32W GetCharWidth32A: i32 = |measure, width| measure.across(width);
    GetCharWidthW GetCharWidthA: i32 = |measure, width| measure.across(width);
    GetCharWidthFloatW GetCharWidthFloatA: f32 = |measure, width| exactly(measure, width) / 16.0;
    GetCharABCWidthsW GetCharABCWidthsA: [i32; 3] = |measure, width| [0, measure.across(width), 0];
    GetCharABCWidthsFloatW GetCharABCWidthsFloatA: [f32; 3] = |measure, width| [0.0, exactly(measure, width), 0.0];
}
#[bridge::export]
pub unsafe extern "system" fn GetCharWidthI(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut i32) -> i32 {
    each_number(dc, first, count, numbers, target, |measure, width| measure.across(width))
}
#[bridge::export]
pub unsafe extern "system" fn GetCharABCWidthsI(dc: u64, first: u32, count: u32, numbers: *const u16, target: *mut [i32; 3]) -> i32 {
    each_number(dc, first, count, numbers, target, |measure, width| [0, measure.across(width), 0])
}

/// TEXTMETRIC: elf Zahlen, vier Zeichen, fünf Bytes
#[repr(C)]
pub struct Metrics<T> {
    pub numbers: [i32; 11],
    chars: [T; 4],
    flags: [u8; 5],
}
pub fn metrics<T>(dc: u64, chars: [T; 4]) -> Option<Metrics<T>> {
    let measure = measure(dc)?;
    let font = measure.font;
    let (face, size) = (font.face(), font.size);
    let (across, down) = (|value| measure.across(value), |value| measure.down(value));
    let widest = if font.console { face.advance('W', size) } else { face.advance('W', size).max(size) };
    Some(Metrics {
        numbers: [down(face.line(size)), down(face.ascent(size)), down(face.descent(size)), down(face.line(size) - size), 0,
            across(face.advance('x', size)), across(widest), if face.has('ß') { font.weight } else { 400 }, 0, 96, 96],
        chars,
        // Das unterste Bit heißt ausgerechnet: Zeichen sind verschieden breit.
        flags: [font.italic.into(), font.underline.into(), font.strike.into(), if font.console { 0x36 } else { 0x27 }, 0],
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetTextMetricsW(dc: u64, target: *mut Metrics<u16>) -> i32 {
    metrics(dc, [32, 0x2193, 0xfffd, 32]).map_or(0, |metrics| {
        target.write(metrics);
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetTextMetricsA(dc: u64, target: *mut Metrics<u8>) -> i32 {
    metrics(dc, [32, 126, b'?', 32]).map_or(0, |metrics| {
        target.write(metrics);
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetTextFaceW(dc: u64, count: i32, name: *mut u16) -> i32 {
    let Some(Measure { font, .. }) = measure(dc) else { return 0 };
    let text = font.name();
    if name.is_null() {
        return text.len() as i32 + 1;
    }
    if count <= 0 {
        return 0;
    }
    let length = text.len().min(count as usize - 1);
    text.bytes().take(length).enumerate().for_each(|(i, c)| name.add(i).write(c.into()));
    name.add(length).write(0);
    length as i32 + 1
}
#[bridge::export]
pub unsafe extern "system" fn GetTextFaceA(dc: u64, count: i32, name: *mut u8) -> i32 {
    let mut wide = [0u16; 32];
    let length = GetTextFaceW(dc, if name.is_null() { 32 } else { count.min(32) }, wide.as_mut_ptr());
    if name.is_null() || length == 0 {
        return length;
    }
    (0..length as usize).for_each(|i| name.add(i).write(wide[i] as u8));
    // Nur hier zählt die 0 am Ende nicht mit.
    length - 1
}
/// GCP_RESULTS: Größe, Text, Reihenfolge, Abstände, Schreibmarken, Klassen, Glyphen, Anzahl, wie viele passen
#[repr(C)]
pub struct Placement {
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
/// Text von links nach rechts, ein Glyph je Zeichen
#[bridge::export]
pub unsafe extern "system" fn GetCharacterPlacementW(dc: u64, text: *const u16, count: i32, limit: i32,
    result: *mut Placement, flags: u32) -> u32 {
    placed(dc, units(text, count), limit, result, flags, true)
}
/// `text` zählt hier je Byte, wie bei allen Funktionen mit ANSI passt das nur bei ASCII genau.
#[bridge::export]
pub unsafe extern "system" fn GetCharacterPlacementA(dc: u64, text: *const u8, count: i32, limit: i32,
    result: *mut Placement, flags: u32) -> u32 {
    let text: Vec<u16> = utf16(from_ansi(units(text, count))).collect();
    placed(dc, &text, limit, result, flags, false)
}
unsafe fn placed(dc: u64, text: &[u16], limit: i32, result: *mut Placement, flags: u32, wide: bool) -> u32 {
    const LIMITED: u32 = 0x10_0000;
    let Some(mut measure) = gdi().measure(dc) else {
        client::set_last_error(0);
        return 0;
    };
    let height = measure.down(measure.font.face().line(measure.font.size)) as u32;
    if result.is_null() {
        let width = measure.width(from_utf16(text));
        return height << 16 | measure.across(width).clamp(0, 0xffff) as u32;
    }
    let result = &mut *result;
    let (mut sum, mut used) = (0i32, 0);
    for (i, &unit) in text.iter().enumerate().take(result.count as usize) {
        // Die zweite Hälfte eines Zeichens hat keine eigene Breite.
        let c = match unit {
            0xdc00..=0xdfff => None,
            _ => from_utf16(&text[i..(i + 2).min(text.len())]).next(),
        };
        let step = c.map_or(0, |c| measure.step(c));
        let step = measure.across(step);
        if flags & LIMITED != 0 && sum.saturating_add(step) > limit {
            break;
        }
        macro_rules! put {
            ($($field:ident = $value:expr;)*) => { $(if !result.$field.is_null() { result.$field.add(i).write($value); })* };
        }
        put! {
            order = i as u32;
            steps = step;
            carets = sum;
            class = 1;
            glyphs = c.map_or(0xffff, |c| crate::truetype::number_of(&measure.font, c));
        }
        if !result.text.is_null() {
            if wide { result.text.add(i).write(unit) } else { result.text.cast::<u8>().add(i).write(unit as u8) }
        }
        sum = sum.saturating_add(step);
        used = i + 1;
    }
    (result.count, result.fits) = (result.count.min(text.len() as u32), used as i32);
    height << 16 | sum.clamp(0, 0xffff) as u32
}
/// Keine eigenen Regeln für verbundene oder verschobene Zeichen
#[bridge::export]
pub extern "system" fn GetFontLanguageInfo(dc: u64) -> u32 {
    if measure(dc).is_some() { 0 } else { 0x8000 }
}
#[bridge::export]
pub extern "system" fn GetTextCharset(dc: u64) -> i32 {
    if measure(dc).is_some() { 0 } else { 1 }
}
/// Dazu welche Zeichen die Schrift hat (FONTSIGNATURE)
#[bridge::export]
pub unsafe extern "system" fn GetTextCharsetInfo(dc: u64, signature: *mut [u32; 6], _flags: u32) -> i32 {
    let Some(Measure { font, .. }) = measure(dc) else { return 1 };
    if !signature.is_null() {
        signature.write(crate::truetype::signature(&font));
    }
    0
}
/// Zeichensatz, seine Tabelle und welches Bit in FONTSIGNATURE für ihn steht
const CHARSETS: [(u32, u32, u32); 17] = [(0, 1252, 0), (238, 1250, 1), (204, 1251, 2), (161, 1253, 3), (162, 1254, 4), (177, 1255, 5), (178, 1256, 6),
    (186, 1257, 7), (163, 1258, 8), (222, 874, 16), (128, 932, 17), (134, 936, 18), (129, 949, 19), (136, 950, 20), (130, 1361, 21), (254, 65001, 26), (2, 42, 31)];
/// CHARSETINFO: Zeichensatz, Tabelle, dann welche Zeichen eine Schrift hat. `kind`: 1 Zeichensatz, 2 Tabelle, 3 Zeiger auf das Bit
#[bridge::export]
pub unsafe extern "system" fn TranslateCharsetInfo(source: u64, target: *mut [u32; 8], kind: u32) -> i32 {
    let found = CHARSETS.iter().find(|&&(charset, page, bit)| match kind {
        1 => charset == source as u32,
        2 => page == source as u32 & 0xffff,
        3 => (source as usize as *const u32).read_unaligned() == 1 << bit,
        _ => false,
    });
    found.map_or(0, |&(charset, page, bit)| {
        target.write([charset, page, 0, 0, 0, 0, 1 << bit, 0]);
        1
    })
}

/// ENUMLOGFONTEX: Schrift, voller Name, Stil, Schreibweise
#[repr(C)]
pub struct Listed<L, T> {
    font: L,
    full: [T; 64],
    style: [T; 32],
    script: [T; 32],
}
/// NEWTEXTMETRICEX: Maße, Schalter, Geviert, Höhe der Zelle und mittlere Breite in Einheiten der Schrift, FONTSIGNATURE
#[repr(C)]
pub struct ListedMetrics<T> {
    metrics: Metrics<T>,
    more: [u32; 4],
    signature: [u32; 6],
}
type Work = unsafe extern "system" fn(*const u8, *const u8, u32, nt::SignedWord) -> i32;
/// Zählt unsere beiden Schriften auf, mit Namen auch jede Stärke davon. Jeder andere Name wird zwar ersetzt, steht aber nicht in
/// der Liste.
/// Names from Windows our fonts stand in for, the same as in GDI+ and in `schriftnamen.py`. Like the substitutes of Windows they are only
/// found by name and are missing in the list of all.
const SUBSTITUTED: [&str; 30] = ["Arial", "Helvetica", "Segoe UI", "Tahoma", "Verdana", "Calibri", "Microsoft Sans Serif", "MS Sans Serif",
    "MS Shell Dlg", "MS Shell Dlg 2", "Consolas", "Courier New", "Courier", "Lucida Console", "Segoe Fluent Icons", "Segoe MDL2 Assets", "Yu Gothic UI",
    "Yu Gothic", "Meiryo UI", "Meiryo", "MS Gothic", "MS PGothic", "MS UI Gothic", "Microsoft YaHei UI", "Microsoft YaHei", "SimSun",
    "Microsoft JhengHei UI", "Microsoft JhengHei", "Malgun Gothic", "Segoe UI Emoji"];
fn is_fixed(name: &str) -> bool {
    ["consol", "courier", "fixed", "mono", "terminal"].iter().any(|part| name.contains(part))
}
unsafe fn list(wanted: &[u16], work: Work, parameter: i64, wide: bool) -> i32 {
    const TRUETYPE: u32 = 4;
    let wanted: Vec<u16> = until_zero(wanted).iter().map(|&c| if (65..=90).contains(&c) { c + 32 } else { c }).collect();
    let is_wanted = |name: &str| name.to_ascii_lowercase().encode_utf16().eq(wanted.iter().copied());
    let asked = SUBSTITUTED.into_iter().find(|name| is_wanted(name));
    let mut result = 1;
    for (console, weight) in [(false, 400), (false, 700), (true, 400), (true, 700)] {
        let mut font = Font { console, weight, size: 32, ..Font::DEFAULT };
        let named = match asked {
            Some(asked) => is_fixed(&asked.to_ascii_lowercase()) == console,
            None => is_wanted(font.name()),
        };
        if if wanted.is_empty() { weight != 400 } else { !named } {
            continue;
        }
        if let Some(asked) = asked {
            let ((sizes, flags), mut name) = (font.numbers(), [0; 32]);
            name.iter_mut().zip(asked.bytes()).for_each(|(to, c)| *to = c.into());
            font.given = Some((sizes, flags, name));
        }
        let (dc, object) = (dc::CreateCompatibleDC(0), gdi().add(Object::Font(font)));
        dc::SelectObject(dc, object);
        let (more, signature) = crate::truetype::listed(&font);
        let style = if weight == 400 { "Regular" } else { "Bold" };
        let full = alloc::format!("{}{}", font.name(), if weight == 400 { "" } else { " Bold" });
        macro_rules! tell {
            ($describe:ident, $kind:ty, $chars:expr) => {{
                let text = |to: &mut [$kind], from: &str| to.iter_mut().zip(from.bytes()).for_each(|(to, c)| *to = c.into());
                let mut listed = Listed { font: font.$describe(), full: [0; 64], style: [0; 32], script: [0; 32] };
                (text(&mut listed.full, &full), text(&mut listed.style, style), text(&mut listed.script, "Western"));
                metrics(dc, $chars).map(|metrics| work((&raw const listed).cast(), (&raw const *&ListedMetrics { metrics, more, signature }).cast(), TRUETYPE, parameter as nt::SignedWord))
            }};
        }
        let told = if wide { tell!(describe_wide, u16, [32, 0x2193, 0xfffd, 32]) } else { tell!(describe, u8, [32, 126, b'?', 32]) };
        dc::DeleteDC(dc);
        object::DeleteObject(object);
        result = told.unwrap_or(0);
        if result == 0 {
            break;
        }
    }
    result
}
#[bridge::export]
pub unsafe extern "system" fn EnumFontFamiliesExW(_dc: u64, wanted: *const LogFontW, work: Work, parameter: i64, _flags: u32) -> i32 {
    // Without a font it is every one, like with an empty name.
    list(wanted.as_ref().map_or(&[0], |wanted| &wanted.name[..]), work, parameter, true)
}
#[bridge::export]
pub unsafe extern "system" fn EnumFontFamiliesExA(_dc: u64, wanted: *const LogFontA, work: Work, parameter: i64, _flags: u32) -> i32 {
    let name: Vec<u16> = wanted.as_ref().map_or_else(Vec::new, |wanted| utf16(from_ansi(until_zero(&wanted.name))).collect());
    list(&name, work, parameter, false)
}
macro_rules! lists {
    ($($wide:ident $narrow:ident)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide(_dc: u64, family: *const u16, work: Work, parameter: i64) -> i32 {
            list(slice(family), work, parameter, true)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $narrow(_dc: u64, family: *const u8, work: Work, parameter: i64) -> i32 {
            let name: Vec<u16> = utf16(from_ansi(slice(family))).collect();
            list(&name, work, parameter, false)
        }
    )* };
}
lists! {
    EnumFontFamiliesW EnumFontFamiliesA
    EnumFontsW EnumFontsA
}
/// ENUMLOGFONTEXDV: Vorn steht die Schrift, dahinter Namen und Achsen, die unsere nicht haben.
#[bridge::export]
pub unsafe extern "system" fn CreateFontIndirectExW(font: *const LogFontW) -> u64 {
    if font.is_null() { 0 } else { CreateFontIndirectW(font) }
}
#[bridge::export]
pub unsafe extern "system" fn CreateFontIndirectExA(font: *const LogFontA) -> u64 {
    if font.is_null() { 0 } else { CreateFontIndirectA(font) }
}
/// POLYTEXT: Stelle, Länge, Text, Schalter, Rechteck, Abstände
#[repr(C)]
pub struct Piece {
    place: [i32; 2],
    count: u32,
    text: nt::Word,
    options: u32,
    area: Rect,
    steps: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn PolyTextOutW(dc: u64, pieces: *const Piece, count: i32) -> i32 {
    curves::list(pieces, count.max(0) as usize).iter().all(|p| ExtTextOutW(dc, p.place[0], p.place[1], p.options, &p.area,
        p.text as usize as *const u16, p.count, p.steps as usize as *const i32) != 0).into()
}
#[bridge::export]
pub unsafe extern "system" fn PolyTextOutA(dc: u64, pieces: *const Piece, count: i32) -> i32 {
    curves::list(pieces, count.max(0) as usize).iter().all(|p| ExtTextOutA(dc, p.place[0], p.place[1], p.options, &p.area,
        p.text as usize as *const u8, p.count, p.steps as usize as *const i32) != 0).into()
}
