// SPDX-License-Identifier: GPL-2.0-or-later
//! Farben der Datei auf dem Bildschirm. Druckfarben mischen sich nicht wie Licht: Dafür liegt an jeder Ecke des Farbraums, was dort auf
//! Papier zu sehen ist, dazwischen wird gemischt.
use crate::{file::File, function::Function, math::pow, object::{Dict, Object}};
use alloc::{rc::Rc, vec, vec::Vec};

#[derive(Clone)]
pub enum Space {
    Gray,
    Rgb,
    Ink,
    Lab { white: [f32; 3], range: Vec<f32> },
    Indexed(Rc<(Space, Vec<u8>)>),
    /// Sonderfarben: wie viele und wie sie sich ersatzweise zusammensetzen
    Tint(Rc<(usize, Space, Option<Function>)>),
    /// Ein Muster. Hat es selbst keine Farbe, gilt der Raum darin.
    Pattern(Option<Rc<Space>>),
}
/// Papier, dann der Reihe nach Cyan (1), Magenta (2), Gelb (4) und Schwarz (8) voll aufgetragen
const CORNERS: [[u8; 3]; 16] = [[255, 255, 255], [0, 174, 239], [236, 0, 140], [46, 49, 146], [255, 242, 0], [0, 166, 81], [237, 28, 36], [54, 54, 57],
    [35, 31, 32], [0, 20, 30], [30, 0, 12], [6, 2, 14], [32, 28, 0], [0, 18, 6], [28, 2, 2], [0, 0, 0]];

