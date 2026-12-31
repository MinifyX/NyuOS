// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnen, auf ein Fenster oder in ein Bild
use crate::{attributes::Attributes, brush::*, figures::*, image::*, matrix::*, path::*, pen::*, region::*, *};
use alloc::{vec, vec::Vec};
use grafik::{Mask, Rect};

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn GetClipBox(dc: u64, area: *mut Rect) -> i32;
    fn GdiAlphaBlend(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32, from_width: i32, from_height: i32, function: u32) -> i32;
    fn GetDeviceCaps(dc: u64, index: i32) -> i32;
}

enum Target {
    Window(u64),
    Image(u64),
}
pub struct Graphics {
    target: Target,
    pub state: State,
    /// Was `GdipSaveGraphics` und Behälter gemerkt haben, jeweils mit einer Nummer
    saved: Vec<(u32, State)>,
    counter: u32,
    /// Eine Fläche von GDI, solange das Programm selbst darauf malt
    lent: Option<Lent>,
    /// Gehört uns und wird am Ende zurückgegeben: Fenster und Fläche.
    window: Option<(u64, u64)>,
}
#[derive(Clone)]
pub struct State {
    /// Zahlen, wie das Programm sie gesetzt hat: Glättung, Mitte der Punkte, Mischen und wie gut, Vergrößern, Schrift und ihr Kontrast
    pub smoothing: i32,
    pub offset: i32,
    /// 1: ersetzen statt mischen
    pub mode: i32,
    pub quality: i32,
    pub zoom: i32,
    pub hint: i32,
    pub contrast: u32,
    pub origin: [i32; 2],
    pub world: Matrix,
    pub unit: i32,
    pub page: f32,
    /// Alles darunter, wenn wir in einem Behälter malen
    base: Matrix,
    outer: Region,
    /// Nur darin wird gemalt, in Punkten des Ziels.
    pub clip: Region,
}
impl State {
    fn new() -> State {
        State { smoothing: 0, offset: 0, mode: 0, quality: 0, zoom: 3, hint: 0, contrast: 4, origin: [0; 2], world: Matrix::NONE, unit: 1, page: 1.0,
            base: Matrix::NONE, outer: Region::Everything, clip: Region::Everything }
    }
}
struct Lent {
    dc: u64,
    bitmap: u64,
    old: u64,
    bits: *mut u32,
    before: Vec<u32>,
}
/// Alles zusammen darf nicht größer werden als ein sehr großer Bildschirm.
const MOST: i64 = 64 << 20;

