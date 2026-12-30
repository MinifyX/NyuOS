// SPDX-License-Identifier: GPL-2.0-or-later
//! Aus Zeichen werden Bilder: `IDWriteGlyphRunAnalysis`, dazu die Vorgaben der Glättung
use crate::face::{Face, Run, BOLD, OBLIQUE, SLANT, WIDER};
use com::{kind, object::{Ref, This}};
use alloc::vec::Vec;
use com::{guid, Guid, INVALID, OK};
use truetype::paint::{ceil, floor, Shape};

const PARAMS: Guid = guid(0x2f0d_a53a, 0x2add, 0x47cd, [0x82, 0xee, 0xd9, 0xec, 0x34, 0x68, 0x8e, 0x75]);
const PARAMS_1: Guid = guid(0x9441_3cf4, 0xa6fc, 0x4248, [0x8b, 0x50, 0x66, 0x74, 0x34, 0x8f, 0xca, 0xd3]);
const PARAMS_2: Guid = guid(0xf9d7_11c3, 0x9777, 0x40ae, [0x87, 0xe8, 0x3e, 0x5a, 0xf9, 0xbf, 0x09, 0x48]);
const ANALYSIS: Guid = guid(0x7d97_dbf7, 0xe085, 0x42d4, [0x81, 0xe3, 0x6a, 0x88, 0x3b, 0xde, 0xd1, 0x18]);

pub struct Params {
    pub gamma: f32,
    pub contrast: f32,
    pub gray_contrast: f32,
    pub level: f32,
    /// 0 = keine Farbstreifen, 1 = rot links, 2 = blau links
    pub geometry: u32,
    pub mode: u32,
    pub fit: u32,
}
impl Default for Params {
    fn default() -> Self {
        Params { gamma: 1.8, contrast: 0.5, gray_contrast: 1.0, level: 1.0, geometry: 1, mode: 0, fit: 0 }
    }
}
const PARAMS_3: Guid = guid(0xb792_4baa, 0x391b, 0x412a, [0x8c, 0x5c, 0xe4, 0x4c, 0xc2, 0xd8, 0x67, 0xdc]);
kind!(Params, [PARAMS, PARAMS_1, PARAMS_2, PARAMS_3], 11, [params_gamma, params_contrast, params_level, params_geometry, params_mode, params_gray, params_fit, params_mode]);
unsafe extern "system" fn params_gamma(this: This<Params>) -> f32 {
    (*this).inner.gamma
}
unsafe extern "system" fn params_contrast(this: This<Params>) -> f32 {
    (*this).inner.contrast
}
unsafe extern "system" fn params_level(this: This<Params>) -> f32 {
    (*this).inner.level
}
unsafe extern "system" fn params_geometry(this: This<Params>) -> u32 {
    (*this).inner.geometry
}
unsafe extern "system" fn params_mode(this: This<Params>) -> u32 {
    (*this).inner.mode
}
unsafe extern "system" fn params_gray(this: This<Params>) -> f32 {
    (*this).inner.gray_contrast
}
unsafe extern "system" fn params_fit(this: This<Params>) -> u32 {
    (*this).inner.fit
}

/// Ein Byte je Punkt oder drei für Rot, Grün und Blau
const ONE: u32 = 0;
const THREE: u32 = 1;
#[repr(C)]
#[derive(Clone, Copy, PartialEq, Default)]
pub struct Rect {
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
}
pub struct Picture {
    kind: u32,
    area: Rect,
    bytes: Vec<u8>,
}
kind!(Picture, [ANALYSIS], 6, [picture_bounds, picture_copy, picture_blend]);

