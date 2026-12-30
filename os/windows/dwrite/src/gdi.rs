// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Brücke zu GDI: Schriften von dort finden (`IDWriteGdiInterop`) und Text in ein Bild malen, das GDI weiterverwendet (`IDWriteBitmapRenderTarget`)
use crate::{face::{Face, Run}, factory::Factory, fonts::{Choice, Collection, FontObject}, picture::{Picture, Wish}};
use client::Mutex;
use com::{guid, kind, object::{Ref, This}, Guid, INVALID, OK};
use core::ptr::null_mut;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut *mut u32, section: u64, offset: u32) -> u64;
    fn GetTextFaceW(dc: u64, count: i32, name: *mut u16) -> i32;
    fn GetTextMetricsW(dc: u64, metrics: *mut [i32; 15]) -> i32;
}
const INTEROP: Guid = guid(0x1edd_9491, 0x9853, 0x4299, [0x89, 0x8f, 0x64, 0x32, 0x98, 0x3b, 0x6f, 0x3a]);
const SHEET: Guid = guid(0x5e5a_32a3, 0x8dff, 0x4773, [0x9f, 0xf6, 0x06, 0x96, 0xea, 0xb7, 0x72, 0x67]);
const SHEET_1: Guid = guid(0x791e_8298, 0x3ef3, 0x4230, [0x98, 0x80, 0xc9, 0xbd, 0xec, 0xc4, 0x20, 0x64]);
const NO_FONT: u32 = 0x8898_5002;

pub struct Interop(pub Ref<Collection>);
kind!(Interop, [INTEROP], 8, [font_of, back, face_back, face_of, sheet]);
/// LOGFONTW
#[repr(C)]
#[derive(Clone, Copy)]
pub struct LogFont {
    height: i32,
    width: i32,
    tilt: [i32; 2],
    weight: i32,
    italic: u8,
    marks: [u8; 7],
    name: [u16; 32],
}
impl Interop {
    unsafe fn font(&self, name: &[u16], weight: u32, italic: bool) -> Option<Ref<FontObject>> {
        const ITALIC: u32 = 2;
        let family = self.0.family(name)?;
        Some(self.0.font_of(family, (if weight == 0 { 400 } else { weight.min(999) }, 5, if italic { ITALIC } else { 0 })))
    }
}
unsafe extern "system" fn font_of(this: This<Interop>, wanted: *const LogFont, result: *mut *mut ()) -> u32 {
    if wanted.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let wanted = *wanted;
    let length = wanted.name.iter().position(|&c| c == 0).unwrap_or(32);
    (*this).inner.font(&wanted.name[..length], wanted.weight.max(0) as u32, wanted.italic != 0).map_or(NO_FONT, |font| font.give(result))
}
unsafe fn describe(name: &[u16], weight: u32, italic: bool, target: *mut LogFont) {
    const ANY_CHARSET: u8 = 1;
    let mut font = LogFont { height: 0, width: 0, tilt: [0; 2], weight: weight as i32, italic: italic.into(), marks: [0, 0, ANY_CHARSET, 0, 0, 0, 0], name: [0; 32] };
    let length = name.len().min(31);
    font.name[..length].copy_from_slice(&name[..length]);
    target.write(font);
}
unsafe extern "system" fn back(this: This<Interop>, font: *mut (), target: *mut LogFont, is_system: *mut i32) -> u32 {
    if target.is_null() || is_system.is_null() {
        return INVALID;
    }
    is_system.write(0);
    let Some(font) = Ref::<FontObject>::known(font) else { return INVALID };
    describe(font.family_name(), font.weight(), font.is_italic(), target);
    is_system.write(font.is_in(&(*this).inner.0).into());
    OK
}
unsafe extern "system" fn face_back(_this: This<Interop>, face: *mut (), target: *mut LogFont) -> u32 {
    let Some(face) = Ref::<Face>::known(face) else { return INVALID };
    if target.is_null() {
        return INVALID;
    }
    let (weight, _, italic) = face.font.style();
    let names = [21, 16, 1].iter().map(|&number| face.font.names(number)).find(|names| !names.is_empty()).unwrap_or_default();
    let weight = if face.simulations & crate::face::BOLD != 0 { 700 } else { weight };
    describe(names.first().map_or(&[], |name| &name.1), weight.into(), italic || face.simulations & crate::face::OBLIQUE != 0, target);
    OK
}
/// Die Schrift, die gerade in einem Gerätekontext gewählt ist
unsafe extern "system" fn face_of(this: This<Interop>, dc: nt::Word, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let (mut name, mut sizes) = ([0u16; 64], [0i32; 15]);
    let length = GetTextFaceW(dc as u64, 64, name.as_mut_ptr());
    if length < 1 || GetTextMetricsW(dc as u64, &mut sizes) == 0 {
        return com::FAILED;
    }
    // TEXTMETRICW: Stärke an achter Stelle, „kursiv“ nach elf Zahlen und vier Zeichen
    let (weight, italic) = (sizes[7].max(0) as u32, sizes[13] & 0xff != 0);
    match (*this).inner.font(&name[..length as usize - 1], weight, italic) {
        Some(font) => match font.open() {
            Ok(face) => face.give(result),
            Err(status) => status,
        },
        None => NO_FONT,
    }
}

