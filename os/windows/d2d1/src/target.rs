// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichenflächen: in einem Fenster, auf einem Gerätekontext oder in einem Bild. Gezeichnet wird immer in den Speicher, `EndDraw` zeigt es.
use crate::{letters::{Look, AUTOMATIC}, bitmap::{self, Bitmap, Extent, Pixels, BGRA, IGNORED, LARGEST, PREMULTIPLIED}, brush::{self, Paint, Texture}, factory::*, geometry, hand, letters, math::*, mix, path::Path,
    raster::{self, Edge, Rule}, stroke, style::{self, State, StateBlock}, *};
use alloc::{sync::Arc, vec, vec::Vec};
use com::{guid, kind, object::{Held, Kind, Ref, This}, Guid, INVALID, NO_INTERFACE, NO_MEMORY, OK};
use core::{cell::UnsafeCell, ptr::null_mut};

const fn own(first: u32) -> Guid {
    guid(first, 0x12e2, 0x11dc, [0x9f, 0xed, 0x00, 0x11, 0x43, 0xa0, 0x55, 0xf9])
}
const TARGET: Guid = own(0x2cd9_0694);
const INTEROP: Guid = guid(0xe0db_51c3, 0x6f77, 0x4bae, [0xb3, 0xd5, 0xe4, 0x75, 0x09, 0xb3, 0x58, 0x38]);

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, code: u32) -> i32;
    fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, from_width: i32, from_height: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetClientRect(window: u64, area: *mut [i32; 4]) -> i32;
    fn IsWindow(window: u64) -> i32;
}
const COPY: u32 = 0x00cc_0020;
/// So genau folgen gezeichnete Kurven ihrer Form, in Bildpunkten.
pub const NEAR: f64 = 0.25;

/// D2D1_RENDER_TARGET_PROPERTIES: Art, Aufbau, Deckkraft, Punkte je Zoll waagerecht und senkrecht, Verwendung, Stufe
pub type About = [u32; 7];
/// D2D1_HWND_RENDER_TARGET_PROPERTIES
#[repr(C)]
pub struct Window {
    window: nt::Word,
    area: Extent,
    _options: u32,
}
/// D2D1_LAYER_PARAMETERS
#[repr(C)]
pub struct Layering {
    area: [f32; 4],
    mask: *mut (),
    hard: u32,
    turn: [f32; 6],
    opacity: f32,
    brush: *mut (),
    _options: u32,
}

enum Role {
    /// Fenster
    Window(u64),
    /// Gerätekontext, darin das Rechteck, und ob der Inhalt schon geholt ist
    Dc { dc: u64, area: Block, loaded: bool },
    Picture,
}
/// Eine Ebene hat eigene Bildpunkte, bis sie sich auf die darunter legt.
struct Sheet {
    area: Block,
    data: Vec<u32>,
}
enum Level {
    /// Ausschnitt: der vorige, und an weichen Rändern, was dort vorher war
    Clip { before: Block, edge: [f64; 4], kept: Vec<(Block, Vec<u32>)> },
    /// Ebene mit ihrer Deckung
    Layer { before: Block, cover: Vec<f32>, brush: Option<Paint> },
}
struct Work {
    role: Role,
    pixels: Option<Arc<Pixels>>,
    size: [i32; 2],
    dpi: [f32; 2],
    format: [u32; 2],
    state: State,
    params: Option<Held>,
    is_drawing: bool,
    error: Option<(u32, [u64; 2])>,
    clip: Block,
    levels: Vec<Level>,
    sheets: Vec<Sheet>,
    dirty: Block,
}
pub struct Target {
    factory: Ref<Factory>,
    work: UnsafeCell<Work>,
    /// Fläche, von der diese abstammt
    usage: u32,
}
macro_rules! targets {
    ($($name:ident $guid:literal $count:literal [$($more:expr),*];)*) => { $(
        #[repr(transparent)]
        pub struct $name(pub Target);
        kind!($name, [RESOURCE, TARGET, own($guid)], $count, [any_factory, create_bitmap, from_source, share_bitmap, bitmap_brush, solid_brush, stops, linear_brush, radial_brush, compatible,
            layer, mesh, draw_line, draw_rectangle, fill_rectangle, draw_rounded, fill_rounded, draw_ellipse, fill_ellipse, draw_geometry, fill_geometry, fill_mesh, fill_mask, draw_bitmap,
            letters::draw_text, letters::draw_layout, draw_glyphs, set_turn, turn, set_hard, hard, set_text, text, set_params, params, set_marks, marks, push_layer, pop_layer, flush, save, restore,
            push_clip, pop_clip, clear, begin, end, pixel_format, set_dpi, dpi, size, pixel_size, largest, supports $(, $more)*], more::<$name>);
    )*
    fn is_target(table: *const *const ()) -> bool {
        [$($name::table()),*].contains(&table)
    } };
}
targets! {
    DcTarget 0x1c51_bc64 58 [bind];
    WindowTarget 0x2cd9_0698 60 [window_state, resize, window_of];
    PictureTarget 0x2cd9_0695 58 [picture];
}
/// Steht für eine beliebige Fläche, sie sehen im Speicher alle gleich aus.
pub type Any = This<PictureTarget>;
pub unsafe fn known(object: *mut ()) -> Option<Ref<PictureTarget>> {
    let ours = !object.is_null() && is_target(object.cast::<*const *const ()>().read());
    ours.then(|| Ref::of(object.cast()))
}
unsafe fn more<T: Kind>(this: This<T>, interface: &Guid, result: *mut *mut ()) -> u32 {
    // Die Kennung der Fläche auf einem Gerätekontext folgt nicht dem Muster der anderen.
    const DC: Guid = guid(0x1c51_bc64, 0xde61, 0x46fd, [0x98, 0x99, 0x63, 0xa5, 0xd8, 0xf0, 0x39, 0x50]);
    let any: Any = this.cast();
    if *interface == DC && T::table() == DcTarget::table() {
        return Ref::of(any).give(result);
    }
    if *interface == INTEROP {
        return Ref::new(Interop { target: Ref::of(any) }).give(result);
    }
    NO_INTERFACE
}

