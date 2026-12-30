// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichenflächen (DC) und alles, was darauf zeichnet.
use crate::{bitmap::Info, curves::{along, Track}, space::Space, *};
use alloc::boxed::Box;
use grafik::{Canvas, Path, Point};
use nt::window::INFO_WORDS;

/// Groß genug für jedes Bild, aber ohne dass beim Rechnen etwas überläuft
pub const EVERYWHERE: Rect = Rect::new(-(1 << 24), -(1 << 24), 1 << 24, 1 << 24);

/// Was `SaveDC` sichert
#[derive(Clone)]
pub struct State {
    pub brush: u64,
    pub pen: u64,
    pub font: u64,
    brush_color: u32,
    pen_color: u32,
    /// Wie vom Programm angegeben, alle 32 Bit
    pub text_color: u32,
    pub back_color: u32,
    pub opaque: bool,
    pub align: u32,
    pub position: (i32, i32),
    /// Vom Programm eingestellt, ab der Ecke des Bilds
    pub clip: Option<Vec<Rect>>,
    /// Rahmen aus `SetMetaRgn`, der Ausschnitt gilt nur darin
    pub frame: Option<Vec<Rect>>,
    pub space: Space,
    pub mode: u32,
    /// AD_COUNTERCLOCKWISE oder AD_CLOCKWISE
    pub direction: i32,
    /// ALTERNATE oder WINDING
    pub fill: i32,
    pub miter: f32,
    pub track: Option<Track>,
    brush_origin: (i32, i32),
    /// Mehr Abstand nach jedem Zeichen
    pub extra: i32,
    /// `SetTextJustification`: so viel mehr, verteilt auf so viele Leerzeichen
    pub justify: (i32, i32),
    stretch_mode: i32,
    /// Merker, der nur zurückkommt
    mapper: u32,
    /// `SetColorAdjustment`
    pub adjust: [u16; 12],
    /// `SetICMMode`
    pub matching: i32,
}
impl State {
    pub fn new() -> Self {
        State { brush: stock(0), pen: stock(7), font: stock(13), brush_color: 0xff_ffff, pen_color: 0,
            text_color: 0, back_color: 0xff_ffff, opaque: true, align: 0, position: (0, 0), clip: None, frame: None,
            space: Space::new(), mode: 13, direction: 1, fill: 1, miter: 10.0, track: None, brush_origin: (0, 0), extra: 0,
            justify: (0, 0), stretch_mode: 1, mapper: 0,
            adjust: [24, 0, 0, 10_000, 10_000, 10_000, 0, 10_000, 0, 0, 0, 0], matching: 1 }
    }
}
/// Verschiebung, Ausschnitt und sichtbarer Teil zählen in den Punkten des Programms, `changed` in echten.
pub struct Dc {
    pub bitmap: u64,
    /// Wie fein das Bild ist
    pub scale: Scale,
    /// Ecke des Fensters im Bild
    pub origin: (i32, i32),
    /// Sichtbarer Teil bei Fenstern, `None` = ganzes Bild im Speicher
    pub visible: Option<Vec<Rect>>,
    pub changed: Rect,
    pub palette: u64,
    pub state: State,
    pub saved: Vec<State>,
    /// So viele davon gehören nicht zu dem Bild, das gerade abgespielt wird.
    pub floor: usize,
    /// Aus `CreateDC`: steht für den Bildschirm
    pub display: bool,
    /// `SetBoundsRect`: Läuft es mit, und was wurde seitdem verändert?
    pub watch: (bool, Rect),
    /// Zeichnet nicht, sondern schreibt mit.
    pub record: Option<Box<meta::Record>>,
    /// Aus `CreateDC` für einen Drucker
    pub paper: Option<Box<print::Paper>>,
}
impl Dc {
    pub fn new(bitmap: u64, origin: (i32, i32), visible: Option<Vec<Rect>>) -> Self {
        Dc { bitmap, scale: Scale::ONE, origin, visible, changed: Rect::default(), palette: stock(15), state: State::new(), saved: Vec::new(),
            floor: 0, display: false, watch: (false, Rect::default()), record: None, paper: None }
    }
    /// Rechteck im Bild in echten Punkten
    pub fn rect(&self, rect: &Rect) -> Rect {
        self.scale.rect(&self.area(rect)).meet(&EVERYWHERE)
    }
    /// Ein einzelner Punkt bleibt auch bei anderem Maßstab einer.
    fn point(&self, x: i32, y: i32) -> Rect {
        let (x, y) = self.place(x, y);
        self.scale.rect(&Rect::sized(x, y, 1, 1)).meet(&EVERYWHERE)
    }
    /// Fläche einer Übertragung in den Punkten des Programms und ob sie gespiegelt liegt. Dann zählt der andere Rand mit.
    fn span(&self, area: &Rect) -> (Rect, [bool; 2]) {
        let (from, to) = (self.place(area.left, area.top), self.place(area.right, area.bottom));
        let side = |from: i32, to: i32| if to < from { (to + 1, from + 1, true) } else { (from, to, false) };
        let ((left, right, a), (top, bottom, b)) = (side(from.0, to.0), side(from.1, to.1));
        (Rect::new(left, top, right, bottom), [a, b])
    }
    /// Schreibt er eine WMF? Dann gibt es weder Ausschnitt noch Umriss.
    pub fn is_old(&self) -> bool {
        self.record.as_ref().is_some_and(|record| record.is_old())
    }
    /// Nimmt eine Fläche in echten Punkten in den Umriss für `GetBoundsRect` auf.
    pub fn touch(&mut self, area: &Rect) {
        if self.watch.0 && !area.is_empty() {
            self.watch.1 = spread(&self.watch.1, &self.scale.around(area));
        }
    }
    pub fn is_opaque(&self) -> bool {
        self.state.opaque
    }
}

/// Von `GetBoundsRect` geleert: Was zuerst dazukommt, gilt allein.
const NOWHERE: Rect = Rect { left: i32::MAX, top: i32::MAX, right: i32::MIN, bottom: i32::MIN };
/// Zählt auch leere mit. Der Umriss eines neuen DC liegt deshalb bei 0, 0.
fn spread(a: &Rect, b: &Rect) -> Rect {
    Rect { left: a.left.min(b.left), top: a.top.min(b.top), right: a.right.max(b.right), bottom: a.bottom.max(b.bottom) }
}

/// Verknüpfung von Muster (P), Quelle (S) und Ziel (D). Bit i von `code` ist das Ergebnis,
/// wenn P, S und D die drei Bits von i sind.
fn combine(code: u32, pattern: u32, source: u32, target: u32) -> u32 {
    let mut result = 0;
    for i in (0..8).filter(|i| code >> i & 1 != 0) {
        let pick = |value: u32, bit: u32| if i & bit != 0 { value } else { !value };
        result |= pick(pattern, 4) & pick(source, 2) & pick(target, 1);
    }
    result & 0xff_ffff
}
/// Dasselbe für Stifte: 1 bis 16 nach `SetROP2`
fn combine_pen(mode: u32, color: u32, target: u32) -> u32 {
    if mode == 13 {
        return color;
    }
    let code = mode - 1;
    combine((0..8).filter(|i| code >> (i >> 1 & 2 | i & 1) & 1 != 0).map(|i| 1 << i).sum(), color, 0, target)
}

impl Gdi {
    /// Alle Rechtecke, in die gezeichnet werden darf, in echten Punkten
    pub fn region(&mut self, handle: u64) -> Vec<Rect> {
        self.allowed(handle, false)
    }
    /// Dasselbe, wie es das Programm erfährt: Ein DC für den Bildschirm reicht über ihn ganz, auch wenn darauf nichts landet.
    pub fn reach(&mut self, handle: u64) -> Vec<Rect> {
        self.allowed(handle, true)
    }
    fn allowed(&mut self, handle: u64, told: bool) -> Vec<Rect> {
        let Some(dc) = self.dc(handle) else { return Vec::new() };
        let (bitmap, scale) = (dc.bitmap, dc.scale);
        let mut region = dc.visible.clone().unwrap_or_else(|| vec![EVERYWHERE]);
        if let Some(clip) = &dc.state.clip {
            region = region::within(&region, clip);
        }
        if let Some(frame) = &dc.state.frame {
            region = region::within(&region, frame);
        }
        if dc.record.is_some() {
            return region;
        }
        if dc.display && told {
            return region::within(&region, &[Rect::new(0, 0, screen()[0] as i32, screen()[1] as i32)]);
        }
        if let Some(paper) = &dc.paper {
            return region::within(&region, &[Rect::new(0, 0, paper.size.0, paper.size.1)]);
        }
        let Some(bitmap) = self.bitmap(bitmap) else { return Vec::new() };
        region.iter_mut().for_each(|part| *part = scale.rect(part));
        region::within(&region, &[Rect::new(0, 0, bitmap.width, bitmap.height)])
    }
    /// Zeichnet innerhalb von `area`, Koordinaten sind echte Punkte des Bilds.
    pub fn paint(&mut self, handle: u64, area: &Rect, mut work: impl FnMut(&mut Canvas, &mut TextCache)) {
        if let Some(dc) = self.dc(handle) {
            dc.touch(area);
        }
        let region = region::within(&self.region(handle), &[*area]);
        let Some(dc) = self.dc(handle).filter(|_| !region.is_empty()) else { return };
        let changed = region::bounds(&region);
        dc.changed = dc.changed.join(&changed);
        if let Some(record) = &mut dc.record {
            return record.reach(&changed);
        }
        let bitmap = dc.bitmap;
        let mut cache = core::mem::take(&mut self.cache);
        if let Some(paper) = self.dc(handle).and_then(|dc| dc.paper.as_mut()) {
            paper.raster(&region, &mut cache, &mut work);
        } else if let Some(bitmap) = self.bitmap(bitmap) {
            let mut canvas = Canvas::new(bitmap);
            for part in &region {
                work(&mut canvas.clipped(part), &mut cache);
            }
        }
        self.cache = cache;
    }

