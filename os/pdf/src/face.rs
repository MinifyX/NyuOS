// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine eingebettete Schrift. In die Datei kommen nur die Zeichen, die vorkommen.
use crate::{pack, File, Number};
use alloc::{collections::BTreeMap, format, string::String, vec, vec::Vec};
use core::fmt::Write;
use truetype::Font;

/// Schrift, Zeichensatz, Beschreibung, Datei, Bedeutung der Nummern
pub const OBJECTS: usize = 5;

pub struct Face {
    data: &'static [u8],
    font: Option<Font<'static>>,
    used: BTreeMap<u16, char>,
}
impl Face {
    pub fn new(data: &'static [u8]) -> Self {
        Face { data, font: Font::new(data, 0), used: BTreeMap::new() }
    }
    pub fn is(&self, data: &'static [u8]) -> bool {
        core::ptr::eq(self.data, data)
    }
    fn units(&self) -> f32 {
        self.font.map_or(1000.0, |font| font.units().into())
    }
    fn step(&self, glyph: u16) -> f32 {
        self.font.map_or(0.0, |font| font.step(glyph).0.into()) / self.units()
    }
    /// Merkt sich ein Zeichen und sagt, wie breit es bei Größe 1 ist.
    pub fn note(&mut self, glyph: u16, letter: char) -> f32 {
        self.used.entry(glyph).or_insert(letter);
        self.step(glyph)
    }
    pub fn write(&self, file: &mut File, object: usize) {
        // Die Buchstaben davor sagen, dass die Schrift nicht vollständig ist.
        let mut sum = self.used.keys().fold(self.data.len() as u32, |sum, &glyph| sum.wrapping_mul(31).wrapping_add(glyph.into()));
        let tag: String = (0..6).map(|_| {
            let letter = char::from(b'A' + (sum % 26) as u8);
            sum /= 26;
            letter
        }).collect();
        let name = format!("{tag}+{}", self.name());
        file.add(&format!("<< /Type /Font /Subtype /Type0 /BaseFont /{name} /Encoding /Identity-H /DescendantFonts [{} 0 R] /ToUnicode {} 0 R >>", object + 1, object + 4));
        let widths: String = self.used.keys().map(|&glyph| format!("{glyph} [{}] ", Number(self.step(glyph) * 1000.0))).collect();
        file.add(&format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /{name} /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> \
            /FontDescriptor {} 0 R /CIDToGIDMap /Identity /DW 0 /W [{widths}] >>", object + 2));
        let metrics = self.font.map(|font| font.metrics()).unwrap_or_default();
        let to = |value: i32| Number(value as f32 * 1000.0 / self.units());
        let [left, low, right, high] = metrics.around.map(|value| to(value.into()));
        let fixed = self.font.is_some_and(|font| font.is_fixed());
        file.add(&format!("<< /Type /FontDescriptor /FontName /{name} /Flags {} /FontBBox [{left} {low} {right} {high}] /ItalicAngle 0 /Ascent {} /Descent {} \
            /CapHeight {} /StemV 80 /FontFile2 {} 0 R >>", 4 | u32::from(fixed), to(metrics.ascent.into()), to(-i32::from(metrics.descent)), to(metrics.capital.into()), object + 3));
        let data = self.font.map(|font| subset(&font, self.used.keys().copied())).unwrap_or_default();
        file.stream(&format!("/Length1 {}", data.len()), &pack(&data));
        file.stream("", &pack(self.meanings().as_bytes()));
    }
    /// Name für PostScript
    fn name(&self) -> String {
        let names = self.font.map(|font| font.names(6)).unwrap_or_default();
        let name: String = names.first().map(|(_, name)| char::decode_utf16(name.iter().copied()).flatten().filter(|c| c.is_ascii_alphanumeric() || *c == '-').collect()).unwrap_or_default();
        if name.is_empty() { "Schrift".into() } else { name }
    }
    /// ToUnicode: Damit wird aus Nummern beim Kopieren wieder Text.
    fn meanings(&self) -> String {
        let mut map = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n\
            /CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <ffff>\nendcodespacerange\n");
        let all: Vec<(&u16, &char)> = self.used.iter().collect();
        for part in all.chunks(100) {
            _ = writeln!(map, "{} beginbfchar", part.len());
            for (glyph, letter) in part {
                _ = write!(map, "<{glyph:04x}> <");
                letter.encode_utf16(&mut [0; 2]).iter().for_each(|unit| _ = write!(map, "{unit:04x}"));
                map.push_str(">\n");
            }
            map.push_str("endbfchar\n");
        }
        map + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n"
    }
}

/// Dieselbe Schrift, in der alle anderen Umrisse leer sind. Die Nummern bleiben.
fn subset(font: &Font, used: impl Iterator<Item = u16>) -> Vec<u8> {
    let mut wanted = vec![false; usize::from(font.glyphs())];
    let mut open: Vec<u16> = used.chain([0]).collect();
    while let Some(glyph) = open.pop() {
        let Some(place) = wanted.get_mut(usize::from(glyph)).filter(|place| !**place) else { continue };
        *place = true;
        open.extend(font.parts(glyph));
    }
    let (mut loca, mut glyf) = (Vec::new(), Vec::new());
    for (glyph, wanted) in (0..).zip(&wanted) {
        loca.extend((glyf.len() as u32).to_be_bytes());
        if *wanted {
            glyf.extend(font.glyph_data(glyph).unwrap_or_default());
            glyf.resize(glyf.len().next_multiple_of(4), 0);
        }
    }
    loca.extend((glyf.len() as u32).to_be_bytes());
    let mut tables: Vec<([u8; 4], Vec<u8>)> = [b"cvt ", b"fpgm", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp", b"prep"].into_iter().filter_map(|name| match name {
        b"glyf" => Some((*name, core::mem::take(&mut glyf))),
        b"loca" => Some((*name, core::mem::take(&mut loca))),
        _ => font.table(name).map(|data| (*name, data.to_vec())),
    }).collect();
    if let Some((_, head)) = tables.iter_mut().find(|table| &table.0 == b"head") {
        head[8..12].fill(0);
        head[50..52].copy_from_slice(&[0, 1]); // Stellen in `loca` mit 32 Bit
    }
    let count = tables.len() as u16;
    let entry = count.ilog2() as u16;
    let mut all = vec![0, 1, 0, 0];
    [count, 16 << entry, entry, 16 * count - (16 << entry)].iter().for_each(|value| all.extend(value.to_be_bytes()));
    let mut at = 12 + 16 * tables.len();
    for (name, data) in &tables {
        let sum = data.chunks(4).fold(0u32, |sum, part| sum.wrapping_add((0..4).fold(0, |all, i| all << 8 | u32::from(part.get(i).copied().unwrap_or(0)))));
        all.extend(name);
        [sum, at as u32, data.len() as u32].iter().for_each(|value| all.extend(value.to_be_bytes()));
        at = (at + data.len()).next_multiple_of(4);
    }
    for (_, data) in &tables {
        all.extend(data);
        all.resize(all.len().next_multiple_of(4), 0);
    }
    all
}
