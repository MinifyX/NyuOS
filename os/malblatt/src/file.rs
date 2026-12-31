// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder lesen und schreiben. Mit Ebenen liegen sie in OpenRaster (`.ora`), das auch Krita, GIMP und MyPaint verstehen: ein ZIP-Archiv mit
//! einem PNG je Ebene und einer Liste. Dateien kommen von überall her, keine Angabe darin gilt ungeprüft.
use crate::{paint::{Layer, Painting, LARGEST}, pixel::{faded, ink, over, plain, Ink, MODES}};
use alloc::{format, rc::Rc, string::String, vec, vec::Vec};
use grafik::{png::Picture, Pixels, Surface};
use ordner::{deflate::BLOCK, zip::{self, Fault, Source, Target, Writer}};
use xml::Tree;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    Png,
    Jpeg,
    Bmp,
    Layers,
}
/// Endung, Art und wie sie in der Auswahl heißt
pub const KINDS: [(&str, Kind, &str); 4] = [("png", Kind::Png, "PNG-Bild"), ("ora", Kind::Layers, "Bild mit Ebenen"), ("jpg", Kind::Jpeg, "JPEG-Bild"), ("bmp", Kind::Bmp, "Bitmap")];
/// Was die Endung eines Namens bedeutet
pub fn kind_of(name: &str) -> Option<Kind> {
    let end = name.rsplit_once('.')?.1.to_ascii_lowercase();
    if matches!(end.as_str(), "jpeg" | "jpe") { Some(Kind::Jpeg) } else if end == "dib" { Some(Kind::Bmp) } else { KINDS.iter().find(|kind| kind.0 == end).map(|kind| kind.1) }
}
/// So viele Ebenen liest „Malen“ höchstens, und so viele Punkte dürfen sie zusammen haben.
const MANY: usize = 200;
const POINTS: usize = 400_000_000;

struct Bytes<'a>(&'a [u8]);
impl Source for Bytes<'_> {
    fn size(&self) -> u64 {
        self.0.len() as u64
    }
    fn read(&mut self, at: u64, target: &mut [u8]) -> Result<(), u32> {
        let from = usize::try_from(at).ok().and_then(|at| self.0.get(at..)?.get(..target.len())).ok_or(38u32)?;
        target.copy_from_slice(from);
        Ok(())
    }
}
struct Store(Vec<u8>);
impl Target for Store {
    fn write(&mut self, at: u64, data: &[u8]) -> Result<(), u32> {
        let (at, end) = (at as usize, at as usize + data.len());
        if self.0.len() < end {
            self.0.resize(end, 0);
        }
        self.0[at..end].copy_from_slice(data);
        Ok(())
    }
}

