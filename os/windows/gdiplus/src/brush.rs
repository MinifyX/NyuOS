// SPDX-License-Identifier: GPL-2.0-or-later
//! Pinsel. Farben sind 0xAARRGGBB.
use crate::{attributes::Attributes, image::Image, matrix::*, path::*, *};
use alloc::{rc::Rc, vec, vec::Vec};
use grafik::Rect;

#[derive(Clone)]
pub enum Brush {
    Solid(u32),
    Line(Line),
    Hatch { style: i32, front: u32, back: u32 },
    Texture(Texture),
    Rings(Rings),
}
/// Verlauf quer zu der Strecke von `from` nach `to`. Danach fängt er von vorn an, oder er läuft gespiegelt zurück.
#[derive(Clone)]
pub struct Line {
    from: Point,
    to: Point,
    area: [f32; 4],
    colors: [u32; 2],
    wrap: i32,
    /// Wie weit die Farbe an welcher Stelle ist
    blend: Vec<[f32; 2]>,
    /// Eigene Farben an festen Stellen, sie gehen vor.
    steps: Vec<(f32, u32)>,
    matrix: Matrix,
    gamma: i32,
}
#[derive(Clone)]
pub struct Texture {
    image: Rc<Image>,
    wrap: i32,
    matrix: Matrix,
}
/// Verlauf vom Rand eines Umrisses zu einem Punkt in der Mitte
#[derive(Clone)]
pub struct Rings {
    path: Path,
    points: Vec<Point>,
    center: Point,
    middle: u32,
    around: Vec<u32>,
    wrap: i32,
    blend: Vec<[f32; 2]>,
    steps: Vec<(f32, u32)>,
    focus: [f32; 2],
    matrix: Matrix,
    gamma: i32,
}
/// Farbe mit eingerechneter Durchsicht, so wird gemischt.
pub fn premultiplied(color: u32) -> u32 {
    let alpha = color >> 24;
    if alpha == 255 {
        return color;
    }
    let part = |shift: u32| ((color >> shift & 255) * alpha + 127) / 255 << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}
