// SPDX-License-Identifier: GPL-2.0-or-later
//! `IDWriteFontFace`: eine Schrift zum Ausmessen und Zeichnen
use crate::{fonts::{Strings, WANTED}, sets::Reference, file::{face_kind, Data, File, FILE_FORMAT}};
use com::{kind, object::{Ref, This}};
use alloc::{sync::Arc, vec::Vec};
use com::{guid, Guid, INVALID, OK};
use core::{ptr::null, sync::atomic::Ordering::Relaxed};
use truetype::{paint::floor, Font, Metrics, Pen};

const FACE: Guid = guid(0x5f49_804d, 0x7024, 0x4d43, [0xbf, 0xa9, 0xd2, 0x59, 0x84, 0xf5, 0x38, 0x49]);
const FACE_1: Guid = guid(0xa71e_fdb4, 0x9fdb, 0x4838, [0xad, 0x90, 0xcf, 0xc3, 0xbe, 0x8c, 0x3d, 0xaf]);
const FACE_2: Guid = guid(0xd8b7_68ff, 0x64bc, 0x4e66, [0x98, 0x2b, 0xec, 0x8e, 0x87, 0xf6, 0x93, 0xf7]);
const FACE_3: Guid = guid(0xd37d_7598, 0x09be, 0x4222, [0xa2, 0x36, 0x20, 0x81, 0x34, 0x1c, 0xc1, 0xf2]);
const FACE_4: Guid = guid(0x27f2_a904, 0x4eb8, 0x441d, [0x96, 0x78, 0x05, 0x63, 0xf5, 0x3e, 0x3e, 0x2f]);
const NO_COLOR: u32 = 0x8898_500c;
/// E_NOT_SUFFICIENT_BUFFER
pub const TOO_SMALL: u32 = 0x8007_007a;
/// Künstlich fett und künstlich schräg
pub const BOLD: u32 = 1;
pub const OBLIQUE: u32 = 2;

pub struct Face {
    /// Liest in `data`. Die bleibt so lange da wie dieses Objekt.
    pub font: Font<'static>,
    _data: Arc<Data>,
    pub file: Ref<File>,
    pub index: u32,
    pub simulations: u32,
    kind: u32,
}
// Von zweien mit demselben Namen steht die zuletzt genannte zuerst in der Tabelle. Deshalb kommt `image_formats` vor `all_formats`.
kind!(Face, [FACE, FACE_1, FACE_2, FACE_3, FACE_4], 53, [face_type, face_files, face_index, face_simulations, face_symbol, face_metrics, face_count, face_glyph_metrics,
    face_glyphs, face_table, face_table_free, face_outline, face_mode, face_gdi_metrics, face_gdi_glyph_metrics,
    face_metrics_1, face_gdi_metrics_1, face_caret, face_ranges, face_fixed, face_steps, face_gdi_steps, face_kerning, face_has_kerning, face_mode_1,
    face_vertical, face_has_vertical,
    face_color, face_palettes, face_palette_entries, face_palette, face_mode_2,
    face_reference, face_panose, face_weight, face_stretch, face_style, face_family_names, face_names, face_strings, face_has, face_mode_3, face_is_here,
    face_glyph_is_here, face_are_here, face_glyphs_are_here,
    image_formats, all_formats, image_data, image_done]);

