// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder der Konten: Vorlagen zeichnen, eigene lesen lassen und den Ausschnitt wählen. Der Kernel bekommt nur fertige Punkte.
//!
//! Das Original steckt in `Source`. Woher es kommt und welcher Ausschnitt gilt, merkt sich das Programm nur beim eigenen Konto.
use crate::{disk, fetch::{fetch, Preview}, store, wallpaper, Action, App, CONTROL_RADIUS, TILE_GAP};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use grafik::{png::Picture, scene::sky, sign::{drawn, Stroke}, theme::*, Canvas, Color, Path, Rect, Surface};
use gui::*;
use nt::account::FACE_SIDE;

const KEY: &str = r"Software\NyuOS\Konto";
const FROM: &str = "Bild";
const CROP: &str = "Ausschnitt";
/// Ein eigenes Bild ist gelesen (`Loaded`).
pub const LOADED: u32 = 0x8007;
/// So groß liest es der andere Prozess höchstens. Vierfach vergrößert ist es damit noch scharf genug.
const MOST: u32 = 1024;
const MOST_ZOOM: i32 = 4;
/// Höhe der gezeichneten Vorlagen. Ihre Maße sind 160 mal 100, wie bei den Beispielbildern im Entwurf.
const DRAWN: i32 = 400;
/// Vorlagen in der Reihenfolge der Auswahl, zuerst das Zeichen von NyuOS
pub const MOTIFS: [&str; 6] = ["NyuOS", "Bergsee", "Dünen", "Polarlicht", "Wald im Nebel", "Haus am See"];

/// Welcher Teil des Originals zu sehen ist: ein Quadrat ab dieser Ecke
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Crop {
    pub x: i32,
    pub y: i32,
    pub side: i32,
}
impl Crop {
    /// Die Mitte, so groß wie möglich. Bei einer Vorlage ist es der Teil aus dem Entwurf, der sieht genauso aus.
    pub fn middle(whole: &Picture) -> Self {
        let side = whole.width.min(whole.height);
        Crop { x: (whole.width - side) / 2, y: (whole.height - side) / 2, side }
    }
    fn least(whole: &Picture) -> i32 {
        (whole.width.min(whole.height) / MOST_ZOOM).max(1)
    }
    fn fit(self, whole: &Picture) -> Self {
        let side = self.side.clamp(Self::least(whole), whole.width.min(whole.height));
        Crop { x: self.x.clamp(0, whole.width - side), y: self.y.clamp(0, whole.height - side), side }
    }
    /// Verschiebt das Bild, gerechnet in seinen eigenen Punkten.
    pub fn moved(self, whole: &Picture, x: i32, y: i32) -> Self {
        Crop { x: self.x - x, y: self.y - y, ..self }.fit(whole)
    }
    /// 0 ist das ganze Bild, 100 vierfach
    pub fn zoom(self, whole: &Picture) -> i32 {
        let most = whole.width.min(whole.height);
        ((most * 100 / self.side.max(1) - 100) / (MOST_ZOOM - 1)).clamp(0, 100)
    }
    /// Die Mitte bleibt, wo sie ist.
    pub fn zoomed(self, whole: &Picture, zoom: i32) -> Self {
        let side = whole.width.min(whole.height) * 100 / (100 + zoom.clamp(0, 100) * (MOST_ZOOM - 1));
        let by = (self.side - side) / 2;
        Crop { x: self.x + by, y: self.y + by, side }.fit(whole)
    }
}
/// Schneidet aus und rechnet es auf `side` Punkte um.
pub fn cut(whole: &Picture, crop: Crop, side: i32) -> Vec<Color> {
    let crop = crop.fit(whole);
    let row = |y: i32| whole.pixels[(y * whole.width + crop.x) as usize..][..crop.side as usize].iter().copied();
    let part = Picture { width: crop.side, height: crop.side, pixels: (crop.y..crop.y + crop.side).flat_map(row).collect() };
    grafik::cover(&part, side, side)
}