fn mixed(colors: [u32; 2], part: f64) -> u32 {
    [24, 16, 8, 0].iter().fold(0, |all, &shift| {
        let [a, b] = colors.map(|color| f64::from(color >> shift & 255));
        all | ((a + (b - a) * part + 0.5) as u32) << shift
    })
}
/// Wert einer Kurve aus geraden Stücken
fn curve(points: &[[f32; 2]], part: f64) -> f64 {
    let after = points.iter().position(|point| f64::from(point[0]) >= part).unwrap_or(points.len() - 1).max(1);
    let ([a, from], [b, to]) = (points[after - 1].map(f64::from), points[after].map(f64::from));
    if b <= a { to } else { from + (to - from) * ((part - a) / (b - a)).clamp(0.0, 1.0) }
}
fn stepped(steps: &[(f32, u32)], part: f64) -> u32 {
    let after = steps.iter().position(|step| f64::from(step.0) >= part).unwrap_or(steps.len() - 1).max(1);
    let ((a, from), (b, to)) = (steps[after - 1], steps[after]);
    let (a, b) = (f64::from(a), f64::from(b));
    mixed([from, to], if b <= a { 1.0 } else { ((part - a) / (b - a)).clamp(0.0, 1.0) })
}
/// Zerlegt eine Stelle in ganze Wiederholung und Rest von 0 bis 1.
fn repeated(place: f64, mirrored: bool) -> f64 {
    let whole = place as i64 - i64::from(place < 0.0);
    let part = place - whole as f64;
    if mirrored && whole % 2 != 0 { 1.0 - part } else { part }
}
impl Line {
    fn new(from: Point, to: Point, colors: [u32; 2], wrap: i32) -> Line {
        let area = [from.x.min(to.x), from.y.min(to.y), (to.x - from.x).abs(), (to.y - from.y).abs()].map(|value| value as f32);
        Line { from, to, area, colors, wrap, blend: Vec::new(), steps: Vec::new(), matrix: Matrix::NONE, gamma: 0 }
    }
    fn color(&self, point: Point) -> u32 {
        let point = if self.matrix.is_plain() { point } else { self.matrix.inverse().map_or(point, |back| back.apply(point)) };
        let (way, here) = (self.to - self.from, point - self.from);
        let part = repeated((here.x * way.x + here.y * way.y) / (way.x * way.x + way.y * way.y), self.wrap & 1 != 0);
        match (self.steps.len(), self.blend.len()) {
            (2.., _) => stepped(&self.steps, part),
            (_, 2..) => mixed(self.colors, curve(&self.blend, part)),
            _ => mixed(self.colors, part),
        }
    }
}
/// Zeilen eines Musters aus 8 mal 8 Punkten, das linke Bit zuerst
fn hatch(style: i32) -> [u8; 8] {
    // Reihenfolge, in der sich ein Feld aus 8 mal 8 Punkten gleichmäßig füllt
    fn order(x: u32, y: u32) -> u32 {
        (0..3).fold(0, |all, bit| {
            let (a, b) = (x >> bit & 1, y >> bit & 1);
            all | ((a ^ b) << 1 | b) << (2 * (2 - bit))
        })
    }
    let from = |work: &dyn Fn(u32, u32) -> bool| {
        let mut rows = [0u8; 8];
        (0..64).filter(|at| work(at % 8, at / 8)).for_each(|at| rows[at as usize / 8] |= 0x80 >> (at % 8));
        rows
    };
    let share = |count: u32| from(&|x, y| order(x, y) < count);
    match style {
        0 => from(&|_, y| y == 0),
        1 => from(&|x, _| x == 0),
        2 => from(&|x, y| x == y),
        3 => from(&|x, y| x + y == 7),
        4 => from(&|x, y| x == 0 || y == 0),
        5 => from(&|x, y| x == y || x + y == 7),
        6..=17 => share([3, 6, 13, 16, 19, 26, 32, 38, 45, 48, 51, 58][style as usize - 6]),
        18 => from(&|x, y| x % 4 == y % 4),
        19 => from(&|x, y| (x + y) % 4 == 3),
        20 => from(&|x, y| (x + 4 - y % 4) % 4 < 2),
        21 => from(&|x, y| (x + y) % 4 > 1),
        22 => from(&|x, y| (x + 8 - y) % 8 < 3),
        23 => from(&|x, y| (x + y) % 8 > 4),
        24 => from(&|x, _| x % 4 == 0),
        25 => from(&|_, y| y % 4 == 0),
        26 => from(&|x, _| x % 2 == 1),
        27 => from(&|_, y| y % 2 == 0),
        28 => from(&|x, _| x % 4 < 2),
        29 => from(&|_, y| y % 4 < 2),
        30 => from(&|x, y| (2..6).contains(&y) && x % 4 == (y - 2) % 4),
        31 => from(&|x, y| (2..6).contains(&y) && x % 4 == 3 - (y - 2) % 4),
        32 => from(&|x, y| y % 8 == 0 && x < 4 || y % 8 == 4 && x >= 4),
        33 => from(&|x, y| x == 0 && y < 4 || x == 4 && y >= 4),
        34 => from(&|x, y| order(x * 5 + y, y * 3 + x) % 64 < 8),
        35 => from(&|x, y| order(x * 5 + y, y * 3 + x) % 64 < 24),
        36 => from(&|x, y| y % 4 == if x % 8 < 4 { x % 4 } else { 3 - x % 4 }),
        37 => from(&|x, y| y % 4 == [1, 2, 2, 1, 0, 0, 1, 1][x as usize]),
        38 => from(&|x, y| x + y == 7 || y > 3 && x == y),
        39 => from(&|x, y| y == 0 || y == 4 || x == if y < 4 { 0 } else { 4 }),
        40 => from(&|x, y| if y % 4 == 0 { x < 4 } else { (x + y) % 4 == 0 }),
        41 => from(&|x, y| if y < 4 { (x + y) % 2 == 0 } else { x >= 4 || (x + y) % 2 == 0 }),
        42 => from(&|x, y| x == 7 && (3..5).contains(&y) || x == 0 && y == 5 || x == 3 && y == 0),
        43 => from(&|x, y| y == 0 && x % 2 == 0 || x == 0 && y % 2 == 0),
        44 => from(&|x, y| (x == y || x + y == 8) && x % 2 == 0),
        45 => from(&|x, y| y < 4 && x + y == 4 || y < 4 && x == y + 4 || y >= 4 && x == 4),
        46 => from(&|x, y| y % 2 == 0 || (x + y) % 4 == 1),
        47 => from(&|x, y| (x % 4 + y % 4) % 7 != 0 && (x / 4 + y / 4) % 2 == 0),
        48 => from(&|x, y| x % 4 == 0 || y % 4 == 0),
        49 => from(&|x, y| (x / 2 + y / 2) % 2 == 0),
        50 => from(&|x, y| (x / 4 + y / 4) % 2 == 0),
        51 => from(&|x, y| x == y || (x + y) % 8 == 0),
        _ => from(&|x, y| (x as i32 - 3).abs() + (y as i32 - 3).abs() <= 3),
    }
}
impl Texture {
    fn color(&self, point: Point) -> u32 {
        let point = if self.matrix.is_plain() { point } else { self.matrix.inverse().map_or(point, |back| back.apply(point)) };
        let side = |value: f64, length: i32, mirrored: bool| {
            let whole = value.clamp(-1e9, 1e9) as i32 - i32::from(value < 0.0 && value as i32 as f64 != value);
            let (tile, at) = (whole.div_euclid(length), whole.rem_euclid(length));
            (tile, if mirrored && tile % 2 != 0 { length - 1 - at } else { at })
        };
        let (across, x) = side(point.x, self.image.width, self.wrap & 1 != 0);
        let (along, y) = side(point.y, self.image.height, self.wrap & 2 != 0);
        if self.wrap == 4 && (across, along) != (0, 0) { 0 } else { self.image.get(x, y) }
    }
}
impl Rings {
    fn color(&self, point: Point) -> u32 {
        let point = if self.matrix.is_plain() { point } else { self.matrix.inverse().map_or(point, |back| back.apply(point)) };
        let here = point - self.center;
        // In welchem Dreieck aus Mitte und einer Kante liegt der Punkt?
        for i in 0..self.points.len() {
            let next = (i + 1) % self.points.len();
            let (a, b) = (self.points[i] - self.center, self.points[next] - self.center);
            let size = a.x * b.y - a.y * b.x;
            if size.abs() < 1e-12 {
                continue;
            }
            let (s, t) = ((here.x * b.y - here.y * b.x) / size, (a.x * here.y - a.y * here.x) / size);
            // Ungleiche Fokuswerte verschieben die Grenzen zwischen den Kanten, dann prüft `toward_core` selbst.
            if self.focus == [0.0; 2] && (s < -1e-9 || t < -1e-9 || s + t > 1.0 + 1e-9) {
                continue;
            }
            let (part, along) = match self.focus {
                [0.0, 0.0] => (1.0 - (s + t).clamp(0.0, 1.0), if s + t > 0.0 { t / (s + t) } else { 0.0 }),
                focus => match toward_core(here, a, b, focus) {
                    Some(place) => place,
                    None => continue,
                },
            };
            if self.steps.len() > 1 {
                return stepped(&self.steps, part);
            }
            let color = |i: usize| self.around[i.min(self.around.len() - 1)];
            let rim = mixed([color(i), color(next)], along);
            return mixed([rim, self.middle], if self.blend.len() > 1 { curve(&self.blend, part) } else { part });
        }
        if self.focus != [0.0; 2] && self.is_inside(here) { if self.steps.len() > 1 { stepped(&self.steps, 1.0) } else { self.full() } } else { 0 }
    }
    /// Die Farbe ganz innen
    fn full(&self) -> u32 {
        let rim = self.around[0];
        mixed([rim, self.middle], if self.blend.len() > 1 { curve(&self.blend, 1.0) } else { 1.0 })
    }
    /// Liegt die Stelle, gemessen von der Mitte, in dem Umriss?
    fn is_inside(&self, here: Point) -> bool {
        let count = self.points.len();
        let crossed = (0..count).filter(|&i| {
            let (a, b) = (self.points[i] - self.center, self.points[(i + 1) % count] - self.center);
            (a.y > here.y) != (b.y > here.y) && here.x < a.x + (here.y - a.y) / (b.y - a.y) * (b.x - a.x)
        });
        crossed.count() % 2 == 1
    }
}
/// Der Kern in der Mitte ist so groß wie der Umriss mal `focus` und hat überall die mittlere Farbe. Zwischen einer Kante `a`–`b` und derselben am Kern
/// liegt ein Viereck. Wo darin liegt `here`: wie weit nach innen und wie weit entlang der Kante?
fn toward_core(here: Point, a: Point, b: Point, focus: [f32; 2]) -> Option<(f64, f64)> {
    let cross = |p: Point, q: Point| p.x * q.y - p.y * q.x;
    let core = |p: Point| Point { x: p.x * f64::from(focus[0]), y: p.y * f64::from(focus[1]) };
    let (step, side) = (core(a) - a, b - a);
    let turn = core(b) - b - step;
    // here = a + t·step + s·(side + t·turn), s fällt beim Kreuzprodukt weg.
    let (two, one, none) = (cross(step, turn) * -1.0, cross(here - a, turn) - cross(step, side), cross(here - a, side));
    let root = crate::path::root((one * one - 4.0 * two * none).max(0.0));
    let found = if two.abs() < 1e-9 * one.abs().max(1.0) { [-none / one; 2] } else { [(-one - root) / (2.0 * two), (-one + root) / (2.0 * two)] };
    found.into_iter().filter(|t| (-1e-6..=1.0 + 1e-6).contains(t)).find_map(|t| {
        let (from, way) = (a + step * t, side + turn * t);
        let size = way.x * way.x + way.y * way.y;
        let along = if size < 1e-12 { 0.0 } else { ((here - from).x * way.x + (here - from).y * way.y) / size };
        (-1e-6..=1.0 + 1e-6).contains(&along).then_some((t.clamp(0.0, 1.0), along.clamp(0.0, 1.0)))
    })
}
impl Brush {
    /// Eingerechnete Farbe an dieser Stelle. `spot` ist der Punkt auf dem Ziel, Muster richten sich danach.
    pub fn color(&self, point: Point, spot: (i32, i32)) -> u32 {
        match self {
            Brush::Solid(color) => premultiplied(*color),
            Brush::Line(line) => premultiplied(line.color(point)),
            Brush::Hatch { style, front, back } => {
                let row = hatch(*style)[(spot.1 & 7) as usize];
                premultiplied(if row & 0x80 >> (spot.0 & 7) != 0 { *front } else { *back })
            }
            Brush::Texture(texture) => texture.color(point),
            Brush::Rings(rings) => premultiplied(rings.color(point)),
        }
    }
    /// Für viele Punkte: rechnet Muster und Verzerrung nur einmal aus.
    pub fn painter(&self) -> impl Fn(Point, (i32, i32)) -> u32 + '_ {
        let (rows, solid) = match self {
            Brush::Hatch { style, .. } => (hatch(*style), 0),
            Brush::Solid(color) => ([0; 8], premultiplied(*color)),
            _ => ([0; 8], 0),
        };
        move |point, spot| match self {
            Brush::Solid(_) => solid,
            Brush::Hatch { front, back, .. } => premultiplied(if rows[(spot.1 & 7) as usize] & 0x80 >> (spot.0 & 7) != 0 { *front } else { *back }),
            _ => self.color(point, spot),
        }
    }
    pub fn kind(&self) -> i32 {
        match self {
            Brush::Solid(_) => 0,
            Brush::Hatch { .. } => 1,
            Brush::Texture(_) => 2,
            Brush::Rings(_) => 3,
            Brush::Line(_) => 4,
        }
    }
    fn matrix(&mut self) -> Option<&mut Matrix> {
        match self {
            Brush::Line(Line { matrix, .. }) | Brush::Texture(Texture { matrix, .. }) | Brush::Rings(Rings { matrix, .. }) => Some(matrix),
            _ => None,
        }
    }
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateSolidFill(color: u32, brush: *mut u64) -> Status {
    if ready() { give(brush, Brush::Solid(color)) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetSolidFillColor(brush: u64, new: u32) -> Status {
    match take::<Brush>(brush) {
        Some(Brush::Solid(color)) => (*color = new, OK).1,
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetSolidFillColor(brush: u64, result: *mut u32) -> Status {
    match take::<Brush>(brush) {
        Some(Brush::Solid(color)) => put(result, *color),
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetBrushType(brush: u64, kind: *mut i32) -> Status {
    let Some(brush) = take::<Brush>(brush) else { return INVALID };
    put(kind, brush.kind())
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneBrush(brush: u64, clone: *mut u64) -> Status {
    take::<Brush>(brush).map_or(INVALID, |brush| give(clone, brush.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteBrush(brush: u64) -> Status {
    drop_of::<Brush>(brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateHatchBrush(style: i32, front: u32, back: u32, brush: *mut u64) -> Status {
    match () {
        _ if !ready() => NOT_STARTED,
        _ if !(0..=52).contains(&style) => INVALID,
        _ => give(brush, Brush::Hatch { style, front, back }),
    }
}
macro_rules! of_hatch {
    ($($name:ident $field:ident $kind:ty;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(brush: u64, result: *mut $kind) -> Status {
            match take::<Brush>(brush) {
                Some(Brush::Hatch { $field, .. }) => put(result, *$field),
                _ => INVALID,
            }
        }
    )* };
}
of_hatch! { GdipGetHatchStyle style i32; GdipGetHatchForegroundColor front u32; GdipGetHatchBackgroundColor back u32; }

// ---- gerade Verläufe ----
unsafe fn between<T: Value>(from: *const [T; 2], to: *const [T; 2], first: u32, second: u32, wrap: i32, brush: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    // Ohne Wiederholung (4) gibt es keinen Verlauf.
    let (Some(from), Some(to), 0..=3) = (points(from, 1), points(to, 1), wrap) else { return INVALID };
    if from[0] == to[0] {
        return NO_MEMORY; // Das meldet auch Windows für eine leere Strecke.
    }
    give(brush, Brush::Line(Line::new(from[0], to[0], [first, second], wrap)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushI(from: *const [i32; 2], to: *const [i32; 2], first: u32, second: u32, wrap: i32, brush: *mut u64) -> Status {
    between(from, to, first, second, wrap, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrush(from: *const [f32; 2], to: *const [f32; 2], first: u32, second: u32, wrap: i32, brush: *mut u64) -> Status {
    between(from, to, first, second, wrap, brush)
}
/// Der Verlauf geht in Richtung `angle` durch das ganze Rechteck. `scaled`: Der Winkel gilt für ein Quadrat, das dann mit verzerrt wird.
unsafe fn across<T: Value>(area: *const [T; 4], colors: [u32; 2], angle: f64, scaled: bool, wrap: i32, brush: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let Some([x, y, width, height]) = area.cast::<[T; 4]>().as_ref().map(|area| area.map(T::wide)) else { return INVALID };
    if !(0..=3).contains(&wrap) || !angle.is_finite() || !(x + y + width + height).is_finite() {
        return INVALID;
    }
    if width == 0.0 || height == 0.0 {
        return NO_MEMORY;
    }
    let (mut sine, mut cosine) = path::angle(angle);
    if scaled {
        // Die Linie gleicher Farbe wird mit verzerrt, der Verlauf steht danach wieder senkrecht darauf.
        (cosine, sine) = (cosine * height, sine * width);
        let long = root(cosine * cosine + sine * sine);
        (cosine, sine) = (cosine / long, sine / long);
    }
    // So weit reicht das Rechteck von seiner Mitte aus in diese Richtung.
    let reach = (width * cosine).abs() / 2.0 + (height * sine).abs() / 2.0;
    let (middle, way) = (at(x + width / 2.0, y + height / 2.0), at(cosine, sine) * reach);
    let mut line = Line::new(middle - way, middle + way, colors, wrap);
    line.area = [x, y, width, height].map(|value| value as f32);
    give(brush, Brush::Line(line))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushFromRectWithAngle(area: *const [f32; 4], first: u32, second: u32, angle: f32, scaled: i32, wrap: i32, brush: *mut u64) -> Status {
    across(area, [first, second], angle.into(), scaled != 0, wrap, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushFromRectWithAngleI(area: *const [i32; 4], first: u32, second: u32, angle: f32, scaled: i32, wrap: i32, brush: *mut u64) -> Status {
    across(area, [first, second], angle.into(), scaled != 0, wrap, brush)
}
/// 0 nach rechts, 1 nach unten, 2 nach rechts unten, 3 nach links unten
fn way(mode: i32) -> Option<f64> {
    [0.0, 90.0, 45.0, 135.0].get(usize::try_from(mode).ok()?).copied()
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushFromRect(area: *const [f32; 4], first: u32, second: u32, mode: i32, wrap: i32, brush: *mut u64) -> Status {
    way(mode).map_or(INVALID, |angle| across(area, [first, second], angle, true, wrap, brush))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushFromRectI(area: *const [i32; 4], first: u32, second: u32, mode: i32, wrap: i32, brush: *mut u64) -> Status {
    way(mode).map_or(INVALID, |angle| across(area, [first, second], angle, true, wrap, brush))
}
unsafe fn line<'a>(brush: u64) -> Option<&'a mut Line> {
    if let Some(Brush::Line(line)) = take::<Brush>(brush) { Some(line) } else { None }
}
unsafe fn rings<'a>(brush: u64) -> Option<&'a mut Rings> {
    if let Some(Brush::Rings(rings)) = take::<Brush>(brush) { Some(rings) } else { None }
}
unsafe fn texture<'a>(brush: u64) -> Option<&'a mut Texture> {
    if let Some(Brush::Texture(texture)) = take::<Brush>(brush) { Some(texture) } else { None }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetLineColors(brush: u64, first: u32, second: u32) -> Status {
    line(brush).map_or(INVALID, |line| (line.colors = [first, second], OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetLineColors(brush: u64, colors: *mut [u32; 2]) -> Status {
    line(brush).map_or(INVALID, |line| put(colors, line.colors))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetLineRect(brush: u64, area: *mut [f32; 4]) -> Status {
    line(brush).map_or(INVALID, |line| put(area, line.area))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetLineRectI(brush: u64, area: *mut [i32; 4]) -> Status {
    line(brush).map_or(INVALID, |line| put(area, line.area.map(|value| round(value.into()))))
}

/// Stellen von 0 bis 1 in aufsteigender Reihe, dazu ein Wert
unsafe fn table<T: Copy>(values: *const T, places: *const f32, count: i32) -> Option<Vec<(f32, T)>> {
    if values.is_null() || places.is_null() || count <= 0 {
        return None;
    }
    let all: Vec<(f32, T)> = (0..count as usize).map(|i| (places.add(i).read_unaligned(), values.add(i).read_unaligned())).collect();
    let is_whole = count == 1 || all[0].0 == 0.0 && all[all.len() - 1].0 == 1.0 && all.windows(2).all(|pair| pair[0].0 <= pair[1].0);
    is_whole.then_some(all)
}
/// Von 0 auf `scale` bei `focus` und wieder zurück, gerade oder als Glocke
fn bell(focus: f32, scale: f32, round: bool) -> Option<Vec<[f32; 2]>> {
    if !(0.0..=1.0).contains(&focus) || !(0.0..=1.0).contains(&scale) {
        return None;
    }
    if !round {
        return Some(match focus {
            0.0 => vec![[0.0, scale], [1.0, 0.0]],
            1.0 => vec![[0.0, 0.0], [1.0, scale]],
            _ => vec![[0.0, 0.0], [focus, scale], [1.0, 0.0]],
        });
    }
    const STEPS: usize = 64;
    // Ein weicher Anlauf zwischen 0 und 1
    let rise = |part: f32| part * part * (3.0 - 2.0 * part);
    Some((0..=2 * STEPS).map(|i| {
        let part = (i % (STEPS + 1)) as f32 / STEPS as f32;
        if i <= STEPS { [focus * part, scale * rise(part)] } else {
            let part = (i - STEPS) as f32 / STEPS as f32;
            [focus + (1.0 - focus) * part, scale * (1.0 - rise(part))]
        }
    }).collect())
}
/// Was gerade und runde Verläufe gemeinsam haben
macro_rules! blends {
    ($find:ident: $set:ident $get:ident $count:ident $set_steps:ident $get_steps:ident $count_steps:ident $linear:ident $sigma:ident) => {
        #[bridge::export]
        pub unsafe extern "system" fn $set(brush: u64, factors: *const f32, places: *const f32, count: i32) -> Status {
            let (Some(brush), Some(all)) = ($find(brush), table(factors, places, count)) else { return INVALID };
            brush.blend = all.into_iter().map(|(place, factor)| [place, factor]).collect();
            brush.steps.clear();
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $count(brush: u64, count: *mut i32) -> Status {
            $find(brush).map_or(INVALID, |brush| put(count, brush.blend.len().max(1) as i32))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(brush: u64, factors: *mut f32, places: *mut f32, count: i32) -> Status {
            let Some(brush) = $find(brush).filter(|_| !factors.is_null() && !places.is_null() && count > 0) else { return INVALID };
            let all = if brush.blend.is_empty() { &[[0.0, 1.0]][..] } else { &brush.blend };
            for (i, [place, factor]) in all.iter().take(count as usize).enumerate() {
                places.add(i).write(*place);
                factors.add(i).write(*factor);
            }
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $set_steps(brush: u64, colors: *const u32, places: *const f32, count: i32) -> Status {
            let (Some(brush), Some(all)) = ($find(brush), table(colors, places, count).filter(|all| all.len() > 1)) else { return INVALID };
            brush.steps = all;
            brush.blend.clear();
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $count_steps(brush: u64, count: *mut i32) -> Status {
            $find(brush).map_or(INVALID, |brush| put(count, brush.steps.len() as i32))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get_steps(brush: u64, colors: *mut u32, places: *mut f32, count: i32) -> Status {
            let Some(brush) = $find(brush).filter(|_| !colors.is_null() && !places.is_null() && count > 0) else { return INVALID };
            if brush.steps.is_empty() {
                return 1;
            }
            for (i, (place, color)) in brush.steps.iter().take(count as usize).enumerate() {
                places.add(i).write(*place);
                colors.add(i).write(*color);
            }
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $linear(brush: u64, focus: f32, scale: f32) -> Status {
            let (Some(brush), Some(blend)) = ($find(brush), bell(focus, scale, false)) else { return INVALID };
            (brush.blend, brush.steps) = (blend, Vec::new());
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $sigma(brush: u64, focus: f32, scale: f32) -> Status {
            let (Some(brush), Some(blend)) = ($find(brush), bell(focus, scale, true)) else { return INVALID };
            (brush.blend, brush.steps) = (blend, Vec::new());
            OK
        }
    };
}
blends! { line: GdipSetLineBlend GdipGetLineBlend GdipGetLineBlendCount GdipSetLinePresetBlend GdipGetLinePresetBlend GdipGetLinePresetBlendCount GdipSetLineLinearBlend GdipSetLineSigmaBlend }
blends! { rings: GdipSetPathGradientBlend GdipGetPathGradientBlend GdipGetPathGradientBlendCount GdipSetPathGradientPresetBlend GdipGetPathGradientPresetBlend
    GdipGetPathGradientPresetBlendCount GdipSetPathGradientLinearBlend GdipSetPathGradientSigmaBlend }
macro_rules! settings {
    ($($find:ident $field:ident $most:literal: $set:ident $get:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $set(brush: u64, value: i32) -> Status {
            let Some(brush) = $find(brush).filter(|_| (0..=$most).contains(&value)) else { return INVALID };
            brush.$field = value;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(brush: u64, value: *mut i32) -> Status {
            $find(brush).map_or(INVALID, |brush| put(value, brush.$field))
        }
    )* };
}
settings! {
    line wrap 3: GdipSetLineWrapMode GdipGetLineWrapMode;
    line gamma 1: GdipSetLineGammaCorrection GdipGetLineGammaCorrection;
    texture wrap 4: GdipSetTextureWrapMode GdipGetTextureWrapMode;
    rings wrap 4: GdipSetPathGradientWrapMode GdipGetPathGradientWrapMode;
    rings gamma 1: GdipSetPathGradientGammaCorrection GdipGetPathGradientGammaCorrection;
}
/// Verzerrungen gehen bei allen drei Arten gleich.
macro_rules! transforms {
    ($($set:ident $get:ident $reset:ident $multiply:ident $translate:ident $scale:ident $rotate:ident;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $set(brush: u64, matrix: u64) -> Status {
            let (Some(own), Some(matrix)) = (take::<Brush>(brush).and_then(Brush::matrix), take::<Matrix>(matrix)) else { return INVALID };
            *own = *matrix;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $get(brush: u64, matrix: u64) -> Status {
            let (Some(own), Some(matrix)) = (take::<Brush>(brush).and_then(Brush::matrix), take::<Matrix>(matrix)) else { return INVALID };
            *matrix = *own;
            OK
        }
        #[bridge::export]
        pub unsafe extern "system" fn $reset(brush: u64) -> Status {
            take::<Brush>(brush).and_then(Brush::matrix).map_or(INVALID, |own| (*own = Matrix::NONE, OK).1)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $multiply(brush: u64, matrix: u64, order: i32) -> Status {
            let (Some(own), Some(matrix)) = (take::<Brush>(brush).and_then(Brush::matrix), take::<Matrix>(matrix)) else { return INVALID };
            own.join(matrix, order)
        }
        #[bridge::export]
        pub unsafe extern "system" fn $translate(brush: u64, x: f32, y: f32, order: i32) -> Status {
            take::<Brush>(brush).and_then(Brush::matrix).map_or(INVALID, |own| own.join(&Matrix::moved(x, y), order))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $scale(brush: u64, x: f32, y: f32, order: i32) -> Status {
            take::<Brush>(brush).and_then(Brush::matrix).map_or(INVALID, |own| own.join(&Matrix::scaled(x, y), order))
        }
        #[bridge::export]
        pub unsafe extern "system" fn $rotate(brush: u64, angle: f32, order: i32) -> Status {
            take::<Brush>(brush).and_then(Brush::matrix).filter(|_| angle.is_finite()).map_or(INVALID, |own| own.join(&Matrix::turned(angle), order))
        }
    )* };
}
transforms! {
    GdipSetLineTransform GdipGetLineTransform GdipResetLineTransform GdipMultiplyLineTransform GdipTranslateLineTransform GdipScaleLineTransform GdipRotateLineTransform;
    GdipSetTextureTransform GdipGetTextureTransform GdipResetTextureTransform GdipMultiplyTextureTransform GdipTranslateTextureTransform GdipScaleTextureTransform GdipRotateTextureTransform;
    GdipSetPathGradientTransform GdipGetPathGradientTransform GdipResetPathGradientTransform GdipMultiplyPathGradientTransform GdipTranslatePathGradientTransform
        GdipScalePathGradientTransform GdipRotatePathGradientTransform;
}

// ---- Bilder als Muster ----
unsafe fn tiled(image: u64, attributes: u64, wrap: i32, area: Option<[f64; 4]>, brush: *mut u64) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| (0..=4).contains(&wrap)) else { return INVALID };
    if image.is_locked() {
        return BUSY;
    }
    let area = area.map_or(Rect::new(0, 0, image.width, image.height), |[x, y, w, h]| Rect::sized(round(x), round(y), round(w), round(h)));
    let mut colors = take::<Attributes>(attributes).map(|attributes| attributes.painter());
    let Some(part) = image.part(&area, |color| colors.as_mut().map_or(color, |work| work(color))) else { return NO_MEMORY };
    give(brush, Brush::Texture(Texture { image: Rc::new(part), wrap, matrix: Matrix::NONE }))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateTexture(image: u64, wrap: i32, brush: *mut u64) -> Status {
    tiled(image, 0, wrap, None, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateTexture2(image: u64, wrap: i32, x: f32, y: f32, width: f32, height: f32, brush: *mut u64) -> Status {
    tiled(image, 0, wrap, Some([x, y, width, height].map(f64::from)), brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateTexture2I(image: u64, wrap: i32, x: i32, y: i32, width: i32, height: i32, brush: *mut u64) -> Status {
    tiled(image, 0, wrap, Some([x, y, width, height].map(f64::from)), brush)
}
/// Wie wiederholt wird, steht hier in den Angaben zum Bild.
#[bridge::export]
pub unsafe extern "system" fn GdipCreateTextureIA(image: u64, attributes: u64, x: f32, y: f32, width: f32, height: f32, brush: *mut u64) -> Status {
    tiled(image, attributes, take::<Attributes>(attributes).map_or(0, |attributes| attributes.wrap), Some([x, y, width, height].map(f64::from)), brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateTextureIAI(image: u64, attributes: u64, x: i32, y: i32, width: i32, height: i32, brush: *mut u64) -> Status {
    GdipCreateTextureIA(image, attributes, x as f32, y as f32, width as f32, height as f32, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetTextureImage(brush: u64, image: *mut u64) -> Status {
    let Some(texture) = texture(brush) else { return INVALID };
    texture.image.copy().map_or(NO_MEMORY, |copy| give(image, copy))
}

// ---- Verläufe in die Mitte ----
unsafe fn ringed(path: Path, wrap: i32, brush: *mut u64) -> Status {
    let points: Vec<Point> = path.figures.first().map(Figure::points).unwrap_or_default();
    let points = if points.len() > 1 && points.first() == points.last() { points[1..].to_vec() } else { points };
    if points.len() < 2 || !(0..=4).contains(&wrap) {
        return if points.len() < 2 { NO_MEMORY } else { INVALID };
    }
    let sum = points.iter().fold(Point::default(), |sum, &point| sum + point);
    let center = sum * (1.0 / points.len() as f64);
    give(brush, Brush::Rings(Rings { path, points, center, middle: 0xff00_0000, around: vec![0xffff_ffff], wrap, blend: Vec::new(), steps: Vec::new(),
        focus: [0.0; 2], matrix: Matrix::NONE, gamma: 0 }))
}
unsafe fn from_points<T: Value>(list: *const [T; 2], count: i32, wrap: i32, brush: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let Some(points) = points(list, count) else { return INVALID };
    let mut path = Path::default();
    points.into_iter().for_each(|point| _ = path.reach(point));
    path.close();
    ringed(path, wrap, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePathGradient(points: *const [f32; 2], count: i32, wrap: i32, brush: *mut u64) -> Status {
    from_points(points, count, wrap, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePathGradientI(points: *const [i32; 2], count: i32, wrap: i32, brush: *mut u64) -> Status {
    from_points(points, count, wrap, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePathGradientFromPath(path: u64, brush: *mut u64) -> Status {
    let Some(path) = take::<Path>(path) else { return INVALID };
    ringed(path.clone(), 4, brush)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathGradientCenterColor(brush: u64, color: u32) -> Status {
    rings(brush).map_or(INVALID, |brush| (brush.middle = color, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientCenterColor(brush: u64, color: *mut u32) -> Status {
    rings(brush).map_or(INVALID, |brush| put(color, brush.middle))
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathGradientCenterPoint(brush: u64, point: *const [f32; 2]) -> Status {
    let (Some(brush), Some(point)) = (rings(brush), points(point, 1)) else { return INVALID };
    brush.center = point[0];
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathGradientCenterPointI(brush: u64, point: *const [i32; 2]) -> Status {
    let (Some(brush), Some(point)) = (rings(brush), points(point, 1)) else { return INVALID };
    brush.center = point[0];
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientCenterPoint(brush: u64, point: *mut [f32; 2]) -> Status {
    rings(brush).map_or(INVALID, |brush| put(point, [brush.center.x as f32, brush.center.y as f32]))
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathGradientSurroundColorsWithCount(brush: u64, colors: *const u32, count: *mut i32) -> Status {
    let Some(brush) = rings(brush).filter(|_| !colors.is_null() && !count.is_null()) else { return INVALID };
    let wanted = count.read();
    if wanted < 1 || wanted as usize > brush.points.len() {
        return INVALID;
    }
    brush.around = (0..wanted as usize).map(|i| colors.add(i).read_unaligned()).collect();
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientSurroundColorCount(brush: u64, count: *mut i32) -> Status {
    rings(brush).map_or(INVALID, |brush| put(count, brush.around.len() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientSurroundColorsWithCount(brush: u64, colors: *mut u32, count: *mut i32) -> Status {
    let Some(brush) = rings(brush).filter(|_| !colors.is_null() && !count.is_null()) else { return INVALID };
    let room = usize::try_from(count.read()).unwrap_or(0);
    if room < brush.around.len() {
        return INVALID;
    }
    colors.copy_from_nonoverlapping(brush.around.as_ptr(), brush.around.len());
    put(count, brush.around.len() as i32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientPointCount(brush: u64, count: *mut i32) -> Status {
    rings(brush).map_or(INVALID, |brush| put(count, brush.points.len() as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientRect(brush: u64, area: *mut [f32; 4]) -> Status {
    let Some(brush) = rings(brush) else { return INVALID };
    let [l, t, r, b] = brush.path.bounds().unwrap_or_default();
    put(area, [l, t, r - l, b - t].map(|value| value as f32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPathGradientFocusScales(brush: u64, x: *mut f32, y: *mut f32) -> Status {
    let Some(brush) = rings(brush).filter(|_| !y.is_null()) else { return INVALID };
    y.write(brush.focus[1]);
    put(x, brush.focus[0])
}
/// Wird gemerkt, aber noch nicht gemalt.
#[bridge::export]
pub unsafe extern "system" fn GdipSetPathGradientFocusScales(brush: u64, x: f32, y: f32) -> Status {
    rings(brush).map_or(INVALID, |brush| (brush.focus = [x, y], OK).1)
}