impl Face {
    pub unsafe fn open(file: Ref<File>, index: u32, simulations: u32) -> Result<Ref<Face>, u32> {
        let data = file.data()?;
        let bytes: &'static [u8] = core::slice::from_raw_parts(data.as_ptr(), data.len());
        let (Some(kind), true) = (face_kind(bytes), index < truetype::count(bytes).unwrap_or(0)) else { return Err(FILE_FORMAT) };
        let font = Font::new(bytes, index).ok_or(FILE_FORMAT)?;
        Ok(Ref::new(Face { font, _data: data, file, index, simulations, kind }))
    }
}
/// DWRITE_FONT_METRICS und die Ergänzung dahinter
#[repr(C)]
pub struct FontMetrics {
    units: u16,
    ascent: u16,
    descent: u16,
    gap: i16,
    capital: u16,
    small: u16,
    underline: i16,
    underline_thick: u16,
    strike: i16,
    strike_thick: u16,
}
#[repr(C)]
pub struct FontMetrics1 {
    base: FontMetrics,
    around: [i16; 4],
    sub: [i16; 4],
    sup: [i16; 4],
    is_typographic: i32,
}
impl FontMetrics {
    pub fn of(m: &Metrics) -> FontMetrics {
        FontMetrics { units: m.units, ascent: m.ascent, descent: m.descent, gap: m.gap, capital: m.capital, small: m.small, underline: m.underline.0,
            underline_thick: m.underline.1, strike: m.strike.0, strike_thick: m.strike.1 }
    }
}
impl FontMetrics1 {
    pub fn of(m: &Metrics) -> FontMetrics1 {
        let [left, bottom, right, top] = m.around;
        let script = |[width, height, x, y]: [i16; 4], sign: i16| [x, y.wrapping_mul(sign), width, height];
        FontMetrics1 { base: FontMetrics::of(m), around: [left, top, right, bottom], sub: script(m.sub, -1), sup: script(m.sup, 1), is_typographic: m.is_typographic.into() }
    }
}
/// Rundet eine Länge so, dass sie bei `size` Punkten auf ganze Punkte fällt.
fn snap(value: i32, size: f32, units: u16) -> i32 {
    let units = f32::from(units);
    round(round(value as f32 * size / units) * units / size) as i32
}
fn round(value: f32) -> f32 {
    floor(value + 0.5)
}
fn snapped(m: &Metrics, size: f32) -> Metrics {
    let one = |value: i32| snap(value, size, m.units);
    // Striche sind mindestens einen Punkt dick.
    let thick = |value: u16| if value == 0 { 0 } else { one(value.into()).max(round(f32::from(m.units) / size) as i32) as u16 };
    Metrics { ascent: one(m.ascent.into()) as u16, descent: one(m.descent.into()) as u16, gap: one(m.gap.into()) as i16, capital: one(m.capital.into()) as u16,
        small: one(m.small.into()) as u16, underline: (one(m.underline.0.into()) as i16, thick(m.underline.1)),
        strike: (one(m.strike.0.into()) as i16, thick(m.strike.1)), ..*m }
}
/// Größe in Punkten, mit der GDI rechnet. `None`: unsinnige Werte
unsafe fn gdi_size(em: f32, scale: f32, matrix: *const [f32; 6]) -> Option<f32> {
    let more = if matrix.is_null() { 1.0 } else { (*matrix)[3].abs() };
    Some(round(em * scale * more)).filter(|size| (1.0..=32767.0).contains(size))
}
unsafe extern "system" fn face_type(this: This<Face>) -> u32 {
    (*this).inner.kind
}
unsafe extern "system" fn face_files(this: This<Face>, count: *mut u32, files: *mut *mut ()) -> u32 {
    if files.is_null() {
        count.write(1);
        return OK;
    }
    if count.read() < 1 {
        return INVALID;
    }
    count.write(1);
    (*this).inner.file.clone().give(files)
}
unsafe extern "system" fn face_index(this: This<Face>) -> u32 {
    (*this).inner.index
}
unsafe extern "system" fn face_simulations(this: This<Face>) -> u32 {
    (*this).inner.simulations
}
unsafe extern "system" fn face_symbol(this: This<Face>) -> i32 {
    (*this).inner.font.is_symbol().into()
}
unsafe extern "system" fn face_metrics(this: This<Face>, target: *mut FontMetrics) {
    target.write(FontMetrics::of(&(*this).inner.font.metrics()));
}
unsafe extern "system" fn face_metrics_1(this: This<Face>, target: *mut FontMetrics1) {
    target.write(FontMetrics1::of(&(*this).inner.font.metrics()));
}
unsafe extern "system" fn face_gdi_metrics(this: This<Face>, em: f32, scale: f32, matrix: *const [f32; 6], target: *mut FontMetrics) -> u32 {
    let Some(size) = gdi_size(em, scale, matrix) else { return INVALID };
    target.write(FontMetrics::of(&snapped(&(*this).inner.font.metrics(), size)));
    OK
}
unsafe extern "system" fn face_gdi_metrics_1(this: This<Face>, em: f32, scale: f32, matrix: *const [f32; 6], target: *mut FontMetrics1) -> u32 {
    let Some(size) = gdi_size(em, scale, matrix) else { return INVALID };
    target.write(FontMetrics1::of(&snapped(&(*this).inner.font.metrics(), size)));
    OK
}
unsafe extern "system" fn face_count(this: This<Face>) -> u16 {
    (*this).inner.font.glyphs()
}
/// DWRITE_GLYPH_METRICS
#[repr(C)]
#[derive(Default, Clone, Copy)]
pub struct GlyphMetrics {
    left: i32,
    width: u32,
    right: i32,
    top: i32,
    height: u32,
    bottom: i32,
    origin: i32,
}
impl GlyphMetrics {
    fn of(font: &Font, all: &Metrics, glyph: u16) -> GlyphMetrics {
        let (step, _) = font.step(glyph);
        let [left, bottom, right, top] = font.bounds(glyph).unwrap_or_default().map(i32::from);
        let (up, height) = (i32::from(all.ascent), i32::from(all.ascent) + i32::from(all.descent));
        GlyphMetrics { left, width: step.into(), right: i32::from(step) - right, top: up - top, height: height as u32, bottom: height - up + bottom, origin: up }
    }
}
unsafe fn glyph_metrics(face: &Face, glyphs: *const u16, count: u32, target: *mut GlyphMetrics, change: impl Fn(GlyphMetrics) -> GlyphMetrics) -> u32 {
    let all = face.font.metrics();
    for i in 0..count as usize {
        let glyph = glyphs.add(i).read();
        if glyph >= face.font.glyphs() {
            return INVALID;
        }
        target.add(i).write(change(GlyphMetrics::of(&face.font, &all, glyph)));
    }
    OK
}
unsafe extern "system" fn face_glyph_metrics(this: This<Face>, glyphs: *const u16, count: u32, target: *mut GlyphMetrics, _sideways: i32) -> u32 {
    glyph_metrics(&(*this).inner, glyphs, count, target, |metrics| metrics)
}
unsafe extern "system" fn face_gdi_glyph_metrics(this: This<Face>, em: f32, scale: f32, matrix: *const [f32; 6], _natural: i32, glyphs: *const u16, count: u32,
    target: *mut GlyphMetrics, _sideways: i32) -> u32 {
    let Some(size) = gdi_size(em, scale, matrix) else { return INVALID };
    let face = &(*this).inner;
    let one = |value: i32| snap(value, size, face.font.units());
    glyph_metrics(face, glyphs, count, target, |m| GlyphMetrics { left: one(m.left), width: one(m.width as i32) as u32, right: one(m.right), top: one(m.top),
        height: one(m.height as i32) as u32, bottom: one(m.bottom), origin: one(m.origin) })
}
unsafe extern "system" fn face_glyphs(this: This<Face>, codes: *const u32, count: u32, target: *mut u16) -> u32 {
    for i in 0..count as usize {
        target.add(i).write((*this).inner.font.glyph(codes.add(i).read()));
    }
    OK
}
unsafe extern "system" fn face_table(this: This<Face>, name: u32, data: *mut *const u8, size: *mut u32, context: *mut *const u8, exists: *mut i32) -> u32 {
    let Face { font, file, .. } = &(*this).inner;
    let hidden = name.to_le_bytes() == *b"name" && file.is_local() && !WANTED.load(Relaxed);
    let table = if hidden { font.plain_names() } else { font.table(&name.to_le_bytes()) };
    data.write(table.map_or(null(), |table| table.as_ptr()));
    size.write(table.map_or(0, |table| table.len() as u32));
    context.write(data.read());
    exists.write(table.is_some().into());
    OK
}
unsafe extern "system" fn face_table_free(_this: This<Face>, _context: *const u8) {}

