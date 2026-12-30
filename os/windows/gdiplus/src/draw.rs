// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnen, auf ein Fenster oder in ein Bild
use crate::{brush::*, image::*, path::*, *};
use alloc::vec::Vec;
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
    fn CreateRectRgn(left: i32, top: i32, right: i32, bottom: i32) -> u64;
    fn CombineRgn(target: u64, one: u64, two: u64, mode: i32) -> i32;
}

enum Target {
    Window(u64),
    Image(u64),
}
pub struct Graphics {
    target: Target,
    smooth: bool,
    /// Zählen die Koordinaten vom Rand eines Punkts statt von seiner Mitte?
    from_edge: bool,
    scale: f64,
    /// Ersetzen statt mischen
    replaces: bool,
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
    fn new(target: Target) -> Self {
        Graphics { target, smooth: false, from_edge: false, scale: 1.0, replaces: false }
    }
    pub fn scale(&self) -> f64 {
        self.scale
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
    /// Meinen ganze Zahlen die Mitte eines Punkts, rückt alles um einen halben.
    fn place(&self, point: Point) -> Point {
        let offset = if self.from_edge { 0.0 } else { 0.5 };
        point * self.scale + at(offset, offset)
    }
    /// Malt in `area` an jeder Stelle, was `color` dort sagt. `None` lässt die Stelle, wie sie ist.
    unsafe fn paint(&self, area: &Rect, color: impl Fn(i32, i32) -> Option<u32>) -> Status {
        let area = area.meet(&self.bounds());
        if area.is_empty() {
            return OK;
        }
        if i64::from(area.width()) * i64::from(area.height()) > MOST {
            return NO_MEMORY;
        }
        match self.target {
            Target::Image(image) => {
                let Some(image) = take::<Image>(image) else { return INVALID };
                if image.is_locked() {
                    return BUSY;
                }
                for y in area.top..area.bottom {
                    for x in area.left..area.right {
                        match color(x, y) {
                            Some(new) if self.replaces => image.put(x, y, new),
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
                        Some(new) if self.replaces => new | 0xff00_0000,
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
        self.fill_mask(&shape.mask(&self.bounds(), even, self.smooth), brush)
    }
    pub unsafe fn fill_mask(&self, mask: &Mask, brush: &Brush) -> Status {
        let middle = if self.from_edge { 0.5 } else { 0.0 };
        self.paint(&mask.bounds.clone(), |x, y| {
            let cover = mask.row(y)[(x - mask.bounds.left) as usize];
            if cover == 0 {
                return None;
            }
            Some(faded(brush.color(at(f64::from(x) + middle, f64::from(y) + middle) * (1.0 / self.scale)), cover))
        })
    }
    unsafe fn fill_path(&self, brush: u64, path: &Path) -> Status {
        let Some(brush) = take::<Brush>(brush) else { return INVALID };
        self.fill(path.mapped(|point| self.place(point)).filled(), path.even, brush)
    }
    unsafe fn draw_path(&self, pen: u64, path: &Path) -> Status {
        let Some(pen) = take::<Pen>(pen) else { return INVALID };
        // Dünner als ein Punkt wird kein Strich.
        let width = (pen.width.abs() * self.scale).max(1.0);
        let (path, brush) = (path.mapped(|point| self.place(point)), Brush::Solid(pen.color));
        if !pen.inside || path.is_open() {
            return self.fill(path.stroked(width, pen.ends), false, &brush);
        }
        // Doppelt so breit, davon zählt nur die Hälfte im Umriss.
        let bounds = self.bounds();
        let mut mask = path.stroked(2.0 * width, pen.ends).mask(&bounds, false, self.smooth);
        let inside = path.filled().mask(&bounds, path.even, self.smooth);
        let area = mask.bounds;
        for (y, row) in (area.top..).zip(mask.cover.chunks_exact_mut(area.width().max(1) as usize)) {
            for (x, cover) in (area.left..).zip(row) {
                let kept = inside.bounds.contains(x, y).then(|| inside.row(y)[(x - inside.bounds.left) as usize]);
                *cover = (*cover).min(kept.unwrap_or(0));
            }
        }
        self.fill_mask(&mask, &brush)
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
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteGraphics(graphics: u64) -> Status {
    drop_of::<Graphics>(graphics)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetSmoothingMode(graphics: u64, mode: i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| (0..=5).contains(&mode)) else { return INVALID };
    graphics.smooth = matches!(mode, 2 | 4 | 5);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPixelOffsetMode(graphics: u64, mode: i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| (0..=4).contains(&mode)) else { return INVALID };
    graphics.from_edge = matches!(mode, 2 | 4);
    OK
}
/// 1 ersetzt, was schon da ist. Unbekannte Werte nimmt auch Windows an.
#[bridge::export]
pub unsafe extern "system" fn GdipSetCompositingMode(graphics: u64, mode: i32) -> Status {
    take::<Graphics>(graphics).map_or(INVALID, |graphics| (graphics.replaces = mode == 1, OK).1)
}
/// Gemischt wird immer gleich gut.
#[bridge::export]
pub unsafe extern "system" fn GdipSetCompositingQuality(graphics: u64, _quality: i32) -> Status {
    if graphics == 0 { INVALID } else { OK }
}
/// Bilder werden immer zwischen den vier nächsten Punkten vergrößert, der Wunsch ändert daran nichts.
#[bridge::export]
pub unsafe extern "system" fn GdipSetInterpolationMode(graphics: u64, mode: i32) -> Status {
    if graphics != 0 && (0..=7).contains(&mode) { OK } else { INVALID }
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
pub unsafe extern "system" fn GdipSetPageUnit(graphics: u64, unit: i32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics) else { return INVALID };
    let Some(scale) = self::unit(unit) else { return INVALID };
    graphics.scale = scale;
    OK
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
fn area(x: f32, y: f32, width: f32, height: f32) -> Option<(Point, Point)> {
    let good = [x, y, width, height].iter().all(|value| value.is_finite()) && width > 0.0 && height > 0.0;
    good.then(|| (at(x.into(), y.into()), at(width.into(), height.into())))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawLine(graphics: u64, pen: u64, x1: f32, y1: f32, x2: f32, y2: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| pen != 0) else { return INVALID };
    if ![x1, y1, x2, y2].iter().all(|value| value.is_finite()) {
        return INVALID;
    }
    graphics.draw_path(pen, &Path::line(at(x1.into(), y1.into()), at(x2.into(), y2.into())))
}
#[bridge::export]
pub unsafe extern "system" fn GdipFillRectangleI(graphics: u64, brush: u64, x: i32, y: i32, width: i32, height: i32) -> Status {
    GdipFillRectangle(graphics, brush, x as f32, y as f32, width as f32, height as f32)
}
/// Was keine Fläche hat, ist kein Fehler. Es gibt nur nichts zu malen.
#[bridge::export]
pub unsafe extern "system" fn GdipFillRectangle(graphics: u64, brush: u64, x: f32, y: f32, width: f32, height: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| brush != 0) else { return INVALID };
    area(x, y, width, height).map_or(OK, |(corner, size)| graphics.fill_path(brush, &Path::rectangle(corner, size)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipFillEllipse(graphics: u64, brush: u64, x: f32, y: f32, width: f32, height: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| brush != 0) else { return INVALID };
    area(x, y, width, height).map_or(OK, |(corner, size)| graphics.fill_path(brush, &Path::ellipse(corner, size)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawEllipse(graphics: u64, pen: u64, x: f32, y: f32, width: f32, height: f32) -> Status {
    let Some(graphics) = take::<Graphics>(graphics).filter(|_| pen != 0) else { return INVALID };
    area(x, y, width, height).map_or(OK, |(corner, size)| graphics.draw_path(pen, &Path::ellipse(corner, size)))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRect(graphics: u64, image: u64, x: f32, y: f32, width: f32, height: f32) -> Status {
    let Some(size) = take::<Image>(image).map(|image| [0, 0, image.width, image.height]) else { return INVALID };
    draw_part(graphics, image, [x, y, width, height], size)
}
/// Ein Stück des Bilds. Angaben zu Farben und der Rückruf zum Abbrechen gelten bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRectRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32, from_width: i32, from_height: i32,
    unit: i32, _attributes: u64, _callback: usize, _data: u64) -> Status {
    if unit != 2 {
        return if graphics == 0 || image == 0 { INVALID } else { NOT_IMPLEMENTED };
    }
    draw_part(graphics, image, [x, y, width, height].map(|value| value as f32), [from_x, from_y, from_width, from_height])
}
/// Vergrößert und verkleinert weich, zwischen den vier nächsten Punkten. Neben dem Bild ist es durchsichtig.
unsafe fn draw_part(graphics: u64, image: u64, [x, y, width, height]: [f32; 4], [from_x, from_y, from_width, from_height]: [i32; 4]) -> Status {
    let (Some(graphics), Some(image)) = (take::<Graphics>(graphics), take::<Image>(image)) else { return INVALID };
    if from_width <= 0 || from_height <= 0 {
        return OK;
    }
    let get = |x: i32, y: i32| {
        let (x, y) = (x.saturating_add(from_x), y.saturating_add(from_y));
        if (0..image.width).contains(&x) && (0..image.height).contains(&y) { image.get(x, y) } else { 0 }
    };
    if image.is_locked() {
        return BUSY;
    }
    let Some((corner, size)) = area(x, y, width, height) else { return OK };
    let (corner, size) = (corner * graphics.scale, size * graphics.scale);
    let (left, top) = ((corner.x + 0.5).clamp(-1e6, 1e6), (corner.y + 0.5).clamp(-1e6, 1e6));
    let floor = |value: f64| value as i32 - i32::from(value < 0.0);
    let (left, top) = (floor(left), floor(top));
    let whole = |value: f64| ((value + 0.5).clamp(1.0, 1e6)) as i32;
    let (wide, high) = (whole(size.x), whole(size.y));
    let shown = Rect::sized(left, top, wide, high);
    if (wide, high) == (from_width, from_height) {
        return graphics.paint(&shown, |x, y| Some(get(x - left, y - top)));
    }
    // Stelle im Bild in 1/256 Punkt
    let source = |at: i32, shown: i32, there: i32| ((2 * i64::from(at) + 1) * i64::from(there) * 128 / i64::from(shown) - 128).clamp(0, (i64::from(there) - 1) * 256);
    graphics.paint(&shown, |x, y| {
        let (sx, sy) = (source(x - left, wide, from_width), source(y - top, high, from_height));
        let (px, py, fx, fy) = ((sx >> 8) as i32, (sy >> 8) as i32, (sx & 255) as u32, (sy & 255) as u32);
        let (nx, ny) = ((px + 1).min(from_width - 1), (py + 1).min(from_height - 1));
        let four = [get(px, py), get(nx, py), get(px, ny), get(nx, ny)];
        Some([24, 16, 8, 0].iter().fold(0, |all, &shift| {
            let [a, b, c, d] = four.map(|color| color >> shift & 255);
            let (up, down) = (a * (256 - fx) + b * fx, c * (256 - fx) + d * fx);
            all | (up * (256 - fy) + down * fy + (1 << 15) >> 16) << shift
        }))
    })
}
#[bridge::export]
pub unsafe extern "system" fn GdipDrawImageRectI(graphics: u64, image: u64, x: i32, y: i32, width: i32, height: i32) -> Status {
    GdipDrawImageRect(graphics, image, x as f32, y as f32, width as f32, height as f32)
}

/// Bereich aus einem Umriss
pub struct Region(Path);
#[bridge::export]
pub unsafe extern "system" fn GdipCreateRegionPath(path: u64, region: *mut u64) -> Status {
    take::<Path>(path).map_or(INVALID, |path| give(region, Region(path.clone())))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteRegion(region: u64) -> Status {
    drop_of::<Region>(region)
}
/// Bereiche von GDI bestehen aus ganzen Punkten. Gleiche Zeilen untereinander werden ein Rechteck.
#[bridge::export]
pub unsafe extern "system" fn GdipGetRegionHRgn(region: u64, graphics: u64, handle: *mut u64) -> Status {
    let (Some(region), Some(graphics)) = (take::<Region>(region), take::<Graphics>(graphics)) else { return INVALID };
    if handle.is_null() {
        return INVALID;
    }
    const FAR: i32 = 4096;
    let mask = region.0.mapped(|point| graphics.place(point)).filled().mask(&Rect::new(-FAR, -FAR, FAR, FAR), region.0.even, false);
    let mut open: Vec<Rect> = Vec::new();
    let all = CreateRectRgn(0, 0, 0, 0);
    let join = |area: &Rect| {
        let one = CreateRectRgn(area.left, area.top, area.right, area.bottom);
        CombineRgn(all, all, one, 2);
        DeleteObject(one);
    };
    for y in mask.bounds.top..mask.bounds.bottom {
        let row = mask.row(y);
        let mut spans: Vec<Rect> = Vec::new();
        let mut x = 0;
        while x < row.len() {
            let length = row[x..].iter().take_while(|&&cover| cover > 0).count();
            if length > 0 {
                spans.push(Rect::sized(mask.bounds.left + x as i32, y, length as i32, 1));
            }
            x += length + 1;
        }
        let same = spans.len() == open.len() && spans.iter().zip(&open).all(|(a, b)| (a.left, a.right) == (b.left, b.right));
        if same {
            open.iter_mut().for_each(|area| area.bottom += 1);
        } else {
            open.iter().for_each(join);
            open = spans;
        }
    }
    open.iter().for_each(join);
    handle.write(all);
    OK
}