/// Mischt eine eingerechnete Farbe über eine andere.
pub fn over(under: u32, new: u32) -> u32 {
    match new >> 24 {
        0 if new == 0 => under,
        255 => new,
        alpha => {
            let part = |shift: u32| ((new >> shift & 255) + ((under >> shift & 255) * (255 - alpha) + 127) / 255).min(255) << shift;
            part(24) | part(16) | part(8) | part(0)
        }
    }
}
fn faded(color: u32, cover: u8) -> u32 {
    if cover == 255 {
        return color;
    }
    let part = |shift: u32| ((color >> shift & 255) * u32::from(cover) + 127) / 255 << shift;
    part(24) | part(16) | part(8) | part(0)
}
impl Graphics {
    /// Nur zum Rechnen, malen kann man darauf nicht.
    pub fn blank() -> Self {
        Graphics::new(Target::Image(0))
    }
    fn new(target: Target) -> Self {
        Graphics { target, state: State::new(), saved: Vec::new(), counter: 0, lent: None, window: None }
    }
    /// So viele Punkte ist eine Einheit der Seite groß.
    pub fn scale(&self) -> f64 {
        unit(self.state.unit).unwrap_or(1.0) * f64::from(self.state.page)
    }
    fn is_smooth(&self) -> bool {
        matches!(self.state.smoothing, 2 | 4 | 5)
    }
    /// Zählen die Koordinaten vom Rand eines Punkts statt von seiner Mitte?
    fn from_edge(&self) -> bool {
        matches!(self.state.offset, 2 | 4)
    }
    /// Von den Zahlen des Programms bis auf das Ziel, ohne den halben Punkt
    pub fn whole(&self) -> Matrix {
        let scale = self.scale() as f32;
        let page = if scale == 1.0 { self.state.world } else { self.state.world.then(&Matrix::scaled(scale, scale)) };
        if self.state.base.is_plain() { page } else { page.then(&self.state.base) }
    }
    pub fn growth(&self) -> f64 {
        self.whole().growth()
    }
    pub unsafe fn bounds(&self) -> Rect {
        match self.target {
            Target::Window(dc) => {
                let mut area = Rect::default();
                if GetClipBox(dc, &mut area) == 0 { Rect::default() } else { area }
            }
            Target::Image(image) => take::<Image>(image).map_or(Rect::default(), |image| Rect::new(0, 0, image.width, image.height)),
        }
    }
    pub fn offset(&self) -> Point {
        if self.from_edge() { at(0.0, 0.0) } else { at(0.5, 0.5) }
    }
    /// Meinen ganze Zahlen die Mitte eines Punkts, rückt alles um einen halben.
    pub fn place(&self, point: Point) -> Point {
        self.whole().apply(point) + self.offset()
    }
    /// Ein Rechteck auf dem Ziel in den Zahlen des Programms
    pub fn back(&self, area: &Rect) -> [f32; 4] {
        let Some(back) = self.whole().inverse() else { return [0.0; 4] };
        let corners = [(area.left, area.top), (area.right, area.top), (area.left, area.bottom), (area.right, area.bottom)].map(|(x, y)| back.apply(at(x.into(), y.into())));
        let least = |pick: fn(&Point) -> f64| corners.iter().map(pick).fold(f64::INFINITY, f64::min);
        let most = |pick: fn(&Point) -> f64| corners.iter().map(pick).fold(f64::NEG_INFINITY, f64::max);
        let (x, y) = (least(|p| p.x), least(|p| p.y));
        [x, y, most(|p| p.x) - x, most(|p| p.y) - y].map(|value| value as f32)
    }
    /// Wo überhaupt gemalt werden darf. `None`: überall
    fn allowed(&self) -> Option<Region> {
        let mut all = self.state.clip.clone();
        all.join(self.state.outer.clone(), 1);
        if matches!(all, Region::Everything) { None } else { Some(all) }
    }
    /// Malt in `area` an jeder Stelle, was `color` dort sagt. `None` lässt die Stelle, wie sie ist.
    unsafe fn paint(&self, area: &Rect, color: impl FnMut(i32, i32) -> Option<u32>) -> Status {
        self.paint_as(area, self.state.mode == 1, color)
    }
    unsafe fn paint_as(&self, area: &Rect, replaces: bool, mut color: impl FnMut(i32, i32) -> Option<u32>) -> Status {
        if self.lent.is_some() {
            return 4; // Gerade malt das Programm selbst.
        }
        let mut area = area.meet(&self.bounds());
        let clip = self.allowed();
        if let Some(reach) = clip.as_ref().and_then(Region::reach) {
            area = area.meet(&reach);
        }
        if area.is_empty() {
            return OK;
        }
        if i64::from(area.width()) * i64::from(area.height()) > MOST {
            return NO_MEMORY;
        }
        let clip = clip.map(|clip| clip.mask(&area));
        let mut color = |x: i32, y: i32| match &clip {
            Some(clip) if clip.row(y)[(x - area.left) as usize] == 0 => None,
            _ => color(x, y),
        };
        match self.target {
            Target::Image(image) => {
                let Some(image) = take::<Image>(image) else { return INVALID };
                if image.is_locked() {
                    return BUSY;
                }
                for y in area.top..area.bottom {
                    for x in area.left..area.right {
                        match color(x, y) {
                            Some(new) if replaces => image.put(x, y, new),
                            None | Some(0) => {}
                            Some(new) => image.put(x, y, over(image.get(x, y), new)),
                        }
                    }
                }
                OK
            }
            Target::Window(dc) => {
                let Some((bitmap, bits)) = section(area.width(), area.height()) else { return NO_MEMORY };
                let pixels = core::slice::from_raw_parts_mut(bits, (area.width() * area.height()) as usize);
                for (y, row) in (area.top..).zip(pixels.chunks_exact_mut(area.width() as usize)) {
                    (area.left..).zip(row).for_each(|(x, pixel)| *pixel = match color(x, y) {
                        // Auf dem Bildschirm gibt es keine Durchsicht, ersetzt wird mit der Farbe allein.
                        Some(new) if replaces => new | 0xff00_0000,
                        new => new.unwrap_or(0),
                    });
                }
                let own = CreateCompatibleDC(dc);
                let old = SelectObject(own, bitmap);
                const BLEND: u32 = 0x01ff_0000; // mit der Durchsicht jedes Punkts
                let done = GdiAlphaBlend(dc, area.left, area.top, area.width(), area.height(), own, 0, 0, area.width(), area.height(), BLEND);
                SelectObject(own, old);
                DeleteDC(own);
                DeleteObject(bitmap);
                if done != 0 { OK } else { WIN32_ERROR }
            }
        }
    }
    unsafe fn fill(&self, shape: Outline, even: bool, brush: &Brush) -> Status {
        self.fill_mask(&shape.mask(&self.bounds(), even, self.is_smooth()), brush)
    }
    pub unsafe fn fill_mask(&self, mask: &Mask, brush: &Brush) -> Status {
        let middle = if self.from_edge() { 0.5 } else { 0.0 };
        let whole = self.whole();
        let back = if whole.is_plain() { None } else { Some(whole.inverse().unwrap_or(Matrix::NONE)) };
        let paint = brush.painter();
        let [left, top] = self.state.origin;
        self.paint(&mask.bounds.clone(), |x, y| {
            let cover = mask.row(y)[(x - mask.bounds.left) as usize];
            if cover == 0 {
                return None;
            }
            let point = at(f64::from(x) + middle, f64::from(y) + middle);
            Some(faded(paint(back.map_or(point, |back| back.apply(point)), (x - left, y - top)), cover))
        })
    }
    unsafe fn fill_path(&self, brush: u64, path: &Path) -> Status {
        let Some(brush) = take::<Brush>(brush) else { return INVALID };
        self.fill(path.mapped(|point| self.place(point)).filled(), path.even, brush)
    }
    unsafe fn draw_path(&self, pen: u64, path: &Path) -> Status {
        let Some(pen) = take::<Pen>(pen) else { return INVALID };
        // Dünner als ein Punkt wird kein Strich.
        let own = if pen.unit == 0 { self.growth() } else { unit(pen.unit).unwrap_or(1.0) * self.state.world.growth() };
        let width = (pen.width.abs() * own * pen.matrix.growth()).max(1.0);
        let (path, brush) = (path.mapped(|point| self.place(point)), &pen.brush);
        if !pen.inside || path.is_open() {
            return self.fill(path.stroked(width, &pen.style), false, brush);
        }
        // Doppelt so breit, davon zählt nur die Hälfte im Umriss.
        let bounds = self.bounds();
        let mut mask = path.stroked(2.0 * width, &pen.style).mask(&bounds, false, self.is_smooth());
        let inside = path.filled().mask(&bounds, path.even, self.is_smooth());
        let area = mask.bounds;
        for (y, row) in (area.top..).zip(mask.cover.chunks_exact_mut(area.width().max(1) as usize)) {
            for (x, cover) in (area.left..).zip(row) {
                let kept = inside.bounds.contains(x, y).then(|| inside.row(y)[(x - inside.bounds.left) as usize]);
                *cover = (*cover).min(kept.unwrap_or(0));
            }
        }
        self.fill_mask(&mask, brush)
    }
}
impl Graphics {
    /// Füllt alles, was erlaubt ist, und ersetzt dabei.
    unsafe fn clear(&self, color: u32) -> Status {
        self.paint_as(&self.bounds(), true, |_, _| Some(premultiplied(color)))
    }
    pub unsafe fn free(&mut self) {
        self.take_back();
        if let Some((window, dc)) = self.window.take() {
            ReleaseDC(window, dc);
        }
    }
    /// Eine Fläche, auf der GDI malen kann. Bei einem Bild ist es eine Kopie.
    pub unsafe fn lend(&mut self) -> Result<u64, Status> {
        if self.lent.is_some() {
            return Err(4);
        }
        let image = match self.target {
            Target::Window(dc) => {
                self.lent = Some(Lent { dc, bitmap: 0, old: 0, bits: core::ptr::null_mut(), before: Vec::new() });
                return Ok(dc);
            }
            Target::Image(image) => take::<Image>(image).ok_or(INVALID)?,
        };
        if image.is_locked() {
            return Err(BUSY);
        }
        let (bitmap, bits) = section(image.width, image.height).ok_or(NO_MEMORY)?;
        let mut before = vec![0u32; image.width as usize * image.height as usize];
        for (y, row) in (0..).zip(before.chunks_exact_mut(image.width as usize)) {
            (0..).zip(row).for_each(|(x, pixel)| *pixel = image.get(x, y));
        }
        bits.copy_from_nonoverlapping(before.as_ptr(), before.len());
        let dc = CreateCompatibleDC(0);
        let old = SelectObject(dc, bitmap);
        self.lent = Some(Lent { dc, bitmap, old, bits, before });
        Ok(dc)
    }
    /// Übernimmt, was GDI gemalt hat. GDI kennt keine Durchsicht, wo es gemalt hat, ist das Bild danach voll gedeckt.
    pub unsafe fn take_back(&mut self) -> Option<u64> {
        let Lent { dc, bitmap, old, bits, before } = self.lent.take()?;
        if let (Target::Image(image), true) = (&self.target, bitmap != 0) {
            if let Some(image) = take::<Image>(*image) {
                for (i, &was) in before.iter().enumerate() {
                    let now = bits.add(i).read();
                    if now != was {
                        image.put(i as i32 % image.width, i as i32 / image.width, if now >> 24 == 0 { now | 0xff00_0000 } else { now });
                    }
                }
            }
            SelectObject(dc, old);
            DeleteDC(dc);
            DeleteObject(bitmap);
        }
        Some(dc)
    }
    pub unsafe fn density(&self) -> [f32; 2] {
        match self.target {
            Target::Window(dc) => [GetDeviceCaps(dc, 88), GetDeviceCaps(dc, 90)].map(|value| if value > 0 { value as f32 } else { 96.0 }),
            Target::Image(image) => take::<Image>(image).map_or([96.0; 2], |image| image.density),
        }
    }
    pub fn save(&mut self) -> u32 {
        self.counter += 1;
        self.saved.push((self.counter, self.state.clone()));
        self.counter
    }
    pub fn restore(&mut self, number: u32) {
        if let Some(at) = self.saved.iter().position(|saved| saved.0 == number) {
            self.state = self.saved.swap_remove(at).1;
            self.saved.truncate(at);
        }
    }
    /// Beginnt einen Behälter: Alles bisherige liegt darunter, darin fängt es von vorn an.
    pub fn enclose(&mut self, inside: Matrix) -> u32 {
        let number = self.save();
        let whole = inside.then(&self.whole());
        let mut outer = self.state.outer.clone();
        outer.join(self.state.clip.clone(), 1);
        self.state = State { base: whole, outer, ..State::new() };
        number
    }
    /// Alles, was sichtbar bleibt, in Punkten des Ziels
    pub unsafe fn visible(&self) -> Region {
        let mut all = self.allowed().unwrap_or_default();
        all.join(Region::from_areas(&[self.bounds()]), 1);
        all
    }
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetDC(window: u64) -> u64;
    fn ReleaseDC(window: u64, dc: u64) -> i32;
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFromHWND(window: u64, graphics: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let dc = GetDC(window);
    if dc == 0 {
        return NO_MEMORY;
    }
    let mut new = Graphics::new(Target::Window(dc));
    new.window = Some((window, dc));
    give(graphics, new)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFromHWNDICM(window: u64, graphics: *mut u64) -> Status {
    GdipCreateFromHWND(window, graphics)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFromHDC2(dc: u64, _device: u64, graphics: *mut u64) -> Status {
    GdipCreateFromHDC(dc, graphics)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteGraphics(graphics: u64) -> Status {
    take::<Graphics>(graphics).into_iter().for_each(|graphics| graphics.free());
    drop_of::<Graphics>(graphics)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGraphicsClear(graphics: u64, color: u32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| graphics.clear(color))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromGraphics(width: i32, height: i32, graphics: u64, bitmap: *mut u64) -> Status {
    let Some(density) = take::<Graphics>(graphics).map(|graphics| graphics.density()) else { return INVALID };
    match GdipCreateBitmapFromScan0(width, height, 0, PARGB, core::ptr::null_mut(), bitmap) {
        OK => {
            take::<Image>(bitmap.read()).into_iter().for_each(|image| image.density = density);
            OK
        }
        status => status,
    }
}
/// Bild im Speicher, das GDI kennt, die oberste Zeile zuerst
pub unsafe fn section(width: i32, height: i32) -> Option<(u64, *mut u32)> {
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn CreateDIBSection(dc: u64, info: *const [u32; 10], usage: u32, bits: *mut u64, section: u64, offset: u32) -> u64;
    }
    let info = [40, width as u32, height.wrapping_neg() as u32, 1 | 32 << 16, 0, 0, 0, 0, 0, 0];
    let mut bits = 0;
    let bitmap = CreateDIBSection(0, &info, 0, &mut bits, 0, 0);
    (bitmap != 0 && bits != 0).then_some((bitmap, bits as *mut u32))
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateFromHDC(dc: u64, graphics: *mut u64) -> Status {
    match (ready(), dc) {
        (false, _) => NOT_STARTED,
        (_, 0) => NO_MEMORY,
        _ => give(graphics, Graphics::new(Target::Window(dc))),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageGraphicsContext(image: u64, graphics: *mut u64) -> Status {
    if image == 0 { INVALID } else { give(graphics, Graphics::new(Target::Image(image))) }
}
/// 1 und 2 meinen Punkte auf dem Bildschirm, dann Schriftpunkte, Zoll, 1/300 Zoll und Millimeter bei 96 Punkten je Zoll.
pub fn unit(unit: i32) -> Option<f64> {
    Some(match unit {
        1 | 2 => 1.0,
        3 => 96.0 / 72.0,
        4 => 96.0,
        5 => 96.0 / 300.0,
        6 => 96.0 / 25.4,
        _ => return None,
    })
}
#[bridge::export]
pub unsafe extern "system" fn GdipFillPath(graphics: u64, brush: u64, path: u64) -> Status {
    let (Some(graphics), Some(path)) = (take::<Graphics>(graphics), take::<Path>(path)) else { return INVALID };
    graphics.fill_path(brush, path)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawPath(graphics: u64, pen: u64, path: u64) -> Status {
    let (Some(graphics), Some(path)) = (take::<Graphics>(graphics), take::<Path>(path)) else { return INVALID };
    graphics.draw_path(pen, path)
}
/// Ohne Fläche gibt es nichts zu malen, das ist kein Fehler.
fn area(x: f64, y: f64, width: f64, height: f64) -> Result<Option<(Point, Point)>, Status> {
    if !(x + y + width + height).is_finite() {
        return Err(INVALID);
    }
    Ok((width > 0.0 && height > 0.0).then(|| (at(x, y), at(width, height))))
}
/// Malen und Füllen jeder Form, je mit Kommazahlen und mit ganzen. `tool` ist Stift oder Pinsel.
macro_rules! shapes {
    ($($work:ident: $float:ident $whole:ident($($name:ident: $kind:ident),*) => $path:expr;)*) => { $(
        shapes!(@one $work $float f32 ($($name: $kind),*) $path);
        shapes!(@one $work $whole i32 ($($name: $kind),*) $path);
    )* };
    (@one $work:ident $export:ident $number:ident ($($name:ident: $kind:ident),*) $path:expr) => {
        #[bridge::export]
        pub unsafe extern "system" fn $export(graphics: u64, tool: u64, $($name: shapes!(@kind $kind $number)),*) -> Status {
            let Some(graphics) = take::<Graphics>(graphics).filter(|_| tool != 0) else { return INVALID };
            let build = || -> Result<Option<Path>, Status> { $path };
            match build() {
                Ok(Some(path)) => graphics.$work(tool, &path),
                Ok(None) => OK,
                Err(status) => status,
            }
        }
    };
    (@kind value $number:ident) => { $number };
    (@kind points $number:ident) => { *const [$number; 2] };
    (@kind areas $number:ident) => { *const [$number; 4] };
    (@kind real $number:ident) => { f32 };
    (@kind count $number:ident) => { i32 };
}
fn known(path: Option<Path>) -> Result<Option<Path>, Status> {
    path.map(Some).ok_or(INVALID)
}
fn filled(mode: i32, path: Option<Path>) -> Result<Option<Path>, Status> {
    known(path.map(|path| Path { even: mode == 0, ..path }))
}
shapes! {
    draw_path: GdipDrawLine GdipDrawLineI(x1: value, y1: value, x2: value, y2: value) => {
        let (from, to) = (at(x1.wide(), y1.wide()), at(x2.wide(), y2.wide()));
        known((from.x + from.y + to.x + to.y).is_finite().then(|| Path::line(from, to)))
    };
    draw_path: GdipDrawLines GdipDrawLinesI(list: points, count: count) => known(points(list, count).filter(|all| all.len() > 1).map(|all| Path::lines(&all, false)));
    draw_path: GdipDrawPolygon GdipDrawPolygonI(list: points, count: count) => known(points(list, count).filter(|all| all.len() > 1).map(|all| Path::lines(&all, true)));
    draw_path: GdipDrawBeziers GdipDrawBeziersI(list: points, count: count) => known(points(list, count).and_then(|all| Path::beziers(&all)));
    draw_path: GdipDrawBezier GdipDrawBezierI(x1: value, y1: value, x2: value, y2: value, x3: value, y3: value, x4: value, y4: value) =>
        known(Path::beziers(&[at(x1.wide(), y1.wide()), at(x2.wide(), y2.wide()), at(x3.wide(), y3.wide()), at(x4.wide(), y4.wide())]));
    draw_path: GdipDrawCurve GdipDrawCurveI(list: points, count: count) => known(points(list, count).and_then(|all| curve(all, 0.5, false)));
    draw_path: GdipDrawCurve2 GdipDrawCurve2I(list: points, count: count, tension: real) => known(points(list, count).and_then(|all| curve(all, tension, false)));
    draw_path: GdipDrawCurve3 GdipDrawCurve3I(list: points, count: count, from: count, parts: count, tension: real) =>
        known(points(list, count).and_then(|all| some_of_curve(all, tension, from, parts)));
    draw_path: GdipDrawClosedCurve GdipDrawClosedCurveI(list: points, count: count) => known(points(list, count).and_then(|all| curve(all, 0.5, true)));
    draw_path: GdipDrawClosedCurve2 GdipDrawClosedCurve2I(list: points, count: count, tension: real) => known(points(list, count).and_then(|all| curve(all, tension, true)));
    draw_path: GdipDrawRectangle GdipDrawRectangleI(x: value, y: value, width: value, height: value) =>
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::rectangle(corner, size)));
    draw_path: GdipDrawRectangles GdipDrawRectanglesI(list: areas, count: count) => known(rectangles(list, count));
    draw_path: GdipDrawEllipse GdipDrawEllipseI(x: value, y: value, width: value, height: value) =>
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::ellipse(corner, size)));
    draw_path: GdipDrawArc GdipDrawArcI(x: value, y: value, width: value, height: value, start: real, sweep: real) => {
        if !is_good(&[start, sweep]) { return Err(INVALID) }
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| {
            let mut path = Path::default();
            path.arc(corner, size, start.into(), sweep.into());
            path
        }))
    };
    draw_path: GdipDrawPie GdipDrawPieI(x: value, y: value, width: value, height: value, start: real, sweep: real) => {
        if !is_good(&[start, sweep]) { return Err(INVALID) }
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::pie(corner, size, start.into(), sweep.into())))
    };
    fill_path: GdipFillRectangle GdipFillRectangleI(x: value, y: value, width: value, height: value) =>
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::rectangle(corner, size)));
    fill_path: GdipFillRectangles GdipFillRectanglesI(list: areas, count: count) => known(rectangles(list, count));
    fill_path: GdipFillEllipse GdipFillEllipseI(x: value, y: value, width: value, height: value) =>
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::ellipse(corner, size)));
    fill_path: GdipFillPie GdipFillPieI(x: value, y: value, width: value, height: value, start: real, sweep: real) => {
        if !is_good(&[start, sweep]) { return Err(INVALID) }
        Ok(area(x.wide(), y.wide(), width.wide(), height.wide())?.map(|(corner, size)| Path::pie(corner, size, start.into(), sweep.into())))
    };
    fill_path: GdipFillPolygon GdipFillPolygonI(list: points, count: count, mode: count) => filled(mode, points(list, count).map(|all| Path::lines(&all, true)));
    fill_path: GdipFillPolygon2 GdipFillPolygon2I(list: points, count: count) => filled(0, points(list, count).map(|all| Path::lines(&all, true)));
    fill_path: GdipFillClosedCurve GdipFillClosedCurveI(list: points, count: count) => filled(0, points(list, count).and_then(|all| curve(all, 0.5, true)));
    fill_path: GdipFillClosedCurve2 GdipFillClosedCurve2I(list: points, count: count, tension: real, mode: count) =>
        filled(mode, points(list, count).and_then(|all| curve(all, tension, true)));
}
#[bridge::export]
pub unsafe extern "system" fn GdipFillRegion(graphics: u64, brush: u64, region: u64) -> Status {
    let (Some(graphics), Some(brush), Some(region)) = (take::<Graphics>(graphics), take::<Brush>(brush), take::<Region>(region)) else { return INVALID };
    let shown = region.mapped(&|point| graphics.place(point));
    let area = shown.reach().map_or(graphics.bounds(), |reach| reach.meet(&graphics.bounds()));
    if area.is_empty() { OK } else { graphics.fill_mask(&shown.mask(&area), brush) }
}
/// Malt ein Stück eines Bilds in ein schräges Viereck aus drei Ecken: oben links, oben rechts, unten links.
unsafe fn draw_part(graphics: u64, image: u64, corners: [Point; 3], from: [f64; 4], attributes: u64) -> Status {
    let (Some(graphics), Some(image)) = (take::<Graphics>(graphics), take::<Image>(image)) else { return INVALID };
    if !from.iter().all(|value| value.is_finite()) || !corners.iter().all(|point| (point.x + point.y).is_finite()) {
        return INVALID;
    }
    let mut colors = take::<Attributes>(attributes).map(|attributes| attributes.painter());
    let mut tint = |color: u32| colors.as_mut().map_or(color, |work| work(color));
    if from[2] <= 0.0 || from[3] <= 0.0 {
        return OK;
    }
    if image.is_locked() {
        return BUSY;
    }
    let whole = graphics.whole();
    let corners = corners.map(|corner| whole.apply(corner));
    let (across, down) = (corners[1] - corners[0], corners[2] - corners[0]);
    let nearest = graphics.state.zoom == 5;
    let is_straight = across.y == 0.0 && down.x == 0.0 && from.iter().all(|&value| f64::from(value as i32) == value);
    if is_straight && (across.x <= 0.0 || down.y <= 0.0) && (across.x == 0.0 || down.y == 0.0) {
        return OK;
    }
    if !is_straight || across.x < 0.0 || down.y < 0.0 {
        return draw_askew(graphics, image, corners, from, nearest, tint);
    }
    let [from_x, from_y, from_width, from_height] = from.map(|value| value as i32);
    let get = |x: i32, y: i32| {
        let (x, y) = (x.saturating_add(from_x), y.saturating_add(from_y));
        if (0..image.width).contains(&x) && (0..image.height).contains(&y) { image.get(x, y) } else { 0 }
    };
    let (left, top) = (round(corners[0].x.clamp(-1e6, 1e6)), round(corners[0].y.clamp(-1e6, 1e6)));
    let size = |value: f64| ((value + 0.5).clamp(1.0, 1e6)) as i32;
    let (wide, high) = (size(across.x), size(down.y));
    let shown = Rect::sized(left, top, wide, high);
    if (wide, high) == (from_width, from_height) {
        return graphics.paint(&shown, |x, y| Some(tint(get(x - left, y - top))));
    }
    if nearest {
        let source = |at: i32, shown: i32, there: i32| (i64::from(at) * i64::from(there) / i64::from(shown)) as i32;
        return graphics.paint(&shown, |x, y| Some(tint(get(source(x - left, wide, from_width), source(y - top, high, from_height)))));
    }
    // Stelle im Bild in 1/256 Punkt
    let source = |at: i32, shown: i32, there: i32| ((2 * i64::from(at) + 1) * i64::from(there) * 128 / i64::from(shown) - 128).clamp(0, (i64::from(there) - 1) * 256);
    graphics.paint(&shown, |x, y| {
        let (sx, sy) = (source(x - left, wide, from_width), source(y - top, high, from_height));
        let (px, py, fx, fy) = ((sx >> 8) as i32, (sy >> 8) as i32, (sx & 255) as u32, (sy & 255) as u32);
        let (nx, ny) = ((px + 1).min(from_width - 1), (py + 1).min(from_height - 1));
        Some(tint(between([get(px, py), get(nx, py), get(px, ny), get(nx, ny)], fx, fy)))
    })
}
/// Mittel aus vier Punkten, `fx` und `fy` in 1/256
fn between(four: [u32; 4], fx: u32, fy: u32) -> u32 {
    [24, 16, 8, 0].iter().fold(0, |all, &shift| {
        let [a, b, c, d] = four.map(|color| color >> shift & 255);
        let (up, down) = (a * (256 - fx) + b * fx, c * (256 - fx) + d * fx);
        all | (up * (256 - fy) + down * fy + (1 << 15) >> 16) << shift
    })
}
/// Gedreht, gespiegelt oder geschert: Für jeden Punkt wird zurückgerechnet, wo er im Bild liegt.
unsafe fn draw_askew(graphics: &Graphics, image: &Image, corners: [Point; 3], from: [f64; 4], nearest: bool, mut tint: impl FnMut(u32) -> u32) -> Status {
    let Some(back) = Matrix::between(from, corners).and_then(|there| there.inverse()) else { return OK };
    let shape = Path::lines(&[corners[0], corners[1], corners[1] + corners[2] - corners[0], corners[2]], true);
    let mask = shape.filled().mask(&graphics.bounds(), false, graphics.is_smooth());
    let (left, top, right, bottom) = (from[0], from[1], from[0] + from[2], from[1] + from[3]);
    let get = |x: i32, y: i32| if (0..image.width).contains(&x) && (0..image.height).contains(&y) { image.get(x, y) } else { 0 };
    graphics.paint(&mask.bounds.clone(), |x, y| {
        let cover = mask.row(y)[(x - mask.bounds.left) as usize];
        if cover == 0 {
            return None;
        }
        let spot = back.apply(at(f64::from(x) + 0.5, f64::from(y) + 0.5));
        let inside = |value: f64, low: f64, high: f64| value.clamp(low, (high - 1.0).max(low));
        let color = if nearest {
            get(round(inside(spot.x - 0.5, left, right)), round(inside(spot.y - 0.5, top, bottom)))
        } else {
            let (sx, sy) = (inside(spot.x - 0.5, left, right), inside(spot.y - 0.5, top, bottom));
            let (px, py) = (round(sx - 0.5), round(sy - 0.5));
            let part = |value: f64, whole: i32| ((value - f64::from(whole)) * 256.0).clamp(0.0, 256.0) as u32;
            let (nx, ny) = ((px + 1).min(right as i32 - 1).max(px), (py + 1).min(bottom as i32 - 1).max(py));
            between([get(px, py), get(nx, py), get(px, ny), get(nx, ny)], part(sx, px), part(sy, py))
        };
        Some(faded(tint(color), cover))
    })
}
fn corners([x, y, width, height]: [f64; 4]) -> [Point; 3] {
    [at(x, y), at(x + width, y), at(x, y + height)]
}
unsafe fn all_of(image: u64) -> Option<[f64; 4]> {
    take::<Image>(image).map(|image| [0.0, 0.0, image.width.into(), image.height.into()])
}
/// Größe in Einheiten der Seite, nach der Auflösung des Bilds
unsafe fn natural(graphics: u64, image: u64, size: [f64; 2]) -> Option<[f64; 2]> {
    let (graphics, image) = (take::<Graphics>(graphics)?, take::<Image>(image)?);
    let scale = graphics.scale();
    Some([size[0] * 96.0 / f64::from(image.density[0]) / scale, size[1] * 96.0 / f64::from(image.density[1]) / scale])
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRect(graphics: u64, image: u64, x: f32, y: f32, width: f32, height: f32) -> Status {
    let Some(from) = all_of(image) else { return INVALID };
    draw_part(graphics, image, corners([x, y, width, height].map(f64::from)), from, 0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32) -> Status {
    GdipDrawImageRect(graphics, image, x as f32, y as f32, width as f32, height as f32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImage(graphics: u64, image: u64, x: f32, y: f32) -> Status {
    let Some(from) = all_of(image) else { return INVALID };
    let Some([width, height]) = natural(graphics, image, [from[2], from[3]]) else { return INVALID };
    draw_part(graphics, image, corners([x.into(), y.into(), width, height]), from, 0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageI(graphics: u64, image: u64, x: i32, y: i32) -> Status {
    GdipDrawImage(graphics, image, x as f32, y as f32)
}
unsafe fn onto<T: Value>(graphics: u64, image: u64, list: *const [T; 2], count: i32, from: Option<[f64; 4]>, attributes: u64) -> Status {
    let (Some(points), Some(from)) = (points(list, count), from) else { return INVALID };
    match points[..] {
        [a, b, c] => draw_part(graphics, image, [a, b, c], from, attributes),
        [_, _, _, _] => NOT_IMPLEMENTED,
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePoints(graphics: u64, image: u64, points: *const [f32; 2], count: i32) -> Status {
    onto(graphics, image, points, count, all_of(image), 0)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePointsI(graphics: u64, image: u64, points: *const [i32; 2], count: i32) -> Status {
    onto(graphics, image, points, count, all_of(image), 0)
}
/// Stücke gibt es nur in ganzen Punkten des Bilds oder Bruchteilen davon, die anderen Einheiten sind dafür selten.
fn is_pixel(unit: i32) -> bool {
    matches!(unit, 0..=2)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePointRect(graphics: u64, image: u64, x: f32, y: f32, from_x: f32, from_y: f32, from_width: f32, from_height: f32, unit: i32) -> Status {
    let from = [from_x, from_y, from_width, from_height].map(f64::from);
    let Some([width, height]) = natural(graphics, image, [from[2], from[3]]) else { return INVALID };
    if is_pixel(unit) { draw_part(graphics, image, corners([x.into(), y.into(), width, height]), from, 0) } else { NOT_IMPLEMENTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePointRectI(graphics: u64, image: u64, x: i32, y: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32, unit: i32) -> Status {
    GdipDrawImagePointRect(graphics, image, x as f32, y as f32, from_x as f32, from_y as f32, from_width as f32, from_height as f32, unit)
}
/// Ein Stück des Bilds. Der Rückruf zum Abbrechen gilt bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRectRect(graphics: u64, image: u64, x: f32, y: f32, width: f32, height: f32, from_x: f32, from_y: f32, from_width: f32, from_height: f32,
    unit: i32, attributes: u64, _callback: usize, _data: u64) -> Status {
    if !is_pixel(unit) {
        return if graphics == 0 || image == 0 { INVALID } else { NOT_IMPLEMENTED };
    }
    draw_part(graphics, image, corners([x, y, width, height].map(f64::from)), [from_x, from_y, from_width, from_height].map(f64::from), attributes)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRectRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32,
    unit: i32, attributes: u64, callback: usize, data: u64) -> Status {
    GdipDrawImageRectRect(graphics, image, x as f32, y as f32, width as f32, height as f32, from_x as f32, from_y as f32, from_width as f32, from_height as f32,
        unit, attributes, callback, data)
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePointsRect(graphics: u64, image: u64, points: *const [f32; 2], count: i32, x: f32, y: f32, width: f32, height: f32, unit: i32,
    attributes: u64, _callback: usize, _data: u64) -> Status {
    if is_pixel(unit) { onto(graphics, image, points, count, Some([x, y, width, height].map(f64::from)), attributes) } else { NOT_IMPLEMENTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImagePointsRectI(graphics: u64, image: u64, points: *const [i32; 2], count: i32, x: i32, y: i32, width: i32, height: i32, unit: i32,
    attributes: u64, _callback: usize, _data: u64) -> Status {
    if is_pixel(unit) { onto(graphics, image, points, count, Some([x, y, width, height].map(f64::from)), attributes) } else { NOT_IMPLEMENTED }
}
