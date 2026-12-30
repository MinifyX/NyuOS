// SPDX-License-Identifier: GPL-2.0-or-later
//! Text: Umrisse kommen aus DirectWrite, gefüllt werden sie hier. Ganze Absätze setzt DirectWrite und ruft uns für jedes Stück zurück.
use crate::{brush::{self, Paint}, factory::Factory, geometry, math::*, raster::Edge, target::{self, Any}};
use alloc::{vec, vec::Vec};
use com::{guid, kind, object::{Held, Ref, This}, Guid, INVALID, OK};
use core::ptr::{null, null_mut};

#[bridge::import]
#[link(name = "dwrite", kind = "raw-dylib")]
extern "system" {
    fn DWriteCreateFactory(kind: u32, interface: *const Guid, result: *mut *mut ()) -> u32;
}
const WRITE: Guid = guid(0xb859_ee5a, 0xd838, 0x4b5b, [0xa2, 0xe8, 0x1a, 0xdc, 0x7d, 0x93, 0xdb, 0x48]);
const RENDERER: Guid = guid(0xef8a_8135, 0x5cc6, 0x45fe, [0x88, 0x25, 0xc5, 0xa0, 0x72, 0x4e, 0xb8, 0x19]);
const SNAPPING: Guid = guid(0xeaf3_a2da, 0xecf4, 0x4d24, [0xb6, 0x44, 0xb3, 0x4f, 0x68, 0x42, 0x02, 0x4b]);

const PARAMS_1: Guid = guid(0x9441_3cf4, 0xa6fc, 0x4248, [0x8b, 0x50, 0x66, 0x74, 0x34, 0x8f, 0xca, 0xd3]);

/// D2D1_TEXT_ANTIALIAS_MODE
pub const AUTOMATIC: u32 = 0;
pub const STRIPES: u32 = 1;
pub const GRAY: u32 = 2;
pub const HARD: u32 = 3;
/// DWRITE_GLYPH_RUN
#[repr(C)]
pub struct Run {
    face: *mut (),
    size: f32,
    count: u32,
    glyphs: *const u16,
    steps: *const f32,
    offsets: *const [f32; 2],
    sideways: i32,
    level: u32,
}
/// Die Kanten aller Zeichen in Bildpunkten. Jedes Zeichen beginnt genau auf einer der geprüften Stellen, `grid` davon hat ein Bildpunkt.
/// So sieht derselbe Buchstabe öfter gleich aus.
pub unsafe fn edges(factory: &Ref<Factory>, run: *const Run, spot: Spot, world: &M, grid: [f64; 2]) -> Vec<Edge> {
    let mut all = Vec::new();
    let Some(run) = run.as_ref().filter(|run| !run.face.is_null() && !run.glyphs.is_null()) else { return all };
    type Outline = unsafe extern "system" fn(*mut (), f32, *const u16, *const f32, *const [f32; 2], u32, i32, i32, *mut ()) -> u32;
    let draw: Outline = com::method(run.face as u64, 14);
    let is_left = run.level % 2 == 1;
    let own = steps(run);
    let M([a, b, c, d, ..]) = *world;
    // Was schon einmal vorkam, muss nicht noch einmal aus der Schrift gelesen werden.
    let mut known: Vec<(u16, Vec<Edge>)> = Vec::new();
    let matrix = M([a, b, c, d, 0.0, 0.0]);
    let mut x = 0.0;
    for i in 0..run.count as usize {
        let glyph = run.glyphs.add(i).read();
        let step = if run.steps.is_null() { own.get(i).copied().unwrap_or(0.0) } else { run.steps.add(i).read() };
        let [along, up] = if run.offsets.is_null() { [0.0; 2] } else { run.offsets.add(i).read() };
        // Von rechts nach links steht der Ausgangspunkt rechts vom Zeichen.
        let place = if is_left { x - step - along } else { x + along };
        x += if is_left { -step } else { step };
        let shape = match known.iter().position(|(known, _)| *known == glyph) {
            Some(at) => at,
            None => {
                let path = geometry::written(factory, |sink| draw(run.face, run.size, &glyph, &0.0, null(), 1, run.sideways, 0, sink)).unwrap_or_default();
                known.push((glyph, geometry::edges(&path.moved(&matrix).snapped().flat(target::NEAR / 64.0))));
                known.len() - 1
            }
        };
        let from = world.apply(v(f64::from(spot.x + place), f64::from(spot.y - up)));
        let near = |value: f64, grid: f64| below(value * grid + 0.5) / grid;
        let from = v(near(from.x, grid[0]), near(from.y, grid[1]));
        all.extend(known[shape].1.iter().map(|edge| edge.map(|spot| spot + from)));
    }
    all
}
/// Wie weit es von jedem Zeichen zum nächsten ist, so wie es in der Schrift steht
unsafe fn steps(run: &Run) -> Vec<f32> {
    if !run.steps.is_null() {
        return Vec::new();
    }
    // DWRITE_FONT_METRICS beginnt mit den Einheiten je Geviert, DWRITE_GLYPH_METRICS hat sieben Zahlen, die zweite ist die Schrittweite.
    let (mut font, mut all) = ([0u16; 10], vec![[0u32; 7]; run.count as usize]);
    com::method::<unsafe extern "system" fn(*mut (), *mut [u16; 10])>(run.face as u64, 8)(run.face, &mut font);
    let measure: unsafe extern "system" fn(*mut (), *const u16, u32, *mut [u32; 7], i32) -> u32 = com::method(run.face as u64, 10);
    if measure(run.face, run.glyphs, run.count, all.as_mut_ptr(), run.sideways) != OK || font[0] == 0 {
        return Vec::new();
    }
    all.iter().map(|glyph| glyph[if run.sideways != 0 { 4 } else { 1 }] as f32 * run.size / f32::from(font[0])).collect()
}