    pub fn pen_of(&mut self, handle: u64) -> Option<(Pen, u32)> {
        let state = &self.dc(handle)?.state;
        let (pen, mode, own) = (state.pen, state.mode, state.pen_color);
        let mut found = match self.get(pen) {
            Some(Object::Pen(pen)) => pen.clone(),
            _ => return None,
        };
        found.brush = if pen == stock(DC_PEN) { Brush::Solid(own) } else { self.placed(handle, found.brush) };
        if let Brush::Solid(mut color) = found.brush {
            if self.is_two_colored(handle) {
                // Stifte sind hier schwarz oder weiß, je nachdem, ob sie dem Hintergrund gleichen.
                let [text, back] = self.inks(handle);
                let dark = if text == 0 || back == 0xff_ffff { color != 0xff_ffff && color != back } else { color == 0 || color == back };
                color = if dark { 0 } else { 0xff_ffff };
                found.brush = Brush::Solid(color);
            }
            found.color = color;
        }
        (found.style & 15 != 5).then_some((found, mode))
    }
    fn is_two_colored(&mut self, handle: u64) -> bool {
        let Some(bitmap) = self.dc(handle).filter(|dc| dc.paper.is_none()).map(|dc| dc.bitmap) else { return false };
        self.bitmap(bitmap).is_some_and(|bitmap| bitmap.is_mono())
    }
    /// Pinsel mit den Farben und dem Anfang des Musters in dieser Zeichenfläche
    fn placed(&mut self, handle: u64, brush: Brush) -> Brush {
        let two = self.is_two_colored(handle);
        let inks = if two { [0, 0xff_ffff] } else { self.inks(handle) };
        let brush = match brush {
            Brush::Solid(color) => Brush::Solid(self.color(handle, turned(color))),
            Brush::Pattern(pattern @ Pattern { ink: Ink::Hatch(line), .. }) => Brush::Pattern(Pattern { ink: Ink::Hatch(self.color(handle, turned(line))), ..pattern }),
            Brush::Pattern(mut pattern) if pattern.ink == Ink::Number => {
                let entries = self.entries(handle);
                pattern.pixels.iter_mut().for_each(|pixel| *pixel = bitmap::entry(entries, *pixel));
                Brush::Pattern(pattern)
            }
            other => other,
        };
        let Some(dc) = self.dc(handle) else { return Brush::Empty };
        match brush {
            Brush::Pattern(pattern) => {
                let start = (dc.origin.0.saturating_add(dc.state.brush_origin.0), dc.origin.1.saturating_add(dc.state.brush_origin.1));
                Brush::Pattern(pattern.placed(inks[0], inks[1], start))
            }
            other => other,
        }
    }
    pub fn resolved(&mut self, handle: u64, brush: u64) -> Brush {
        let own = self.dc(handle).map_or(0, |dc| dc.state.brush_color);
        let found = if brush == stock(DC_BRUSH) { Brush::Solid(own) } else { self.brush(brush) };
        self.placed(handle, found)
    }
    pub fn brush_of(&mut self, handle: u64) -> Brush {
        let brush = self.dc(handle).map_or(0, |dc| dc.state.brush);
        self.resolved(handle, brush)
    }
    /// Pinsel für Formen: Anders als bei `PatBlt` bleiben Schraffuren ohne Hintergrund durchsichtig.
    pub fn inner_brush(&mut self, handle: u64) -> Brush {
        let mut brush = self.brush_of(handle);
        let clear = self.dc(handle).is_some_and(|dc| !dc.is_opaque());
        if let Brush::Pattern(pattern @ Pattern { ink: Ink::Hatch(_), .. }) = &mut brush {
            let line = if let Ink::Hatch(line) = pattern.ink { line } else { 0 };
            pattern.pixels.iter_mut().filter(|pixel| clear && **pixel != line).for_each(|pixel| *pixel = GAP);
        }
        brush
    }
    /// Füllt ein Rechteck in echten Punkten, verknüpft wie bei `SetROP2`.
    pub fn flood(&mut self, handle: u64, area: &Rect, brush: &Brush, mode: u32) {
        if self.is_paper(handle) && self.paper_flood(handle, area, brush, mode) {
            return;
        }
        let Some(scale) = self.dc(handle).map(|dc| dc.scale) else { return };
        self.paint(handle, area, |canvas, _| canvas.rows(area, |y, first, row| {
            if let (Brush::Solid(color), 13) = (brush, mode) {
                return row.fill(*color);
            }
            for (x, pixel) in (first..).zip(row) {
                if let Some(color) = brush.at(scale, x, y) {
                    *pixel = combine_pen(mode, color, *pixel);
                }
            }
        }));
    }
    /// Füllt eine Form in echten Punkten. `even`: Wo sie sich überdeckt, ist abwechselnd ein Loch.
    pub fn fill_shape(&mut self, handle: u64, path: Path, brush: &Brush, even: bool) {
        let Some(dc) = self.dc(handle).filter(|_| !matches!(brush, Brush::Empty)) else { return };
        if dc.watch.0 {
            dc.touch(&path.bounds());
        }
        let (scale, mode, recording) = (dc.scale, dc.state.mode, dc.record.is_some());
        if recording {
            // Hier zählt nur, wie weit sie reicht.
            return self.paint(handle, &path.bounds(), |_, _| {});
        }
        if let (true, Brush::Solid(color)) = (self.is_paper(handle), brush) {
            if self.paper_shape(handle, &path, *color, mode, even) {
                return;
            }
        }
        let bounds = region::bounds(&self.region(handle));
        let mask = path.fill_by(&bounds, even);
        self.paint(handle, &mask.bounds, |canvas, _| {
            canvas.rows(&mask.bounds, |y, first, row| {
                let cover = &mask.row(y)[(first - mask.bounds.left) as usize..];
                for ((x, pixel), &amount) in (first..).zip(row).zip(cover) {
                    let Some(color) = brush.at(scale, x, y).filter(|_| amount != 0) else { continue };
                    // Verknüpft wird nur ganz oder gar nicht, sonst gäbe es beim zweiten Mal Reste an den Kanten.
                    *pixel = match mode {
                        13 => grafik::mix(*pixel, color, amount.into()),
                        _ if amount < 128 => continue,
                        _ => combine_pen(mode, color, *pixel),
                    };
                }
            });
        });
    }
    /// Dünne Linie zwischen zwei Stellen aus `place`, ohne den letzten Punkt wie bei Windows. `step`: So weit ist das Muster.
    pub fn thin(&mut self, handle: u64, pen: &Pen, mode: u32, from: (i32, i32), to: (i32, i32), step: &mut i64) {
        let [_, back] = self.inks(handle);
        let Some(dc) = self.dc(handle) else { return };
        let (scale, back) = (dc.scale, (dc.state.opaque && pen.extended.is_none()).then_some(back));
        let area = Rect::new(from.0.min(to.0), from.1.min(to.1), from.0.max(to.0) + 1, from.1.max(to.1) + 1);
        let (dx, dy) = (i64::from(to.0) - i64::from(from.0), i64::from(to.1) - i64::from(from.1));
        let steps = dx.abs().max(dy.abs());
        let (pattern, start) = (pen.pattern(), *step);
        *step += steps;
        if self.is_paper(handle) && self.paper_line(handle, pen, mode, from, to, back, start) {
            return;
        }
        // Bei einer ungeraden Zahl werden beim zweiten Mal aus Strichen Lücken.
        let whole = 2 * pattern.iter().sum::<i64>();
        let color = |i: i64| {
            if whole == 0 {
                return Some(pen.color);
            }
            let mut left = (start + i) % whole;
            let at = pattern.iter().chain(&pattern).position(|&length| {
                left -= length;
                left < 0
            });
            if at.unwrap_or(0) % 2 == 0 { Some(pen.color) } else { back }
        };
        self.paint(handle, &scale.rect(&area), |canvas, _| {
            let clip = scale.around(&canvas.visible());
            // Nur den sichtbaren Teil ablaufen, Linien können beliebig lang sein.
            let steep = dy.abs() > dx.abs();
            let (start, delta, low, high) = if steep {
                (i64::from(from.1), dy.signum(), clip.top, clip.bottom)
            } else {
                (i64::from(from.0), dx.signum(), clip.left, clip.right)
            };
            let (a, b) = ((i64::from(low) - start) * delta, (i64::from(high) - 1 - start) * delta);
            for i in a.min(b).max(0)..(a.max(b) + 1).min(steps) {
                let (x, y) = (from.0 + along(dx, i, steps) as i32, from.1 + along(dy, i, steps) as i32);
                if let Some(color) = color(i) {
                    canvas.rows(&scale.rect(&Rect::sized(x, y, 1, 1)), |_, _, row| row.iter_mut().for_each(|p| *p = combine_pen(mode, color, *p)));
                }
            }
        });
    }
    /// Aufrechte Form mit dünnem Rand in Stiftfarbe und Inhalt in Pinselfarbe. `radius` waagerecht und senkrecht.
    pub fn framed(&mut self, handle: u64, area: Rect, radius: (i32, i32)) -> i32 {
        let Some(dc) = self.dc(handle) else { return 0 };
        let (mut area, mode, scale) = (dc.area(&area), dc.state.mode, dc.scale);
        if dc.state.space.is_advanced() {
            (area.right, area.bottom) = (area.right.saturating_add(1), area.bottom.saturating_add(1));
        }
        let (pen, brush) = (self.pen_of(handle), self.inner_brush(handle));
        let edge = if pen.is_some() { scale.line(1) } else { 0 };
        // Ohne Stift fehlt rechts und unten ein Punkt.
        let area = if pen.is_none() { Rect { right: area.right - 1, bottom: area.bottom - 1, ..area } } else { area };
        let (area, radius) = (scale.rect(&area).meet(&EVERYWHERE), (scale.size(radius.0), scale.size(radius.1)));
        let inner = area.grown(-edge);
        if radius.0 > 0 && radius.1 > 0 {
            if let Some((pen, _)) = &pen {
                let mut path = Path::default();
                path.rounded(area, radius.0, radius.1);
                if matches!(brush, Brush::Empty) && !inner.is_empty() {
                    path.hole(inner, radius.0 - edge, radius.1 - edge);
                }
                self.fill_shape(handle, path, &Brush::Solid(pen.color), false);
            }
            if !inner.is_empty() {
                let mut path = Path::default();
                path.rounded(inner, radius.0 - edge, radius.1 - edge);
                self.fill_shape(handle, path, &brush, false);
            }
            return 1;
        }
        if self.is_paper(handle) {
            if let Some((pen, _)) = &pen {
                let line = Brush::Solid(pen.color);
                let (top, bottom) = (Rect { bottom: inner.top, ..area }, Rect { top: inner.bottom.max(inner.top), ..area });
                let (left, right) = (Rect { left: area.left, right: inner.left, ..inner }, Rect { left: inner.right.max(inner.left), right: area.right, ..inner });
                [top, bottom, left, right].iter().filter(|part| !part.is_empty()).for_each(|part| self.flood(handle, part, &line, mode));
            }
            if !inner.is_empty() {
                self.flood(handle, &inner, &brush, mode);
            }
            return 1;
        }
        self.paint(handle, &area, |canvas, _| {
            canvas.rows(&area, |y, first, row| {
                for (x, pixel) in (first..).zip(row) {
                    let color = if inner.contains(x, y) { brush.at(scale, x, y) } else { pen.as_ref().map(|(pen, _)| pen.color) };
                    if let Some(color) = color {
                        *pixel = combine_pen(mode, color, *pixel);
                    }
                }
            });
        });
        1
    }
    /// Überträgt ein Rechteck in echten Punkten, `source` liefert für eine Zeile die Farbe zu einer Spalte, beide ab der Zielecke.
    pub fn transfer<F: Fn(i32) -> Option<u32>>(&mut self, handle: u64, area: &Rect, code: u32, source: impl Fn(i32) -> F) -> i32 {
        let Some(scale) = self.dc(handle).map(|dc| dc.scale) else { return 0 };
        let brush = self.brush_of(handle);
        let code = code >> 16 & 0xff;
        self.paint(handle, area, |canvas, _| {
            canvas.rows(area, |y, first, row| {
                let source = source(y - area.top);
                for (x, pixel) in (first..).zip(row) {
                    let Some(source) = source(x - area.left) else { continue };
                    *pixel = match code {
                        0xcc => source,
                        _ => combine(code, brush.at(scale, x, y).unwrap_or(0), source, *pixel),
                    };
                }
            });
        });
        1
    }
}