/// Das Original zu einem Bild
pub struct Source {
    pub id: u32,
    /// Name der Vorlage oder Pfad
    pub name: String,
    pub whole: Picture,
    pub crop: Crop,
}
/// Fertig gelesen, oder eben nicht
pub struct Loaded {
    pub id: u32,
    pub name: String,
    pub whole: Option<Picture>,
    /// Der Ausschnitt von zuletzt, ein neues Bild hat noch keinen.
    pub crop: Option<Crop>,
}
/// Lässt eine Datei lesen, das Ergebnis kommt als `LOADED`. Fremde Bilder entpackt immer ein eigener Prozess im Konto des Benutzers.
/// `false`: Dafür ist gerade kein Platz.
pub unsafe fn load(window: u64, id: u32, name: String, crop: Option<Crop>) -> bool {
    unsafe extern "system" fn work(argument: u64) -> u32 {
        let (window, mut loaded) = *Box::from_raw(argument as *mut (u64, Loaded));
        let path: Vec<u16> = loaded.name.encode_utf16().collect();
        if let Some(Preview::Picture { mut pixels, width, height, .. }) = fetch(&wide(disk::MANAGER), &path, MOST) {
            pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
            loaded.whole = Some(Picture { width, height, pixels });
        }
        let loaded = Box::into_raw(Box::new(loaded));
        if PostMessageW(window, LOADED, 0, loaded as i64) == 0 {
            drop(Box::from_raw(loaded));
        }
        0
    }
    disk::thread(work, (window, Loaded { id, name, whole: None, crop }))
}
/// Woher das eigene Bild kam
pub fn remembered() -> Option<(String, Crop)> {
    let (name, crop) = (store::text(KEY, FROM)?, store::text(KEY, CROP)?);
    let mut numbers = crop.split(' ').map(str::parse);
    let mut next = || numbers.next()?.ok();
    let crop = Crop { x: next()?, y: next()?, side: next()? };
    (!name.is_empty() && crop.side > 0).then_some((name, crop))
}
/// Ohne Namen ist da keins mehr.
pub fn remember(name: &str, crop: Crop) {
    store::set_text(KEY, FROM, name);
    store::set_text(KEY, CROP, &format!("{} {} {}", crop.x, crop.y, crop.side));
}

/// Zeichnet eine Vorlage ganz, 160 mal 100, das Zeichen von NyuOS quadratisch.
pub fn motif(at: usize) -> Option<Picture> {
    let mut image = Surface::new(if at == 0 { DRAWN } else { DRAWN * 8 / 5 }, DRAWN, ELEVATED)?;
    let bounds = image.bounds();
    let mut canvas = Canvas::new(&mut image);
    if at == 0 {
        let size = DRAWN * 38 / 56;
        grafik::logo(&mut canvas, (DRAWN - size) / 2, (DRAWN - size) / 2, size, INK);
    } else {
        let mut brush = Brush { canvas, bounds };
        match at {
            1 => brush.lake(),
            2 => brush.dunes(),
            3 => brush.lights(),
            4 => brush.forest(),
            _ => brush.house(),
        }
    }
    let pixels = (0..bounds.bottom).flat_map(|y| image.read(y)).map(|pixel| pixel | 0xff00_0000).collect();
    Some(Picture { width: bounds.right, height: bounds.bottom, pixels })
}