/// Die Einstellungen aus `IDWriteRenderingParams`
pub struct Look {
    gamma: f32,
    contrast: f32,
    gray_contrast: f32,
    /// Wie bunt die Farbstreifen sein dürfen, von 0 bis 1
    pub level: f32,
    pub is_hard: bool,
}
impl Look {
    pub unsafe fn new(params: &Option<Held>) -> Look {
        let Some(params) = params else { return Look { gamma: 1.8, contrast: 0.5, gray_contrast: 1.0, level: 1.0, is_hard: false } };
        type Number = unsafe extern "system" fn(*mut ()) -> f32;
        let object = params.raw();
        let number = |method| com::method::<Number>(object as u64, method)(object);
        let mut newer: *mut () = null_mut();
        com::method::<unsafe extern "system" fn(*mut (), *const Guid, *mut *mut ()) -> u32>(object as u64, 0)(object, &PARAMS_1, &mut newer);
        let gray_contrast = if newer.is_null() { 1.0 } else {
            let contrast = com::method::<Number>(newer as u64, 8)(newer);
            com::release(newer as u64);
            contrast
        };
        const ALIASED: u32 = 1;
        let mode = com::method::<unsafe extern "system" fn(*mut ()) -> u32>(object as u64, 7)(object);
        Look { gamma: number(3), contrast: number(4), gray_contrast, level: number(5).clamp(0.0, 1.0), is_hard: mode == ALIASED }
    }
    fn curve(&self, contrast: f32, paint: &Paint, tone: impl Fn([f32; 3]) -> f32) -> Curve {
        // Verläufe und Bilder haben keine feste Helligkeit, dort gilt die von Schwarz.
        let [red, green, blue] = match paint {
            Paint::Solid([blue, green, red, alpha]) if *alpha > 0.0 => [red / alpha, green / alpha, blue / alpha],
            _ => [0.0; 3],
        };
        // Helle Schrift braucht keinen Kontrast.
        let contrast = contrast * (3.0 - 4.0 * (0.3 * red + 0.59 * green + 0.11 * blue)).clamp(0.0, 1.0);
        let tone = tone([red, green, blue]);
        let at = (self.gamma.clamp(1.0, 2.2) - 1.0) / 0.2;
        let first = (at as usize).min(CURVES.len() - 2);
        let part = |i: usize| CURVES[first][i] + (CURVES[first + 1][i] - CURVES[first][i]) * (at - first as f32);
        Curve { contrast, high: part(0) * tone + part(1), low: part(2) * tone + part(3) }
    }
    /// Deckung je gezählter Stelle, 16 davon hat ein Bildpunkt.
    pub fn shares(&self, paint: &Paint) -> [f32; 17] {
        let curve = self.curve(self.gray_contrast, paint, middle);
        core::array::from_fn(|i| curve.at(i as f32 / 16.0))
    }
    /// Für jede Farbe eine eigene
    pub fn curves(&self, paint: &Paint) -> [Curve; 3] {
        // Die Streifen gehen von Rot nach Blau, im Speicher liegt Blau vorn.
        core::array::from_fn(|i| self.curve(self.contrast, paint, |color| if self.level == 0.0 { middle(color) } else { color[2 - i] }))
    }
}
fn middle([red, green, blue]: [f32; 3]) -> f32 {
    (red + 2.0 * green + blue) / 4.0
}
/// Am echten Windows gemessen, für Gamma 1,0 bis 2,2 in Schritten von 0,2. Mehr als 2,2 wirkt nicht.
const CURVES: [[f32; 4]; 7] = [
    [0.0, -0.0238, 0.0, 0.0128],
    [0.0292, -0.1949, 0.4207, -0.1316],
    [0.0715, -0.4203, 0.8063, -0.2218],
    [0.1155, -0.6599, 1.1470, -0.2860],
    [0.1063, -0.8887, 1.4872, -0.3306],
    [0.1739, -1.1722, 1.7397, -0.3362],
    [0.2111, -1.4190, 1.9793, -0.3424],
];
/// Aus der gezählten Deckung wird die sichtbare: Helle Schrift wird kräftiger, dunkle bleibt dünn.
pub struct Curve {
    contrast: f32,
    high: f32,
    low: f32,
}
impl Curve {
    pub fn at(&self, share: f32) -> f32 {
        let share = share * (1.0 + self.contrast) / (1.0 + self.contrast * share);
        (share + share * (1.0 - share) * (self.high * share + self.low)).clamp(0.0, 1.0)
    }
}
/// So viele Stellen prüft Schrift mit Farbstreifen je Bildpunkt: zwei nebeneinander in jedem der drei Streifen, fünf übereinander.
pub const STRIPE_GRID: [f64; 2] = [6.0, 5.0];
/// Die mittleren Zeilen zählen mehr, zusammen sind es 255.
pub const WEIGHTS: [u16; 5] = [28, 64, 71, 64, 28];
/// Deckung für Blau, Grün und Rot. Jede Farbe nimmt ihren Streifen und die beiden Nachbarn, sonst wäre die Schrift zu bunt.
pub fn stripes(full: &[u16], at: usize, level: f32) -> Option<[f32; 3]> {
    let near = &full[at - 2..at + 8];
    if near.iter().all(|&part| part == 0) {
        return None;
    }
    let sum = |from: usize| f32::from(near[from..from + 6].iter().sum::<u16>()) / 1530.0;
    let (red, green, blue) = (sum(0), sum(2), sum(4));
    Some([green + (blue - green) * level, green, green + (red - green) * level])
}