/// `ID2D1SimplifiedGeometrySink` eines Programms. Dort gibt es nur Linien und kubische Kurven, y zeigt nach unten.
struct Sink {
    object: *mut (),
    /// Punkte je Einheit, Neigung, Stelle
    scale: f32,
    slant: f32,
    place: (f32, f32),
    at: (f32, f32),
}
#[repr(C)]
#[derive(Clone, Copy)]
struct Spot {
    x: f32,
    y: f32,
}
impl Sink {
    fn spot(&self, (x, y): (f32, f32)) -> Spot {
        Spot { x: self.place.0 + (x + y * self.slant) * self.scale, y: self.place.1 - y * self.scale }
    }
    unsafe fn method<F: Copy>(&self, number: usize) -> F {
        com::method(self.object as u64, number)
    }
}
impl Pen for Sink {
    fn go(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        unsafe { self.method::<unsafe extern "system" fn(*mut (), Spot, u32)>(5)(self.object, self.spot((x, y)), 0) };
    }
    fn line(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        unsafe { self.method::<unsafe extern "system" fn(*mut (), *const Spot, u32)>(6)(self.object, &self.spot((x, y)), 1) };
    }
    fn quad(&mut self, a: (f32, f32), end: (f32, f32)) {
        let toward = |p: (f32, f32)| (p.0 + (a.0 - p.0) * 2.0 / 3.0, p.1 + (a.1 - p.1) * 2.0 / 3.0);
        self.curve(toward(self.at), toward(end), end);
    }
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        self.at = end;
        let spots = [a, b, end].map(|p| self.spot(p));
        unsafe { self.method::<unsafe extern "system" fn(*mut (), *const [Spot; 3], u32)>(7)(self.object, &spots, 1) };
    }
    fn close(&mut self) {
        unsafe { self.method::<unsafe extern "system" fn(*mut (), u32)>(8)(self.object, 1) };
    }
}
/// DWRITE_GLYPH_RUN
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Run {
    pub face: *mut (),
    pub size: f32,
    pub count: u32,
    pub glyphs: *const u16,
    pub steps: *const f32,
    /// Verschiebung in Laufrichtung und nach oben
    pub offsets: *const [f32; 2],
    pub sideways: i32,
    pub level: u32,
}
impl Run {
    /// Nummer und Stelle jedes Zeichens, y zeigt nach unten.
    pub unsafe fn places(&self, font: &Font) -> Vec<(u16, f32, f32)> {
        let scale = self.size / f32::from(font.units());
        let left = self.level % 2 == 1;
        let mut x = 0.0;
        (0..self.count as usize).map(|i| {
            let glyph = self.glyphs.add(i).read();
            let step = if self.steps.is_null() { f32::from(font.step(glyph).0) * scale } else { self.steps.add(i).read() };
            let [along, up] = if self.offsets.is_null() { [0.0; 2] } else { self.offsets.add(i).read() };
            // Von rechts nach links steht der Ausgangspunkt rechts vom Zeichen.
            let place = if left { x - step - along } else { x + along };
            x += if left { -step } else { step };
            (glyph, place, -up)
        }).collect()
    }
}
/// Neigung künstlich schräger Schrift: 20 Grad
pub const SLANT: f32 = 0.363_97;
/// Künstlich fett ist der Umriss mehrmals nebeneinander. So weit, gemessen an der Schriftgröße
pub const WIDER: f32 = 0.034;
unsafe extern "system" fn face_outline(this: This<Face>, size: f32, glyphs: *const u16, steps: *const f32, offsets: *const [f32; 2], count: u32, sideways: i32,
    leftward: i32, sink: *mut ()) -> u32 {
    if sink.is_null() || count > 0 && glyphs.is_null() {
        return INVALID;
    }
    if sideways != 0 {
        return com::NOT_IMPLEMENTED;
    }
    let face = &(*this).inner;
    const WINDING: u32 = 1;
    com::method::<unsafe extern "system" fn(*mut (), u32)>(sink as u64, 3)(sink, WINDING);
    let run = Run { face: this.cast(), size, count, glyphs, steps, offsets, sideways, level: (leftward != 0).into() };
    for (glyph, x, y) in run.places(&face.font) {
        for i in 0..if face.simulations & BOLD != 0 { 3 } else { 1 } {
            let mut pen = Sink { object: sink, scale: size / f32::from(face.font.units()), slant: if face.simulations & OBLIQUE != 0 { SLANT } else { 0.0 },
                place: (x + i as f32 * size * WIDER / 2.0, y), at: (0.0, 0.0) };
            face.font.outline(glyph, &mut pen);
        }
    }
    OK
}
/// Ab dieser Größe füllen Programme Zeichen besser als Fläche.
const OUTLINE_FROM: f32 = 100.0;
unsafe fn mode(size: f32, measuring: u32, params: *mut (), target: *mut u32) -> u32 {
    let wanted = if params.is_null() { 0 } else { com::method::<unsafe extern "system" fn(*mut ()) -> u32>(params as u64, 7)(params) };
    target.write(match measuring {
        _ if wanted != 0 => wanted,
        _ if size > OUTLINE_FROM => 6,
        1 => 2,
        2 => 3,
        _ => 5,
    });
    OK
}
unsafe extern "system" fn face_mode(_this: This<Face>, em: f32, scale: f32, measuring: u32, params: *mut (), target: *mut u32) -> u32 {
    mode(em * scale, measuring, params, target)
}
unsafe extern "system" fn face_mode_1(_this: This<Face>, em: f32, _dpi_x: f32, dpi_y: f32, _matrix: *const [f32; 6], _sideways: i32, _limit: u32, measuring: u32,
    target: *mut u32) -> u32 {
    mode(em * dpi_y / 96.0, measuring, core::ptr::null_mut(), target)
}
unsafe extern "system" fn face_mode_2(_this: This<Face>, em: f32, _dpi_x: f32, dpi_y: f32, _matrix: *const [f32; 6], _sideways: i32, _limit: u32, measuring: u32,
    params: *mut (), target: *mut u32, fit: *mut u32) -> u32 {
    const NO_FIT: u32 = 1;
    fit.write(NO_FIT);
    mode(em * dpi_y / 96.0, measuring, params, target)
}
unsafe extern "system" fn face_caret(this: This<Face>, target: *mut [i16; 3]) {
    target.write((*this).inner.font.caret());
}
pub unsafe fn ranges(font: &Font, room: u32, target: *mut (u32, u32), count: *mut u32) -> u32 {
    let ranges = font.ranges();
    count.write(ranges.len() as u32);
    ranges.iter().take(room as usize).enumerate().for_each(|(i, &(first, last))| target.cast::<[u32; 2]>().add(i).write([first, last]));
    if ranges.len() > room as usize { TOO_SMALL } else { OK }
}
unsafe extern "system" fn face_ranges(this: This<Face>, room: u32, target: *mut (u32, u32), count: *mut u32) -> u32 {
    ranges(&(*this).inner.font, room, target, count)
}
unsafe extern "system" fn face_fixed(this: This<Face>) -> i32 {
    (*this).inner.font.is_fixed().into()
}
unsafe extern "system" fn face_steps(this: This<Face>, count: u32, glyphs: *const u16, target: *mut i32, _sideways: i32) -> u32 {
    for i in 0..count as usize {
        target.add(i).write((*this).inner.font.step(glyphs.add(i).read()).0.into());
    }
    OK
}
unsafe extern "system" fn face_gdi_steps(this: This<Face>, em: f32, scale: f32, matrix: *const [f32; 6], _natural: i32, sideways: i32, count: u32,
    glyphs: *const u16, target: *mut i32) -> u32 {
    let Some(size) = gdi_size(em, scale, matrix) else { return INVALID };
    face_steps(this, count, glyphs, target, sideways);
    for i in 0..count as usize {
        target.add(i).write(snap(target.add(i).read(), size, (*this).inner.font.units()));
    }
    OK
}
/// Nur die alte Tabelle „kern“ zählt hier. Unsere Schriften haben die neue, die Programme selbst auswerten.
unsafe extern "system" fn face_kerning(_this: This<Face>, count: u32, _glyphs: *const u16, target: *mut i32) -> u32 {
    (0..count as usize).for_each(|i| target.add(i).write(0));
    OK
}
unsafe extern "system" fn face_has_kerning(_this: This<Face>) -> i32 {
    0
}
unsafe extern "system" fn face_vertical(_this: This<Face>, count: u32, glyphs: *const u16, target: *mut u16) -> u32 {
    core::ptr::copy(glyphs, target, count as usize);
    OK
}
unsafe extern "system" fn face_has_vertical(_this: This<Face>) -> i32 {
    0
}
unsafe extern "system" fn face_color(this: This<Face>) -> i32 {
    (*this).inner.font.has_images().into()
}
unsafe extern "system" fn face_palettes(_this: This<Face>) -> u32 {
    0
}
unsafe extern "system" fn face_palette_entries(_this: This<Face>) -> u32 {
    0
}
unsafe extern "system" fn face_palette(_this: This<Face>, _palette: u32, _first: u32, _count: u32, _target: *mut [f32; 4]) -> u32 {
    NO_COLOR
}