/// Bildpunkte in einem Gerätekontext
struct Canvas {
    dc: u64,
    bitmap: u64,
    data: *mut u32,
    width: u32,
    height: u32,
}
unsafe impl Send for Canvas {}
impl Canvas {
    unsafe fn new(width: u32, height: u32) -> Option<Canvas> {
        const LARGEST: u32 = 0x7fff;
        if width > LARGEST || height > LARGEST {
            return None;
        }
        let mut data = null_mut();
        // Von oben nach unten, 32 Bit
        let info = [40, width.max(1), height.max(1).wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
        let (dc, bitmap) = (CreateCompatibleDC(0), CreateDIBSection(0, &info, 0, &mut data, 0, 0));
        let canvas = Canvas { dc, bitmap, data, width, height };
        if dc == 0 || bitmap == 0 || data.is_null() {
            return None;
        }
        SelectObject(dc, bitmap);
        Some(canvas)
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            DeleteObject(self.bitmap);
        }
    }
}
struct Work {
    canvas: Canvas,
    scale: f32,
    matrix: [f32; 6],
    smoothing: u32,
}
pub struct Sheet(Mutex<Work>);
kind!(Sheet, [SHEET, SHEET_1], 13, [draw, dc, scale, set_scale, matrix, set_matrix, size, resize, smoothing, set_smoothing]);
unsafe extern "system" fn sheet(_this: This<Interop>, _dc: nt::Word, width: u32, height: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let Some(canvas) = Canvas::new(width, height) else { return INVALID };
    Ref::new(Sheet(Mutex::new(Work { canvas, scale: 1.0, matrix: SAME, smoothing: 0 }))).give(result)
}
/// Mischt eine Farbe über einen Bildpunkt. Beides liegt als Blau, Grün, Rot im Speicher.
fn blend(old: u32, color: u32, parts: [u8; 3]) -> u32 {
    let mut new = old & 0xff00_0000;
    for (i, part) in parts.into_iter().enumerate() {
        // Die Streifen gehen von Rot nach Blau, und auch in COLORREF steht Rot unten.
        let place = 16 - 8 * i;
        let (from, to, part) = (old >> place & 0xff, color >> (8 * i) & 0xff, u32::from(part));
        new |= (from * (255 - part) + to * part + 127) / 255 << place;
    }
    new
}
unsafe extern "system" fn draw(this: This<Sheet>, x: f32, y: f32, measuring: u32, run: *const Run, params: *mut (), color: u32, area: *mut [i32; 4]) -> u32 {
    if run.is_null() || params.is_null() {
        return INVALID;
    }
    let own = &(*this).inner;
    let work = own.0.lock();
    let number = |method| com::method::<unsafe extern "system" fn(*mut ()) -> u32>(params as u64, method)(params);
    let (geometry, wanted) = (number(6), number(7));
    let gray = work.smoothing == 1 || geometry == 0;
    let mode = match wanted { 1..=5 => wanted, _ => [5, 2, 3][measuring.min(2) as usize] };
    let picture = match Picture::new(&*run, &Wish { scale: work.scale, matrix: Some(work.matrix), mode, gray, origin: (x, y) }) {
        Ok(picture) => picture,
        Err(status) => return status,
    };
    let (own_area, each, bytes) = picture.parts();
    let [left, top, right, bottom] = own_area;
    if !area.is_null() {
        area.write(own_area);
    }
    let canvas = &work.canvas;
    let row = (right - left).max(0) as usize;
    for y in top.max(0)..bottom.min(canvas.height as i32) {
        for x in left.max(0)..right.min(canvas.width as i32) {
            let at = ((y - top) as usize * row + (x - left) as usize) * each;
            let mut parts = if each == 3 { [bytes[at], bytes[at + 1], bytes[at + 2]] } else { [bytes[at]; 3] };
            if geometry == 2 {
                parts.reverse();
            }
            if parts != [0; 3] {
                let pixel = canvas.data.add(y as usize * canvas.width as usize + x as usize);
                pixel.write(blend(pixel.read(), color, parts));
            }
        }
    }
    OK
}
unsafe extern "system" fn dc(this: This<Sheet>) -> nt::Word {
    (*this).inner.0.lock().canvas.dc as nt::Word
}
unsafe extern "system" fn scale(this: This<Sheet>) -> f32 {
    (*this).inner.0.lock().scale
}
unsafe extern "system" fn set_scale(this: This<Sheet>, value: f32) -> u32 {
    if !(value > 0.0 && value.is_finite()) {
        return INVALID;
    }
    (*this).inner.0.lock().scale = value;
    OK
}
const SAME: [f32; 6] = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
unsafe extern "system" fn matrix(this: This<Sheet>, result: *mut [f32; 6]) -> u32 {
    result.write((*this).inner.0.lock().matrix);
    OK
}
unsafe extern "system" fn set_matrix(this: This<Sheet>, value: *const [f32; 6]) -> u32 {
    (*this).inner.0.lock().matrix = value.as_ref().copied().unwrap_or(SAME);
    OK
}
unsafe extern "system" fn size(this: This<Sheet>, result: *mut [i32; 2]) -> u32 {
    let own = &(*this).inner;
    let work = own.0.lock();
    result.write([work.canvas.width as i32, work.canvas.height as i32]);
    OK
}
unsafe extern "system" fn resize(this: This<Sheet>, width: u32, height: u32) -> u32 {
    let own = &(*this).inner;
    let mut work = own.0.lock();
    let Some(new) = Canvas::new(width, height) else { return INVALID };
    work.canvas = new;
    OK
}
unsafe extern "system" fn smoothing(this: This<Sheet>) -> u32 {
    (*this).inner.0.lock().smoothing
}
unsafe extern "system" fn set_smoothing(this: This<Sheet>, value: u32) -> u32 {
    if value > 1 {
        return INVALID;
    }
    (*this).inner.0.lock().smoothing = value;
    OK
}
pub unsafe fn interop(factory: &Factory, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    Ref::new(Interop(factory.fonts(false))).give(result)
}
