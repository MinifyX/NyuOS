// SPDX-License-Identifier: GPL-2.0-or-later
//! Bunte Zeichen als fertige Bilder: die Tabelle „sbix“
use crate::{from, i16_at, u16_at, u32_at, Font};

/// Größer sind Bilder von Zeichen nicht.
const BIGGEST: usize = 2048;
/// Verweise auf ein anderes Zeichen, mehr ist ein Kreis.
pub const DEEPEST: usize = 4;

/// Ein Zeichen als PNG
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Image<'a> {
    pub data: &'a [u8],
    /// Für diese Schriftgröße ist es gemalt.
    pub size: u16,
    pub width: u32,
    pub height: u32,
    /// Vom Anfang des Zeichens auf der Grundlinie nach rechts und nach oben bis zur linken unteren Ecke
    pub left: i32,
    pub bottom: i32,
}

/// Alle Größen, die es gibt, mit ihrem Teil der Tabelle
fn sizes<'a>(table: &'a [u8]) -> impl Iterator<Item = (u16, &'a [u8])> + 'a {
    let count = u32_at(table, 4).min(256);
    (0..count).map(|at| from(table, u32_at(table, 8 + 4 * at))).filter(|part| part.len() > 4).map(|part| (u16_at(part, 0) as u16, part))
}
fn read<'a>(font: &Font<'a>, part: &'a [u8], size: u16, glyph: u16) -> Option<Image<'a>> {
    let (mut wanted, mut left) = (glyph, DEEPEST);
    let bytes = loop {
        if wanted >= font.glyphs() {
            return None;
        }
        let at = 4 + 4 * usize::from(wanted);
        let bytes = part.get(u32_at(part, at)..u32_at(part, at + 4))?;
        if bytes.get(4..8)? != b"dupe" {
            break bytes;
        }
        (wanted, left) = (u16_at(bytes, 8) as u16, left.checked_sub(1)?);
    };
    let data = bytes.get(8..)?;
    if &bytes[4..8] != b"png " || !data.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let (width, height) = (u32_at(data, 16), u32_at(data, 20));
    if !(1..=BIGGEST).contains(&width) || !(1..=BIGGEST).contains(&height) || size == 0 {
        return None;
    }
    // Gemessen wird von der Ecke des Umrisses aus, der dafür mit in der Datei steht.
    let corner = font.bounds(glyph).unwrap_or_default();
    let scaled = |value: i16| i32::from(value) * i32::from(size) / i32::from(font.units());
    Some(Image { data, size, width: width as u32, height: height as u32, left: scaled(corner[0]) + i16_at(bytes, 0), bottom: scaled(corner[1]) + i16_at(bytes, 2) })
}

impl<'a> Font<'a> {
    pub fn has_images(&self) -> bool {
        self.table(b"sbix").is_some()
    }
    /// Gibt es das Zeichen als Bild in einer Größe von `first` bis `last`?
    pub fn has_image(&self, glyph: u16, first: u32, last: u32) -> bool {
        let table = self.table(b"sbix").unwrap_or_default();
        sizes(table).any(|(size, part)| (first..=last).contains(&size.into()) && read(self, part, size, glyph).is_some())
    }
    /// Das kleinste Bild, das für diese Größe reicht, sonst das größte
    pub fn image(&self, glyph: u16, size: u32) -> Option<Image<'a>> {
        let table = self.table(b"sbix")?;
        let (size, part) = sizes(table).min_by_key(|&(own, _)| if u32::from(own) >= size { (0, own.into()) } else { (1, u32::MAX - u32::from(own)) })?;
        read(self, part, size, glyph)
    }
}