fn byte(value: f32) -> u32 {
    (value.clamp(0.0, 1.0) * 255.0 + 0.5) as u32
}
pub fn ink(all: [f32; 4]) -> u32 {
    let mut out = [0.0f32; 3];
    let all = all.map(|one| one.clamp(0.0, 1.0));
    for (i, corner) in CORNERS.iter().enumerate() {
        let weight: f32 = all.iter().enumerate().map(|(j, one)| if i >> j & 1 == 1 { *one } else { 1.0 - one }).product();
        if weight > 0.0 {
            out.iter_mut().zip(corner).for_each(|(to, &one)| *to += weight * f32::from(one));
        }
    }
    out.iter().fold(0, |all, one| all << 8 | (one + 0.5) as u32)
}
impl Space {
    /// `resources` nennt eigene Namen für Farbräume.
    pub fn load(file: &File, object: &Object, resources: Option<&Dict>, deep: u32) -> Option<Space> {
        if deep > 8 {
            return None;
        }
        let object = file.get(object);
        if let Some(name) = object.name() {
            return Some(match name {
                "DeviceGray" | "G" | "CalGray" => Space::Gray,
                "DeviceRGB" | "RGB" | "CalRGB" => Space::Rgb,
                "DeviceCMYK" | "CMYK" => Space::Ink,
                "Pattern" => Space::Pattern(None),
                _ => {
                    let own = resources.map(|all| file.of(all, "ColorSpace"))?;
                    return Space::load(file, own.dict()?.get(name)?, None, deep + 1);
                }
            });
        }
        let all = object.list()?;
        let at = |i: usize| all.get(i).map(|one| file.get(one)).unwrap_or_default();
        let next = |i: usize| Space::load(file, all.get(i)?, resources, deep + 1);
        Some(match at(0).name()? {
            "ICCBased" => {
                let profile = at(1);
                let dict = profile.dict()?;
                match file.of(dict, "N").whole() {
                    Some(1) => Space::Gray,
                    Some(3) => match file.of(dict, "Alternate") {
                        Object::List(other) => Space::load(file, &Object::List(other), None, deep + 1).filter(|space| matches!(space, Space::Lab { .. })).unwrap_or(Space::Rgb),
                        _ => Space::Rgb,
                    },
                    Some(4) => Space::Ink,
                    _ => return Space::load(file, dict.get("Alternate")?, resources, deep + 1),
                }
            }
            "Lab" => {
                let dict = at(1);
                let numbers = |name| dict.dict().map(|dict| file.numbers_of(dict, name)).unwrap_or_default();
                let white = numbers("WhitePoint").first_chunk().copied().unwrap_or([0.9505, 1.0, 1.089]);
                let range = numbers("Range");
                Space::Lab { white, range: if range.len() == 4 { range } else { vec![-100.0, 100.0, -100.0, 100.0] } }
            }
            "Indexed" | "I" => {
                let table = match at(3) {
                    Object::Text(text) => text,
                    Object::Stream(stream) => file.content(&stream).0,
                    _ => return None,
                };
                Space::Indexed(Rc::new((next(1)?, table)))
            }
            kind @ ("Separation" | "DeviceN") => {
                let names = at(1);
                let count = if kind == "DeviceN" { names.list()?.len() } else { 1 };
                Space::Tint(Rc::new((count.clamp(1, 32), next(2)?, Function::load(file, all.get(3)?, 0))))
            }
            "Pattern" => Space::Pattern(next(1).map(Rc::new)),
            _ => return Space::load(file, &at(0), resources, deep + 1),
        })
    }
    pub fn parts(&self) -> usize {
        match self {
            Space::Gray | Space::Indexed(_) => 1,
            Space::Rgb | Space::Lab { .. } => 3,
            Space::Ink => 4,
            Space::Tint(all) => all.0,
            Space::Pattern(under) => under.as_ref().map_or(0, |space| space.parts()),
        }
    }
    /// Womit es losgeht, wenn niemand eine Farbe nennt
    pub fn first(&self) -> Vec<f32> {
        match self {
            Space::Ink => vec![0.0, 0.0, 0.0, 1.0],
            Space::Tint(all) => vec![1.0; all.0],
            _ => vec![0.0; self.parts()],
        }
    }
    /// Welche Werte ein Bild in diesem Raum ohne eigene Angabe hat
    pub fn decode(&self, bits: u32) -> Vec<f32> {
        match self {
            Space::Indexed(_) => vec![0.0, ((1u32 << bits) - 1) as f32],
            Space::Lab { range, .. } => [&[0.0, 100.0], &range[..]].concat(),
            _ => [0.0, 1.0].repeat(self.parts().max(1)),
        }
    }
    /// 0xRRGGBB
    pub fn color(&self, all: &[f32]) -> u32 {
        let at = |i: usize| all.get(i).copied().unwrap_or(0.0);
        match self {
            Space::Gray => byte(at(0)) * 0x01_0101,
            Space::Rgb => byte(at(0)) << 16 | byte(at(1)) << 8 | byte(at(2)),
            Space::Ink => ink([at(0), at(1), at(2), at(3)]),
            Space::Lab { white, range } => {
                let (a, b) = (at(1).max(range[0]).min(range[1]), at(2).max(range[2]).min(range[3]));
                let middle = (at(0).clamp(0.0, 100.0) + 16.0) / 116.0;
                let back = |x: f32| if x >= 6.0 / 29.0 { x * x * x } else { 108.0 / 841.0 * (x - 4.0 / 29.0) };
                let [x, y, z] = [back(middle + a / 500.0) * white[0] * 0.9505 / white[0].max(0.1), back(middle), back(middle - b / 200.0) * 1.089];
                let curve = |value: f32| if value <= 0.003_130_8 { 12.92 * value } else { 1.055 * pow(value, 1.0 / 2.4) - 0.055 };
                let [red, green, blue] = [3.2406 * x - 1.5372 * y - 0.4986 * z, -0.9689 * x + 1.8758 * y + 0.0415 * z, 0.0557 * x - 0.2040 * y + 1.0570 * z].map(curve);
                byte(red) << 16 | byte(green) << 8 | byte(blue)
            }
            Space::Indexed(own) => {
                let (base, table) = &**own;
                let count = base.parts();
                let from = at(0).max(0.0) as usize * count;
                let decode = base.decode(8);
                let values: Vec<f32> = (0..count).map(|i| {
                    let (low, high) = (decode[2 * i], decode[2 * i + 1]);
                    low + f32::from(table.get(from + i).copied().unwrap_or(0)) / 255.0 * (high - low)
                }).collect();
                base.color(&values)
            }
            Space::Tint(own) => {
                let (_, other, function) = &**own;
                match function {
                    Some(function) => other.color(&function.at(all)),
                    None => byte(1.0 - at(0)) * 0x01_0101,
                }
            }
            Space::Pattern(under) => under.as_ref().map_or(0, |space| space.color(all)),
        }
    }
}