pub unsafe extern "system" fn draw_text(this: Any, text: *const u16, length: u32, format: *mut (), area: *const [f32; 4], brush: *mut (), options: u32, _measuring: u32) {
    let own = &(*this).inner.0;
    if format.is_null() || area.is_null() {
        return own.fail(INVALID);
    }
    let [left, top, right, bottom] = *area;
    let mut layout = null_mut();
    let factory = match writer() {
        Ok(factory) => factory,
        Err(status) => return own.fail(status),
    };
    type Create = unsafe extern "system" fn(*mut (), *const u16, u32, *mut (), f32, f32, *mut *mut ()) -> u32;
    let status = com::method::<Create>(factory as u64, 18)(factory, text, length, format, (right - left).max(0.0), (bottom - top).max(0.0), &mut layout);
    com::release(factory as u64);
    if status != OK {
        return own.fail(status);
    }
    draw_layout(this, Spot { x: left, y: top }, layout, brush, options);
    com::release(layout as u64);
}
unsafe fn writer() -> Result<*mut (), u32> {
    let mut factory = null_mut();
    const SHARED: u32 = 0;
    match DWriteCreateFactory(SHARED, &WRITE, &mut factory) {
        OK => Ok(factory),
        status => Err(status),
    }
}
pub unsafe extern "system" fn draw_layout(this: Any, spot: Spot, layout: *mut (), brush: *mut (), options: u32) {
    let own = &(*this).inner.0;
    if layout.is_null() {
        return own.fail(INVALID);
    }
    if brush::known(brush).is_none() {
        return own.fail(INVALID);
    }
    const CLIP: u32 = 2;
    let area = [spot.x, spot.y, spot.x + size(layout, 42), spot.y + size(layout, 43)];
    if options & CLIP != 0 {
        com::method::<unsafe extern "system" fn(Any, *const [f32; 4], u32)>(this as u64, 45)(this, &area, 0);
    }
    let renderer = Ref::new(Renderer { target: Ref::of(this), brush, options });
    type Draw = unsafe extern "system" fn(*mut (), *mut (), *mut (), f32, f32) -> u32;
    let status = com::method::<Draw>(layout as u64, 58)(layout, null_mut(), renderer.raw(), spot.x, spot.y);
    if status != OK {
        own.fail(status);
    }
    if options & CLIP != 0 {
        com::method::<unsafe extern "system" fn(Any)>(this as u64, 46)(this);
    }
}
/// `GetMaxWidth` und `GetMaxHeight`
unsafe fn size(layout: *mut (), method: usize) -> f32 {
    com::method::<unsafe extern "system" fn(*mut ()) -> f32>(layout as u64, method)(layout)
}

