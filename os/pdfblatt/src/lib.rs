// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet die Seiten einer PDF-Datei als Bild. Gedacht für die Vorschau: Alles Übliche ist zu sehen, und eine kaputte oder böse Datei
//! kostet höchstens Zeit und Speicher, die der Aufrufer begrenzt.
//!
//! Noch nicht dabei: Bilder in JBIG2 und JPEG 2000, Verläufe aus Dreiecken, die alten Zeichensätze für Chinesisch, Japanisch und Koreanisch, wenn
//! die Schrift nicht beiliegt, und Dateien, die sich nur mit einem Kennwort öffnen.
#![no_std]
extern crate alloc;
#[cfg(test)]
extern crate std;
mod cff;
mod cmap;
mod color;
mod fax;
mod file;
mod filter;
mod font;
mod function;
mod glyph;
mod image;
mod lock;
mod math;
mod names;
mod object;
mod page;
mod raster;
mod shade;
#[cfg(test)]
mod tests;
mod type1;

use alloc::{rc::Rc, vec::Vec};
use math::Matrix;
use object::{Dict, Object};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Fault {
    Broken,
    /// Geht nur mit einem Kennwort auf.
    Locked,
}
/// Eine geöffnete Datei
pub struct Paper<'a> {
    file: file::File<'a>,
    pages: Vec<Rc<Dict>>,
}
/// Eine gezeichnete Seite
pub struct Drawn {
    pub width: i32,
    pub height: i32,
    /// 0x00RRGGBB
    pub pixels: Vec<u32>,
    /// Es war keine Zeit mehr, darum fehlt etwas.
    pub cut: bool,
}
pub fn is_pdf(data: &[u8]) -> bool {
    data[..data.len().min(1024)].windows(5).any(|part| part == b"%PDF-")
}
impl<'a> Paper<'a> {
    pub fn open(data: &'a [u8]) -> Result<Self, Fault> {
        let file = file::File::open(data)?;
        let pages = file.pages();
        if pages.is_empty() { Err(Fault::Broken) } else { Ok(Paper { file, pages }) }
    }
    pub fn count(&self) -> usize {
        self.pages.len()
    }
    /// Links, unten, rechts, oben und die Drehung in Vierteln
    fn frame(&self, at: usize) -> ([f32; 4], usize) {
        let page = &self.pages[at];
        let read = |name: &str| {
            let all = self.file.numbers_of(page, name);
            let &[a, b, c, d] = all.get(..4)? else { return None };
            let sides = [a.min(c), b.min(d), a.max(c), b.max(d)];
            (sides[2] - sides[0] >= 1.0 && sides[3] - sides[1] >= 1.0 && sides.iter().all(|side| side.abs() < 1e6)).then_some(sides)
        };
        let whole = read("MediaBox").unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let seen = read("CropBox").map(|own| [own[0].max(whole[0]), own[1].max(whole[1]), own[2].min(whole[2]), own[3].min(whole[3])]);
        let seen = seen.filter(|own| own[2] - own[0] >= 1.0 && own[3] - own[1] >= 1.0).unwrap_or(whole);
        let turn = self.file.of(page, "Rotate").whole().unwrap_or(0).rem_euclid(360) / 90;
        (seen, turn as usize)
    }
    /// Breite und Höhe einer Seite in Punkten, 72 sind ein Zoll
    pub fn size(&self, at: usize) -> (f32, f32) {
        let ([left, bottom, right, top], turn) = self.frame(at);
        let unit = self.file.of(&self.pages[at], "UserUnit").number().unwrap_or(1.0).clamp(0.01, 1000.0);
        let (width, height) = ((right - left) * unit, (top - bottom) * unit);
        if turn % 2 == 1 { (height, width) } else { (width, height) }
    }
    /// Zeichnet eine Seite in dieser Größe. `go` fragt immer wieder, ob noch Zeit ist.
    pub fn draw(&self, at: usize, width: i32, height: i32, go: &mut dyn FnMut() -> bool) -> Option<Drawn> {
        if !(1..=8192).contains(&width) || !(1..=8192).contains(&height) {
            return None;
        }
        let ([left, bottom, right, top], turn) = self.frame(at);
        let (across, down) = (right - left, top - bottom);
        // Auf 1 mal 1 bringen, drehen, auf die Größe des Bilds bringen. Unten ist in der Datei 0.
        let unit = Matrix([1.0 / across, 0.0, 0.0, 1.0 / down, -left / across, -bottom / down]);
        let turned = match turn {
            0 => Matrix([1.0, 0.0, 0.0, -1.0, 0.0, 1.0]),
            1 => Matrix([0.0, 1.0, 1.0, 0.0, 0.0, 0.0]),
            2 => Matrix([-1.0, 0.0, 0.0, 1.0, 1.0, 0.0]),
            _ => Matrix([0.0, -1.0, -1.0, 0.0, 1.0, 1.0]),
        };
        let base = unit.then(turned).then(Matrix([width as f32, 0.0, 0.0, height as f32, 0.0, 0.0]));
        let mut painter = page::Painter::new(&self.file, width, height, base, go);
        painter.page(&self.pages[at]);
        let cut = painter.cut;
        let pixels = painter.sheet.pixels.into_iter().map(|pixel| pixel & 0xff_ffff).collect();
        Some(Drawn { width, height, pixels, cut })
    }
}