unsafe extern "system" fn face_reference(this: This<Face>, result: *mut *mut ()) -> u32 {
    Reference::of(&(*this).inner).give(result)
}
unsafe extern "system" fn face_panose(this: This<Face>, target: *mut [u8; 10]) {
    target.write((*this).inner.font.panose());
}
unsafe extern "system" fn face_weight(this: This<Face>) -> u32 {
    let face = &(*this).inner;
    if face.simulations & BOLD != 0 { 700 } else { face.font.style().0.into() }
}
unsafe extern "system" fn face_stretch(this: This<Face>) -> u32 {
    (*this).inner.font.style().1.into()
}
/// 0 = gerade, 1 = schräg gestellt, 2 = kursiv
unsafe extern "system" fn face_style(this: This<Face>) -> u32 {
    let face = &(*this).inner;
    if face.font.style().2 { 2 } else { (face.simulations & OBLIQUE != 0).into() }
}
unsafe extern "system" fn face_family_names(this: This<Face>, result: *mut *mut ()) -> u32 {
    Strings::family(&(*this).inner).give(result)
}
unsafe extern "system" fn face_names(this: This<Face>, result: *mut *mut ()) -> u32 {
    Strings::cut(&(*this).inner).give(result)
}
unsafe extern "system" fn face_strings(this: This<Face>, id: u32, result: *mut *mut (), exists: *mut i32) -> u32 {
    Strings::about(&(*this).inner, id, result, exists)
}
unsafe extern "system" fn face_has(this: This<Face>, code: u32) -> i32 {
    ((*this).inner.font.glyph(code) != 0).into()
}
unsafe extern "system" fn face_mode_3(this: This<Face>, em: f32, dpi_x: f32, dpi_y: f32, matrix: *const [f32; 6], sideways: i32, limit: u32, measuring: u32,
    params: *mut (), target: *mut u32, fit: *mut u32) -> u32 {
    face_mode_2(this, em, dpi_x, dpi_y, matrix, sideways, limit, measuring, params, target, fit)
}
/// Alles liegt schon auf diesem PC.
unsafe extern "system" fn face_is_here(this: This<Face>, code: u32) -> i32 {
    face_has(this, code)
}
unsafe extern "system" fn face_glyph_is_here(this: This<Face>, glyph: u16) -> i32 {
    (glyph < (*this).inner.font.glyphs()).into()
}
unsafe extern "system" fn face_are_here(_this: This<Face>, _text: *const u16, _count: u32, _load: i32, all: *mut i32) -> u32 {
    all.write(1);
    OK
}
unsafe extern "system" fn face_glyphs_are_here(_this: This<Face>, _glyphs: *const u16, _count: u32, _load: i32, all: *mut i32) -> u32 {
    all.write(1);
    OK
}