#[bridge::export]
pub extern "system" fn CreateCompatibleDC(dc: u64) -> u64 {
    let mut gdi = gdi();
    if dc != 0 && gdi.dc(dc).is_none() {
        return curves::missing() as u64;
    }
    // Zu einer WMF passt keiner.
    if gdi.dc(dc).is_some_and(|dc| dc.is_old()) {
        return 0;
    }
    gdi.add(Object::Dc(Dc::new(stock(STOCK), (0, 0), None)))
}
/// Zum Nachfragen, wie der Bildschirm ist. Darauf zu zeichnen, ohne ein Fenster zu haben, geht nicht: Es landet im Nichts.
unsafe fn screen_dc(driver: Option<Vec<u16>>, device: Option<Vec<u16>>, mode: *const u8, narrow: bool) -> u64 {
    let is = |name: &Option<Vec<u16>>, wanted: &str| {
        let name = name.as_deref().unwrap_or_default();
        name.get(..wanted.len()).is_some_and(|start| start.iter().zip(wanted.bytes()).all(|(&unit, c)| (unit as u8).eq_ignore_ascii_case(&c) && unit < 128))
    };
    if is(&driver, "DISPLAY") || is(&driver, r"\\.\DISPLAY") || driver.is_none() && is(&device, r"\\.\DISPLAY") {
        return gdi().add(Object::Dc(Dc { display: true, ..Dc::new(stock(STOCK), (0, 0), None) }));
    }
    let printer = print::open(device.as_deref().unwrap_or_default(), mode, narrow);
    if printer == 0 {
        client::set_last_error(1801); // Den Drucker gibt es nicht.
    }
    printer
}
unsafe fn name<T: Copy + Default + PartialEq>(text: *const T, change: impl Fn(&[T]) -> Vec<u16>) -> Option<Vec<u16>> {
    (!text.is_null()).then(|| change(base::text::slice(text)))
}
#[bridge::export]
pub unsafe extern "system" fn CreateDCW(driver: *const u16, device: *const u16, _port: u64, mode: *const u8) -> u64 {
    screen_dc(name(driver, |text| text.to_vec()), name(device, |text| text.to_vec()), mode, false)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDCA(driver: *const u8, device: *const u8, _port: u64, mode: *const u8) -> u64 {
    let change = |text: &[u8]| base::text::utf16(base::text::from_ansi(text)).collect();
    screen_dc(name(driver, change), name(device, change), mode, true)
}
#[bridge::export]
pub unsafe extern "system" fn CreateICW(driver: *const u16, device: *const u16, port: u64, mode: *const u8) -> u64 {
    CreateDCW(driver, device, port, mode)
}
#[bridge::export]
pub unsafe extern "system" fn CreateICA(driver: *const u8, device: *const u8, port: u64, mode: *const u8) -> u64 {
    CreateDCA(driver, device, port, mode)
}
#[bridge::export]
pub extern "system" fn DeleteDC(dc: u64) -> i32 {
    let mut gdi = gdi();
    if gdi.dc(dc).is_none() {
        return 0;
    }
    gdi.remove(dc).into()
}
#[bridge::export]
pub extern "system" fn SaveDC(handle: u64) -> i32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else { return curves::missing() };
    dc.saved.push(dc.state.clone());
    let level = dc.saved.len() as i32;
    gdi.note(handle, 33, &[]);
    level
}
#[bridge::export]
pub extern "system" fn RestoreDC(handle: u64, level: i32) -> i32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else { return curves::missing() };
    let count = dc.saved.len() as i32;
    let (old, given) = (dc.record.as_ref().is_some_and(|record| record.is_old()), level);
    let level = if level < 0 { count.saturating_add(level).saturating_add(1) } else { level };
    if level < 1 || level > count {
        if old {
            gdi.note(handle, 34, &[given]);
        }
        return 0;
    }
    dc.state = dc.saved[level as usize - 1].clone();
    dc.saved.truncate(level as usize - 1);
    // In einer EMF steht immer, wie viele Stufen es zurückgeht.
    gdi.note(handle, 34, &[if old { given } else { level - count - 1 }]);
    1
}
#[bridge::export]
pub extern "system" fn SelectObject(handle: u64, object: u64) -> u64 {
    let mut gdi = gdi();
    enum Kind { Brush, Pen, Font, Bitmap }
    let kind = match gdi.get(object) {
        Some(Object::Brush(_)) => Kind::Brush,
        Some(Object::Pen(_)) => Kind::Pen,
        Some(Object::Font(_)) => Kind::Font,
        Some(Object::Bitmap(_)) => Kind::Bitmap,
        Some(Object::Region(_)) => {
            drop(gdi);
            return region::SelectClipRgn(handle, object) as u64;
        }
        _ => return 0,
    };
    let scale = gdi.bitmap(object).map(|bitmap| bitmap.scale);
    // Ohne `CreateDIBSection` geht nur die Tiefe des Bildschirms oder ein Bild mit zwei Farben.
    let strange = gdi.bitmap(object).is_some_and(|bitmap| bitmap.is_plain && bitmap.depth() != 1);
    let Some(dc) = gdi.dc(handle) else { return 0 };
    let place = match kind {
        Kind::Brush => &mut dc.state.brush,
        Kind::Pen => &mut dc.state.pen,
        Kind::Font => &mut dc.state.font,
        // In ein Fenster passt kein anderes Bild.
        Kind::Bitmap if dc.visible.is_some() => return 0,
        Kind::Bitmap => {
            // Auch in etwas, das nur mitschreibt, passt keins.
            if dc.record.is_some() || dc.paper.is_some() || dc.display || strange {
                return 0;
            }
            dc.scale = scale.unwrap_or_default();
            &mut dc.bitmap
        }
    };
    let old = core::mem::replace(place, object);
    gdi.note_object(handle, object);
    old
}
#[bridge::export]
pub extern "system" fn GetCurrentObject(dc: u64, kind: u32) -> u64 {
    let mut gdi = gdi();
    gdi.dc(dc).map_or(0, |dc| match kind {
        1 | 11 => dc.state.pen,
        2 => dc.state.brush,
        5 => dc.palette,
        6 => dc.state.font,
        7 => dc.bitmap,
        _ => 0,
    })
}
#[bridge::export]
pub extern "system" fn GetDeviceCaps(dc: u64, index: i32) -> i32 {
    match gdi().dc(dc) {
        None => return curves::missing(),
        // In einer WMF gibt es kein Gerät.
        Some(dc) if dc.record.as_ref().is_some_and(|record| record.is_old()) => return if index == 2 { 5 } else { 0 },
        Some(Dc { paper: Some(paper), .. }) => return print::caps(paper, index),
        _ => {}
    }
    match index {
        2 => 1,             // Bildschirm
        4 => space::resolution()[2], // Größe in mm
        6 => space::resolution()[3],
        8 | 118 => screen()[0] as i32,
        10 | 117 => screen()[1] as i32,
        12 => 32,           // Bit je Punkt
        14 => 1,
        24 => -1,           // Farben: mehr als 256
        38 => 0x7e99,       // was geht: alles Übliche
        88 | 90 => 96,      // Punkte je Zoll
        116 => 60,          // Bilder je Sekunde
        _ => 0,
    }
}
pub fn screen() -> [u32; INFO_WORDS] {
    let mut info = [0; INFO_WORDS];
    unsafe { client::ntdll::NtUserGetDesktopInfo(&mut info) };
    info
}
#[bridge::export]
pub extern "system" fn GdiFlush() -> i32 {
    1 // Auf den Bildschirm kommt es mit `ReleaseDC` oder der nächsten Nachricht.
}