/// Aufbau, wie ihn Flächen haben können. Ohne Angabe gilt `usual`.
fn layout(about: &About, usual: u32) -> Result<[u32; 2], u32> {
    let format = [if about[1] == 0 { BGRA } else { about[1] }, if about[2] == 0 { usual } else { about[2] }];
    if format[0] == BGRA && matches!(format[1], PREMULTIPLIED | IGNORED) { Ok(format) } else { Err(PIXEL_FORMAT) }
}
fn dots(about: &About) -> Result<[f32; 2], u32> {
    match [f32::from_bits(about[3]), f32::from_bits(about[4])] {
        [0.0, 0.0] => Ok(screen_dpi()),
        // Beide oder keiner
        [0.0, _] | [_, 0.0] => Err(INVALID),
        dpi => Ok(dpi),
    }
}
fn create(factory: Ref<Factory>, role: Role, size: [i32; 2], dpi: [f32; 2], format: [u32; 2], pixels: Option<Arc<Pixels>>, usage: u32) -> Target {
    let clip = Block::new(0, 0, size[0], size[1]);
    let work = Work { role, pixels, size, dpi, format, state: State::NEW, params: None, is_drawing: false, error: None, clip, levels: Vec::new(), sheets: Vec::new(), dirty: Block::default() };
    let target = Target { factory, work: UnsafeCell::new(work), usage };
    if format[1] == IGNORED {
        unsafe { (*target.work.get()).solidify() };
    }
    target
}
pub unsafe fn dc(factory: Ref<Factory>, about: *const About) -> Result<Ref<DcTarget>, u32> {
    if about.is_null() {
        return Err(INVALID);
    }
    // Hier muss das Programm den Aufbau nennen.
    if (*about)[1] == 0 || (*about)[2] == 0 {
        return Err(PIXEL_FORMAT);
    }
    let format = layout(&*about, PREMULTIPLIED)?;
    Ok(Ref::new(DcTarget(create(factory, Role::Dc { dc: 0, area: Block::default(), loaded: false }, [0, 0], dots(&*about)?, format, None, (*about)[5] | GDI_USAGE))))
}
pub unsafe fn window(factory: Ref<Factory>, about: *const About, window: *const Window) -> Result<Ref<WindowTarget>, u32> {
    if about.is_null() || window.is_null() {
        return Err(INVALID);
    }
    if IsWindow((*window).window.into()) == 0 {
        // ERROR_INVALID_WINDOW_HANDLE
        return Err(0x8007_0578);
    }
    // Fenster dürfen Rot und Blau auch vertauscht haben. Zu sehen ist davon nichts, im Speicher bleibt es wie immer.
    let is_swapped = (*about)[1] == bitmap::RGBA;
    let mut format = layout(&if is_swapped { [(*about)[0], BGRA, (*about)[2], 0, 0, 0, 0] } else { *about }, IGNORED)?;
    if is_swapped {
        format[0] = bitmap::RGBA;
    }
    // Ohne Größe bleibt die Fläche leer, bis das Programm sie ändert.
    let (window, area) = (&*window, window.read().area);
    if area.width > LARGEST || area.height > LARGEST {
        return Err(TOO_BIG);
    }
    let size = [area.width as i32, area.height as i32];
    let pixels = Arc::new(Pixels::shared(size[0], size[1]).ok_or(NO_MEMORY)?);
    Ok(Ref::new(WindowTarget(create(factory, Role::Window(client::sign(window.window)), size, dots(&*about)?, format, Some(pixels), (*about)[5]))))
}

/// Malfarbe und Maske für eine Form
struct Ink<'a> {
    paint: &'a Paint,
    /// Deckt zusätzlich nur so weit wie dieser Pinsel.
    mask: Option<&'a Paint>,
    /// Deckung je gezählter Stelle
    shares: &'a [f32],
}
impl Work {
    pub fn fail(&mut self, status: u32) {
        if self.error.is_none() {
            self.error = Some((status, self.state.marks));
        }
    }
    /// Vom Raum des Programms zu den Bildpunkten
    fn world(&self) -> M {
        M(self.state.turn.map(f64::from)).then(&self.scale())
    }
    fn scale(&self) -> M {
        M::scale(f64::from(self.dpi[0]) / 96.0, f64::from(self.dpi[1]) / 96.0)
    }
    /// Überall deckend, für Flächen ohne Deckkraft
    unsafe fn solidify(&mut self) {
        if let Some(pixels) = &self.pixels {
            (0..pixels.height).for_each(|y| pixels.row(y, 0, pixels.width).iter_mut().for_each(|pixel| *pixel |= 0xff00_0000));
        }
    }
    /// Holt, was auf dem Gerätekontext schon steht. Erst jetzt, denn meist wird zuerst alles gelöscht.
    unsafe fn load(&mut self) {
        let is_solid = self.format[1] == IGNORED;
        if let (Role::Dc { dc, area, loaded: loaded @ false }, Some(pixels)) = (&mut self.role, &self.pixels) {
            *loaded = true;
            if let Some(own) = pixels.dc() {
                BitBlt(own, 0, 0, self.size[0], self.size[1], *dc, area.left, area.top, COPY);
            }
            if is_solid {
                self.solidify();
            }
        }
    }
    /// Zeile `y` von `from` bis `to` in der Ebene, in die gerade gemalt wird
    #[allow(clippy::mut_from_ref)]
    unsafe fn row(&self, y: i32, from: i32, to: i32) -> &mut [u32] {
        if let Some(sheet) = self.sheets.last() {
            let at = (y - sheet.area.top) as usize * sheet.area.width() + (from - sheet.area.left) as usize;
            return core::slice::from_raw_parts_mut(sheet.data.as_ptr().add(at).cast_mut(), (to - from) as usize);
        }
        match &self.pixels {
            Some(pixels) => pixels.row(y, from, to),
            None => &mut [],
        }
    }
    /// Malt ein Stück Zeile mit überall derselben Deckung. `colors` beginnt bei `start`.
    unsafe fn span(&self, y: i32, from: i32, to: i32, share: f32, paint: &Paint, colors: &[mix::Color], start: i32) {
        let row = self.row(y, from, to);
        match paint {
            Paint::Solid(color) if colors.is_empty() => mix::solid(row, color, share),
            _ => mix::colors(row, &colors[(from - start) as usize..(to - start) as usize], share),
        }
    }
    /// Farben einer Zeile, wenn sie nicht überall gleich sind
    fn colors(ink: &Ink, y: i32, from: i32, to: i32, colors: &mut Vec<mix::Color>) {
        colors.clear();
        if ink.mask.is_none() && matches!(ink.paint, Paint::Solid(_)) {
            return;
        }
        colors.resize((to - from) as usize, [0.0; 4]);
        ink.paint.row(from, y, colors);
        if let Some(mask) = ink.mask {
            let mut masks = vec![[0.0; 4]; colors.len()];
            mask.row(from, y, &mut masks);
            colors.iter_mut().zip(masks).for_each(|(color, mask)| *color = color.map(|part| part * mask[3]));
        }
    }
    unsafe fn ready(&mut self) -> bool {
        if !self.is_drawing {
            self.fail(WRONG_STATE);
        }
        if self.error.is_some() || self.pixels.is_none() {
            return false;
        }
        self.load();
        true
    }
    /// Füllt eine Fläche. Die Kanten sind in Bildpunkten.
    unsafe fn cover(&mut self, edges: &[Edge], rule: Rule, fine: i32, ink: &Ink) {
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        edges.iter().for_each(|edge| edge.iter().for_each(|&spot| widen(&mut area, spot)));
        if edges.is_empty() || area.iter().any(|value| !value.is_finite()) {
            return;
        }
        let around = Block::around(area);
        let clip = self.clip.both(Block::new(around.left - 1, around.top - 1, around.right + 1, around.bottom + 1));
        if clip.is_empty() {
            return;
        }
        self.dirty = self.dirty.with(clip);
        let mut colors = Vec::new();
        raster::cover(edges, rule, fine, clip, |y, start, shares| unsafe {
            Work::colors(ink, y, start, start + shares.len() as i32, &mut colors);
            let mut at = 0;
            while at < shares.len() {
                let share = shares[at];
                let count = shares[at..].iter().take_while(|&&other| other == share).count();
                if share != 0 {
                    self.span(y, start + at as i32, start + (at + count) as i32, ink.shares[usize::from(share)], ink.paint, &colors, start);
                }
                at += count;
            }
        });
    }
    /// Füllt ein aufrechtes Rechteck, am Rand nach genauer Fläche.
    unsafe fn cover_box(&mut self, area: [f64; 4], ink: &Ink) {
        if !area.iter().all(|value| value.is_finite()) {
            return;
        }
        let block = Block::around(area).both(self.clip);
        if block.is_empty() {
            return;
        }
        self.dirty = self.dirty.with(block);
        let [left, top, right, bottom] = area;
        let mut colors = Vec::new();
        // Der volle Teil in der Mitte
        let (first, last) = (up(left).clamp(block.left, block.right), down(right).clamp(block.left, block.right));
        for y in block.top..block.bottom {
            let share = raster::part(y, top, bottom);
            Work::colors(ink, y, block.left, block.right, &mut colors);
            if share == 0.0 {
                continue;
            }
            if first < last {
                self.span(y, first, last, share, ink.paint, &colors, block.left);
            }
            for x in (block.left..first.min(block.right)).chain(last.max(first)..block.right) {
                self.span(y, x, x + 1, share * raster::part(x, left, right), ink.paint, &colors, block.left);
            }
        }
    }
    unsafe fn fill(&mut self, path: &Path, world: &M, brush: &brush::Brush, mask: Option<&Paint>) {
        let Some(paint) = Paint::new(brush, world) else { return };
        let edges = geometry::edges(&path.moved(world).flat(NEAR));
        self.cover_shape(&edges, path.winding, &paint, mask);
    }
    unsafe fn cover_shape(&mut self, edges: &[Edge], winding: bool, paint: &Paint, mask: Option<&Paint>) {
        let fine = if self.state.hard == 1 { 1 } else { 8 };
        self.cover(&snapped(edges), Rule::of(winding), fine, &Ink { paint, mask, shares: shares(fine) });
    }
    unsafe fn stroke(&mut self, path: &Path, brush: &brush::Brush, width: f32, style: *mut ()) {
        let world = self.world();
        let Some(paint) = Paint::new(brush, &world) else { return };
        // Die Linie wird erst dick und dann verzerrt.
        let near = NEAR / world.stretch().max(1e-9);
        let mut edges = stroke::stroke(&path.flat(near), &style::pen(style, width), near);
        edges.iter_mut().for_each(|edge| *edge = edge.map(|spot| world.apply(spot)));
        self.cover_shape(&edges, true, &paint, None);
    }
    /// Rechteck in Bildpunkten, wenn es aufrecht bleibt
    fn upright(&self, area: [f64; 4]) -> Option<[f64; 4]> {
        let world = self.world();
        world.is_upright().then(|| world.around(area))
    }
    unsafe fn fill_box(&mut self, area: [f64; 4], brush: &brush::Brush) {
        let Some(area) = self.upright(area) else { return self.fill(&Path::rectangle(area), &self.world(), brush, None) };
        let Some(paint) = Paint::new(brush, &self.world()) else { return };
        let ink = Ink { paint: &paint, mask: None, shares: &[] };
        self.cover_box(area.map(|value| if self.state.hard == 1 { edge(value, 1.0) } else { edge(value, 8.0) }), &ink);
    }

