// SPDX-License-Identifier: GPL-2.0-or-later
//! Womit Text gezeichnet wird: mit unseren Schriften oder mit einer, die das Programm aus einer Datei mitbringt.
use alloc::{string::String, sync::Arc, vec::Vec};
use base::text::from_utf16;
use grafik::{Font as Own, Path, NORMAL};
use truetype::{Font, Kind, Pen};

/// Ein Schnitt aus einer Datei. Sie bleibt im Speicher, solange jemand ihn benutzt.
#[derive(Clone)]
pub struct Cut {
    file: Arc<Vec<u8>>,
    index: u32,
    /// 1 fett, 2 kursiv
    pub style: i32,
}
impl Cut {
    /// Alle Schnitte der Datei mit dem Namen ihrer Familie. GDI+ kann nur Umrisse von TrueType, so ist es auch unter Windows.
    pub fn all(file: &[u8]) -> Vec<(String, Cut)> {
        const FAMILY: u16 = 1;
        const ENGLISH: u16 = 0x409;
        let count = truetype::count(file).unwrap_or(0).min(256);
        let file = Arc::new(file.to_vec());
        (0..count).filter_map(|index| {
            let font = Font::new(&file, index).filter(|font| font.kind() == Kind::TrueType && font.units() > 0)?;
            let names = font.names(FAMILY);
            let name = names.iter().min_by_key(|name| name.0 != ENGLISH)?;
            let (weight, _, italic) = font.style();
            Some((from_utf16(&name.1).collect(), Cut { file: file.clone(), index, style: i32::from(weight >= 600) | i32::from(italic) << 1 }))
        }).collect()
    }
    fn font(&self) -> Option<Font<'_>> {
        Font::new(&self.file, self.index)
    }
}
#[derive(Clone)]
pub enum Face {
    Own(&'static Own),
    /// `bold` und `slant`: Diesen Schnitt gibt es nicht, er entsteht aus dem gewöhnlichen.
    File { cut: Cut, bold: bool, slant: bool },
}
/// Setzt Umrisse der Schrift in Punkte um, 256 davon sind einer.
struct Tracer {
    path: Path,
    scale: f32,
    slant: bool,
    shift: i32,
}
impl Tracer {
    fn at(&self, (x, y): (f32, f32)) -> (i32, i32) {
        let x = if self.slant { x + y / 5.0 } else { x };
        ((x * self.scale) as i32 + self.shift, (-y * self.scale) as i32)
    }
}
impl Pen for Tracer {
    fn go(&mut self, x: f32, y: f32) {
        let (x, y) = self.at((x, y));
        self.path.go(x, y);
    }
    fn line(&mut self, x: f32, y: f32) {
        let (x, y) = self.at((x, y));
        self.path.line(x, y);
    }
    fn quad(&mut self, a: (f32, f32), end: (f32, f32)) {
        let (a, end) = (self.at(a), self.at(end));
        self.path.quad(a, end);
    }
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32)) {
        let (a, b, end) = (self.at(a), self.at(b), self.at(end));
        self.path.curve(a, b, end);
    }
    fn close(&mut self) {
        self.path.close();
    }
}
fn scaled(value: u32, size: i32, units: u16) -> i32 {
    ((i64::from(value) * i64::from(size) + i64::from(units) - 1) / i64::from(units)) as i32
}
impl Face {
    fn opened(&self) -> Option<Font<'_>> {
        if let Face::File { cut, .. } = self { cut.font() } else { None }
    }
    /// So viele Einheiten hat das Geviert.
    pub fn units(&self) -> i32 {
        self.opened().map_or(2048, |font| font.units().into())
    }
    pub fn ascent(&self, size: i32) -> i32 {
        match self {
            Face::Own(own) => own.ascent(size),
            _ => self.opened().map_or(0, |font| scaled(font.metrics().ascent.into(), size, font.units())),
        }
    }
    pub fn descent(&self, size: i32) -> i32 {
        match self {
            Face::Own(own) => own.descent(size),
            _ => self.opened().map_or(0, |font| scaled(font.metrics().descent.into(), size, font.units())),
        }
    }
    /// Abstand zweier Zeilen
    pub fn line(&self, size: i32) -> i32 {
        match self {
            Face::Own(own) => own.line(size),
            _ => self.opened().map_or(0, |font| {
                let all = font.metrics();
                scaled(u32::from(all.ascent) + u32::from(all.descent) + all.gap.max(0) as u32, size, font.units())
            }).max(1),
        }
    }
    /// Nummer des Zeichens in der Datei. Fehlt es dort, springt unsere Schrift ein.
    fn glyph(&self, c: char) -> Option<(Font<'_>, u16)> {
        let font = self.opened()?;
        // Schriften aus lauter Symbolen legen sie in einen eigenen Bereich.
        let code = u32::from(c);
        let glyph = match font.glyph(code) {
            0 if font.is_symbol() && code < 0x100 => font.glyph(0xf000 + code),
            glyph => glyph,
        };
        (glyph != 0).then_some((font, glyph))
    }
    pub fn advance(&self, c: char, size: i32) -> i32 {
        match (self, self.glyph(c)) {
            (Face::Own(own), _) => own.advance(c, size),
            (_, Some((font, glyph))) => (i64::from(font.step(glyph).0) * i64::from(size) + i64::from(font.units()) / 2).div_euclid(font.units().into()) as i32,
            _ => NORMAL.advance(c, size),
        }
    }
    pub fn outline(&self, c: char, size: i32, slant: bool) -> Path {
        let (Face::File { bold, slant: made, .. }, Some((font, glyph))) = (self, self.glyph(c)) else {
            return if let Face::Own(own) = self { own.outline(c, size, slant) } else { NORMAL.outline(c, size, slant) };
        };
        let mut pen = Tracer { path: Path::default(), scale: size as f32 * 256.0 / f32::from(font.units()), slant: *made, shift: 0 };
        font.outline(glyph, &mut pen);
        if *bold {
            // Ein Stück daneben noch einmal, das macht die Striche dicker.
            pen.shift = (size * 256 / 24).max(64);
            font.outline(glyph, &mut pen);
        }
        pen.path
    }
}