/// Einstellungen: liefern alle den vorigen Wert. Die Zahl ist der Satz, als der es in eine Metadatei kommt.
macro_rules! settings {
    ($($name:ident($($value:ident: $kind:ty),*) $record:literal -> $result:ty, $failed:expr, |$dc:ident| $work:expr;)*) => { $(
        #[bridge::export]
        pub extern "system" fn $name(dc: u64, $($value: $kind),*) -> $result {
            // 0: Das kommt in keine Metadatei.
            if $record != 0 {
                meta::note(dc, $record, &[$($value as i32),*]);
            }
            let mut gdi = gdi();
            let Some($dc) = gdi.dc(dc) else {
                client::set_last_error(6);
                return $failed;
            };
            $work
        }
    )* };
}
#[bridge::export]
pub extern "system" fn SetTextCharacterExtra(dc: u64, extra: i32) -> i32 {
    meta::note(dc, 1001, &[extra]);
    gdi().dc(dc).map_or_else(|| NOTHING + curves::wrong(), |dc| replace(&mut dc.state.extra, extra))
}
#[bridge::export]
pub extern "system" fn GetTextCharacterExtra(dc: u64) -> i32 {
    gdi().dc(dc).map_or(NOTHING, |dc| dc.state.extra)
}
use core::mem::replace;
const INVALID: u32 = u32::MAX;
const NOTHING: i32 = i32::MIN;
settings! {
    SetTextColor(color: u32) 24 -> u32, INVALID, |dc| replace(&mut dc.state.text_color, color);
    GetTextColor() 0 -> u32, INVALID, |dc| dc.state.text_color;
    SetBkColor(color: u32) 25 -> u32, INVALID, |dc| replace(&mut dc.state.back_color, color);
    GetBkColor() 0 -> u32, INVALID, |dc| dc.state.back_color;
    SetBkMode(mode: i32) 18 -> i32, 0, |dc| 1 + i32::from(replace(&mut dc.state.opaque, mode == 2));
    GetBkMode() 0 -> i32, 0, |dc| 1 + i32::from(dc.state.opaque);
    SetTextAlign(align: u32) 22 -> u32, INVALID, |dc| replace(&mut dc.state.align, align);
    GetTextAlign() 0 -> u32, INVALID, |dc| dc.state.align;
    SetDCBrushColor(color: u32) 0 -> u32, INVALID, |dc| swap(replace(&mut dc.state.brush_color, swap(color)));
    GetDCBrushColor() 0 -> u32, INVALID, |dc| swap(dc.state.brush_color);
    SetDCPenColor(color: u32) 0 -> u32, INVALID, |dc| swap(replace(&mut dc.state.pen_color, swap(color)));
    GetDCPenColor() 0 -> u32, INVALID, |dc| swap(dc.state.pen_color);
    SetROP2(mode: i32) 20 -> i32, 0, |dc| {
        if (1..=16).contains(&mode) { replace(&mut dc.state.mode, mode as u32) as i32 } else { 0 }
    };
    GetROP2() 0 -> i32, 0, |dc| dc.state.mode as i32;
    SetStretchBltMode(mode: i32) 21 -> i32, 0, |dc| replace(&mut dc.state.stretch_mode, mode);
    GetStretchBltMode() 0 -> i32, 0, |dc| dc.state.stretch_mode;
    SetMapperFlags(flags: u32) 0 -> u32, INVALID, |dc| replace(&mut dc.state.mapper, flags);
    SetTextJustification(extra: i32, count: i32) 1002 -> i32, 0, |dc| {
        dc.state.justify = (extra, count);
        1
    };
}
/// Mitlaufender Umriss von allem, was gezeichnet wird. 1 leeren, 2 `area` dazunehmen, 4 an, 8 aus. Liefert, wie es vorher war.
#[bridge::export]
pub unsafe extern "system" fn SetBoundsRect(dc: u64, area: *const Rect, flags: u32) -> u32 {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(dc).filter(|dc| !dc.is_old()) else { return 0 };
    let old = if dc.watch.0 { 4 } else { 8 } | if dc.watch.1.is_empty() { 1 } else { 3 };
    if flags & 1 != 0 {
        dc.watch.1 = NOWHERE;
    }
    if flags & 2 != 0 && !area.is_null() {
        let area = area.read();
        let (from, to) = (dc.place(area.left, area.top), dc.place(area.right, area.bottom));
        dc.watch.1 = spread(&dc.watch.1, &Rect::new(from.0, from.1, to.0, to.1));
    }
    if flags & 12 != 0 {
        dc.watch.0 = flags & 4 != 0;
    }
    old
}
#[bridge::export]
pub unsafe extern "system" fn GetBoundsRect(dc: u64, area: *mut Rect, flags: u32) -> u32 {
    let mut gdi = gdi();
    let clip = region::bounds(&gdi.reach(dc));
    let Some(dc) = gdi.dc(dc).filter(|dc| !dc.is_old()) else { return 0 };
    let found = dc.watch.1;
    if flags & 1 != 0 {
        dc.watch.1 = NOWHERE;
    }
    if area.is_null() {
        return 0;
    }
    if found.is_empty() {
        area.write(Rect::default());
        return 1;
    }
    // Erst hier zählt, was davon im Ausschnitt liegt, jede Seite für sich.
    let clip = dc.scale.around(&clip);
    let found = Rect::new(found.left.max(clip.left), found.top.max(clip.top), found.right.min(clip.right), found.bottom.min(clip.bottom));
    let found = found.moved(-dc.origin.0, -dc.origin.1);
    let [from, to] = [(found.left, found.top), (found.right, found.bottom)].map(|(x, y)| dc.state.space.back((x.into(), y.into())));
    area.write(Rect::new(from.0, from.1, to.0, to.1));
    3
}

#[bridge::export]
pub extern "system" fn SetPixel(handle: u64, x: i32, y: i32, color: u32) -> u32 {
    let mut gdi = gdi();
    let flat = gdi.is_flat(handle);
    let own = gdi.color(handle, color);
    let near = gdi.near(handle, own);
    let Some(dc) = gdi.dc(handle) else { return INVALID };
    let area = dc.point(x, y);
    if dc.record.is_some() {
        let at = if flat { dc.place(x, y) } else { (x, y) };
        gdi.note(handle, 15, &[at.0, at.1, color as i32]);
        gdi.paint(handle, &area, |_, _| {});
        return color & 0xff_ffff;
    }
    if gdi.is_paper(handle) {
        gdi.flood(handle, &area, &Brush::Solid(own), 13);
        return swap(own);
    }
    let mut drawn = INVALID;
    gdi.paint(handle, &area, |canvas, _| {
        canvas.fill(&area, own);
        drawn = swap(near);
    });
    drawn
}
#[bridge::export]
pub extern "system" fn SetPixelV(dc: u64, x: i32, y: i32, color: u32) -> i32 {
    i32::from(SetPixel(dc, x, y, color) != INVALID)
}
#[bridge::export]
pub extern "system" fn GetPixel(handle: u64, x: i32, y: i32) -> u32 {
    let mut gdi = gdi();
    let region = gdi.region(handle);
    let Some(dc) = gdi.dc(handle) else { return INVALID };
    let (area, bitmap) = (dc.point(x, y), dc.bitmap);
    let (x, y) = (area.left, area.top);
    if dc.paper.is_some() {
        return INVALID;
    }
    if !region.iter().any(|r| r.contains(x, y)) {
        return INVALID;
    }
    gdi.bitmap(bitmap).map_or(INVALID, |bitmap| swap(bitmap.line(y)[x as usize]))
}

#[bridge::export]
pub extern "system" fn PatBlt(dc: u64, x: i32, y: i32, width: i32, height: i32, code: u32) -> i32 {
    if gdi().note_blit(dc, 76, &[x, y, width, height], code, None) {
        return 1;
    }
    let mut gdi = gdi();
    let Some(area) = gdi.dc(dc).map(|dc| dc.rect(&Rect::new(x, y, x.saturating_add(width), y.saturating_add(height)))) else { return 0 };
    if gdi.is_paper(dc) {
        let color = match gdi.brush_of(dc) {
            Brush::Solid(color) => Some(color),
            _ => (!matches!(code >> 16 & 0xff, 0xf0 | 0x5a | 0xa0 | 0xfa)).then_some(0),
        };
        if let Some((mix, color)) = color.and_then(|color| print::filled(code, color)) {
            gdi.paper_fill(dc, &area, mix, color);
            return 1;
        }
    }
    gdi.transfer(dc, &area, code, |_| |_| Some(0))
}
/// Füllt mit einem Pinsel, der nicht ausgewählt sein muss. Dafür ruft die `user32` an.
#[bridge::export]
pub unsafe extern "system" fn NyuFillRect(handle: u64, area: *const Rect, brush: u64) -> i32 {
    let area = area.read();
    let mut gdi = gdi();
    if gdi.is_recording(handle) {
        drop(gdi);
        let old = SelectObject(handle, brush);
        PatBlt(handle, area.left, area.top, area.width(), area.height(), 0xf0_0021);
        SelectObject(handle, old);
        return 1;
    }
    let brush = gdi.resolved(handle, brush);
    let Some(area) = gdi.dc(handle).map(|dc| dc.rect(&area)) else { return 0 };
    gdi.flood(handle, &area, &brush, 13);
    1
}