    unsafe fn push_clip(&mut self, area: [f64; 4], is_hard: bool) {
        // Gedreht gilt das Rechteck darum herum.
        let area = self.world().around(area);
        let area = if area.iter().all(|value| value.is_finite()) { area } else { [0.0; 4] };
        let area = if is_hard { area.map(|value| edge(value, 1.0)) } else { area };
        let (before, block) = (self.clip, Block::around(area));
        self.clip = before.both(block);
        let mut kept = Vec::new();
        if !self.clip.is_empty() {
            // Am weichen Rand deckt alles zusammen nur teilweise. Deshalb merken, was dort war, und zuletzt mischen.
            let clip = self.clip;
            let whole = Block::new(up(area[0]), up(area[1]), down(area[2]), down(area[3])).both(clip);
            let parts = if whole.is_empty() { [clip, Block::default(), Block::default(), Block::default()] } else {
                [Block { bottom: whole.top, ..clip }, Block { top: whole.bottom, ..clip }, Block { top: whole.top, bottom: whole.bottom, right: whole.left, left: clip.left },
                    Block { top: whole.top, bottom: whole.bottom, left: whole.right, right: clip.right }]
            };
            for part in parts.into_iter().filter(|part| !part.is_empty()) {
                let mut data = Vec::with_capacity(part.width() * part.height());
                (part.top..part.bottom).for_each(|y| data.extend_from_slice(self.row(y, part.left, part.right)));
                kept.push((part, data));
            }
        }
        self.levels.push(Level::Clip { before, edge: area, kept });
    }
    unsafe fn pop_clip(&mut self) {
        match self.levels.pop() {
            Some(Level::Clip { before, edge: [left, top, right, bottom], kept }) => {
                for (part, data) in kept {
                    for (y, old) in (part.top..part.bottom).zip(data.chunks_exact(part.width())) {
                        let share = raster::part(y, top, bottom);
                        let row = self.row(y, part.left, part.right);
                        (part.left..part.right).zip(row).zip(old).filter(|((_, new), old)| new != old).for_each(|((x, new), &old)| {
                            *new = mix::between(old, *new, share * raster::part(x, left, right));
                        });
                    }
                }
                self.clip = before;
            }
            Some(other) => {
                self.levels.push(other);
                self.fail(POP_MISMATCH);
            }
            None => self.fail(UNBALANCED),
        }
    }
    unsafe fn push_layer(&mut self, about: &Layering, factory: &Ref<Factory>) {
        let world = self.world();
        let area = world.around(about.area.map(f64::from));
        let area = area.map(|value| if value.is_nan() { 0.0 } else { value });
        let before = self.clip;
        let mut block = before.both(Block::around(area));
        let mask = if about.mask.is_null() { None } else {
            match geometry::outline_of(about.mask, factory) {
                Ok(path) => {
                    let winding = path.winding;
                    let edges = geometry::edges(&path.moved(&M(about.turn.map(f64::from)).then(&world)).flat(NEAR));
                    let mut around = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
                    edges.iter().for_each(|edge| widen(&mut around, edge[0]));
                    block = if edges.is_empty() { Block::default() } else { block.both(Block::around(around)) };
                    Some((edges, winding))
                }
                Err(status) => return self.fail(status),
            }
        };
        if block.is_empty() {
            block = Block::new(before.left, before.top, before.left, before.top);
        }
        let opacity = about.opacity.clamp(0.0, 1.0);
        let mut cover = vec![0.0; block.width() * block.height()];
        let part = |x: i32, y: i32| raster::part(x, area[0], area[2]) * raster::part(y, area[1], area[3]) * opacity;
        match mask {
            None => (block.top..block.bottom).flat_map(|y| (block.left..block.right).map(move |x| (x, y))).zip(&mut cover).for_each(|((x, y), cover)| *cover = part(x, y)),
            Some((edges, winding)) => {
                let fine = if about.hard == 1 { 1 } else { 8 };
                raster::cover(&snapped(&edges), Rule::of(winding), fine, block, |y, start, found| {
                    let row = &mut cover[(y - block.top) as usize * block.width() + (start - block.left) as usize..];
                    row.iter_mut().zip(found).zip(start..).for_each(|((cover, &found), x)| *cover = shares(fine)[usize::from(found)] * part(x, y));
                });
            }
        }
        let brush = brush::known(about.brush).and_then(|brush| Paint::new(&brush.0, &world));
        self.sheets.push(Sheet { area: block, data: vec![0; block.width() * block.height()] });
        self.clip = block;
        self.levels.push(Level::Layer { before, cover, brush });
    }
    unsafe fn pop_layer(&mut self) {
        match self.levels.pop() {
            Some(Level::Layer { before, mut cover, brush }) => {
                self.clip = before;
                let Some(Sheet { area, data }) = self.sheets.pop() else { return };
                if area.is_empty() {
                    return;
                }
                self.dirty = self.dirty.with(area);
                let mut colors = vec![[0.0; 4]; area.width()];
                for ((y, data), cover) in (area.top..area.bottom).zip(data.chunks_exact(area.width())).zip(cover.chunks_exact_mut(area.width())) {
                    if let Some(brush) = &brush {
                        brush.row(area.left, y, &mut colors);
                        cover.iter_mut().zip(&colors).for_each(|(cover, color)| *cover *= color[3]);
                    }
                    colors.iter_mut().zip(data).for_each(|(color, &pixel)| *color = mix::unpack(pixel));
                    mix::colors_with(self.row(y, area.left, area.right), &colors, cover);
                }
            }
            Some(other) => {
                self.levels.push(other);
                self.fail(POP_MISMATCH);
            }
            None => self.fail(UNBALANCED),
        }
    }
    unsafe fn clear(&mut self, color: [f32; 4]) {
        let [red, green, blue, alpha] = color.map(|part| part.clamp(0.0, 1.0));
        let mut pixel = mix::pack([blue * alpha, green * alpha, red * alpha, alpha]);
        if self.format[1] == IGNORED && self.sheets.is_empty() {
            pixel |= 0xff00_0000;
        }
        let clip = self.clip;
        if self.levels.is_empty() {
            // Was hier stand, muss niemand mehr holen.
            if let Role::Dc { loaded, .. } = &mut self.role {
                *loaded = true;
            }
        }
        self.load();
        if !clip.is_empty() {
            (clip.top..clip.bottom).for_each(|y| self.row(y, clip.left, clip.right).fill(pixel));
            self.dirty = self.dirty.with(clip);
        }
    }
    /// Beendet das Zeichnen und nennt den ersten Fehler. Danach ist er vergessen.
    unsafe fn settle(&mut self) -> (u32, [u64; 2]) {
        if !self.levels.is_empty() {
            self.fail(UNBALANCED);
        }
        while let Some(level) = self.levels.pop() {
            let (Level::Clip { before, .. } | Level::Layer { before, .. }) = level;
            self.clip = before;
        }
        self.sheets.clear();
        self.error.take().unwrap_or_default()
    }
    unsafe fn show(&mut self) {
        let dirty = core::mem::take(&mut self.dirty).both(Block::new(0, 0, self.size[0], self.size[1]));
        let Some(own) = self.pixels.as_ref().and_then(|pixels| pixels.dc()).filter(|_| !dirty.is_empty()) else { return };
        let (wide, high) = (dirty.width() as i32, dirty.height() as i32);
        match self.role {
            Role::Dc { dc, area, .. } => {
                BitBlt(dc, area.left + dirty.left, area.top + dirty.top, wide, high, own, dirty.left, dirty.top, COPY);
            }
            Role::Window(window) => {
                let (dc, mut client) = (GetDC(window), [0; 4]);
                GetClientRect(window, &mut client);
                if client[2..] == self.size || client[2] <= 0 || client[3] <= 0 {
                    BitBlt(dc, dirty.left, dirty.top, wide, high, own, dirty.left, dirty.top, COPY);
                } else {
                    // Solange das Programm die Größe nicht nachzieht, wird gestreckt.
                    StretchBlt(dc, 0, 0, client[2], client[3], own, 0, 0, self.size[0], self.size[1], COPY);
                }
                ReleaseDC(window, dc);
            }
            Role::Picture => {}
        }
    }
}
/// Kante so verschoben, dass genau die geprüften Stellen innen liegen. `fine` davon hat ein Bildpunkt.
fn edge(value: f64, fine: f64) -> f64 {
    let whole = below(value.clamp(-1e6, 1e6) * fine * 16.0 + 0.5);
    -below(-(whole - 8.0) / 16.0) / fine
}
/// Direct2D rundet die Ecken von Flächen und Linien auf 1/16 Bildpunkt, und zwar auf.
fn snapped(edges: &[Edge]) -> Vec<Edge> {
    let up = |value: f64| -below(1e-4 - value * 16.0) / 16.0;
    edges.iter().map(|edge| edge.map(|spot| v(up(spot.x), up(spot.y)))).collect()
}
fn shares(fine: i32) -> &'static [f32] {
    static FULL: [f32; 65] = {
        let (mut all, mut i) = ([0.0; 65], 0);
        while i < 65 {
            all[i] = i as f32 / 64.0;
            i += 1;
        }
        all
    };
    static HARD: [f32; 2] = [0.0, 1.0];
    if fine == 1 { &HARD } else { &FULL }
}

