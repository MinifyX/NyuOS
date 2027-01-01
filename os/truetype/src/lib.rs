// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest Schriftdateien (TrueType und OpenType) und macht aus Zeichen geglättete Bilder. Die Dateien kommen auch aus dem Internet, deshalb
//! gilt nichts darin als wahr: Jede Stelle wird geprüft, Verschachtelung und Menge sind begrenzt. Fehlt etwas, bleibt es leer.
#![no_std]
#![forbid(unsafe_code)]
extern crate alloc;

mod color;
mod glyf;
pub mod layout;
pub mod map;
pub mod paint;
pub mod pieces;

use alloc::vec::Vec;
pub use color::Image;

/// Nimmt einen Umriss entgegen. Einheiten der Schrift, y zeigt nach oben.
pub trait Pen {
    fn go(&mut self, x: f32, y: f32);
    fn line(&mut self, x: f32, y: f32);
    fn quad(&mut self, a: (f32, f32), end: (f32, f32));
    fn curve(&mut self, a: (f32, f32), b: (f32, f32), end: (f32, f32));
    fn close(&mut self);
}

fn u8_at(data: &[u8], at: usize) -> usize {
    data.get(at).copied().unwrap_or(0).into()
}
fn u16_at(data: &[u8], at: usize) -> usize {
    match data.get(at..).and_then(|rest| rest.first_chunk()) {
        Some(&bytes) => u16::from_be_bytes(bytes).into(),
        None => 0,
    }
}
fn i16_at(data: &[u8], at: usize) -> i32 {
    (u16_at(data, at) as u16 as i16).into()
}
fn u32_at(data: &[u8], at: usize) -> usize {
    match data.get(at..).and_then(|rest| rest.first_chunk()) {
        Some(&bytes) => u32::from_be_bytes(bytes) as usize,
        None => 0,
    }
}
/// Alles ab `at`, dahinter ist nichts.
fn from(data: &[u8], at: usize) -> &[u8] {
    data.get(at..).unwrap_or(&[])
}

/// So viele Schriften stehen in der Datei. `None`: keine Schrift, die wir kennen
pub fn count(data: &[u8]) -> Option<u32> {
    match data.first_chunk()? {
        b"ttcf" => Some(u32_at(data, 8) as u32).filter(|&count| count > 0 && data.len() / 4 > count as usize),
        [0, 1, 0, 0] | b"true" | b"OTTO" => Some(1),
        _ => None,
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    TrueType,
    /// Umrisse in einer Tabelle „CFF “
    Compact,
}

/// Eine Schrift aus einer Datei
#[derive(Clone, Copy)]
pub struct Font<'a> {
    data: &'a [u8],
    /// Verzeichnis der Tabellen
    list: &'a [u8],
    head: &'a [u8],
    hhea: &'a [u8],
    hmtx: &'a [u8],
    loca: &'a [u8],
    glyf: &'a [u8],
    map: map::Map<'a>,
    glyphs: u16,
}

/// Maße der ganzen Schrift in ihren eigenen Einheiten
#[derive(Clone, Copy, Default, Debug)]
pub struct Metrics {
    pub units: u16,
    pub ascent: u16,
    pub descent: u16,
    pub gap: i16,
    pub capital: u16,
    pub small: u16,
    pub underline: (i16, u16),
    pub strike: (i16, u16),
    /// Kleinster Kasten um alle Zeichen: links, unten, rechts, oben
    pub around: [i16; 4],
    /// Tief- und Hochgestelltes: Breite, Höhe, Versatz nach rechts und nach oben oder unten
    pub sub: [i16; 4],
    pub sup: [i16; 4],
    pub typographic: [i16; 3],
    pub is_typographic: bool,
}