/// Wie das Bild werden soll
pub struct Wish {
    pub scale: f32,
    pub matrix: Option<[f32; 6]>,
    pub mode: u32,
    pub gray: bool,
    pub origin: (f32, f32),
}
impl Picture {
    /// Wo das Bild liegt (links, oben, rechts, unten), wie viele Bytes ein Bildpunkt hat und die Deckung
    pub fn parts(&self) -> ([i32; 4], usize, &[u8]) {
        ([self.area.left, self.area.top, self.area.right, self.area.bottom], if self.kind == THREE { 3 } else { 1 }, &self.bytes)
    }
    pub unsafe fn new(run: &Run, wish: &Wish) -> Result<Ref<Picture>, u32> {
        const ALIASED: u32 = 1;
        let Some(face) = Ref::<Face>::known(run.face) else { return Err(INVALID) };
        if !matches!(wish.mode, 1..=5) || run.count > 0 && run.glyphs.is_null() || !(0.0..1e5).contains(&run.size) {
            return Err(INVALID);
        }
        if run.sideways != 0 {
            return Err(com::NOT_IMPLEMENTED);
        }
        let kind = if wish.mode == ALIASED || wish.gray { ONE } else { THREE };
        // Ohne Glättung zählt nur die Mitte jedes Bildpunkts. Dafür zeichnen wir feiner und nehmen den mittleren Teil.
        const PARTS: usize = 9;
        let fine = if wish.mode == ALIASED { PARTS as f32 } else { 1.0 };
        let wide = if kind == THREE { 3.0 } else { fine };
        let [a, b, c, d, e, f] = wish.matrix.unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let size = run.size / f32::from(face.font.units()) * wish.scale;
        let slant = if face.simulations & OBLIQUE != 0 { SLANT } else { 0.0 };
        let mut shape = Shape::new([0.0; 6]);
        for (glyph, x, y) in run.places(&face.font) {
            for i in 0..if face.simulations & BOLD != 0 { 3 } else { 1 } {
                let x = (wish.origin.0 + x + i as f32 * run.size * WIDER / 2.0) * wish.scale;
                let y = (wish.origin.1 + y) * wish.scale;
                let (mut left, mut top) = (x * a + y * c + e, x * b + y * d + f);
                // Ohne Glättung steht jedes Zeichen auf einem ganzen Bildpunkt.
                if wish.mode == ALIASED {
                    (left, top) = (floor(left + 0.5), floor(top + 0.5));
                }
                shape.matrix = [size * a * wide, size * b * fine, size * (slant * a - c) * wide, size * (slant * b - d) * fine, left * wide, top * fine];
                face.font.outline(glyph, &mut shape);
            }
        }
        let empty = Picture { kind, area: Rect::default(), bytes: Vec::new() };
        let Some([left, top, right, bottom]) = shape.bounds() else { return Ok(Ref::new(empty)) };
        // Das Verteilen auf die Nachbarn braucht links und rechts einen Punkt mehr.
        let more = if kind == THREE { 1 } else { 0 };
        let area = Rect { left: floor(left / wide) as i32 - more, top: floor(top / fine) as i32, right: ceil(right / wide) as i32 + more, bottom: ceil(bottom / fine) as i32 };
        let (width, height) = ((area.right - area.left) as usize * wide as usize, (area.bottom - area.top) as usize * fine as usize);
        let parts = shape.fill(area.left * wide as i32, area.top * fine as i32, width, height).ok_or(INVALID)?;
        if wish.mode == ALIASED {
            let (area, bytes) = hard(&parts, area, width, height, PARTS);
            return Ok(Ref::new(Picture { kind, area, bytes }));
        }
        let byte = |part: f32| (part * 255.0 + 0.5) as u8;
        let bytes = match kind {
            ONE => parts.iter().map(|&part| byte(part)).collect(),
            _ => parts.chunks_exact(width.max(1)).flat_map(|line| {
                // Damit die Farben nicht auffallen, bekommt jeder Streifen etwas von zwei Nachbarn auf jeder Seite.
                (0..width).map(move |x| {
                    let at = |by: isize| x.checked_add_signed(by).and_then(|x| line.get(x)).copied().unwrap_or(0.0);
                    byte((3.0 * at(0) + 2.0 * (at(-1) + at(1)) + at(-2) + at(2)) / 9.0)
                })
            }).collect(),
        };
        Ok(Ref::new(Picture { kind, area, bytes }))
    }
}
/// Harte Kanten: Ein Bildpunkt ist an, wenn seine Mitte in der Form liegt. Striche, die so dünn sind, dass sie keine Mitte treffen, bekommen den Punkt,
/// in dem sie liegen. `parts` ist auf jeder Seite `fine`-mal so fein. Übrig bleibt nur die Fläche, auf der etwas zu sehen ist.
fn hard(parts: &[f32], area: Rect, width: usize, height: usize, fine: usize) -> (Rect, Vec<u8>) {
    let (columns, rows) = (width / fine, height / fine);
    let mut bytes = alloc::vec![0u8; columns * rows];
    let mut line = |count: usize, is_on: &dyn Fn(usize) -> bool, place: &dyn Fn(usize) -> usize| {
        let mut at = 0;
        while at < count {
            let end = (at..count).find(|&next| is_on(next) != is_on(at)).unwrap_or(count);
            if is_on(at) {
                // Die Mitten liegen bei fine / 2, fine / 2 + fine und so weiter.
                let (first, after) = ((at + fine / 2) / fine, (end + fine / 2) / fine);
                (first..after).for_each(|pixel| bytes[place(pixel)] = 255);
                if first == after {
                    bytes[place((at + end) / 2 / fine)] = 255;
                }
            }
            at = end;
        }
    };
    for y in 0..rows {
        line(width, &|x| parts[(y * fine + fine / 2) * width + x] >= 0.5, &|x| y * columns + x);
    }
    for x in 0..columns {
        line(height, &|y| parts[y * width + x * fine + fine / 2] >= 0.5, &|y| y * columns + x);
    }
    let is_row = |y: &usize| bytes[y * columns..(y + 1) * columns].contains(&255);
    let is_column = |x: &usize| (0..rows).any(|y| bytes[y * columns + x] != 0);
    let (Some(top), Some(bottom), Some(left), Some(right)) = ((0..rows).find(is_row), (0..rows).rfind(is_row), (0..columns).find(is_column), (0..columns).rfind(is_column)) else {
        return (Rect::default(), Vec::new());
    };
    let kept = (top..=bottom).flat_map(|y| bytes[y * columns + left..=y * columns + right].iter().copied()).collect();
    (Rect { left: area.left + left as i32, top: area.top + top as i32, right: area.left + right as i32 + 1, bottom: area.top + bottom as i32 + 1 }, kept)
}
unsafe extern "system" fn picture_bounds(this: This<Picture>, kind: u32, area: *mut Rect) -> u32 {
    if kind > THREE {
        return INVALID;
    }
    let picture = &(*this).inner;
    area.write(if kind == picture.kind { picture.area } else { Rect::default() });
    OK
}
unsafe extern "system" fn picture_copy(this: This<Picture>, kind: u32, area: *const Rect, target: *mut u8, size: u32) -> u32 {
    let (picture, wanted) = (&(*this).inner, area.read());
    let each = if kind == THREE { 3 } else { 1 };
    let sides = (wanted.right.checked_sub(wanted.left), wanted.bottom.checked_sub(wanted.top));
    let (Some(width @ 0..), Some(height @ 0..)) = sides else { return INVALID };
    let length = (width as usize).checked_mul(height as usize).and_then(|count| count.checked_mul(each));
    let Some(length) = length else { return INVALID };
    if kind > THREE {
        return INVALID;
    }
    if (size as usize) < length {
        return crate::face::TOO_SMALL;
    }
    if length == 0 {
        return OK;
    }
    let target = core::slice::from_raw_parts_mut(target, length);
    target.fill(0);
    let own = picture.area;
    let (left, right) = (wanted.left.max(own.left), wanted.right.min(own.right));
    if kind != picture.kind || left >= right {
        return OK;
    }
    let row = (own.right - own.left) as usize * each;
    let count = (right - left) as usize * each;
    for y in wanted.top.max(own.top)..wanted.bottom.min(own.bottom) {
        let from = (y - own.top) as usize * row + (left - own.left) as usize * each;
        let to = ((y - wanted.top) as usize * width as usize + (left - wanted.left) as usize) * each;
        target[to..to + count].copy_from_slice(&picture.bytes[from..from + count]);
    }
    OK
}
unsafe extern "system" fn picture_blend(_this: This<Picture>, params: *mut (), gamma: *mut f32, contrast: *mut f32, level: *mut f32) -> u32 {
    if params.is_null() {
        return INVALID;
    }
    for (number, target) in [(3, gamma), (4, contrast), (5, level)] {
        target.write(com::method::<unsafe extern "system" fn(*mut ()) -> f32>(params as u64, number)(params));
    }
    OK
}