/// `IDWriteTextRenderer`, der auf unsere Fläche malt
struct Renderer {
    target: Ref<target::PictureTarget>,
    /// Gehört dem Aufrufer, der wartet, bis alles gemalt ist.
    brush: *mut (),
    options: u32,
}
kind!(Renderer, [SNAPPING, RENDERER], 10, [is_loose, view, dots, glyphs, line, line, inline]);
impl Renderer {
    /// Ein Stück Text darf seinen eigenen Pinsel haben.
    unsafe fn brush(&self, effect: *mut ()) -> *mut () {
        if brush::known(effect).is_some() { effect } else { self.brush }
    }
}
unsafe extern "system" fn is_loose(this: This<Renderer>, _context: *mut (), result: *mut i32) -> u32 {
    const NO_SNAP: u32 = 1;
    result.write(((*this).inner.options & NO_SNAP != 0).into());
    OK
}
unsafe extern "system" fn view(this: This<Renderer>, _context: *mut (), matrix: *mut [f32; 6]) -> u32 {
    let own = &(*this).inner;
    matrix.write(own.target.0.view().0);
    OK
}
unsafe extern "system" fn dots(this: This<Renderer>, _context: *mut (), result: *mut f32) -> u32 {
    let own = &(*this).inner;
    result.write(own.target.0.view().1);
    OK
}
unsafe extern "system" fn glyphs(this: This<Renderer>, _context: *mut (), x: f32, y: f32, _measuring: u32, run: *const Run, _about: *const (), effect: *mut ()) -> u32 {
    let own = &(*this).inner;
    own.target.0.draw_letters(Spot { x, y }, run, own.brush(effect));
    OK
}
/// Unterstrichen und durchgestrichen. Beide Strukturen beginnen mit Breite, Dicke und Abstand zur Schreiblinie.
unsafe extern "system" fn line(this: This<Renderer>, _context: *mut (), x: f32, y: f32, about: *const [f32; 3], effect: *mut ()) -> u32 {
    let own = &(*this).inner;
    let [width, thick, offset] = *about;
    com::method::<unsafe extern "system" fn(*mut (), *const [f32; 4], *mut ())>(own.target.raw() as u64, 17)(own.target.raw(), &[x, y + offset, x + width, y + offset + thick], own.brush(effect));
    OK
}
unsafe extern "system" fn inline(this: This<Renderer>, context: *mut (), x: f32, y: f32, object: *mut (), sideways: i32, leftward: i32, effect: *mut ()) -> u32 {
    if object.is_null() {
        return INVALID;
    }
    type Draw = unsafe extern "system" fn(*mut (), *mut (), *mut (), f32, f32, i32, i32, *mut ()) -> u32;
    com::method::<Draw>(object as u64, 3)(object, context, this.cast(), x, y, sideways, leftward, effect)
}