fn inks(picture: Picture) -> Vec<Ink> {
    let mut all = picture.pixels;
    all.iter_mut().for_each(|pixel| *pixel = faded(*pixel | 0xff00_0000, *pixel >> 24));
    all
}
fn picture(data: &[u8]) -> Option<Picture> {
    const MOST: u32 = LARGEST as u32;
    if grafik::png::is_png(data) {
        grafik::png::read_up_to(data, MOST)
    } else if grafik::jpeg::is_jpeg(data) {
        grafik::jpeg::read_up_to(data, MOST)
    } else if bilder::webp::is_webp(data) {
        bilder::webp::read_up_to(data, MOST)
    } else if bilder::tiff::is_tiff(data) {
        grafik::jpeg::turned(bilder::tiff::read_up_to(data, MOST)?, bilder::tiff::orientation(data))
    } else {
        bitmap(data)
    }
}
/// Ein Bild zum Weitermalen. `None`: kein Bild oder zu groß
pub fn read(data: &[u8]) -> Option<Painting> {
    if data.starts_with(b"PK") {
        return layers(data);
    }
    let picture = picture(data).filter(|picture| picture.width > 0 && picture.height > 0)?;
    let size = (picture.width, picture.height);
    Some(Painting::new(size, vec![Layer::new("Hintergrund".into(), inks(picture))]))
}
/// BMP ohne Packen: mit Palette oder 16, 24 und 32 Bit je Punkt
fn bitmap(data: &[u8]) -> Option<Picture> {
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let word = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    if !data.starts_with(b"BM") {
        return None;
    }
    let (start, head) = (long(10)? as usize, long(14)? as usize);
    let (width, height) = (long(18)? as i32, long(22)? as i32);
    let (bits, packed) = (usize::from(word(28)?), long(30)?);
    let rows = height.checked_abs().filter(|rows| (1..=LARGEST).contains(rows))?;
    if head < 40 || !(1..=LARGEST).contains(&width) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) || !(packed == 0 || packed == 3 && matches!(bits, 16 | 32)) {
        return None;
    }
    // Bei `packed` 3 stehen die Bits jeder Farbe dabei, in neueren Köpfen auch die der Durchsicht.
    let masks = if packed == 3 { [long(54)?, long(58)?, long(62)?, if head >= 56 { long(66)? } else { 0 }] } else if bits == 16 { [0x7c00, 0x3e0, 0x1f, 0] } else { [0xff_0000, 0xff00, 0xff, 0] };
    let colors = 14 + head;
    let line = (width as usize * bits).div_ceil(32) * 4;
    let body = data.get(start..)?;
    if body.len() < line * rows as usize {
        return None;
    }
    let part = |value: u32, mask: u32| if mask == 0 { 255 } else { (u64::from((value & mask) >> mask.trailing_zeros()) * 255 / u64::from(mask >> mask.trailing_zeros())) as u32 };
    let mut pixels = Vec::with_capacity(width as usize * rows as usize);
    for y in 0..rows as usize {
        let row = &body[if height > 0 { rows as usize - 1 - y } else { y } * line..][..line];
        for x in 0..width as usize {
            pixels.push(match bits {
                1 | 4 | 8 => {
                    let at = x * bits;
                    let index = row[at / 8] >> (8 - bits - at % 8) & (255 >> (8 - bits)) as u8;
                    long(colors + 4 * usize::from(index))? | 0xff00_0000
                }
                24 => 0xff00_0000 | u32::from(row[3 * x + 2]) << 16 | u32::from(row[3 * x + 1]) << 8 | u32::from(row[3 * x]),
                _ => {
                    let value = if bits == 16 { u32::from(u16::from_le_bytes([row[2 * x], row[2 * x + 1]])) } else { u32::from_le_bytes([row[4 * x], row[4 * x + 1], row[4 * x + 2], row[4 * x + 3]]) };
                    masks.iter().fold(0, |all, &mask| all << 8 | part(value, mask)).rotate_right(8)
                }
            });
        }
    }
    Some(Picture { width, height: rows, pixels })
}
/// Ein OpenRaster-Bild
fn layers(data: &[u8]) -> Option<Painting> {
    let mut source = Bytes(data);
    let items = zip::list(&mut source).ok()?;
    let mut load = |name: &str| {
        let name: Vec<u16> = name.replace('/', "\\").encode_utf16().collect();
        let item = items.iter().find(|item| item.name == name)?;
        let mut out = Vec::new();
        zip::unpack(&mut source, item, &mut |part| { out.extend_from_slice(part); if out.len() > 1 << 30 { Err(Fault::Bomb) } else { Ok(()) } }).ok()?;
        Some(out)
    };
    let list = load("stack.xml")?;
    let tree = xml::parse(core::str::from_utf8(&list).ok()?, false).ok()?;
    let image = tree.root().filter(|&root| tree.local(root) == "image")?;
    let side = |name: &str| tree.attribute(image, name)?.trim().parse().ok().filter(|side| (1..=LARGEST).contains(side));
    let size: (i32, i32) = (side("w")?, side("h")?);
    let count = size.0 as usize * size.1 as usize;
    let mut found = Vec::new();
    gather(&tree, image, (0, 0), 1000, true, 0, &mut found);
    let mut out = Vec::new();
    for one in found.into_iter().take(MANY.min(POINTS / count)) {
        let picture = grafik::png::read_up_to(&load(&one.source)?, LARGEST as u32)?;
        let (width, height) = (picture.width, picture.height);
        let new = inks(picture);
        let mut all = vec![0; count];
        for y in 0..height {
            let to = y + one.at.1;
            let (from, end) = ((-one.at.0).clamp(0, width), (size.0 - one.at.0).clamp(0, width));
            if (0..size.1).contains(&to) && from < end {
                let line = to as usize * size.0 as usize + (from + one.at.0) as usize;
                all[line..line + (end - from) as usize].copy_from_slice(&new[(y * width + from) as usize..(y * width + end) as usize]);
            }
        }
        out.push(Layer { inks: Rc::new(all), ..one.layer });
    }
    if out.is_empty() { None } else {
        // In der Liste steht die oberste zuerst.
        out.reverse();
        Some(Painting::new(size, out))
    }
}
struct Found {
    source: String,
    at: (i32, i32),
    layer: Layer,
}
/// Gruppen löst „Malen“ auf: Ihre Ebenen bekommen die Deckkraft der Gruppe mit.
fn gather(tree: &Tree, of: xml::Id, at: (i32, i32), strong: u32, shown: bool, depth: u32, out: &mut Vec<Found>) {
    for one in tree.elements(of) {
        let number = |name: &str| tree.attribute(one, name).and_then(|value| value.trim().parse::<i32>().ok()).unwrap_or(0).clamp(-LARGEST, LARGEST);
        let at = (at.0 + number("x"), at.1 + number("y"));
        let strong = strong * tree.attribute(one, "opacity").and_then(thousandths).unwrap_or(1000) / 1000;
        let shown = shown && tree.attribute(one, "visibility") != Some("hidden");
        match tree.local(one) {
            "stack" if depth < 20 => gather(tree, one, at, strong, shown, depth + 1, out),
            "layer" => if let Some(source) = tree.attribute(one, "src") {
                let how = tree.attribute(one, "composite-op").unwrap_or("");
                let mode = MODES.iter().find(|mode| mode.2 == how).unwrap_or(&MODES[0]).0;
                let is = |name: &str| tree.attribute(one, name) == Some("true");
                let mut layer = Layer::new(tree.attribute(one, "name").unwrap_or("Ebene").chars().take(60).collect(), Vec::new());
                (layer.shown, layer.strong, layer.mode, layer.locked, layer.clipped) = (shown, (strong + 5) / 10, mode, is("nyu:locked"), is("nyu:clipped"));
                out.push(Found { source: source.into(), at, layer });
            },
            _ => {}
        }
    }
}
/// „0.75“ als 750
fn thousandths(text: &str) -> Option<u32> {
    let (whole, rest) = text.trim().split_once('.').unwrap_or((text.trim(), ""));
    let digits: String = rest.chars().chain("000".chars()).take(3).collect();
    Some((whole.parse::<u32>().ok()?.min(1) * 1000 + digits.parse::<u32>().ok()?).min(1000))
}

