// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder der Datei. Schon beim Lesen werden sie auf ungefähr die Größe verkleinert, in der sie zu sehen sind.
use crate::{color::Space, fax, file::File, object::{Dict, Object, Stream}};
use alloc::{rc::Rc, vec, vec::Vec};

/// Mehr Punkte liest niemand am Stück.
const MOST: usize = 1 << 27;

pub struct Image {
    pub width: usize,
    pub height: usize,
    /// 0xAARRGGBB
    pub pixels: Vec<u32>,
    /// Durchsichtigkeit mit eigener Größe
    pub soft: Option<Rc<Image>>,
    /// Es ist nur eine Form, die Farbe kommt von außen.
    pub stencil: bool,
}
/// Woraus sich ein Bild zusammensetzt, ganz oder als kurzes mitten in der Seite
struct Raw<'a> {
    data: Vec<u8>,
    width: usize,
    height: usize,
    bits: usize,
    /// Werte je Punkt
    parts: usize,
    space: Space,
    decode: Vec<f32>,
    dict: &'a Dict,
}
fn either(file: &File, dict: &Dict, long: &str, short: &str) -> Object {
    match file.of(dict, long) {
        Object::Null => file.of(dict, short),
        found => found,
    }
}
impl Image {
    /// `wanted`: So groß ist es auf der Seite zu sehen. `None`: kaputt oder ein Format, das wir nicht lesen.
    pub fn load(file: &File, stream: &Stream, resources: Option<&Dict>, wanted: (f32, f32)) -> Option<Image> {
        let (data, coded) = file.content(stream);
        Image::read(file, &stream.dict, data, coded, resources, wanted, 0)
    }
    /// `BI … ID … EI`: Die Daten stehen gleich dahinter.
    pub fn inline(file: &File, dict: &Dict, mut data: Vec<u8>, resources: Option<&Dict>, wanted: (f32, f32)) -> Option<Image> {
        let coded = file.steps(dict, &mut data);
        Image::read(file, dict, data, coded, resources, wanted, 0)
    }
    fn read(file: &File, dict: &Dict, data: Vec<u8>, coded: Option<crate::file::Coded>, resources: Option<&Dict>, wanted: (f32, f32), deep: u32) -> Option<Image> {
        let whole = |long, short| either(file, dict, long, short).whole().and_then(|value| usize::try_from(value).ok());
        let stencil = either(file, dict, "ImageMask", "IM") == Object::Bool(true);
        let (mut width, mut height) = (whole("Width", "W")?, whole("Height", "H")?);
        if width == 0 || height == 0 || width.checked_mul(height)? > MOST {
            return None;
        }
        let mut bits = if stencil { 1 } else { whole("BitsPerComponent", "BPC").unwrap_or(8) };
        let mut data = data;
        // Was die Daten selbst über ihre Farben sagen, falls das Verzeichnis nichts nennt
        let mut own = None;
        match coded.as_ref().map(|coded| coded.name.as_str()) {
            None => {}
            Some("DCTDecode" | "DCT") => {
                let (picture, four) = grafik::jpeg::read_plain(&data, 1 << 15)?;
                (width, height, bits) = (picture.width as usize, picture.height as usize, 8);
                own = Some(if four { 4 } else { 3 });
                data = picture.pixels.iter().flat_map(|pixel| if four { pixel.to_be_bytes() } else { (pixel << 8).to_be_bytes() }.into_iter().take(if four { 4 } else { 3 })).collect();
            }
            Some("CCITTFaxDecode" | "CCF") => {
                data = fax::unpack(&data, coded.as_ref().and_then(|coded| coded.params.as_deref()), height);
                bits = 1;
            }
            Some(_) => return None,
        }
        if !matches!(bits, 1 | 2 | 4 | 8 | 16) {
            return None;
        }
        let named = match either(file, dict, "ColorSpace", "CS") {
            Object::Null => None,
            object => Space::load(file, &object, resources, 0),
        };
        let mut space = named.unwrap_or(match own { Some(4) => Space::Ink, Some(3) => Space::Rgb, _ => Space::Gray });
        let mut parts = space.parts().max(1);
        if let Some(own) = own.filter(|&own| own != parts) {
            // Ein graues JPEG kommt dreimal gleich an.
            if parts == 1 && own == 3 {
                data = data.chunks_exact(3).map(|three| three[0]).collect();
            } else {
                (space, parts) = (if own == 4 { Space::Ink } else { Space::Rgb }, own);
            }
        }
        let decode = file.numbers(&either(file, dict, "Decode", "D"));
        let usual = space.decode(bits.min(8) as u32);
        let decode = if decode.len() >= usual.len() { decode } else { usual };
        let raw = Raw { data, width, height, bits, parts, space, decode, dict };
        let mut image = raw.reduce(file, stencil, wanted)?;
        if deep == 0 && !stencil {
            let (soft, mask) = (file.of(dict, "SMask"), file.of(dict, "Mask"));
            for (one, is_mask) in [(soft, false), (mask, true)] {
                let Object::Stream(stream) = one else { continue };
                let (data, coded) = file.content(&stream);
                image.soft = Image::read(file, &stream.dict, data, coded, None, wanted, 1).map(|mut found| {
                    // Bei einer Maske zeigt 1 (weiß), was wegfällt. Beim anderen ist Weiß die volle Deckung.
                    found.pixels.iter_mut().for_each(|pixel| *pixel = if is_mask && found.stencil { *pixel & 0xff00_0000 } else { (*pixel & 255) << 24 });
                    Rc::new(found)
                });
                break;
            }
        }
        Some(image)
    }
    /// Ein Punkt, x und y von 0 bis 1. Dazwischen wird gemischt.
    pub fn at(&self, x: f32, y: f32, smooth: bool) -> u32 {
        let (x, y) = (x * self.width as f32, y * self.height as f32);
        let mut color = if smooth {
            let (x, y) = ((x - 0.5).max(0.0), (y - 0.5).max(0.0));
            let (left, top) = ((x as usize).min(self.width - 1), (y as usize).min(self.height - 1));
            let (right, bottom) = ((left + 1).min(self.width - 1), (top + 1).min(self.height - 1));
            let (across, down) = (((x - left as f32) * 256.0) as u32, ((y - top as f32) * 256.0) as u32);
            let get = |x: usize, y: usize| self.pixels[y * self.width + x];
            let four = [(get(left, top), (256 - across) * (256 - down)), (get(right, top), across * (256 - down)), (get(left, bottom), (256 - across) * down), (get(right, bottom), across * down)];
            [24, 16, 8, 0].iter().fold(0, |all, shift| all | (four.iter().map(|(pixel, share)| (pixel >> shift & 255) * share).sum::<u32>() + 32768 >> 16) << shift)
        } else {
            self.pixels[(y.max(0.0) as usize).min(self.height - 1) * self.width + (x.max(0.0) as usize).min(self.width - 1)]
        };
        if let Some(soft) = &self.soft {
            let deck = soft.at(x / self.width as f32, y / self.height as f32, smooth) >> 24;
            color = (color >> 24) * deck / 255 << 24 | color & 0xff_ffff;
        }
        color
    }
}
impl Raw<'_> {
    fn value(&self, row: &[u8], at: usize) -> u32 {
        match self.bits {
            8 => row.get(at).copied().unwrap_or(0).into(),
            // Das obere Byte genügt.
            16 => row.get(2 * at).copied().unwrap_or(0).into(),
            bits => {
                let first = at * bits;
                u32::from(row.get(first / 8).copied().unwrap_or(0)) >> (8 - bits - first % 8) & ((1 << bits) - 1)
            }
        }
    }
    fn reduce(&self, file: &File, stencil: bool, wanted: (f32, f32)) -> Option<Image> {
        let by = |real: usize, wanted: f32| ((real as f32 / wanted.max(1.0)) as usize).clamp(1, real);
        let (across, down) = (by(self.width, wanted.0), by(self.height, wanted.1));
        let (width, height) = (self.width.div_ceil(across), self.height.div_ceil(down));
        let mut pixels = Vec::new();
        pixels.try_reserve_exact(width * height).ok()?;
        let most = ((1u32 << self.bits.min(8)) - 1) as f32;
        let real = |part: usize, value: u32| {
            let (low, high) = (self.decode[2 * part], self.decode[2 * part + 1]);
            low + value as f32 / most * (high - low)
        };
        // Farben, die durchsichtig sein sollen
        let holes: Vec<i64> = match file.of(self.dict, "Mask") {
            Object::List(all) if all.len() >= 2 * self.parts => all.iter().map(|one| file.get(one).whole().unwrap_or(0)).collect(),
            _ => Vec::new(),
        };
        // Bei einem Wert je Punkt lohnt sich eine Tabelle, sonst merkt es sich die letzten Farben.
        let table: Vec<u32> = if self.parts == 1 {
            (0..1u32 << self.bits.min(8)).map(|value| match stencil {
                // 0 malt, außer `Decode` dreht es um.
                true => if real(0, value) < 0.5 { 0xff00_0000 } else { 0 },
                false => 0xff00_0000 | self.space.color(&[real(0, value)]),
            }).collect()
        } else {
            Vec::new()
        };
        let plain = matches!(self.space, Space::Rgb) && self.decode[..6] == [0.0, 1.0, 0.0, 1.0, 0.0, 1.0] && self.bits >= 8;
        let mut known = vec![(u32::MAX, 0u32); 1024];
        let stride = (self.width * self.parts * self.bits).div_ceil(8);
        let mut sums = vec![[0u64; 5]; width];
        let mut values = vec![0.0f32; self.parts];
        for y in 0..self.height {
            let row = self.data.get((y * stride).min(self.data.len())..).unwrap_or(&[]);
            if row.is_empty() {
                // Abgeschnitten: Der Rest bleibt durchsichtig.
                pixels.resize(width * height, 0);
                break;
            }
            for x in 0..self.width {
                let mut color = if self.parts == 1 {
                    table[self.value(row, x) as usize]
                } else if plain {
                    let at = 3 * x;
                    0xff00_0000 | self.value(row, at) << 16 | self.value(row, at + 1) << 8 | self.value(row, at + 2)
                } else {
                    let find = |values: &mut [f32]| {
                        values.iter_mut().enumerate().for_each(|(i, value)| *value = real(i, self.value(row, x * self.parts + i)));
                        0xff00_0000 | self.space.color(values)
                    };
                    if self.parts <= 4 {
                        let key = (0..self.parts).fold(0u32, |all, i| all << 8 | self.value(row, x * self.parts + i));
                        let slot = &mut known[(key.wrapping_mul(0x9e37_79b1) >> 22) as usize];
                        if slot.0 != key || slot.1 == 0 {
                            *slot = (key, find(&mut values));
                        }
                        slot.1
                    } else {
                        find(&mut values)
                    }
                };
                if !holes.is_empty() && (0..self.parts).all(|i| (holes[2 * i]..=holes[2 * i + 1]).contains(&self.value(row, x * self.parts + i).into())) {
                    color = 0;
                }
                let sum = &mut sums[x / across];
                if color >> 24 != 0 {
                    sum[0] += u64::from(color >> 16 & 255);
                    sum[1] += u64::from(color >> 8 & 255);
                    sum[2] += u64::from(color & 255);
                    sum[3] += 1;
                }
                sum[4] += 1;
            }
            if (y + 1) % down == 0 || y + 1 == self.height {
                pixels.extend(sums.iter_mut().map(|sum| {
                    let [red, green, blue, solid, all] = core::mem::take(sum);
                    let mean = |value: u64| ((value + solid / 2) / solid.max(1)) as u32;
                    (((255 * solid + all / 2) / all.max(1)) as u32) << 24 | mean(red) << 16 | mean(green) << 8 | mean(blue)
                }));
            }
        }
        Some(Image { width, height, pixels, soft: None, stencil })
    }
}