impl Target {
    #[allow(clippy::mut_from_ref)]
    unsafe fn work(&self) -> &mut Work {
        &mut *self.work.get()
    }
    pub unsafe fn format(&self) -> [u32; 2] {
        self.work().format
    }
    /// Die Bildpunkte, so wie sie jetzt sind
    pub unsafe fn shown(&self) -> Option<Arc<Pixels>> {
        self.work().load();
        self.work().pixels.clone()
    }
    /// Führt einen Malbefehl aus, wenn gerade gemalt werden darf. Der Pinsel muss aus derselben Fabrik sein.
    unsafe fn with(&self, brush: *mut (), run: impl FnOnce(&mut Work, &brush::Brush)) {
        let _entered = self.factory.enter();
        let work = self.work();
        if !work.ready() {
            return;
        }
        match brush::known(brush) {
            Some(brush) if same_factory(&brush, &self.factory) => run(work, &brush.0),
            Some(_) => work.fail(WRONG_FACTORY),
            None => work.fail(INVALID),
        }
    }
    unsafe fn when_drawing(&self, run: impl FnOnce(&mut Work)) {
        let _entered = self.factory.enter();
        let work = self.work();
        if work.ready() {
            run(work);
        }
    }
    /// Malt Zeichen, die schon Umrisse sind. Der Ausgangspunkt liegt auf der Schreiblinie.
    pub unsafe fn draw_letters(&self, spot: Spot, run: *const letters::Run, brush: *mut ()) {
        self.with(brush, |work, brush| {
            let world = work.world();
            let Some(paint) = Paint::new(brush, &world) else { return };
            let look = Look::new(&work.params);
            let can_stripe = work.format[1] == IGNORED && work.sheets.is_empty();
            let mode = match work.state.text {
                // Ohne eigenen Wunsch gilt, was in den Einstellungen für Schrift steht.
                AUTOMATIC if look.is_hard => letters::HARD,
                AUTOMATIC | letters::STRIPES if can_stripe => letters::STRIPES,
                letters::HARD => letters::HARD,
                _ => letters::GRAY,
            };
            let grid = match mode {
                letters::HARD => [1.0, 1.0],
                letters::GRAY => [4.0, 4.0],
                _ => letters::STRIPE_GRID,
            };
            let edges = letters::edges(&self.factory, run, spot, &world, grid);
            match mode {
                letters::HARD => work.cover(&edges, Rule::Letters, 1, &Ink { paint: &paint, mask: None, shares: shares(1) }),
                letters::GRAY => work.cover(&edges, Rule::Letters, 4, &Ink { paint: &paint, mask: None, shares: &look.shares(&paint) }),
                _ => work.stripes(&edges, &paint, &look),
            }
        });
    }
    pub unsafe fn fail(&self, status: u32) {
        let _entered = self.factory.enter();
        self.work().fail(status);
    }
    /// Matrix des Programms und Bildpunkte je Einheit
    pub unsafe fn view(&self) -> ([f32; 6], f32) {
        (self.work().state.turn, self.work().dpi[1] / 96.0)
    }
}
impl Work {
    /// Schrift mit Farbstreifen: Rot, Grün und Blau liegen auf dem Bildschirm nebeneinander.
    unsafe fn stripes(&mut self, edges: &[Edge], paint: &Paint, look: &Look) {
        let mut area = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        edges.iter().for_each(|edge| widen(&mut area, edge[0]));
        if edges.is_empty() || area.iter().any(|value| !value.is_finite()) {
            return;
        }
        let around = Block::around(area);
        let clip = self.clip.both(Block::new(around.left - 1, around.top, around.right + 1, around.bottom));
        if clip.is_empty() {
            return;
        }
        self.dirty = self.dirty.with(clip);
        // Jede geprüfte Stelle ist hier ein eigener Punkt. Der Filter schaut einen Streifen weit über den Rand.
        let [across, along] = letters::STRIPE_GRID;
        let wide: Vec<Edge> = edges.iter().map(|edge| edge.map(|spot| v(spot.x * across, spot.y * along))).collect();
        let (across, along) = (across as i32, along as i32);
        let room = Block::new((clip.left - 1) * across, clip.top * along, (clip.right + 1) * across, clip.bottom * along);
        let curves = look.curves(paint);
        let (mut full, mut colors) = (vec![0u16; room.width()], Vec::new());
        let mut before = None;
        let mut paint_row = |y: i32, full: &mut [u16]| unsafe {
            Work::colors(&Ink { paint, mask: None, shares: &[] }, y, clip.left, clip.right, &mut colors);
            for (i, pixel) in self.row(y, clip.left, clip.right).iter_mut().enumerate() {
                if let Some(shares) = letters::stripes(full, (i + 1) * across as usize, look.level) {
                    let color = match paint {
                        Paint::Solid(color) => color,
                        _ => &colors[i],
                    };
                    mix::striped(pixel, color, core::array::from_fn(|i| curves[i].at(shares[i])));
                }
            }
            full.fill(0);
        };
        raster::cover(&wide, Rule::Letters, 1, room, |line, start, found| {
            let y = line.div_euclid(along);
            if let Some(before) = before.replace(y).filter(|&before| before != y) {
                paint_row(before, &mut full);
            }
            let weight = letters::WEIGHTS[line.rem_euclid(along) as usize];
            full[(start - room.left) as usize..].iter_mut().zip(found).for_each(|(full, &found)| *full += weight * u16::from(found));
        });
        if let Some(y) = before {
            paint_row(y, &mut full);
        }
    }
}
unsafe fn same_factory<T: Kind>(object: &Ref<T>, factory: &Ref<Factory>) -> bool {
    let mut own = null_mut();
    com::method::<unsafe extern "system" fn(*mut (), *mut *mut ())>(object.raw() as u64, 3)(object.raw(), &mut own);
    com::release(own as u64);
    own == factory.raw()
}
unsafe fn target<'a>(this: Any) -> &'a Target {
    &(*this).inner.0
}

