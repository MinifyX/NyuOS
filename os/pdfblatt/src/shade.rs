// SPDX-License-Identifier: GPL-2.0-or-later
//! Verläufe: entlang einer Linie, zwischen zwei Kreisen und solche, die für jeden Ort eine Farbe ausrechnen
use crate::{color::Space, file::File, function::Function, math::*, object::{Dict, Object}, raster::Path};
use alloc::vec::Vec;

enum Kind {
    /// Von einem Punkt zum anderen
    Line([f32; 4]),
    /// x, y und Radius beider Kreise
    Circles([f32; 6]),
    Place(Matrix, Function),
}
pub struct Shade {
    kind: Kind,
    /// Die Farben von Anfang bis Ende in 256 Schritten
    colors: Vec<u32>,
    space: Space,
    extend: [bool; 2],
    pub bounds: Option<[f32; 4]>,
    pub back: Option<u32>,
}
impl Shade {
    pub fn load(file: &File, object: &Object, resources: Option<&Dict>) -> Option<Shade> {
        let object = file.get(object);
        let dict = object.dict()?;
        let numbers = |name| file.numbers_of(dict, name);
        let space = Space::load(file, dict.get("ColorSpace")?, resources, 0)?;
        let function = dict.get("Function").and_then(|one| Function::load(file, one, 0));
        let extend = file.of(dict, "Extend");
        let extend = [0, 1].map(|i| extend.list().and_then(|all| all.get(i)).map(|one| file.get(one)) == Some(Object::Bool(true)));
        let coords = numbers("Coords");
        let kind = match file.of(dict, "ShadingType").whole()? {
            1 => Kind::Place(Matrix::of(&numbers("Matrix")).unwrap_or(Matrix::ONE).back()?, Function::load(file, dict.get("Function")?, 0)?),
            2 => Kind::Line(*coords.first_chunk()?),
            3 => Kind::Circles(*coords.first_chunk()?),
            _ => return None,
        };
        let domain = numbers("Domain");
        let (from, to) = if let [from, to, ..] = domain[..] { (from, to) } else { (0.0, 1.0) };
        let colors = match (&kind, &function) {
            (Kind::Place(..), _) => Vec::new(),
            (_, function) => (0..256).map(|i| {
                let t = from + (to - from) * i as f32 / 255.0;
                Some(space.color(&function.as_ref()?.at(&[t])))
            }).collect::<Option<Vec<u32>>>()?,
        };
        let back = Some(numbers("Background")).filter(|all| !all.is_empty()).map(|all| space.color(&all));
        Some(Shade { kind, colors, space, extend, bounds: numbers("BBox").first_chunk().copied(), back })
    }
    /// Die Farbe an einer Stelle, durchsichtig wo der Verlauf nicht hinkommt
    pub fn at(&self, x: f32, y: f32) -> u32 {
        let along = match &self.kind {
            Kind::Place(back, function) => {
                let (x, y) = back.to((x, y));
                return 0xff00_0000 | self.space.color(&function.at(&[x, y]));
            }
            Kind::Line([x0, y0, x1, y1]) => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let long = dx * dx + dy * dy;
                if long == 0.0 { None } else { Some(((x - x0) * dx + (y - y0) * dy) / long).filter(|&t| self.reaches(t)) }
            }
            &Kind::Circles([x0, y0, r0, x1, y1, r1]) => {
                // Der größte Kreis zwischen beiden, auf dem der Punkt liegt
                let (dx, dy, dr, px, py) = (x1 - x0, y1 - y0, r1 - r0, x - x0, y - y0);
                let (a, b, c) = (dx * dx + dy * dy - dr * dr, px * dx + py * dy + r0 * dr, px * px + py * py - r0 * r0);
                let fits = |t: f32| self.reaches(t) && r0 + t * dr >= 0.0;
                if a.abs() < 1e-6 {
                    if b == 0.0 { None } else { Some(c / (2.0 * b)).filter(|&t| fits(t)) }
                } else {
                    let root = b * b - a * c;
                    if root < 0.0 { None } else {
                        let root = sqrt(root);
                        let (first, second) = ((b + root) / a, (b - root) / a);
                        [first.max(second), first.min(second)].into_iter().find(|&t| fits(t))
                    }
                }
            }
        };
        match along {
            Some(t) => 0xff00_0000 | self.colors[(t.clamp(0.0, 1.0) * 255.0 + 0.5) as usize],
            None => self.back.map_or(0, |color| 0xff00_0000 | color),
        }
    }
    fn reaches(&self, t: f32) -> bool {
        (t >= 0.0 || self.extend[0]) && (t <= 1.0 || self.extend[1])
    }
    /// Sein eigener Rand, falls er einen hat
    pub fn edge(&self, matrix: &Matrix) -> Option<Path> {
        let [left, bottom, right, top] = self.bounds?;
        let mut path = Path::default();
        path.polygon(&[(left, bottom), (right, bottom), (right, top), (left, top)].map(|point| matrix.to(point)));
        Some(path)
    }
}