/// DWRITE_GLYPH_IMAGE_FORMATS
const PNG: u32 = 0x10;
const OUTLINE: u32 = 1;
const COMPACT: u32 = 2;
/// DWRITE_GLYPH_IMAGE_DATA. Die Punkte zählen von der linken oberen Ecke des Bilds nach rechts und unten.
#[repr(C)]
#[derive(Default)]
pub struct ImageData {
    data: usize,
    length: u32,
    id: u32,
    size: u32,
    width: u32,
    height: u32,
    left: [i32; 2],
    right: [i32; 2],
    top: [i32; 2],
    bottom: [i32; 2],
}
unsafe extern "system" fn all_formats(this: This<Face>) -> u32 {
    let font = &(*this).inner.font;
    (if font.has_images() { PNG } else { 0 }) | if font.kind() == truetype::Kind::Compact { COMPACT } else { OUTLINE }
}
/// Zeichen aus einer Schrift mit Bildern, die selbst keins haben, sind wie bei Windows leer.
unsafe extern "system" fn image_formats(this: This<Face>, glyph: u16, first: u32, last: u32, formats: *mut u32) -> u32 {
    if formats.is_null() {
        return INVALID;
    }
    let font = &(*this).inner.font;
    formats.write(if font.has_images() { if font.has_image(glyph, first, last) { PNG } else { 0 } } else { all_formats(this) });
    OK
}
unsafe extern "system" fn image_data(this: This<Face>, glyph: u16, size: u32, format: u32, target: *mut ImageData, context: *mut *mut ()) -> u32 {
    if target.is_null() || context.is_null() {
        return INVALID;
    }
    context.write(core::ptr::null_mut());
    target.write(ImageData::default());
    let font = &(*this).inner.font;
    let Some(image) = (format == PNG).then(|| font.image(glyph, size)).flatten() else { return OK };
    let scaled = |value: u16| i32::from(value) * i32::from(image.size) / i32::from(font.units());
    let (metrics, step) = (font.metrics(), scaled(font.step(glyph).0));
    let (x, y) = (-image.left, image.height as i32 + image.bottom);
    target.write(ImageData { data: image.data.as_ptr() as usize, length: image.data.len() as u32,
        // Die Stelle in der Datei, damit ist es innerhalb der Schrift eindeutig.
        id: (image.data.as_ptr() as usize).wrapping_sub((*this).inner._data.as_ptr() as usize) as u32,
        size: image.size.into(), width: image.width, height: image.height, left: [x, y], right: [x + step, y],
        top: [x + step / 2, y - scaled(metrics.ascent)], bottom: [x + step / 2, y + scaled(metrics.descent)] });
    OK
}
/// Das Bild steht in der Datei und lebt so lange wie die Schrift.
unsafe extern "system" fn image_done(_this: This<Face>, _context: *mut ()) {}