unsafe extern "system" fn any_factory(this: Any, result: *mut *mut ()) {
    target(this).factory.clone().give(result);
}
unsafe extern "system" fn create_bitmap(this: Any, area: Extent, data: *const u8, pitch: u32, about: *const bitmap::About, result: *mut *mut ()) -> u32 {
    let own = target(this);
    answer(bitmap::create(own.factory.clone(), area, data, pitch, about, own.work().dpi), result)
}
unsafe extern "system" fn from_source(this: Any, source: *mut (), about: *const bitmap::About, result: *mut *mut ()) -> u32 {
    answer(bitmap::from_source(target(this).factory.clone(), source, about), result)
}
unsafe extern "system" fn share_bitmap(this: Any, kind: *const Guid, data: *mut (), about: *const bitmap::About, result: *mut *mut ()) -> u32 {
    let shared = match Ref::<Bitmap>::known(data) {
        Some(bitmap) if *kind == bitmap::BITMAP => {
            let dpi = if about.is_null() { [0.0; 2] } else { [f32::from_bits((*about)[2]), f32::from_bits((*about)[3])] };
            Ok(bitmap::over(target(this).factory.clone(), bitmap.pixels.clone(), bitmap.format, if dpi == [0.0; 2] { bitmap.dpi } else { dpi }))
        }
        // Flächen von DXGI und Sperren von WIC gibt es noch nicht.
        _ => Err(com::NOT_IMPLEMENTED),
    };
    answer(shared, result)
}
unsafe extern "system" fn bitmap_brush(this: Any, bitmap: *mut (), own: *const [u32; 3], about: *const brush::About, result: *mut *mut ()) -> u32 {
    answer(brush::picture(target(this).factory.clone(), bitmap, own, about), result)
}
unsafe extern "system" fn solid_brush(this: Any, color: *const [f32; 4], about: *const brush::About, result: *mut *mut ()) -> u32 {
    answer(brush::solid(target(this).factory.clone(), color, about), result)
}
unsafe extern "system" fn stops(this: Any, stops: *const [f32; 5], count: u32, gamma: u32, extend: u32, result: *mut *mut ()) -> u32 {
    answer(brush::stops(target(this).factory.clone(), stops, count, gamma, extend), result)
}
unsafe extern "system" fn linear_brush(this: Any, ends: *const [Spot; 2], about: *const brush::About, stops: *mut (), result: *mut *mut ()) -> u32 {
    answer(brush::linear(target(this).factory.clone(), ends, about, stops), result)
}
unsafe extern "system" fn radial_brush(this: Any, form: *const [Spot; 3], about: *const brush::About, stops: *mut (), result: *mut *mut ()) -> u32 {
    answer(brush::radial(target(this).factory.clone(), form, about, stops), result)
}
unsafe extern "system" fn compatible(this: Any, area: *const Spot, dots: *const Extent, format: *const [u32; 2], options: u32, result: *mut *mut ()) -> u32 {
    let work = target(this).work();
    let mut wanted = if format.is_null() { [0; 2] } else { *format };
    wanted = [if wanted[0] == 0 { BGRA } else { wanted[0] }, if wanted[1] == 0 { if format.is_null() { work.format[1] } else { PREMULTIPLIED } } else { wanted[1] }];
    if wanted[0] != BGRA || !matches!(wanted[1], PREMULTIPLIED | IGNORED) {
        return answer::<Bitmap>(Err(PIXEL_FORMAT), result);
    }
    let scale = work.dpi.map(|dpi| dpi / 96.0);
    let own = [work.size[0], work.size[1]];
    let (size, dpi) = match (area.as_ref(), dots.as_ref()) {
        (None, None) => (own, work.dpi),
        (None, Some(dots)) => ([dots.width.min(LARGEST) as i32, dots.height.min(LARGEST) as i32], work.dpi),
        (Some(area), dots) => {
            let size = dots.map_or([up((area.x * scale[0]).into()).max(0), up((area.y * scale[1]).into()).max(0)], |dots| [dots.width.min(LARGEST) as i32, dots.height.min(LARGEST) as i32]);
            (size, [size[0] as f32 * 96.0 / area.x, size[1] as f32 * 96.0 / area.y])
        }
    };
    const GDI: u32 = 1;
    let pixels = if options & GDI != 0 { Pixels::shared(size[0], size[1]) } else { Pixels::new(size[0], size[1]) };
    answer(pixels.ok_or(NO_MEMORY).map(|pixels| {
        let usual = [96.0; 2];
        let dpi = if dpi.iter().all(|dpi| dpi.is_finite() && *dpi > 0.0) { dpi } else { usual };
        Ref::new(PictureTarget(create(target(this).factory.clone(), Role::Picture, size, dpi, wanted, Some(Arc::new(pixels)), if options & GDI != 0 { GDI_USAGE } else { 0 })))
    }), result)
}
/// D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE
const GDI_USAGE: u32 = 2;