type Place = (i32, i32);
/// Zeichnet mit den Maßen aus dem Entwurf in Zehnteln.
struct Brush<'a> {
    canvas: Canvas<'a>,
    bounds: Rect,
}
fn to(value: i32) -> i32 {
    value * DRAWN * 256 / 1000
}
fn at((x, y): Place) -> Place {
    (to(x), to(y))
}
/// Zwei Bögen mit je einem Griff, der zweite setzt den ersten gerade fort.
fn wave(path: &mut Path, start: Place, grip: Place, middle: Place, end: Place) {
    path.go(to(start.0), to(start.1));
    path.quad(at(grip), at(middle));
    path.quad(at((2 * middle.0 - grip.0, 2 * middle.1 - grip.1)), at(end));
}
impl Brush<'_> {
    fn sky(&mut self, colors: [Color; 2]) {
        self.canvas.rows(&self.bounds, |y, _, row| row.fill(sky(colors, y, DRAWN)));
    }
    fn shape(&mut self, points: &[Place], color: Color) {
        let mut path = Path::default();
        path.polygon(points.iter().map(|&point| at(point)));
        self.canvas.path(path, color);
    }
    fn block(&mut self, left: i32, top: i32, right: i32, bottom: i32, color: Color) {
        self.shape(&[(left, top), (right, top), (right, bottom), (left, bottom)], color);
    }
    /// Waagerechte Striche auf dem Wasser, 1,5 dick. Anfang, Ende und Höhe
    fn ripples(&mut self, lines: [[i32; 3]; 3], color: Color) {
        lines.into_iter().for_each(|[from, end, y]| self.block(from, y - 8, end, y + 7, color));
    }
    /// Alles unter einer Welle
    fn hill(&mut self, start: Place, grip: Place, middle: Place, end: Place, bottom: i32, color: Color) {
        let mut path = Path::default();
        wave(&mut path, start, grip, middle, end);
        path.line(to(end.0), to(bottom));
        path.line(to(start.0), to(bottom));
        path.close();
        self.canvas.path(path, color);
    }
    /// Breiter Strich entlang einer Welle, durchscheinend mit `amount` von 255
    fn band(&mut self, start: Place, grip: Place, middle: Place, end: Place, wide: i32, color: Color, amount: u32) {
        const STEPS: i32 = 32;
        let second = (2 * middle.0 - grip.0, 2 * middle.1 - grip.1);
        let (mut upper, mut lower) = (Vec::new(), Vec::new());
        for (a, b, c) in [(at(start), at(grip), at(middle)), (at(middle), at(second), at(end))] {
            for t in 0..=STEPS {
                let s = STEPS - t;
                let on = |a: i32, b: i32, c: i32| ((i64::from(s * s) * i64::from(a) + i64::from(2 * s * t) * i64::from(b) + i64::from(t * t) * i64::from(c)) / i64::from(STEPS * STEPS)) as i32;
                let along = |a: i32, b: i32, c: i32| i64::from(s * (b - a) + t * (c - b));
                let ((x, y), (dx, dy)) = ((on(a.0, b.0, c.0), on(a.1, b.1, c.1)), (along(a.0, b.0, c.0), along(a.1, b.1, c.1)));
                let (long, half) = ((dx * dx + dy * dy).isqrt().max(1), i64::from(to(wide) / 2));
                let (across, down) = ((-dy * half / long) as i32, (dx * half / long) as i32);
                upper.push((x + across, y + down));
                lower.push((x - across, y - down));
            }
        }
        let mut path = Path::default();
        path.polygon(upper.into_iter().chain(lower.into_iter().rev()));
        let mut mask = path.fill(&self.bounds);
        mask.cover.iter_mut().for_each(|cover| *cover = (u32::from(*cover) * amount / 255) as u8);
        self.canvas.mask(&mask, 0, 0, color);
    }
    fn lake(&mut self) {
        self.sky([0xa9c9e8, 0xf3e6d8]);
        self.shape(&[(0, 620), (280, 340), (440, 480), (700, 180), (960, 460), (1160, 300), (1600, 640), (1600, 700), (0, 700)], 0x7189a8);
        self.shape(&[(700, 180), (600, 300), (680, 280), (730, 330), (790, 290), (840, 340)], 0xffffff);
        self.shape(&[(0, 660), (400, 500), (800, 640), (1200, 480), (1600, 620), (1600, 720), (0, 720)], 0x41586f);
        self.block(0, 700, 1600, 1000, 0x88a9c4);
        self.ripples([[200, 700, 780], [900, 1340, 840], [400, 700, 910]], 0xc4d8e8);
    }
    fn dunes(&mut self) {
        self.sky([0xf2c58a, 0xf7e3c2]);
        self.canvas.dot(at((400, 300)), to(80), 0xfff3d6, 255);
        self.hill((0, 600), (400, 400), (800, 580), (1600, 500), 1000, 0xdca066);
        self.hill((0, 780), (500, 560), (1000, 760), (1600, 700), 1000, 0xb9763f);
    }
    fn lights(&mut self) {
        self.sky([0x0c1430, 0x1c3a4a]);
        self.band((-100, 700), (360, 60), (780, 440), (1720, 80), 160, 0x3ddc84, 89);
        self.band((-100, 740), (360, 120), (780, 460), (1720, 120), 40, 0x9cf5c4, 153);
        self.shape(&[(0, 780), (400, 620), (800, 760), (1200, 600), (1600, 760), (1600, 1000), (0, 1000)], 0x0a1020);
    }
    fn forest(&mut self) {
        self.sky([0xcfdcd8, 0xeef2ee]);
        for (k, (color, y, height)) in (0..).zip([(0xa9bdb6, 560, 90), (0x728d84, 680, 120), (0x34504a, 840, 160)]) {
            for i in 0..18 {
                let (x, top) = (i * 100 - 40 + k * 30, y - height - i * 7 % 5 * 25);
                self.shape(&[(x, top), (x + 60, y + 30), (x - 60, y + 30)], color);
            }
            self.block(0, y, 1600, 1000, color);
        }
    }
    fn house(&mut self) {
        self.sky([0xb9d2dc, 0xeef0e6]);
        self.hill((0, 600), (500, 460), (1000, 580), (1600, 540), 720, 0x7f9c78);
        self.shape(&[(960, 580), (1220, 580), (1220, 460), (1090, 370), (960, 460)], 0x8a4b3a);
        self.shape(&[(1060, 580), (1060, 510), (1120, 510), (1120, 580)], 0xf2dfb2);
        self.block(0, 680, 1600, 1000, 0x6f97a8);
        self.ripples([[980, 1200, 740], [300, 700, 800], [800, 1300, 900]], 0xa9c8d4);
    }
}