/// Zuordnung in einer Richtung: Welcher Punkt der Quelle gehört zu einem im Ziel? Beide zählen in echten Punkten ab der
/// Ecke. `place` ist Anfang und Länge beim Programm, `wide` die Länge in echten Punkten.
#[derive(Clone, Copy)]
struct Side {
    scale: Scale,
    place: (i32, i32),
    wide: i32,
}
fn matching(to: Side, from: Side, mirrored: bool) -> impl Fn(i32) -> i32 + Copy {
    let (start, first) = (to.scale.to(to.place.0), from.scale.to(from.place.0));
    // Unterscheiden sich die Längen nur um einen Punkt, wird nicht gestreckt.
    let nearly = !mirrored && to.scale == from.scale && (to.wide - from.wide).abs() == 1;
    move |at| if to.place.1 != from.place.1 {
        // Es zählt die Mitte jedes Punkts.
        let found = if nearly { at.min(from.wide - 1) } else { ((2 * i64::from(at) + 1) * i64::from(from.wide) / (2 * i64::from(to.wide.max(1)))) as i32 };
        if mirrored { from.wide - 1 - found } else { found }
    } else {
        let at = if mirrored { to.wide - 1 - at } else { at };
        if to.scale == from.scale {
        // Je nach Stelle ist ein Bereich einen echten Punkt breiter. Der letzte bleibt immer, oft ist er ein Rand.
        if at >= to.wide - 1 { from.wide - 1 } else { at.min(from.wide - 1) }
    } else {
        from.scale.to((to.scale.from(start.saturating_add(at)) - to.place.0).saturating_add(from.place.0)) - first
    }
    }
}
fn sides(scale: Scale, area: &Rect, size: (i32, i32)) -> [Side; 2] {
    let real = scale.rect(area).meet(&EVERYWHERE);
    [Side { scale, place: (area.left, size.0), wide: real.width() }, Side { scale, place: (area.top, size.1), wide: real.height() }]
}
/// Mischt vier Nachbarn. `x` und `y` sind Stellen in der Quelle mal 256, gemessen ab der Mitte ihres ersten Punkts.
fn between(x: i32, y: i32, pixel: impl Fn(i32, i32) -> u32) -> u32 {
    let (left, top, right, down) = (x >> 8, y >> 8, (x & 255) as u32, (y & 255) as u32);
    let around = [(0, 0, (256 - right) * (256 - down)), (1, 0, right * (256 - down)), (0, 1, (256 - right) * down), (1, 1, right * down)];
    let found = around.map(|(x, y, share)| (pixel(left + x, top + y), share));
    (0..4).map(|i| ((found.iter().map(|(value, share)| (value >> (8 * i) & 255) * share).sum::<u32>() + 0x8000) >> 16) << (8 * i)).sum()
}
/// Ein Bild mit groben Punkten soll auf einem feinen Fenster keine Treppen bekommen, wenn sie nicht glatt aufgehen.
fn soft(to: &[Side; 2], from: &[Side; 2], code: u32) -> bool {
    code >> 16 & 0xff == 0xcc && from[0].scale == Scale::ONE && to[0].scale.percent() % 100 != 0
        && (0..2).all(|i| to[i].place.1 == from[i].place.1)
}
/// Stelle für `between`
fn finely(to: Side) -> impl Fn(i32) -> i32 + Copy {
    let start = i64::from(to.scale.to(to.place.0));
    let percent = i64::from(to.scale.percent());
    move |at| (((2 * (start + i64::from(at)) + 1) * 12800 / percent) - 128 - i64::from(to.place.0) * 256) as i32
}