/// `ID2D1Layer`. Ebenen holen sich ihren Speicher selbst, hier steht nur die gewünschte Größe.
struct Room {
    factory: Ref<Factory>,
    area: Spot,
}
kind!(Room, [RESOURCE, own(0x2cd9_069b)], 5, [factory_of::<Room>, room_size]);
impl Owned for Room {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
unsafe extern "system" fn room_size(this: This<Room>, to: *mut Spot) -> *mut Spot {
    hand(to, (*this).inner.area)
}
unsafe extern "system" fn layer(this: Any, area: *const Spot, result: *mut *mut ()) -> u32 {
    answer(Ok(Ref::new(Room { factory: target(this).factory.clone(), area: area.as_ref().copied().unwrap_or_default() })), result)
}

/// `ID2D1Mesh`: Dreiecke, und ob das Programm schon fertig ist
struct Mesh {
    factory: Ref<Factory>,
    /// Noch nicht geöffnet, offen, geschlossen
    stage: UnsafeCell<u32>,
    triangles: UnsafeCell<Vec<[Spot; 3]>>,
}
kind!(Mesh, [RESOURCE, own(0x2cd9_06c2)], 5, [factory_of::<Mesh>, mesh_open]);
impl Owned for Mesh {
    fn factory(&self) -> &Ref<Factory> {
        &self.factory
    }
}
struct MeshSink {
    mesh: Ref<Mesh>,
}
kind!(MeshSink, [own(0x2cd9_06c1)], 5, [mesh_add, mesh_close]);
unsafe extern "system" fn mesh(this: Any, result: *mut *mut ()) -> u32 {
    answer(Ok(Ref::new(Mesh { factory: target(this).factory.clone(), stage: UnsafeCell::new(0), triangles: UnsafeCell::default() })), result)
}
unsafe extern "system" fn mesh_open(this: This<Mesh>, result: *mut *mut ()) -> u32 {
    let stage = &mut *(*this).inner.stage.get();
    if *stage != 0 {
        return answer::<MeshSink>(Err(WRONG_STATE), result);
    }
    *stage = 1;
    answer(Ok(Ref::new(MeshSink { mesh: Ref::of(this) })), result)
}
unsafe extern "system" fn mesh_add(this: This<MeshSink>, triangles: *const [Spot; 3], count: u32) {
    let mesh = &(*this).inner.mesh;
    if *mesh.stage.get() == 1 && !triangles.is_null() {
        (*mesh.triangles.get()).extend_from_slice(core::slice::from_raw_parts(triangles, count as usize));
    }
}
unsafe extern "system" fn mesh_close(this: This<MeshSink>) -> u32 {
    let own = &(*this).inner;
    let stage = &mut *own.mesh.stage.get();
    if *stage != 1 {
        return WRONG_STATE;
    }
    *stage = 2;
    OK
}

unsafe extern "system" fn draw_line(this: Any, from: Spot, to: Spot, brush: *mut (), width: f32, style: *mut ()) {
    let figure = path::Figure { start: from.into(), parts: vec![(path::Part::Line(to.into()), 0)], hollow: true, closed: false };
    target(this).with(brush, |work, brush| work.stroke(&Path { figures: vec![figure], winding: false }, brush, width, style));
}
/// Ein Rechteck mit rechts und unten hinter links und oben
fn ordered(area: [f32; 4]) -> [f64; 4] {
    let [left, top, right, bottom] = area.map(f64::from);
    [left.min(right), top.min(bottom), left.max(right), top.max(bottom)]
}
unsafe extern "system" fn draw_rectangle(this: Any, area: *const [f32; 4], brush: *mut (), width: f32, style: *mut ()) {
    target(this).with(brush, |work, brush| work.stroke(&Path::rectangle(ordered(*area)), brush, width, style));
}
unsafe extern "system" fn fill_rectangle(this: Any, area: *const [f32; 4], brush: *mut ()) {
    target(this).with(brush, |work, brush| if (*area).iter().all(|value| !value.is_nan()) { work.fill_box(ordered(*area), brush) });
}
fn rounded(about: &[f32; 6]) -> Path {
    let [left, top, right, bottom, x, y] = *about;
    Path::rounded(ordered([left, top, right, bottom]), x.into(), y.into())
}
unsafe extern "system" fn draw_rounded(this: Any, about: *const [f32; 6], brush: *mut (), width: f32, style: *mut ()) {
    target(this).with(brush, |work, brush| work.stroke(&rounded(&*about), brush, width, style));
}
unsafe extern "system" fn fill_rounded(this: Any, about: *const [f32; 6], brush: *mut ()) {
    target(this).with(brush, |work, brush| work.fill(&rounded(&*about), &work.world(), brush, None));
}
unsafe extern "system" fn draw_ellipse(this: Any, about: *const [f32; 4], brush: *mut (), width: f32, style: *mut ()) {
    target(this).with(brush, |work, brush| work.stroke(&Path::ellipse((*about).map(f64::from)), brush, width, style));
}
unsafe extern "system" fn fill_ellipse(this: Any, about: *const [f32; 4], brush: *mut ()) {
    target(this).with(brush, |work, brush| work.fill(&Path::ellipse((*about).map(f64::from)), &work.world(), brush, None));
}
unsafe extern "system" fn draw_geometry(this: Any, shape: *mut (), brush: *mut (), width: f32, style: *mut ()) {
    let factory = &target(this).factory;
    target(this).with(brush, |work, brush| match geometry::outline_of(shape, factory) {
        Ok(path) => work.stroke(&path, brush, width, style),
        Err(status) => work.fail(status),
    });
}
unsafe extern "system" fn fill_geometry(this: Any, shape: *mut (), brush: *mut (), mask: *mut ()) {
    let factory = &target(this).factory;
    target(this).with(brush, |work, brush| match geometry::outline_of(shape, factory) {
        Ok(path) => {
            let world = work.world();
            let mask = brush::known(mask).map(|mask| Paint::new(&mask.0, &world));
            match &mask {
                Some(None) => {}
                Some(Some(mask)) => work.fill(&path, &world, brush, Some(mask)),
                None => match geometry::known(shape).and_then(|shape| shape.0.rectangle()) {
                    Some(area) if area.iter().all(|value| !value.is_nan()) => work.fill_box(ordered(area), brush),
                    _ => work.fill(&path, &world, brush, None),
                },
            }
        }
        Err(status) => work.fail(status),
    });
}
unsafe extern "system" fn fill_mesh(this: Any, mesh: *mut (), brush: *mut ()) {
    target(this).with(brush, |work, brush| {
        // Netze gibt es nur ohne weiche Kanten, sonst sähe man jede Naht.
        if work.state.hard != 1 {
            return work.fail(WRONG_STATE);
        }
        let Some(mesh) = Ref::<Mesh>::known(mesh) else { return work.fail(INVALID) };
        if *mesh.stage.get() != 2 {
            return work.fail(WRONG_STATE);
        }
        let world = work.world();
        let Some(paint) = Paint::new(brush, &world) else { return };
        for triangle in &*mesh.triangles.get() {
            let [a, b, c] = triangle.map(|spot| world.apply(spot.into()));
            work.cover_shape(&[[a, b], [b, c], [c, a]], true, &paint, None);
        }
    });
}
/// Bild `bitmap` so, dass `part` davon `area` ausfüllt. Beides darf fehlen.
unsafe fn place(bitmap: &Bitmap, area: *const [f32; 4], part: *const [f32; 4]) -> ([f64; 4], M) {
    let scale = bitmap.dpi.map(|dpi| f64::from(dpi) / 96.0);
    let whole = [0.0, 0.0, f64::from(bitmap.pixels.width) / scale[0], f64::from(bitmap.pixels.height) / scale[1]];
    let part = if part.is_null() { whole } else { (*part).map(f64::from) };
    let area = if area.is_null() { [0.0, 0.0, part[2] - part[0], part[3] - part[1]] } else { (*area).map(f64::from) };
    // Vom Raum des Bildes in den des Programms
    let (across, along) = ((area[2] - area[0]) / (part[2] - part[0]), (area[3] - area[1]) / (part[3] - part[1]));
    let matrix = M([across / scale[0], 0.0, 0.0, along / scale[1], area[0] - part[0] * across, area[1] - part[1] * along]);
    (area, matrix)
}
unsafe extern "system" fn fill_mask(this: Any, bitmap: *mut (), brush: *mut (), content: u32, area: *const [f32; 4], part: *const [f32; 4]) {
    target(this).with(brush, |work, brush| {
        if work.state.hard != 1 {
            return work.fail(WRONG_STATE);
        }
        let (Some(bitmap), true) = (Ref::<Bitmap>::known(bitmap), content <= 2) else { return work.fail(INVALID) };
        let world = work.world();
        let (area, matrix) = place(&bitmap, area, part);
        let texture = matrix.then(&world).inverse().and_then(|back| Texture::new(bitmap.pixels.clone(), back, [0, 0], true));
        let (Some(texture), Some(paint)) = (texture, Paint::new(brush, &world)) else { return };
        let mask = Paint::Picture(texture, 1.0);
        let edges = geometry::edges(&Path::rectangle(area).moved(&world).flat(NEAR));
        work.cover_shape(&edges, true, &paint, Some(&mask));
    });
}
unsafe extern "system" fn draw_bitmap(this: Any, bitmap: *mut (), area: *const [f32; 4], opacity: f32, soft: u32, part: *const [f32; 4]) {
    let own = target(this);
    own.when_drawing(|work| {
        let Some(bitmap) = Ref::<Bitmap>::known(bitmap) else { return work.fail(INVALID) };
        if !same_factory(&bitmap, &own.factory) {
            return work.fail(WRONG_FACTORY);
        }
        let world = work.world();
        let (area, matrix) = place(&bitmap, area, part);
        let texture = matrix.then(&world).inverse().and_then(|back| Texture::new(bitmap.pixels.clone(), back, [0, 0], soft == 1));
        let Some(texture) = texture else { return };
        let paint = Paint::Picture(texture, opacity.clamp(0.0, 1.0));
        match work.upright(area) {
            Some(area) => {
                let area = if work.state.hard == 1 { area.map(|value| edge(value, 1.0)) } else { area };
                work.cover_box(area, &Ink { paint: &paint, mask: None, shares: &[] });
            }
            None => work.cover_shape(&geometry::edges(&Path::rectangle(area).moved(&world).flat(NEAR)), true, &paint, None),
        }
    });
}
unsafe extern "system" fn draw_glyphs(this: Any, spot: Spot, run: *const letters::Run, brush: *mut (), _measuring: u32) {
    target(this).draw_letters(spot, run, brush);
}

unsafe extern "system" fn set_turn(this: Any, turn: *const [f32; 6]) {
    target(this).work().state.turn = M::read(turn).small();
}
unsafe extern "system" fn turn(this: Any, to: *mut [f32; 6]) {
    to.write(target(this).work().state.turn);
}
unsafe extern "system" fn set_hard(this: Any, hard: u32) {
    target(this).work().state.hard = hard;
}
unsafe extern "system" fn hard(this: Any) -> u32 {
    target(this).work().state.hard
}
unsafe extern "system" fn set_text(this: Any, mode: u32) {
    target(this).work().state.text = mode;
}
unsafe extern "system" fn text(this: Any) -> u32 {
    target(this).work().state.text
}
unsafe extern "system" fn set_params(this: Any, params: *mut ()) {
    target(this).work().params = style::held(params);
}
unsafe extern "system" fn params(this: Any, result: *mut *mut ()) {
    style::lend(&target(this).work().params, result);
}
unsafe extern "system" fn set_marks(this: Any, one: u64, other: u64) {
    target(this).work().state.marks = [one, other];
}
unsafe fn tell_marks(marks: [u64; 2], one: *mut u64, other: *mut u64) {
    for (mark, to) in marks.into_iter().zip([one, other]) {
        if !to.is_null() {
            to.write_unaligned(mark);
        }
    }
}
unsafe extern "system" fn marks(this: Any, one: *mut u64, other: *mut u64) {
    tell_marks(target(this).work().state.marks, one, other);
}
unsafe extern "system" fn push_layer(this: Any, about: *const Layering, _layer: *mut ()) {
    let own = target(this);
    own.when_drawing(|work| work.push_layer(&*about, &own.factory));
}
unsafe extern "system" fn pop_layer(this: Any) {
    target(this).when_drawing(|work| work.pop_layer());
}
unsafe extern "system" fn push_clip(this: Any, area: *const [f32; 4], hard: u32) {
    target(this).when_drawing(|work| work.push_clip(ordered(*area), hard == 1));
}
unsafe extern "system" fn pop_clip(this: Any) {
    target(this).when_drawing(|work| work.pop_clip());
}
unsafe extern "system" fn flush(this: Any, one: *mut u64, other: *mut u64) -> u32 {
    let _entered = target(this).factory.enter();
    let (status, marks) = target(this).work().error.take().unwrap_or_default();
    tell_marks(marks, one, other);
    status
}
unsafe extern "system" fn save(this: Any, block: *mut ()) {
    if let Some(block) = Ref::<StateBlock>::known(block) {
        let work = target(this).work();
        *block.state.borrow_mut() = (work.state, work.params.clone());
    }
}
unsafe extern "system" fn restore(this: Any, block: *mut ()) {
    if let Some(block) = Ref::<StateBlock>::known(block) {
        let work = target(this).work();
        (work.state, work.params) = block.state.borrow().clone();
    }
}
unsafe extern "system" fn clear(this: Any, color: *const [f32; 4]) {
    let own = target(this);
    let _entered = own.factory.enter();
    let work = own.work();
    if !work.is_drawing {
        work.fail(WRONG_STATE);
    }
    if work.error.is_none() && work.pixels.is_some() {
        work.clear(if color.is_null() { [0.0; 4] } else { *color });
    }
}
unsafe extern "system" fn begin(this: Any) {
    let _entered = target(this).factory.enter();
    let work = target(this).work();
    if work.is_drawing {
        return work.fail(WRONG_STATE);
    }
    work.error = None;
    work.is_drawing = true;
    if let Role::Dc { loaded, .. } = &mut work.role {
        *loaded = false;
    }
    // Ein Gerätekontext muss erst verbunden sein.
    if work.pixels.is_none() {
        work.fail(WRONG_STATE);
    }
}
unsafe extern "system" fn end(this: Any, one: *mut u64, other: *mut u64) -> u32 {
    let _entered = target(this).factory.enter();
    let work = target(this).work();
    if !work.is_drawing {
        work.error = None;
        tell_marks([0; 2], one, other);
        return WRONG_STATE;
    }
    work.is_drawing = false;
    let (status, marks) = work.settle();
    tell_marks(marks, one, other);
    if status == OK {
        work.show();
    } else {
        work.dirty = Block::default();
    }
    status
}
unsafe extern "system" fn pixel_format(this: Any, to: *mut [u32; 2]) -> *mut [u32; 2] {
    hand(to, target(this).work().format)
}
unsafe extern "system" fn set_dpi(this: Any, x: f32, y: f32) {
    let work = target(this).work();
    if x == 0.0 && y == 0.0 {
        work.dpi = screen_dpi();
    } else if x > 0.0 && y > 0.0 {
        work.dpi = [x, y];
    }
}
unsafe extern "system" fn dpi(this: Any, x: *mut f32, y: *mut f32) {
    let own = target(this).work().dpi;
    x.write(own[0]);
    y.write(own[1]);
}
unsafe extern "system" fn size(this: Any, to: *mut Spot) -> *mut Spot {
    let work = target(this).work();
    hand(to, Spot { x: work.size[0] as f32 * 96.0 / work.dpi[0], y: work.size[1] as f32 * 96.0 / work.dpi[1] })
}
unsafe extern "system" fn pixel_size(this: Any, to: *mut Extent) -> *mut Extent {
    let size = target(this).work().size;
    hand(to, Extent { width: size[0] as u32, height: size[1] as u32 })
}
unsafe extern "system" fn largest(_this: Any) -> u32 {
    LARGEST
}
unsafe extern "system" fn supports(this: Any, about: *const About) -> i32 {
    const HARDWARE: u32 = 2;
    let (about, own) = (&*about, target(this).work());
    let same = |wanted: u32, own: u32| wanted == 0 || wanted == own;
    (about[0] != HARDWARE && same(about[1], own.format[0]) && same(about[2], own.format[1]) && about[5] & !target(this).usage == 0 && about[6] == 0).into()
}

unsafe extern "system" fn bind(this: Any, dc: nt::Word, area: *const Block) -> u32 {
    let _entered = target(this).factory.enter();
    let work = target(this).work();
    if dc == 0 || area.is_null() {
        return INVALID;
    }
    if work.is_drawing {
        return WRONG_STATE;
    }
    let area = *area;
    let size = [area.width() as i32, area.height() as i32];
    if work.pixels.is_none() || size != work.size {
        let Some(pixels) = Pixels::shared(size[0], size[1]) else { return NO_MEMORY };
        work.pixels = Some(Arc::new(pixels));
    }
    work.size = size;
    work.clip = Block::new(0, 0, size[0], size[1]);
    work.role = Role::Dc { dc: client::sign(dc), area, loaded: false };
    OK
}
unsafe extern "system" fn window_state(_this: Any) -> u32 {
    const NORMAL: u32 = 0;
    NORMAL
}
unsafe extern "system" fn resize(this: Any, area: *const Extent) -> u32 {
    let _entered = target(this).factory.enter();
    let work = target(this).work();
    if area.is_null() {
        return INVALID;
    }
    if (*area).width > LARGEST || (*area).height > LARGEST {
        return TOO_BIG;
    }
    let size = [(*area).width as i32, (*area).height as i32];
    if size != work.size {
        let Some(pixels) = Pixels::shared(size[0], size[1]) else { return NO_MEMORY };
        work.pixels = Some(Arc::new(pixels));
        work.size = size;
        work.clip = Block::new(0, 0, size[0], size[1]);
        if work.format[1] == IGNORED {
            work.solidify();
        }
    }
    OK
}
unsafe extern "system" fn window_of(this: Any) -> nt::Word {
    if let Role::Window(window) = target(this).work().role { window as nt::Word } else { 0 }
}
unsafe extern "system" fn picture(this: Any, result: *mut *mut ()) -> u32 {
    let work = target(this).work();
    let bitmap = work.pixels.clone().map(|pixels| bitmap::over(target(this).factory.clone(), pixels, work.format, work.dpi));
    answer(bitmap.ok_or(WRONG_STATE), result)
}

/// `ID2D1GdiInteropRenderTarget`: GDI malt zwischendurch in dieselben Bildpunkte.
struct Interop {
    target: Ref<PictureTarget>,
}
kind!(Interop, [INTEROP], 5, [interop_dc, interop_done]);
unsafe extern "system" fn interop_dc(this: This<Interop>, keep: u32, result: *mut nt::Word) -> u32 {
    let own = &(*this).inner;
    let own = &own.target.0;
    let _entered = own.factory.enter();
    let work = own.work();
    result.write(0);
    if !work.is_drawing || !work.levels.is_empty() {
        return WRONG_STATE;
    }
    let dc = work.pixels.as_ref().and_then(|pixels| pixels.dc()).filter(|_| own.usage & GDI_USAGE != 0);
    let Some(dc) = dc else { return NOT_GDI };
    const CLEAR: u32 = 1;
    if keep == CLEAR {
        work.clear([0.0; 4]);
    }
    work.load();
    result.write(dc as nt::Word);
    OK
}
unsafe extern "system" fn interop_done(this: This<Interop>, area: *const Block) -> u32 {
    let own = &(*this).inner;
    let own = &own.target.0;
    let _entered = own.factory.enter();
    let work = own.work();
    let whole = Block::new(0, 0, work.size[0], work.size[1]);
    work.dirty = work.dirty.with(if area.is_null() { whole } else { (*area).both(whole) });
    if work.format[1] == IGNORED {
        work.solidify();
    }
    OK
}