impl<'a> Font<'a> {
    pub fn new(data: &'a [u8], index: u32) -> Option<Font<'a>> {
        if index >= count(data)? {
            return None;
        }
        let start = if data.starts_with(b"ttcf") { u32_at(data, 12 + 4 * index as usize) } else { 0 };
        let head = from(data, start);
        let tables = u16_at(head, 4);
        let mut font = Font { data, list: head.get(12..12 + 16 * tables)?, head: &[], hhea: &[], hmtx: &[], loca: &[], glyf: &[],
            map: map::Map::default(), glyphs: 0 };
        let table = |name| font.table(name).unwrap_or_default();
        let [head, hhea, hmtx, loca, glyf, cmap, maxp] = [b"head", b"hhea", b"hmtx", b"loca", b"glyf", b"cmap", b"maxp"].map(table);
        (font.head, font.hhea, font.hmtx, font.loca, font.glyf) = (head, hhea, hmtx, loca, glyf);
        font.map = map::Map::new(cmap);
        font.glyphs = u16_at(maxp, 4) as u16;
        (font.glyphs > 0 && font.head.len() >= 54).then_some(font)
    }
    pub fn table(&self, name: &[u8; 4]) -> Option<&'a [u8]> {
        let entry = self.list.chunks_exact(16).find(|entry| entry.starts_with(name))?;
        let start = u32_at(entry, 8);
        self.data.get(start..start.checked_add(u32_at(entry, 12))?)
    }
    pub fn kind(&self) -> Kind {
        if self.glyf.is_empty() && self.table(b"CFF ").is_some() { Kind::Compact } else { Kind::TrueType }
    }
    /// Anzahl der Umrisse
    pub fn glyphs(&self) -> u16 {
        self.glyphs
    }
    pub fn units(&self) -> u16 {
        (u16_at(self.head, 18) as u16).max(1)
    }
    /// Nummer des Umrisses, 0 = keiner
    pub fn glyph(&self, code: u32) -> u16 {
        self.map.get(code)
    }
    /// Eine bestimmte Zuordnung, zum Beispiel (1, 0) für die alte vom Mac. `None`: Die gibt es nicht.
    pub fn map(&self, platform: u16, encoding: u16) -> Option<map::Map<'a>> {
        map::Map::of(self.table(b"cmap")?, (platform.into(), encoding.into()))
    }
    /// Alle Zeichen, die es gibt, als erstes und letztes
    pub fn ranges(&self) -> Vec<(u32, u32)> {
        self.map.ranges()
    }
    /// Zeichen mit eigener Bedeutung statt Buchstaben
    pub fn is_symbol(&self) -> bool {
        self.map.is_symbol()
    }
    /// Schritt zum nächsten Zeichen und Abstand links
    pub fn step(&self, glyph: u16) -> (u16, i16) {
        let wide = u16_at(self.hhea, 34).max(1);
        let glyph = usize::from(glyph);
        let step = u16_at(self.hmtx, 4 * glyph.min(wide - 1)) as u16;
        let left = if glyph < wide { 4 * glyph + 2 } else { 4 * wide + 2 * (glyph - wide) };
        (step, i16_at(self.hmtx, left) as i16)
    }
    /// Kasten um ein Zeichen: links, unten, rechts, oben
    pub fn bounds(&self, glyph: u16) -> Option<[i16; 4]> {
        let data = glyf::data(self, glyph)?;
        Some([2, 4, 6, 8].map(|at| i16_at(data, at) as i16))
    }
    /// Zeichnet den Umriss. Bei `false` hat das Zeichen keinen.
    pub fn outline(&self, glyph: u16, pen: &mut dyn Pen) -> bool {
        glyf::draw(self, glyph, pen)
    }
    /// So steht der Umriss in der Datei.
    pub fn glyph_data(&self, glyph: u16) -> Option<&'a [u8]> {
        glyf::data(self, glyph)
    }
    /// Aus welchen anderen er zusammengesetzt ist
    pub fn parts(&self, glyph: u16) -> Vec<u16> {
        glyf::data(self, glyph).map(glyf::parts).unwrap_or_default()
    }
    /// Stärke (400 = normal), Breite (5 = normal) und ob kursiv
    pub fn style(&self) -> (u16, u16, bool) {
        let os2 = self.table(b"OS/2").unwrap_or_default();
        let looks = u16_at(self.head, 44);
        if os2.len() < 64 {
            return (if looks & 1 != 0 { 700 } else { 400 }, 5, looks & 2 != 0);
        }
        let weight = match u16_at(os2, 4) as u16 {
            0 => 400,
            small @ 1..=9 => small * 100, // alte Schriften
            weight => weight.min(999),
        };
        (weight, (u16_at(os2, 6) as u16).clamp(1, 9), u16_at(os2, 62) & 0x201 != 0)
    }
    /// Jedes Zeichen gleich breit?
    pub fn is_fixed(&self) -> bool {
        u32_at(self.table(b"post").unwrap_or_default(), 12) != 0
    }
    pub fn panose(&self) -> [u8; 10] {
        self.table(b"OS/2").and_then(|os2| os2.get(32..42)).and_then(|bytes| bytes.try_into().ok()).unwrap_or_default()
    }
    pub fn metrics(&self) -> Metrics {
        let (os2, post) = (self.table(b"OS/2").unwrap_or_default(), self.table(b"post").unwrap_or_default());
        let short = |data, at| i16_at(data, at) as i16;
        let units = self.units();
        let typographic = [68, 70, 72].map(|at| short(os2, at));
        let is_typographic = u16_at(os2, 62) & 0x80 != 0;
        let across = [4, 6, 8].map(|at| i16_at(self.hhea, at));
        let (ascent, descent, gap) = if os2.len() < 78 {
            (across[0].max(0), (-across[1]).max(0), across[2].max(0))
        } else if is_typographic {
            (typographic[0].max(0).into(), (-i32::from(typographic[1])).max(0), typographic[2].max(0).into())
        } else {
            // Der Abstand gleicht aus, was die Zeile nach der anderen Tabelle höher ist.
            let (up, down) = (u16_at(os2, 74) as i32, u16_at(os2, 76) as i32);
            (up, down, (across[0] - across[1] + across[2] - up - down).max(0))
        };
        let has_heights = os2.len() >= 90 && u16_at(os2, 0) >= 2;
        let height = |at: usize, c: char, share: u16| match short(os2, at) {
            height @ 1.. if has_heights => height as u16,
            _ => match self.bounds(self.glyph(c.into())) {
                Some([.., top]) if self.glyph(c.into()) != 0 && top > 0 => top as u16,
                _ => (u32::from(units) * u32::from(share) / 100) as u16,
            },
        };
        Metrics {
            units, ascent: ascent as u16, descent: descent as u16, gap: gap.min(i16::MAX.into()) as i16,
            capital: height(88, 'H', 70), small: height(86, 'x', 50),
            underline: (short(post, 8), short(post, 10).max(0) as u16),
            strike: (short(os2, 28), short(os2, 26).max(0) as u16),
            around: [36, 38, 40, 42].map(|at| short(self.head, at)),
            sub: [10, 12, 14, 16].map(|at| short(os2, at)), sup: [18, 20, 22, 24].map(|at| short(os2, at)),
            typographic, is_typographic,
        }
    }
    /// Die Tabelle der Namen. Unsere Emojis tragen dort einen Zweitnamen, der hier fehlt, siehe `schriftnamen.py`.
    pub fn plain_names(&self) -> Option<&'a [u8]> {
        self.table(b"NyuN").or_else(|| self.table(b"name"))
    }
    /// Namen mit dieser Nummer in allen Sprachen, wie Windows sie zählt. Texte in UTF-16
    pub fn names(&self, number: u16) -> Vec<(u16, Vec<u16>)> {
        const WINDOWS: usize = 3;
        let table = self.plain_names().unwrap_or_default();
        let (count, texts) = (u16_at(table, 2), from(table, u16_at(table, 4)));
        let entries = from(table, 6).chunks_exact(12).take(count).filter(|entry| u16_at(entry, 6) == number.into());
        let mut names: Vec<(u16, Vec<u16>)> = Vec::new();
        for entry in entries.filter(|entry| u16_at(entry, 0) == WINDOWS && matches!(u16_at(entry, 2), 0 | 1 | 10)) {
            let (language, start) = (u16_at(entry, 4) as u16, u16_at(entry, 10));
            let Some(text) = texts.get(start..start + u16_at(entry, 8)) else { continue };
            // Ab 0x8000 stehen eigene Sprachen in einer weiteren Liste.
            if language < 0x8000 && !text.is_empty() && names.iter().all(|name| name.0 != language) {
                names.push((language, text.chunks_exact(2).map(|unit| u16::from_be_bytes([unit[0], unit[1]])).collect()));
            }
        }
        names
    }
    /// Kursive Schrift: Steigung der Schreibmarke (hoch, weit) und ihr Versatz
    pub fn caret(&self) -> [i16; 3] {
        [18, 20, 22].map(|at| i16_at(self.hhea, at) as i16)
    }
    /// Ab welcher Größe wie geglättet wird, als Paar aus Größe und Schaltern
    pub fn smoothing(&self, size: u16) -> Option<u16> {
        let table = self.table(b"gasp")?;
        from(table, 4).chunks_exact(4).take(u16_at(table, 2)).find(|part| usize::from(size) <= u16_at(part, 0)).map(|part| u16_at(part, 2) as u16)
    }
}