/// Ausschnitt eines DC als eigenes Bild, `area` in den Punkten des Programms ab der Ecke des Bilds. Quelle und Ziel können
/// dasselbe Bild sein.
fn cut(gdi: &mut Gdi, dc: u64, area: &Rect) -> Option<(Vec<u32>, Rect, Rect)> {
    let dc = gdi.dc(dc)?;
    let (area, bitmap) = (dc.scale.rect(area).meet(&EVERYWHERE), dc.bitmap);
    let bitmap = gdi.bitmap(bitmap)?;
    let inside = area.meet(&Rect::new(0, 0, bitmap.width, bitmap.height));
    let mut pixels = Vec::new();
    for y in inside.top..inside.bottom.max(inside.top) {
        if !inside.is_empty() {
            pixels.extend_from_slice(&bitmap.line(y)[inside.left as usize..inside.right as usize]);
        }
    }
    Some((pixels, inside.moved(-area.left, -area.top), area))
}
/// Ausschnitt eines DC für eine Metadatei: Punkte, Größe und wo darin die Quelle liegt. Außerhalb des Bilds ist es schwarz.
pub fn snapshot(gdi: &mut Gdi, dc: u64, [x, y, width, height]: &[i32; 4]) -> Option<(Vec<u32>, (i32, i32), [i32; 4])> {
    let dc = gdi.dc(dc)?;
    let ((area, turned), bitmap) = (dc.span(&stretched(*x, *y, *width, *height)), dc.bitmap);
    let size = (area.width(), area.height());
    if !(1..1 << 15).contains(&size.0) || !(1..1 << 15).contains(&size.1) || i64::from(size.0) * i64::from(size.1) > 1 << 26 {
        return None;
    }
    let bitmap = gdi.bitmap(bitmap)?;
    let (mut pixels, height) = (vec![0; size.0 as usize * size.1 as usize], bitmap.logical.1);
    for (y, row) in (area.top..).zip(pixels.chunks_mut(size.0 as usize)).filter(|(y, _)| (0..height).contains(y)) {
        for (x, pixel) in (0..).zip(bitmap.read(y)) {
            if (area.left..area.right).contains(&x) {
                row[(x - area.left) as usize] = pixel;
            }
        }
    }
    let part = |size: i32, turned: bool| if turned { (size, -size) } else { (0, size) };
    let ((x, width), (y, height)) = (part(size.0, turned[0]), part(size.1, turned[1]));
    Some((pixels, size, [x, y, width, height]))
}
/// Ziel und Quelle einer Übertragung
struct Link {
    /// Ziel in echten Punkten
    area: Rect,
    ends: [[Side; 2]; 2],
    mirrored: [bool; 2],
    pixels: Vec<u32>,
    /// So viel davon liegt im Bild der Quelle, ab ihrer Ecke
    inside: Rect,
    /// Farben für Schwarz und Weiß, wenn nur die Quelle zwei Farben hat
    colors: Option<[u32; 2]>,
    /// Was weiß wird, wenn nur das Ziel zwei Farben hat
    white: Option<u32>,
}
impl Link {
    fn new(gdi: &mut Gdi, to: u64, area: &Rect, from: u64, source: &Rect) -> Option<Self> {
        let mut mono = |handle: u64| {
            let bitmap = gdi.dc(handle)?.bitmap;
            Some(gdi.bitmap(bitmap)?.is_mono() && !gdi.is_paper(handle))
        };
        let (thin, thick) = (mono(from)?, mono(to)?);
        // Hat die Quelle nur zwei Farben, wird die weiß, die dem Hintergrund näher ist.
        let colors = gdi.inks(to);
        let back = gdi.inks(from)[1];
        let back = if thick && !thin { gdi.nearer(from, back) } else { back };
        let from_dc = gdi.dc(from)?;
        let (mut source, turned) = from_dc.span(source);
        let from_scale = from_dc.scale;
        let to_dc = gdi.dc(to)?;
        let (mut area, flipped) = to_dc.span(area);
        // Beide gespiegelt und gleich groß: Dann gilt es als gar nicht gespiegelt.
        let same = [turned[0] && flipped[0] && source.width() == area.width(), turned[1] && flipped[1] && source.height() == area.height()].map(i32::from);
        (source, area) = (source.moved(-same[0], -same[1]), area.moved(-same[0], -same[1]));
        let start = sides(from_scale, &source, (source.width(), source.height()));
        let end = sides(to_dc.scale, &area, (area.width(), area.height()));
        let area = to_dc.scale.rect(&area).meet(&EVERYWHERE);
        let (pixels, inside, _) = cut(gdi, from, &source)?;
        Some(Link { area, ends: [end, start], mirrored: [0, 1].map(|i| flipped[i] != turned[i]), pixels, inside,
            colors: (thin && !thick).then_some(colors), white: (thick && !thin).then_some(back) })
    }
    /// Welche Stelle der Quelle zu einer im Ziel gehört, waagerecht oder senkrecht
    fn way(&self, side: usize) -> impl Fn(i32) -> i32 + Copy {
        matching(self.ends[0][side], self.ends[1][side], self.mirrored[side])
    }
    fn pixel(&self, x: i32, y: i32) -> Option<u32> {
        self.inside.contains(x, y).then(|| {
            let pixel = self.pixels[((y - self.inside.top) * self.inside.width() + x - self.inside.left) as usize];
            match (self.colors, self.white) {
                (Some(colors), _) => colors[usize::from(pixel & 0xff_ffff != 0)],
                (_, Some(white)) => if pixel & 0xff_ffff == white { 0xff_ffff } else { 0 },
                _ => pixel,
            }
        })
    }
}
/// Hängt das Ergebnis von der Quelle ab?
fn needs_source(code: u32) -> bool {
    let byte = code >> 16;
    (byte >> 2 ^ byte) & 0x33 != 0
}
#[bridge::export]
pub extern "system" fn BitBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32,
    code: u32) -> i32 {
    if needs_source(code) && gdi().note_blit(to, 76, &[x, y, width, height], code, Some((from, [from_x, from_y, width, height]))) {
        return 1;
    }
    StretchBlt(to, x, y, width, height, from, from_x, from_y, width, height, code)
}
#[bridge::export]
pub extern "system" fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32,
    from_y: i32, from_width: i32, from_height: i32, code: u32) -> i32 {
    if !needs_source(code) {
        return PatBlt(to, x, y, width, height, code);
    }
    if gdi().note_blit(to, 77, &[x, y, width, height], code, Some((from, [from_x, from_y, from_width, from_height]))) {
        return 1;
    }
    let mut gdi = gdi();
    let (source, area) = (stretched(from_x, from_y, from_width, from_height), stretched(x, y, width, height));
    let Some(link) = Link::new(&mut gdi, to, &area, from, &source) else { return curves::missing() };
    if link.area.is_empty() || link.ends[1].iter().any(|side| side.wide == 0) {
        return 1;
    }
    if let (true, Some(mix)) = (gdi.is_paper(to), print::copied(code)) {
        let size = (link.ends[1][0].wide, link.ends[1][1].wide);
        gdi.paper_image(to, &link.area, size, link.mirrored, mix, 255, |x, y| link.pixel(x, y).map_or((0, 0), |pixel| (pixel, 255)));
        return 1;
    }
    if !link.inside.is_empty() && gdi.dc(to).is_some_and(|dc| dc.visible.is_some()) && link.mirrored == [false; 2] && soft(&link.ends[0], &link.ends[1], code) {
        let (across, down, inside) = (finely(link.ends[0][0]), finely(link.ends[0][1]), &link.inside);
        let near = |x: i32, y: i32| link.pixel(x.clamp(inside.left, inside.right - 1), y.clamp(inside.top, inside.bottom - 1)).unwrap_or(0);
        return gdi.transfer(to, &link.area, code, |y| move |x| Some(between(across(x), down(y), near)));
    }
    let (across, down, link) = (link.way(0), link.way(1), &link);
    gdi.transfer(to, &link.area, code, |y| {
        let y = down(y);
        move |x| link.pixel(across(x), y)
    })
}
/// Rechteck, das auch rückwärts liegen darf
fn stretched(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect::new(x, y, x.saturating_add(width), y.saturating_add(height))
}
/// Maske aus einem Bild mit zwei Farben: `true`, wo es weiß ist. `None`, wenn es keine ist oder das Stück nicht darin liegt
fn masked(gdi: &mut Gdi, mask: u64, area: &Rect) -> Option<Vec<bool>> {
    let bitmap = gdi.bitmap(mask).filter(|bitmap| bitmap.is_mono())?;
    if area.meet(&Rect::new(0, 0, bitmap.width, bitmap.height)) != *area {
        return None;
    }
    Some((area.top..area.bottom).flat_map(|y| bitmap.line(y)[area.left as usize..area.right as usize].iter().map(|&pixel| pixel & 1 != 0).collect::<Vec<_>>()).collect())
}
/// Wo die Maske weiß ist, gilt die Verknüpfung in Bit 16 bis 23, sonst die in den obersten 8 Bit.
#[bridge::export]
pub extern "system" fn MaskBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32,
    mask: u64, mask_x: i32, mask_y: i32, code: u32) -> i32 {
    if mask == 0 {
        return BitBlt(to, x, y, width, height, from, from_x, from_y, code & 0xff_ffff);
    }
    let mut gdi = gdi();
    let Some(shape) = masked(&mut gdi, mask, &Rect::sized(mask_x, mask_y, width, height)) else { return curves::wrong() };
    let (fore, other) = (code & 0xff_0000, code >> 8 & 0xff_0000);
    let source = if needs_source(fore) || needs_source(other) { from } else { to };
    let Some(link) = Link::new(&mut gdi, to, &stretched(x, y, width, height), source, &stretched(from_x, from_y, width, height)) else {
        return curves::missing();
    };
    let (across, down, link, shape) = (link.way(0), link.way(1), &link, &shape);
    // Die Maske misst so viel wie die Fläche beim Programm.
    let place = |at: i32, side: usize, size: i32| (i64::from(at) * i64::from(size) / i64::from(link.ends[0][side].wide.max(1))) as usize;
    for (code, wanted) in [(fore, true), (other, false)] {
        gdi.transfer(to, &link.area, code, |y| {
            let row = place(y, 1, height) * width as usize;
            move |x| if shape[row + place(x, 0, width)] != wanted { None } else if !needs_source(code) { Some(0) } else { link.pixel(across(x), down(y)) }
        });
    }
    1
}
/// Überträgt ein Rechteck in ein Parallelogramm: Ecken links oben, rechts oben und links unten.
#[bridge::export]
pub unsafe extern "system" fn PlgBlt(to: u64, corners: *const Point, from: u64, x: i32, y: i32, width: i32, height: i32,
    mask: u64, mask_x: i32, mask_y: i32) -> i32 {
    let mut gdi = gdi();
    let shape = masked(&mut gdi, mask, &Rect::sized(mask_x, mask_y, width, height));
    if mask != 0 && shape.is_none() {
        return curves::wrong();
    }
    let Some(dc) = gdi.dc(to).filter(|_| !corners.is_null() && width > 0 && height > 0) else { return curves::wrong() };
    let [a, b, c] = [0, 1, 2].map(|i| {
        let (x, y) = dc.place((*corners.add(i)).x, (*corners.add(i)).y);
        (f64::from(dc.scale.to(x)), f64::from(dc.scale.to(y)))
    });
    let (wide, high) = (f64::from(width), f64::from(height));
    let change = space::Change([(b.0 - a.0) / wide, (b.1 - a.1) / wide, (c.0 - a.0) / high, (c.1 - a.1) / high, a.0, a.1]);
    let Some(back) = change.back() else { return 1 };
    let all = [(0.0, 0.0), (wide, 0.0), (0.0, high), (wide, high)].map(|corner| change.of(corner));
    let area = all.iter().fold(Rect::sized(space::round(a.0), space::round(a.1), 1, 1), |area, &(x, y)| area.join(&Rect::sized(space::floor(x), space::floor(y), 1, 1)));
    let Some(link) = Link::new(&mut gdi, to, &Rect::sized(0, 0, width, height), from, &Rect::sized(x, y, width, height)) else { return curves::missing() };
    let (area, link, shape) = (area.meet(&EVERYWHERE), &link, &shape);
    let real = link.ends[1];
    gdi.transfer(to, &area, 0xcc_0020, |row| move |column| {
        let (x, y) = back.of((f64::from(area.left + column) + 0.5, f64::from(area.top + row) + 0.5));
        let (x, y) = (space::floor(x + 1e-9), space::floor(y + 1e-9));
        let shown = Rect::new(0, 0, width, height).contains(x, y) && shape.as_ref().is_none_or(|shape| shape[(y * width + x) as usize]);
        shown.then(|| link.pixel(x * real[0].wide / width, y * real[1].wide / height)).flatten()
    })
}
/// Füllt ab einer Stelle mit dem Pinsel. `kind` 1: so weit alles diese Farbe hat, sonst: bis zu ihr hin
#[bridge::export]
pub extern "system" fn ExtFloodFill(handle: u64, x: i32, y: i32, color: u32, kind: u32) -> i32 {
    let mut gdi = gdi();
    if gdi.is_paper(handle) {
        return 0;
    }
    if gdi.is_recording(handle) {
        let at = if gdi.is_flat(handle) { gdi.dc(handle).map_or((x, y), |dc| dc.place(x, y)) } else { (x, y) };
        gdi.note(handle, 53, &[at.0, at.1, color as i32, kind as i32]);
        return 1;
    }
    let (region, brush) = (gdi.region(handle), gdi.inner_brush(handle));
    let Some(dc) = gdi.dc(handle) else { return curves::missing() };
    let (start, bitmap) = (dc.point(x, y), dc.bitmap);
    let all = region::bounds(&region);
    let size = (all.width(), all.height());
    let place = |x: i32, y: i32| (y * size.0 + x) as usize;
    // Frei ist, was gefüllt werden darf.
    let mut free = vec![false; size.0 as usize * size.1 as usize];
    let Some(bitmap) = gdi.bitmap(bitmap) else { return 0 };
    for part in &region {
        for y in part.top..part.bottom {
            let line = &bitmap.line(y)[part.left as usize..part.right as usize];
            for (x, pixel) in (part.left..).zip(line) {
                free[place(x - all.left, y - all.top)] = (pixel & 0xff_ffff == swap(color)) == (kind == 1);
            }
        }
    }
    let (x, y) = (start.left - all.left, start.top - all.top);
    if !all.contains(start.left, start.top) || !free[place(x, y)] {
        return 0;
    }
    let (mut rows, mut open) = (Vec::new(), vec![(x, y)]);
    while let Some((x, y)) = open.pop() {
        if !free[place(x, y)] {
            continue;
        }
        let left = (0..x).rev().take_while(|&x| free[place(x, y)]).last().unwrap_or(x);
        let right = (x..size.0).take_while(|&x| free[place(x, y)]).last().unwrap_or(x) + 1;
        free[place(left, y)..place(left, y) + (right - left) as usize].fill(false);
        rows.push(Rect::new(left, y, right, y + 1).moved(all.left, all.top));
        for next in [y - 1, y + 1].into_iter().filter(|next| (0..size.1).contains(next)) {
            open.extend((left..right).filter(|&x| free[place(x, next)] && (x == left || !free[place(x - 1, next)])).map(|x| (x, next)));
        }
    }
    let mode = gdi.dc(handle).map_or(13, |dc| dc.state.mode);
    rows.iter().for_each(|row| gdi.flood(handle, row, &brush, mode));
    1
}
#[bridge::export]
pub extern "system" fn FloodFill(dc: u64, x: i32, y: i32, color: u32) -> i32 {
    ExtFloodFill(dc, x, y, color, 0)
}
/// Bild mit Durchsichtigkeit in den oberen 8 Bit. `ready`: Die Farben sind schon damit
/// malgenommen. Verkleinert wird mit dem Mittel aller Punkte, damit Symbole sauber aussehen.
fn blend(gdi: &mut Gdi, dc: u64, area: &Rect, (from_width, from_height): (i32, i32), ready: bool, opacity: u32,
    pixel: impl Fn(i32, i32) -> u32) {
    let Some((area, scale)) = gdi.dc(dc).map(|dc| (dc.rect(area), dc.scale)).filter(|found| !found.0.is_empty()) else { return };
    if gdi.is_paper(dc) {
        return gdi.paper_image(dc, &area, (from_width, from_height), [false; 2], pdf::Mix::Cover, opacity.min(255) as u8, |x, y| {
            let value = pixel(x, y);
            let own = value >> 24;
            // Im PDF steht jede Farbe so da, als deckte sie ganz.
            let color = if ready && own != 0 { [16, 8, 0].iter().fold(0, |all, &shift| all | ((value >> shift & 255) * 255 / own).min(255) << shift) } else { value & 0xff_ffff };
            (color, own as u8)
        });
    }
    let (width, height) = (area.width(), area.height());
    // Punkt auf Punkt ist der häufigste Fall, und die Rechnung darunter kostet das Zwanzigfache. Heraus kommt dasselbe.
    if (width, height) == (from_width, from_height) {
        return gdi.paint(dc, &area, |canvas, _| canvas.rows(&area, |y, first, row| for (x, target) in (first..).zip(row) {
            let value = pixel(x - area.left, y - area.top);
            let own = value >> 24;
            if own & opacity == 255 {
                *target = value & 0xff_ffff;
                continue;
            }
            let (weight, rest) = (if ready { 255 } else { own }, 255 - own * opacity / 255);
            *target = [16, 8, 0].iter().fold(0, |all, &shift| {
                let part = (value >> shift & 255) * weight / 255 * opacity / 255 + (*target >> shift & 255) * rest / 255;
                all | part.min(255) << shift
            });
        }));
    }
    // Vergrößert nur, weil der Bildschirm feiner ist: dann ohne Treppen.
    let smooth = scale != Scale::ONE && width > from_width && height > from_height;
    let place = |at: i32, from: i32, to: i32| ((2 * i64::from(at) + 1) * i64::from(from) * 128 / i64::from(to) - 128) as i32;
    let whole = |x: i32, y: i32| {
        let value = pixel(x.clamp(0, from_width - 1), y.clamp(0, from_height - 1));
        if ready { value } else { value & 0xff00_0000 | grafik::mix(0, value & 0xff_ffff, value >> 24) }
    };
    let range = |at: i32, from: i32, to: i32| {
        let scale = |at: i32| (i64::from(at) * i64::from(from) / i64::from(to)) as i32;
        scale(at)..scale(at + 1).max(scale(at) + 1).min(from)
    };
    gdi.paint(dc, &area, |canvas, _| canvas.rows(&area, |y, first, row| {
        let lines = range(y - area.top, from_height, height);
        for (x, target) in (first..).zip(row) {
            let (mut sum, mut alpha, mut count) = ([0u32; 3], 0, 0);
            if smooth {
                let value = between(place(x - area.left, from_width, width), place(y - area.top, from_height, height), whole);
                (sum, alpha, count) = ([16, 8, 0].map(|shift| value >> shift & 255), value >> 24, 1);
            }
            for y in if smooth { 0..0 } else { lines.clone() } {
                for x in range(x - area.left, from_width, width) {
                    let value = pixel(x, y);
                    let own = value >> 24;
                    let weight = if ready { 255 } else { own };
                    for (part, shift) in sum.iter_mut().zip([16, 8, 0]) {
                        *part += (value >> shift & 255) * weight / 255;
                    }
                    (alpha, count) = (alpha + own, count + 1);
                }
            }
            let count = count.max(1);
            let rest = 255 - alpha / count * opacity / 255;
            let mut result = 0;
            for (part, shift) in sum.iter().zip([16, 8, 0]) {
                let value = part / count * opacity / 255 + (*target >> shift & 255) * rest / 255;
                result |= value.min(255) << shift;
            }
            *target = result;
        }
    }));
}
/// Balken mit zwei runden Enden, glatt in jeder Größe der Darstellung
#[bridge::export]
pub unsafe extern "system" fn NyuFillPill(handle: u64, area: *const Rect, color: u32) {
    let mut gdi = gdi();
    let Some(dc) = gdi.dc(handle) else { return };
    let mut path = Path::default();
    path.pill(dc.rect(&area.read()));
    gdi.fill_shape(handle, path, &Brush::Solid(swap(color)), false);
}
/// Symbol, die Farben sind nicht mit der Durchsichtigkeit malgenommen.
#[bridge::export]
pub unsafe extern "system" fn NyuDrawPixels(dc: u64, area: *const Rect, pixels: *const u32, width: i32, height: i32) {
    if width > 0 && height > 0 {
        blend(&mut gdi(), dc, &*area, (width, height), false, 255, |x, y| pixels.add((y * width + x) as usize).read());
    }
}
/// Bild für Menüs und Knöpfe. Hat es Durchsichtigkeit, gilt sie.
#[bridge::export]
pub unsafe extern "system" fn NyuDrawBitmap(dc: u64, area: *const Rect, bitmap: u64) {
    let mut gdi = gdi();
    let Some(found) = gdi.bitmap(bitmap).filter(|b| b.width > 0 && b.height > 0) else { return };
    let size = (found.width, found.height);
    let mut pixels: Vec<u32> = (0..size.1).flat_map(|y| found.line(y).to_vec()).collect();
    if pixels.iter().all(|pixel| pixel >> 24 == 0) {
        pixels.iter_mut().for_each(|pixel| *pixel |= 0xff00_0000);
    }
    blend(&mut gdi, dc, &*area, size, true, 255, |x, y| pixels[(y * size.0 + x) as usize]);
}
/// Kopiert einen Ausschnitt samt Durchsichtigkeit, so fein wie der Bildschirm bei `percent`. Er muss ganz im Bild liegen.
#[bridge::export]
pub unsafe extern "system" fn NyuReadPixels(dc: u64, area: *const Rect, percent: i32, pixels: *mut u32) -> i32 {
    let (area, mut gdi) = (area.read(), gdi());
    let Some(there) = gdi.dc(dc).map(|dc| dc.area(&area)) else { return 0 };
    let Some((found, inside, real)) = cut(&mut gdi, dc, &there) else { return 0 };
    if inside.is_empty() || inside != Rect::sized(0, 0, real.width(), real.height()) {
        return 0;
    }
    let size = (area.width(), area.height());
    let to = sides(Scale::new(percent), &Rect::sized(0, 0, size.0, size.1), size);
    let Some(from) = gdi.dc(dc).map(|dc| sides(dc.scale, &dc.area(&area), size)) else { return 0 };
    let (across, down) = (matching(to[0], from[0], false), matching(to[1], from[1], false));
    let places = (0..to[1].wide).flat_map(|y| (0..to[0].wide).map(move |x| (x, down(y))));
    for (at, (x, y)) in places.enumerate() {
        pixels.add(at).write(found[(y * real.width() + across(x)) as usize]);
    }
    1
}
/// `function`: Deckkraft in Bit 16 bis 23, Bit 24 = Durchsichtigkeit je Punkt beachten
#[bridge::export]
pub extern "system" fn GdiAlphaBlend(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32, from_y: i32,
    from_width: i32, from_height: i32, function: u32) -> i32 {
    if gdi().note_blit(to, 114, &[x, y, width, height], function, Some((from, [from_x, from_y, from_width, from_height]))) {
        return 1;
    }
    let mut gdi = gdi();
    let Some(source) = gdi.dc(from).map(|dc| dc.area(&Rect::sized(from_x, from_y, from_width, from_height))) else { return 0 };
    let Some((pixels, inside, real)) = cut(&mut gdi, from, &source).filter(|(_, inside, _)| !inside.is_empty()) else { return 0 };
    if width <= 0 || height <= 0 || inside != Rect::sized(0, 0, real.width(), real.height()) {
        return 0; // Die Quelle muss ganz im Bild liegen.
    }
    let (from_width, from_height) = (real.width(), real.height());
    let own = function >> 24 & 1 != 0;
    blend(&mut gdi, to, &Rect::sized(x, y, width, height), (from_width, from_height), true, function >> 16 & 255,
        |x, y| pixels[(y * from_width + x) as usize] | if own { 0 } else { 0xff00_0000 });
    1
}
/// Lässt eine Farbe der Quelle weg.
#[bridge::export]
pub extern "system" fn GdiTransparentBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, from_x: i32,
    from_y: i32, from_width: i32, from_height: i32, missing: u32) -> i32 {
    if width <= 0 || height <= 0 || from_width <= 0 || from_height <= 0 {
        return 0;
    }
    if gdi().note_blit(to, 116, &[x, y, width, height], missing, Some((from, [from_x, from_y, from_width, from_height]))) {
        return 1;
    }
    let mut gdi = gdi();
    let (source, area) = (Rect::sized(from_x, from_y, from_width, from_height), Rect::sized(x, y, width, height));
    let Some(link) = Link::new(&mut gdi, to, &area, from, &source) else { return 0 };
    if gdi.is_paper(to) {
        let size = (link.ends[1][0].wide, link.ends[1][1].wide);
        let shown = |pixel: &u32| pixel & 0xff_ffff != swap(missing);
        gdi.paper_image(to, &link.area, size, link.mirrored, pdf::Mix::Cover, 255, |x, y| link.pixel(x, y).filter(shown).map_or((0, 0), |pixel| (pixel, 255)));
        return 1;
    }
    let (across, down, link) = (link.way(0), link.way(1), &link);
    gdi.transfer(to, &link.area, 0xcc_0020, |y| {
        let y = down(y);
        move |x| link.pixel(across(x), y).filter(|&pixel| pixel & 0xff_ffff != swap(missing))
    })
}
#[bridge::export]
pub unsafe extern "system" fn StretchDIBits(dc: u64, x: i32, y: i32, width: i32, height: i32, from_x: i32, from_y: i32,
    from_width: i32, from_height: i32, bits: *const u8, info: *const Info, usage: u32, code: u32) -> i32 {
    let mut gdi = gdi();
    let Some(source) = bitmap::source(&mut gdi, dc, bits, info, usage) else { return 0 };
    let lines = source.height;
    if gdi.dc(dc).is_some_and(|dc| dc.record.is_some()) {
        gdi.note_source(dc, [x, y, width, height], [from_x, from_y, from_width, from_height], &source, code, None);
        return lines;
    }
    if width == 0 || height == 0 || from_width == 0 || from_height == 0 {
        return 0;
    }
    let Some((scale, (area, flipped), shown)) = gdi.dc(dc).map(|dc| (dc.scale, dc.span(&stretched(x, y, width, height)), dc.visible.is_some())) else { return 0 };
    let to = sides(scale, &area, (area.width(), area.height()));
    let start = |at: i32, size: i32| Side { scale: Scale::ONE, place: (at.min(at.saturating_add(size)), size.saturating_abs()), wide: size.saturating_abs() };
    let from = [start(from_x, from_width), start(from_y, from_height)];
    let mirrored = [flipped[0] != (from_width < 0), flipped[1] != (from_height < 0)];
    let (left, top) = (from[0].place.0, from[1].place.0);
    let (inside, area) = (Rect::new(0, 0, source.width, source.height), scale.rect(&area).meet(&EVERYWHERE));
    if let (true, Some(mix)) = (gdi.is_paper(dc), print::copied(code)) {
        gdi.paper_image(dc, &area, (from[0].wide, from[1].wide), mirrored, mix, 255, |x, y| {
            let (x, y) = (x.saturating_add(left), y.saturating_add(top));
            if inside.contains(x, y) { (source.at(x, y), 255) } else { (0, 0) }
        });
        return lines;
    }
    if shown && mirrored == [false; 2] && soft(&to, &from, code) {
        let (across, down) = (finely(to[0]), finely(to[1]));
        // Nur was übertragen wird, darf hineinspielen.
        let part = inside.meet(&Rect::sized(left, top, from[0].wide.min(1 << 24), from[1].wide.min(1 << 24)));
        if part.is_empty() {
            return lines;
        }
        let near = |x: i32, y: i32| source.at(x.saturating_add(left).clamp(part.left, part.right - 1), y.saturating_add(top).clamp(part.top, part.bottom - 1));
        gdi.transfer(dc, &area, code, |y| move |x| Some(between(across(x), down(y), near)));
    } else {
        let find = [0, 1].map(|side| matching(to[side], from[side], mirrored[side]));
        gdi.transfer(dc, &area, code, |y| {
            let (y, source) = (find[1](y).saturating_add(top), &source);
            move |x| {
                let x = find[0](x).saturating_add(left);
                inside.contains(x, y).then(|| source.at(x, y))
            }
        });
    }
    lines
}
#[bridge::export]
pub unsafe extern "system" fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32,
    from_y: i32, _start: u32, lines: u32, bits: *const u8, info: *const Info, usage: u32) -> i32 {
    let found = bitmap::source(&mut gdi(), dc, bits, info, usage);
    let Some(source) = found else { return 0 };
    // `from_y` zählt hier von unten.
    let (width, height) = (width.min(1 << 16) as i32, height.min(1 << 16) as i32);
    if gdi().is_recording(dc) {
        gdi().note_source(dc, [x, y, width, height], [from_x, from_y, width, height], &source, 0xcc_0020, Some(lines));
        return lines as i32;
    }
    let top = source.height.saturating_sub(from_y).saturating_sub(height);
    StretchDIBits(dc, x, y, width, height, from_x, top, width, height, bits, info, usage, 0xcc_0020).min(1) * lines as i32
}
/// TRIVERTEX: Stelle und Farbe mit 16 Bit je Anteil, der letzte zählt nicht.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Corner {
    pub x: i32,
    pub y: i32,
    pub color: [u16; 4],
}
/// Verlauf in Rechtecken (0 von links nach rechts, 1 von oben nach unten) oder in Dreiecken (2). `mesh` nennt je zwei oder drei Ecken.
#[bridge::export]
pub unsafe extern "system" fn GdiGradientFill(handle: u64, corners: *const Corner, count: u32, mesh: *const u32, figures: u32, mode: u32) -> i32 {
    let size = if mode == 2 { 3 } else { 2 };
    let (corners, mesh) = (curves::list(corners, count as usize), curves::list(mesh, figures as usize * size));
    if mode > 2 || mesh.is_empty() {
        return curves::wrong();
    }
    if mesh.iter().any(|&at| at as usize >= corners.len()) {
        return 0;
    }
    let mut gdi = gdi();
    if gdi.dc(handle).is_none() {
        return curves::missing();
    }
    for figure in mesh.chunks_exact(size) {
        let Some(dc) = gdi.dc(handle) else { return 0 };
        let scale = dc.scale;
        let place = |at: u32| {
            let corner = corners[at as usize];
            let (x, y) = dc.place(corner.x, corner.y);
            ((scale.to(x), scale.to(y)), corner.color.map(i64::from))
        };
        let (mut a, mut b) = (place(figure[0]), place(figure[1]));
        let shade = |parts: [i64; 3]| parts.iter().fold(0, |all, part| all << 8 | (part >> 8).clamp(0, 255) as u32);
        if mode == 2 {
            let c = place(figure[2]);
            let cross = |p: (i32, i32), q: (i32, i32), r: (i32, i32)| (i64::from(q.0) - i64::from(p.0)) * (i64::from(r.1) - i64::from(p.1))
                - (i64::from(q.1) - i64::from(p.1)) * (i64::from(r.0) - i64::from(p.0));
            let whole = cross(a.0, b.0, c.0);
            let spots = [a.0, b.0, c.0].map(|(x, y)| (f64::from(x), f64::from(y)));
            for part in curves::Outline::polygon(spots, true).region(false) {
                gdi.paint(handle, &part, |canvas, _| canvas.rows(&part, |y, first, row| for (x, pixel) in (first..).zip(row) {
                    let shares = [cross((x, y), b.0, c.0), cross(a.0, (x, y), c.0), cross(a.0, b.0, (x, y))];
                    *pixel = shade([0, 1, 2].map(|i| (a.1[i] * shares[0] + b.1[i] * shares[1] + c.1[i] * shares[2]) / whole));
                }));
            }
            continue;
        }
        // Je Richtung zählt die Ecke mit dem kleineren Wert zuerst.
        let area = Rect::new(a.0.0.min(b.0.0), a.0.1.min(b.0.1), a.0.0.max(b.0.0), a.0.1.max(b.0.1)).meet(&EVERYWHERE);
        if if mode == 0 { a.0.0 > b.0.0 } else { a.0.1 > b.0.1 } {
            core::mem::swap(&mut a, &mut b);
        }
        let length = i64::from(if mode == 0 { area.width() } else { area.height() });
        gdi.paint(handle, &area, |canvas, _| canvas.rows(&area, |y, first, row| for (x, pixel) in (first..).zip(row) {
            let at = i64::from(if mode == 0 { x - area.left } else { y - area.top });
            *pixel = shade([0, 1, 2].map(|i| a.1[i] + (b.1[i] - a.1[i]) * at / length));
        }));
    }
    let bounds = gdi.dc(handle).map_or(Rect::default(), |dc| corners.iter().fold(Rect::default(), |all, c| all.join(&dc.area(&Rect::sized(c.x, c.y, 1, 1)))));
    gdi.note_gradient(handle, &bounds, corners, mesh, figures, mode);
    1
}
/// Hier beginnen Muster.
#[bridge::export]
pub unsafe extern "system" fn SetBrushOrgEx(dc: u64, x: i32, y: i32, old: *mut Point) -> i32 {
    meta::note(dc, 13, &[x, y]);
    gdi().dc(dc).map_or(0, |dc| {
        let before = replace(&mut dc.state.brush_origin, (x, y));
        if !old.is_null() {
            old.write(before.into());
        }
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetBrushOrgEx(dc: u64, point: *mut Point) -> i32 {
    gdi().dc(dc).filter(|_| !point.is_null()).map_or(0, |dc| {
        point.write(dc.state.brush_origin.into());
        1
    })
}
/// Gibt es seit Win32 nur noch dem Namen nach.
#[bridge::export]
pub extern "system" fn FixBrushOrgEx(_dc: u64, _x: i32, _y: i32, _old: u64) -> i32 {
    0
}