/// Alles auf Weiß, für Formate ohne Durchsicht
fn opaque(all: &[Ink]) -> Vec<u32> {
    all.iter().map(|&new| over(0xffff_ffff, new)).collect()
}
fn png(all: &[Ink], size: (i32, i32)) -> Vec<u8> {
    bildblatt::png::write_clear(&all.iter().map(|&one| plain(one)).collect::<Vec<_>>(), size, 100)
}
/// Schreibt das Bild so, wie `kind` es verlangt. `time` ist die Uhrzeit wie bei DOS.
pub fn write(painting: &Painting, kind: Kind, time: u32) -> Option<Vec<u8>> {
    let (size, flat) = (painting.size(), painting.flat());
    match kind {
        Kind::Png => Some(png(flat, size)),
        Kind::Jpeg => mediathek::write::jpeg(&opaque(flat), size.0, size.1, 92),
        Kind::Bmp => {
            let line = (size.0 as usize * 3).div_ceil(4) * 4;
            let body = line * size.1 as usize;
            let mut out = b"BM".to_vec();
            out.extend([54 + body as u32, 0, 54, 40, size.0 as u32, size.1 as u32, 24 << 16 | 1, 0, body as u32, 3780, 3780, 0, 0].iter().flat_map(|value| value.to_le_bytes()));
            for row in opaque(flat).chunks(size.0 as usize).rev() {
                let start = out.len();
                out.extend(row.iter().flat_map(|pixel| [*pixel as u8, (pixel >> 8) as u8, (pixel >> 16) as u8]));
                out.resize(start + line, 0);
            }
            Some(out)
        }
        Kind::Layers => {
            let mut store = Store(Vec::new());
            let mut writer = Writer::new(&mut store);
            writer.add_plain("mimetype", time, b"image/openraster").ok()?;
            let mut tree = Tree::new();
            let image = tree.element("image");
            for (name, value) in [("version", "0.0.6"), ("w", &format!("{}", size.0)), ("h", &format!("{}", size.1)), ("xmlns:nyu", "https://nyuos.de/malen")] {
                tree.set_attribute(image, name, value);
            }
            tree.append(xml::DOCUMENT, image);
            let stack = tree.element("stack");
            tree.append(image, stack);
            let mut put = |name: &str, data: &[u8]| {
                let mut parts = data.chunks(BLOCK);
                let name: Vec<u16> = name.replace('/', "\\").encode_utf16().collect();
                writer.add(&name, time, Some(&mut |to| { to.clear(); to.extend_from_slice(parts.next().unwrap_or(&[])); Ok(()) })).ok()
            };
            for (at, layer) in painting.layers().iter().enumerate().rev() {
                let source = format!("data/layer{at:03}.png");
                put(&source, &png(&layer.inks, size))?;
                let one = tree.element("layer");
                let mode = MODES.iter().find(|mode| mode.0 == layer.mode).map_or("svg:src-over", |mode| mode.2);
                let strong = format!("{}.{:02}", layer.strong / 100, layer.strong % 100);
                for (name, value) in [("name", layer.name.as_str()), ("src", &source), ("x", "0"), ("y", "0"), ("opacity", &strong), ("visibility", if layer.shown { "visible" } else { "hidden" }), ("composite-op", mode)] {
                    tree.set_attribute(one, name, value);
                }
                for (name, on) in [("nyu:locked", layer.locked), ("nyu:clipped", layer.clipped)] {
                    if on {
                        tree.set_attribute(one, name, "true");
                    }
                }
                tree.append(stack, one);
            }
            put("stack.xml", format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n{}", tree.write(image, Some(("\n", " ")))).as_bytes())?;
            put("mergedimage.png", &png(flat, size))?;
            // Eine Vorschau, höchstens 256 Punkte breit und hoch
            let most = size.0.max(size.1).max(256);
            let small = (size.0 * 256 / most, size.1 * 256 / most);
            let small = (small.0.max(1), small.1.max(1));
            put("Thumbnails/thumbnail.png", &png(&crate::change::resized(flat, size, small, false), small))?;
            writer.finish().ok()?;
            Some(store.0)
        }
    }
}
/// Eine leere weiße Fläche
pub fn blank(size: (i32, i32)) -> Painting {
    Painting::new(size, vec![Layer::new("Hintergrund".into(), vec![ink(0xff_ffff, 255); size.0 as usize * size.1 as usize])])
}
/// Das ganze Bild auf Weiß, zum Kopieren und Anheften
pub fn image(painting: &Painting) -> Option<Surface> {
    let size = painting.size();
    let mut image = Surface::new(size.0, size.1, 0)?;
    for (y, line) in (0..).zip(painting.flat().chunks(size.0 as usize)) {
        image.row(y).iter_mut().zip(line).for_each(|(to, &new)| *to = over(0xffff_ffff, new) & 0xff_ffff);
    }
    Some(image)
}
