// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Schrift der Datei: Aus Bytes werden Zeichen mit Umriss und Breite. Liegt die Schrift nicht bei, springt eine von NyuOS ein und
//! passt sich der Breite an, die in der Datei steht.
use crate::{cff::Cff, cmap::Cmap, file::File, glyph::{Outline, Piece}, math::Matrix, names, object::{Dict, Object}, type1::Type1};
use alloc::{borrow::ToOwned, collections::BTreeMap, rc::Rc, string::String, vec, vec::Vec};
use core::cell::RefCell;

/// Ein Zeichen aus dem Text
pub struct Char {
    pub code: u32,
    /// Schritt in Tausendsteln, bei senkrechter Schrift nach unten
    pub step: f32,
    /// Ein einzelnes Leerzeichen: Dafür gilt der Wortabstand.
    pub blank: bool,
    /// So weit liegt der Umriss von der Schreiblinie weg, nur bei senkrechter Schrift.
    pub shift: (f32, f32),
}
enum Shape {
    TrueType(Vec<u8>),
    Cff(Cff),
    Type1(Type1),
    /// Nicht dabei: fett, kursiv, feste Breite
    Own(bool, bool, bool),
}
pub struct Type3 {
    pub procs: BTreeMap<u32, Object>,
    pub matrix: Matrix,
    pub resources: Option<Object>,
}
pub struct Font {
    shape: Shape,
    pub type3: Option<Type3>,
    /// Bei Schriften mit mehr als 256 Zeichen
    cmap: Option<Cmap>,
    letters: Cmap,
    /// Name zu jedem der 256 Zeichen
    names: Vec<String>,
    /// Es gibt eine Angabe zur Kodierung, nicht nur die der Schrift selbst.
    encoded: bool,
    symbolic: bool,
    widths: BTreeMap<u32, f32>,
    usual: f32,
    /// `None`: Die Nummer des Zeichens ist die des Umrisses.
    to_glyph: Option<Vec<u8>>,
    zapf: Option<bool>,
    known: RefCell<BTreeMap<u32, Rc<Outline>>>,
}
/// Was sich aus dem Namen einer Schrift schließen lässt, und welche Tabelle mit Breiten passt
fn looks(name: &str) -> (bool, bool, bool, usize) {
    let low = name.to_lowercase();
    let has = |all: &[&str]| all.iter().any(|part| low.contains(part));
    let (bold, slant) = (has(&["bold", "black", "heavy", "semibold", "demi"]), has(&["italic", "oblique"]));
    let fixed = has(&["courier", "mono", "consol", "typewriter"]);
    let serif = has(&["times", "serif", "roman", "georgia", "garamond", "cambria", "palatino", "bookman", "minion", "century"]) && !has(&["sans"]);
    (bold, slant, fixed, if serif { 2 + usize::from(bold) + 2 * usize::from(slant) } else { bold.into() })
}
impl Font {
    pub fn load(file: &File, dict: &Dict) -> Font {
        let kind = file.of(dict, "Subtype");
        let kind = kind.name().unwrap_or("");
        let composite = file.of(dict, "DescendantFonts");
        let below = composite.list().and_then(|all| all.first()).map(|one| file.get(one)).unwrap_or_default();
        let own = below.dict().filter(|_| kind == "Type0").unwrap_or(dict);
        let descriptor = file.of(own, "FontDescriptor");
        let empty = Dict::new();
        let descriptor = descriptor.dict().unwrap_or(&empty);
        let name = file.of(own, "BaseFont");
        // Vor dem Namen steht oft ein Kürzel: ABCDEF+Arial
        let name = name.name().map(|name| name.split_once('+').map_or(name, |two| two.1)).unwrap_or("").to_owned();
        let (mut bold, slant, fixed, table) = looks(&name);
        let flags = file.of(descriptor, "Flags").whole().unwrap_or(0);
        bold |= flags & 1 << 18 != 0 || file.of(descriptor, "FontWeight").number().unwrap_or(400.0) >= 600.0;
        let zapf = if name.contains("ZapfDingbats") { Some(true) } else if name.starts_with("Symbol") { Some(false) } else { None };
        let mut shape = Shape::Own(bold, slant || flags & 64 != 0, fixed || flags & 1 != 0);
        for key in ["FontFile2", "FontFile3", "FontFile"] {
            let Object::Stream(stream) = file.of(descriptor, key) else { continue };
            let data = file.content(&stream).0;
            // Was wirklich darin steckt, zählt mehr als der Eintrag.
            let found = if let Some(font) = truetype::Font::new(&data, 0) {
                match font.table(b"CFF ") {
                    Some(inner) if font.kind() == truetype::Kind::Compact => Cff::open(inner.to_vec()).map(Shape::Cff),
                    _ => Some(Shape::TrueType(data)),
                }
            } else if data.starts_with(b"OTTO") {
                // Ohne „head“ ist es keine ganze Schrift, die Umrisse sind trotzdem da.
                table_of(&data, b"CFF ").and_then(|inner| Cff::open(inner.to_vec())).map(Shape::Cff)
            } else if data.first() == Some(&1) && data.get(1) == Some(&0) {
                Cff::open(data).map(Shape::Cff)
            } else {
                Type1::open(&data).map(Shape::Type1)
            };
            if let Some(found) = found {
                shape = found;
                break;
            }
        }
        let letters = match file.of(dict, "ToUnicode") {
            Object::Stream(stream) => Cmap::read(&file.content(&stream).0),
            _ => Cmap::default(),
        };
        let mut font = Font { shape, type3: None, cmap: None, letters, names: Vec::new(), encoded: false, symbolic: flags & 4 != 0 && flags & 32 == 0, widths: BTreeMap::new(), usual: 0.0, to_glyph: None, zapf, known: Default::default() };
        if kind == "Type0" {
            font.composite(file, dict, own);
            return font;
        }
        font.simple(file, dict, kind, table, fixed);
        font.usual = file.of(descriptor, "MissingWidth").number().unwrap_or(0.0);
        if kind == "Type3" {
            let matrix = Matrix::of(&file.numbers_of(dict, "FontMatrix")).unwrap_or(Matrix([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]));
            let procs = file.of(dict, "CharProcs");
            let procs = procs.dict().map(|procs| font.names.iter().enumerate().filter_map(|(code, name)| Some((code as u32, procs.get(name)?.clone()))).collect()).unwrap_or_default();
            font.type3 = Some(Type3 { procs, matrix, resources: dict.get("Resources").cloned() });
        }
        font
    }
    fn simple(&mut self, file: &File, dict: &Dict, kind: &str, table: usize, fixed: bool) {
        let encoding = file.of(dict, "Encoding");
        let base = encoding.name().map(ToOwned::to_owned).or_else(|| encoding.dict().and_then(|all| file.of(all, "BaseEncoding").name().map(ToOwned::to_owned)));
        let base = match base.as_deref() {
            Some("WinAnsiEncoding") => Some(names::WINDOWS),
            Some("MacRomanEncoding") => Some(names::MAC),
            Some("StandardEncoding") => Some(names::STANDARD),
            _ => None,
        };
        self.encoded = base.is_some();
        self.names = match (base, &self.shape) {
            (Some(base), _) => names::encoding(base).map(Into::into).collect(),
            (None, Shape::Type1(font)) => (0..=255).map(|code| font.codes.get(&code).cloned().unwrap_or_default()).collect(),
            (None, Shape::Own(..)) if self.zapf.is_some() => (0..=255).map(|code| names::special(self.zapf == Some(true), code).map_or("", |one| one.0).into()).collect(),
            // Die Umrisse finden sich dann über den Code selbst.
            (None, Shape::Cff(_)) => vec![String::new(); 256],
            _ => names::encoding(names::STANDARD).map(Into::into).collect(),
        };
        self.names.resize(256, String::new());
        if let Some(changes) = encoding.dict().map(|all| file.of(all, "Differences")) {
            let mut code = 0usize;
            for one in changes.list().unwrap_or(&[]) {
                match file.get(one) {
                    Object::Number(value) => code = value.max(0.0) as usize,
                    Object::Name(name) => {
                        if let Some(to) = self.names.get_mut(code) {
                            *to = name;
                        }
                        code += 1;
                    }
                    _ => {}
                }
            }
            self.encoded |= kind != "TrueType" || !self.symbolic;
        }
        let first = file.of(dict, "FirstChar").whole().unwrap_or(0).clamp(0, 255) as u32;
        let widths = file.of(dict, "Widths");
        if let Some(all) = widths.list() {
            self.widths = all.iter().take(256).enumerate().filter_map(|(i, one)| Some((first + i as u32, file.get(one).number()?))).collect();
        } else {
            // Eine der vierzehn Schriften, die jedes Programm kennen muss
            for (code, name) in self.names.iter().enumerate() {
                let width = match self.zapf {
                    Some(zapf) => names::special(zapf, code as u8).map(|one| one.1),
                    None if fixed => Some(600.0),
                    None => names::width(table, name),
                };
                self.widths.extend(width.map(|width| (code as u32, width)));
            }
        }
    }
    fn composite(&mut self, file: &File, dict: &Dict, own: &Dict) {
        self.cmap = Some(match file.of(dict, "Encoding") {
            Object::Stream(stream) => {
                let mut cmap = Cmap::read(&file.content(&stream).0);
                cmap.upright |= file.of(&stream.dict, "WMode").whole() == Some(1);
                cmap
            }
            Object::Name(name) => Cmap::identity(name.ends_with("-V")),
            _ => Cmap::identity(false),
        });
        self.usual = file.of(own, "DW").number().unwrap_or(1000.0);
        let widths = file.of(own, "W");
        let mut all = widths.list().unwrap_or(&[]).iter().map(|one| file.get(one));
        while let (Some(first), Some(second)) = (all.next().and_then(|one| one.whole()), all.next()) {
            let first = first.clamp(0, 0xffff) as u32;
            match second {
                Object::List(each) => self.widths.extend(each.iter().take(0x10000).enumerate().filter_map(|(i, one)| Some((first + i as u32, file.get(one).number()?)))),
                Object::Number(last) => {
                    let Some(width) = all.next().and_then(|one| one.number()) else { break };
                    self.widths.extend((first..=(last.clamp(0.0, 65535.0) as u32)).map(|cid| (cid, width)));
                }
                _ => break,
            }
        }
        if let Object::Stream(stream) = file.of(own, "CIDToGIDMap") {
            self.to_glyph = Some(file.content(&stream).0);
        }
    }
    pub fn is_upright(&self) -> bool {
        self.cmap.as_ref().is_some_and(|cmap| cmap.upright)
    }
    pub fn chars(&self, text: &[u8]) -> Vec<Char> {
        let Some(cmap) = &self.cmap else {
            return text.iter().map(|&byte| {
                let code = u32::from(byte);
                Char { code, step: self.widths.get(&code).copied().unwrap_or(self.usual), blank: byte == 32, shift: (0.0, 0.0) }
            }).collect();
        };
        let (mut out, mut rest) = (Vec::new(), text);
        while !rest.is_empty() {
            let (code, size) = cmap.next(rest);
            rest = &rest[size.max(1)..];
            let width = self.widths.get(&cmap.cid(code)).copied().unwrap_or(self.usual);
            let (step, shift) = if cmap.upright { (-1000.0, (-width / 2.0, -880.0)) } else { (width, (0.0, 0.0)) };
            out.push(Char { code, step, blank: size == 1 && code == 32, shift });
        }
        out
    }
    /// Der Umriss, ein Geviert ist 1 groß.
    pub fn outline(&self, code: u32) -> Rc<Outline> {
        if let Some(known) = self.known.borrow().get(&code) {
            return known.clone();
        }
        let outline = Rc::new(self.draw(code));
        self.known.borrow_mut().insert(code, outline.clone());
        outline
    }
    fn name(&self, code: u32) -> &str {
        self.names.get(code as usize).map_or("", |name| if name == "." { "" } else { name })
    }
    fn draw(&self, code: u32) -> Outline {
        let cid = self.cmap.as_ref().map(|cmap| cmap.cid(code));
        match &self.shape {
            Shape::TrueType(data) => {
                let Some(font) = truetype::Font::new(data, 0) else { return Outline::default() };
                let glyph = match (cid, &self.to_glyph) {
                    (Some(cid), Some(map)) => map.get(2 * cid as usize..2 * cid as usize + 2).map_or(0, |two| u16::from_be_bytes([two[0], two[1]])),
                    (Some(cid), None) => cid.min(65535) as u16,
                    (None, _) => self.in_truetype(&font, code),
                };
                let mut out = Outline::default();
                font.outline(glyph, &mut out);
                let part = 1.0 / f32::from(font.units());
                out.change(&Matrix([part, 0.0, 0.0, part, 0.0, 0.0]));
                out
            }
            Shape::Cff(font) => {
                let glyph = match (cid, &self.to_glyph) {
                    (Some(cid), Some(map)) => map.get(2 * cid as usize..2 * cid as usize + 2).map_or(0, |two| u16::from_be_bytes([two[0], two[1]])),
                    (Some(cid), None) => font.of_cid(cid),
                    (None, _) if font.is_cid => code.min(65535) as u16,
                    (None, _) => match self.name(code) {
                        "" => font.coded(code as u8),
                        name => font.named(name).unwrap_or(0),
                    },
                };
                let mut out = font.outline(glyph);
                out.change(&font.matrix);
                out
            }
            Shape::Type1(font) => {
                let name = self.name(code);
                let mut out = font.outline(if font.has(name) { name } else { ".notdef" });
                out.change(&font.matrix);
                out
            }
            &Shape::Own(bold, slant, fixed) => {
                let c = self.letters.letter(code).or_else(|| match self.zapf {
                    Some(zapf) if self.cmap.is_none() => names::special(zapf, code as u8).and_then(|one| one.2),
                    _ => names::letter(self.name(code)),
                });
                let Some(c) = c.filter(|c| !c.is_whitespace() && !c.is_control()) else { return Outline::default() };
                let width = self.widths.get(&cid.unwrap_or(code)).copied().unwrap_or(self.usual);
                own(c, bold, slant, fixed, width / 1000.0)
            }
        }
    }
    /// So findet sich das Zeichen in einer TrueType-Schrift mit einem Byte je Zeichen.
    fn in_truetype(&self, font: &truetype::Font, code: u32) -> u16 {
        let name = self.name(code);
        let symbols = font.map(3, 0);
        let mac = font.map(1, 0);
        if self.encoded && !name.is_empty() && (!self.symbolic || symbols.is_none() && mac.is_none()) {
            if let (Some(map), Some(c)) = (font.map(3, 1).or_else(|| font.map(0, 3)).or_else(|| font.map(3, 10)), names::letter(name)) {
                let found = map.get(c.into());
                if found != 0 {
                    return found;
                }
            }
            if let Some(map) = &mac {
                let found = names::encoding(names::MAC).position(|one| one == name).map_or(0, |at| map.get(at as u32));
                if found != 0 {
                    return found;
                }
            }
            let found = by_name(font, name);
            if found != 0 {
                return found;
            }
        }
        let tries = [symbols.map(|map| map.get(code)), mac.map(|map| map.get(code)), Some(font.glyph(code))];
        let found = tries.into_iter().flatten().find(|&glyph| glyph != 0);
        // Ohne jede Zuordnung zählt die Nummer.
        found.unwrap_or(if font.table(b"cmap").is_none() { code as u16 } else { 0 })
    }
}
fn table_of<'a>(data: &'a [u8], name: &[u8; 4]) -> Option<&'a [u8]> {
    let word = |at: usize| Some(u32::from_be_bytes(*data.get(at..)?.first_chunk()?) as usize);
    let count = usize::from(u16::from_be_bytes([*data.get(4)?, *data.get(5)?]));
    let at = (0..count).map(|i| 12 + 16 * i).find(|&at| data.get(at..at + 4) == Some(name))?;
    data.get(word(at + 8)?..word(at + 8)?.checked_add(word(at + 12)?)?)
}
/// Tabelle „post“, Fassung 2: Namen der Umrisse. Die ersten 258 stehen fest und finden sich meist schon anders.
fn by_name(font: &truetype::Font, name: &str) -> u16 {
    let search = || {
        let post = font.table(b"post")?;
        if post.get(..4)? != [0, 2, 0, 0] {
            return None;
        }
        let word = |at: usize| Some(usize::from(u16::from_be_bytes([*post.get(at)?, *post.get(at + 1)?])));
        let count = word(32)?;
        let (mut at, mut number) = (34 + 2 * count, 258);
        while let Some(&size) = post.get(at) {
            if post.get(at + 1..at + 1 + usize::from(size))? == name.as_bytes() {
                return (0..count).find(|&glyph| word(34 + 2 * glyph) == Some(number)).map(|glyph| glyph as u16);
            }
            at += 1 + usize::from(size);
            number += 1;
        }
        None
    };
    search().unwrap_or(0)
}
/// Ein Zeichen aus den Schriften von NyuOS, so breit wie gewünscht
fn own(c: char, bold: bool, slant: bool, fixed: bool, width: f32) -> Outline {
    const SIZE: i32 = 64;
    let font = if fixed { &grafik::CONSOLE } else if bold { &grafik::BOLD } else { &grafik::NORMAL };
    let part = 1.0 / (256 * SIZE) as f32;
    let real = font.advance(c, 1024) as f32 / 1024.0;
    let across = if width > 0.0 && real > 0.0 { (width / real).clamp(0.4, 1.6) } else { 1.0 };
    let mut out = Outline::default();
    for figure in font.outline(c, SIZE, slant).figures() {
        for (i, (x, y)) in figure.into_iter().enumerate() {
            let at = (x as f32 * part * across, -y as f32 * part);
            out.0.push(if i == 0 { Piece::Go(at) } else { Piece::Line(at) });
        }
        out.0.push(Piece::Close);
    }
    out
}