/// Zeichnet ein Bild als Kreis.
pub unsafe fn circle(dc: u64, area: &Rect, pixels: &[Color]) {
    let side = wallpaper::scale().to(area.width());
    let whole = Picture { width: FACE_SIDE as i32, height: FACE_SIDE as i32, pixels: pixels.iter().map(|pixel| pixel | 0xff00_0000).collect() };
    let mut path = Path::default();
    path.rounded(Rect::new(0, 0, side, side), side, side);
    let mask = path.fill(&Rect::new(0, 0, side, side));
    let mut small = grafik::cover(&whole, side, side);
    small.iter_mut().zip(&mask.cover).for_each(|(pixel, &cover)| *pixel = *pixel & 0xff_ffff | u32::from(cover) << 24);
    NyuDrawPixels(dc, area, small.as_ptr(), side, side);
}
/// Das Bild beim Ausschneiden, um den Kreis herum blasser
pub unsafe fn view(dc: u64, area: &Rect, source: &Source, crop: Crop) {
    let scale = wallpaper::scale();
    let side = scale.to(area.width());
    let mut path = Path::default();
    path.rounded(Rect::new(0, 0, side, side), side, side);
    let mask = path.fill(&Rect::new(0, 0, side, side));
    let mut pixels = cut(&source.whole, crop, side);
    for (i, (pixel, &cover)) in pixels.iter_mut().zip(&mask.cover).enumerate() {
        let (x, y) = (i as i32 % side, i as i32 / side);
        let pale = grafik::mix(*pixel, SURFACE, 150);
        *pixel = grafik::mix(pale, *pixel, cover.into()) | crate::corner(x, y, side, side, scale.size(crate::CONTROL_RADIUS)) << 24;
    }
    NyuDrawPixels(dc, area, pixels.as_ptr(), side, side);
}
/// Ein Zeichen aus Strichen auf einer Fläche in der Farbe `back`
pub unsafe fn icon(dc: u64, area: &Rect, strokes: &[Stroke], ink: Color, back: Color) {
    drawing(dc, area, back, |canvas| drawn(canvas, strokes, 0, 0, area.width(), grafik::washed(ink, crate::tint()), 16));
}
/// Das Logo, der dunkle Teil des Rings in der Farbe `ink`
pub unsafe fn logo(dc: u64, area: &Rect, ink: Color, back: Color) {
    drawing(dc, area, back, |canvas| grafik::logo(canvas, 0, 0, area.width(), grafik::washed(ink, crate::tint())));
}
pub unsafe fn drawing(dc: u64, area: &Rect, back: Color, draw: impl FnOnce(&mut Canvas)) {
    let Some(mut image) = Surface::scaled(area.width(), area.height(), wallpaper::scale(), grafik::washed(back, crate::tint())) else { return };
    draw(&mut Canvas::new(&mut image));
    let side = image.bounds().right;
    let pixels: Vec<u32> = (0..image.bounds().bottom).flat_map(|y| image.read(y)).map(|&pixel| pixel | 0xff00_0000).collect();
    NyuDrawPixels(dc, area, pixels.as_ptr(), side, image.bounds().bottom);
}
/// Eine anklickbare Zeile einer Karte: Zeichen, Name, Erklärung und rechts der Pfeil
pub unsafe fn row(app: &App, dc: u64, area: &Rect, action: Action, strokes: &[Stroke], name: &str, about: &str) {
    let (hot, focus) = (app.hot == Some(action), app.keys && app.focus == action);
    let back = if hot || focus { ELEVATED } else { SURFACE };
    if hot || focus {
        round(dc, &Rect::new(area.left + 6, area.top + 5, area.right - 6, area.bottom - 5), CONTROL_RADIUS, crate::color(back), crate::color(if focus { CONTROL } else { back }));
    }
    let middle = (area.top + area.bottom) / 2;
    icon(dc, &Rect::sized(area.left + TILE_GAP, middle - 10, 20, 20), strokes, MUTED, back);
    crate::label(dc, &Rect { left: area.left + 32, ..*area }, name, about, 28);
    icon(dc, &Rect::sized(area.right - TILE_GAP - 20, middle - 10, 20, 20), grafik::sign::FORWARD, MUTED, back);
}
