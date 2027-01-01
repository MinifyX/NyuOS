// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine große Schriftdatei stückweise lesen: Nur die Verzeichnisse bleiben im Speicher, jedes Zeichen kommt einzeln von der Platte.
use crate::{color, glyf, i16_at, map::Map, u16_at, u32_at, Pen};
use alloc::vec::Vec;

/// Liest `length` Bytes ab einer Stelle der Datei. `None`: So viele gibt es dort nicht.
pub type Read<'a> = &'a mut dyn FnMut(u64, usize) -> Option<Vec<u8>>;

/// Größere Verzeichnisse und Zeichen hat keine Schrift, die wir so lesen.
const LARGEST_TABLE: usize = 1 << 20;
const LARGEST_GLYPH: usize = 1 << 16;
const LARGEST_IMAGE: usize = 1 << 20;

pub struct Pieces {
    map: Vec<u8>,
    loca: Vec<u8>,
    glyf: u64,
    glyphs: usize,
    units: i32,
    long: bool,
    /// Bunte Zeichen: gemalt für diese Größe, Anfang in der Datei, Verzeichnis
    images: Vec<(i32, u64, Vec<u8>)>,
}
/// Ein Zeichen als PNG, Maße in Punkten bei dieser Schriftgröße
pub struct Painted {
    pub png: Vec<u8>,
    pub size: i32,
    pub left: i32,
    pub bottom: i32,
}

impl Pieces {
    pub fn open(read: Read) -> Option<Pieces> {
        let start = read(0, 12).filter(|start| crate::count(start) == Some(1))?;
        let list = read(12, 16 * u16_at(&start, 4))?;
        let place = |name: &[u8; 4]| list.chunks_exact(16).find(|entry| entry.starts_with(name)).map(|entry| (u32_at(entry, 8) as u64, u32_at(entry, 12)));
        let mut table = |name| place(name).filter(|place| place.1 <= LARGEST_TABLE).and_then(|(start, length)| read(start, length));
        let (head, most, map, loca) = (table(b"head")?, table(b"maxp")?, table(b"cmap")?, table(b"loca")?);
        let glyphs = u16_at(&most, 4);
        let mut images = Vec::new();
        if let Some((start, _)) = place(b"sbix") {
            let sizes = u32_at(&read(start, 8)?, 4).min(16);
            let list = read(start + 8, 4 * sizes)?;
            for at in 0..sizes {
                let part = start + u32_at(&list, 4 * at) as u64;
                let places = read(part, 4 + 4 * (glyphs + 1))?;
                images.push((u16_at(&places, 0) as i32, part, places));
            }
        }
        images.retain(|one| one.0 > 0);
        Some(Pieces { map, loca, glyf: place(b"glyf")?.0, glyphs, units: (u16_at(&head, 18) as i32).max(1), long: u16_at(&head, 50) != 0, images })
    }
    pub fn units(&self) -> i32 {
        self.units
    }
    pub fn glyph(&self, code: u32) -> u16 {
        Map::new(&self.map).get(code)
    }
    fn data(&self, glyph: u16, read: Read) -> Option<Vec<u8>> {
        let number = usize::from(glyph);
        let place = |number: usize| if self.long { u32_at(&self.loca, 4 * number) } else { 2 * u16_at(&self.loca, 2 * number) };
        let (start, end) = (place(number), place(number + 1));
        let length = end.checked_sub(start).filter(|length| number < self.glyphs && (10..=LARGEST_GLYPH).contains(length))?;
        read(self.glyf + start as u64, length)
    }
    /// Zeichnet ein Zeichen, das nicht aus anderen zusammengesetzt ist.
    pub fn outline(&self, glyph: u16, read: Read, pen: &mut dyn Pen) -> bool {
        self.data(glyph, read).is_some_and(|data| glyf::plain(&data, pen))
    }
    /// Das kleinste Bild, das für diese Größe reicht, sonst das größte
    pub fn image(&self, glyph: u16, size: i32, read: Read) -> Option<Painted> {
        let (own, start, places) = self.images.iter().min_by_key(|one| if one.0 >= size { (0, one.0) } else { (1, -one.0) })?;
        let mut wanted = usize::from(glyph);
        for _ in 0..color::DEEPEST {
            if wanted >= self.glyphs {
                return None;
            }
            let (first, last) = (u32_at(places, 4 + 4 * wanted), u32_at(places, 8 + 4 * wanted));
            let length = last.checked_sub(first).filter(|length| (9..=LARGEST_IMAGE).contains(length))?;
            let mut bytes = read(start + first as u64, length)?;
            match &bytes[4..8] {
                b"dupe" => wanted = u16_at(&bytes, 8),
                b"png " => {
                    let corner = self.data(glyph, read).map_or((0, 0), |data| (i16_at(&data, 2), i16_at(&data, 4)));
                    let (left, bottom) = (corner.0 * own / self.units + i16_at(&bytes, 0), corner.1 * own / self.units + i16_at(&bytes, 2));
                    return Some(Painted { png: bytes.split_off(8), size: *own, left, bottom });
                }
                _ => return None,
            }
        }
        None
    }
}
