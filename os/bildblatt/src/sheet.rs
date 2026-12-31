// SPDX-License-Identifier: GPL-2.0-or-later
//! Das Bild, das man bearbeitet. Jeder Zug kommt sofort hinein. Was darunter war, wird aufgehoben, damit er sich zurücknehmen lässt.
use crate::cover::{around, frame, smooth, Cover, Place};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{mix, plate::{plate, Shadow}, Canvas, Color, Path, Pixels, Rect, Surface, TextCache, BOLD, TURN, theme::WHITE};

/// So viele Züge lassen sich zurücknehmen, und so viele Bytes dürfen sie zusammen belegen.
const STEPS: usize = 25;
const MOST: usize = 384 << 20;
/// Womit geschwärzt wird
const BLACK: Color = 0x17161b;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool {
    Arrow,
    Frame,
    Marker,
    Pen,
    Text,
    Number,
    Ruler,
    Dropper,
    Black,
    Pixels,
    Blur,
    Crop,
}
impl Tool {
    pub fn is_free(self) -> bool {
        matches!(self, Tool::Pen | Tool::Marker)
    }
}
/// Womit gemalt wird
#[derive(Clone, Copy)]
pub struct Brush {
    pub tool: Tool,
    pub color: Color,
    /// Dicke, wie sie am Regler steht
    pub wide: i32,
    /// So viele Punkte des Bilds sind einer im Fenster, mal 256. Ein Strich sieht damit immer so dick aus wie eingestellt.
    pub unit: i32,
    /// Verpixeltes bekommt damit Zufall.
    pub seed: u64,
}
impl Brush {
    /// Ein Maß aus dem Entwurf, in Zehnteln, als 1/256 Punkte des Bilds
    fn size(&self, tenths: i32) -> i32 {
        (i64::from(tenths) * i64::from(self.unit) / 10).clamp(1, 1 << 22) as i32
    }
    fn dots(&self, tenths: i32) -> i32 {
        (self.size(tenths) + 128 >> 8).max(1)
    }
}
enum Step {
    /// Was vorher in dieser Fläche stand
    Part(Rect, Vec<Color>),
    Whole(Surface),
}
impl Step {
    fn bytes(&self) -> usize {
        4 * match self {
            Step::Part(_, pixels) => pixels.len(),
            Step::Whole(image) => image.bounds().width() as usize * image.bounds().height() as usize,
        }
    }
}
/// Ein Zug, der noch nicht zu Ende ist
struct Live {
    brush: Brush,
    points: Vec<Place>,
    /// Was unter ihm liegt
    under: Option<Step>,
}
/// Text, der gerade entsteht: wo, wie und was
pub struct Typing {
    pub at: Place,
    pub brush: Brush,
    pub size: i32,
    pub entry: blatt::Entry,
}
pub struct Sheet {
    image: Surface,
    back: Vec<(Step, u32)>,
    ahead: Vec<(Step, u32)>,
    live: Option<Live>,
    pub typing: Option<Typing>,
    /// Die nächste Nummer
    pub number: u32,
    /// Was sich seit dem letzten Zeichnen geändert hat
    pub dirty: Rect,
    /// Steigt mit jeder Änderung, auch beim Zurücknehmen.
    pub version: u32,
    size_changed: bool,
}
/// Rechteck aus zwei Ecken, auf ganze Punkte und nur im Bild
fn whole(a: Place, b: Place, bounds: &Rect) -> Rect {
    let near = |value: i32| value + 128 >> 8;
    Rect::new(near(a.0.min(b.0)), near(a.1.min(b.1)), near(a.0.max(b.0)), near(a.1.max(b.1))).meet(bounds)
}
fn far(a: Place, b: Place) -> i64 {
    let (x, y) = (i64::from(a.0 - b.0), i64::from(a.1 - b.1));
    grafik::plate::root(x * x + y * y)
}
impl Sheet {
    pub fn new(image: Surface) -> Self {
        let dirty = image.bounds();
        Sheet { image, back: Vec::new(), ahead: Vec::new(), live: None, typing: None, number: 1, dirty, version: 0, size_changed: false }
    }
    pub fn image(&self) -> &Surface {
        &self.image
    }
    pub fn size(&self) -> (i32, i32) {
        (self.image.bounds().width(), self.image.bounds().height())
    }
    pub fn has_back(&self) -> bool {
        !self.back.is_empty()
    }
    pub fn has_ahead(&self) -> bool {
        !self.ahead.is_empty()
    }
    pub fn is_busy(&self) -> bool {
        self.live.is_some()
    }
    /// Hat das Bild jetzt eine andere Größe? Gilt bis zur nächsten Frage.
    pub fn take_resized(&mut self) -> bool {
        core::mem::take(&mut self.size_changed)
    }
    pub fn color_at(&self, at: Place) -> Option<Color> {
        let (x, y) = (at.0 >> 8, at.1 >> 8);
        self.image.bounds().contains(x, y).then(|| self.image.read(y)[x as usize] & 0xff_ffff)
    }

    fn keep(&self, area: &Rect) -> Step {
        let mut pixels = Vec::with_capacity(area.width().max(0) as usize * area.height().max(0) as usize);
        (area.top..area.bottom).for_each(|y| pixels.extend_from_slice(self.image.span(y, area.left, area.right)));
        Step::Part(*area, pixels)
    }
    /// Stellt etwas wieder her und liefert, was bis eben da war.
    fn swap(&mut self, step: Step) -> Step {
        match step {
            Step::Part(area, pixels) => {
                let old = self.keep(&area);
                for (y, line) in (area.top..).zip(pixels.chunks(area.width().max(1) as usize)) {
                    self.image.row(y)[area.left as usize..area.right as usize].copy_from_slice(line);
                }
                self.dirty = self.dirty.join(&area);
                old
            }
            Step::Whole(image) => {
                self.dirty = image.bounds();
                self.size_changed = true;
                Step::Whole(core::mem::replace(&mut self.image, image))
            }
        }
    }
    fn done(&mut self, under: Step, number: u32) {
        self.ahead.clear();
        self.back.push((under, number));
        self.version += 1;
        while self.back.len() > STEPS || self.back.len() > 1 && self.back.iter().map(|step| step.0.bytes()).sum::<usize>() > MOST {
            self.back.remove(0);
        }
    }
    pub fn undo(&mut self) {
        if let Some((step, number)) = self.back.pop() {
            let step = self.swap(step);
            self.ahead.push((step, core::mem::replace(&mut self.number, number)));
            self.version += 1;
        }
    }
    pub fn redo(&mut self) {
        if let Some((step, number)) = self.ahead.pop() {
            let step = self.swap(step);
            self.back.push((step, core::mem::replace(&mut self.number, number)));
            self.version += 1;
        }
    }

    /// Ein Zug beginnt.
    pub fn begin(&mut self, brush: Brush, at: Place, cache: &mut TextCache) {
        self.cancel();
        self.live = Some(Live { brush, points: [at].into(), under: None });
        if brush.tool.is_free() || brush.tool == Tool::Number {
            self.show(cache);
        }
    }
    pub fn drag(&mut self, to: Place, cache: &mut TextCache) {
        let Some(live) = &mut self.live else { return };
        if live.brush.tool.is_free() {
            // Was näher liegt als ein halber Punkt, macht nur Arbeit.
            if live.points.last().is_some_and(|last| far(*last, to) < 128) {
                return;
            }
            live.points.push(to);
        } else {
            live.points.truncate(1);
            live.points.push(to);
            if live.brush.tool == Tool::Number {
                live.points.remove(0);
            }
        }
        self.show(cache);
    }
    /// Wo der Zug anfing und wo er gerade ist
    pub fn span(&self) -> Option<(Place, Place)> {
        let live = self.live.as_ref()?;
        Some((live.points[0], *live.points.last()?))
    }
    /// Der Ausschnitt, der beim Zuschneiden bleibt
    pub fn crop(&self) -> Option<Rect> {
        let live = self.live.as_ref().filter(|live| live.brush.tool == Tool::Crop && live.points.len() > 1)?;
        Some(whole(live.points[0], live.points[1], &self.image.bounds()))
    }
    fn lift(&mut self) {
        if let Some(under) = self.live.as_mut().and_then(|live| live.under.take()) {
            self.swap(under);
        }
    }
    pub fn cancel(&mut self) {
        self.lift();
        self.live = None;
    }
    pub fn finish(&mut self) {
        let crop = self.crop();
        let Some(live) = self.live.take() else { return };
        if live.brush.tool == Tool::Crop {
            if let Some(area) = crop.filter(|area| area.width() > 7 && area.height() > 7 && *area != self.image.bounds()) {
                self.cut(&area);
            }
            return;
        }
        // Ein Klick ohne Ziehen ist noch kein Pfeil.
        let long = live.points.len() > 1 && far(live.points[0], live.points[1]) > i64::from(live.brush.size(30));
        let Some(under) = live.under else { return };
        if live.brush.tool.is_free() || live.brush.tool == Tool::Number || long {
            let number = self.number;
            self.number += u32::from(live.brush.tool == Tool::Number);
            self.done(under, number);
        } else {
            self.swap(under);
        }
    }
    fn cut(&mut self, area: &Rect) {
        let Some(mut new) = Surface::new(area.width(), area.height(), 0) else { return };
        for y in 0..area.height() {
            new.row(y).copy_from_slice(self.image.span(area.top + y, area.left, area.right));
        }
        let old = self.swap(Step::Whole(new));
        self.done(old, self.number);
    }
    /// Zeichnet den Zug neu.
    fn show(&mut self, cache: &mut TextCache) {
        self.lift();
        let Some(live) = self.live.take() else { return };
        let bounds = self.image.bounds();
        let area = reach(&live, self.number).meet(&bounds);
        let under = if area.is_empty() || live.brush.tool == Tool::Crop { None } else {
            let under = self.keep(&area);
            paint(&mut self.image, &area, &live, self.number, cache);
            self.dirty = self.dirty.join(&area);
            Some(under)
        };
        self.live = Some(Live { under, ..live });
    }

    pub fn type_at(&mut self, brush: Brush, at: Place) {
        self.typing = Some(Typing { at, brush, size: brush.dots(140 + 30 * brush.wide).clamp(6, 600), entry: blatt::Entry::default() });
    }
    /// Der Text ist fertig und kommt ins Bild.
    pub fn typed(&mut self, cache: &mut TextCache) {
        let Some(typing) = self.typing.take().filter(|typing| !typing.entry.text.trim().is_empty()) else { return };
        let (x, y) = typing.corner();
        let area = Rect::sized(x - typing.size, y - typing.size / 2, BOLD.width(&typing.entry.text, typing.size) + 2 * typing.size, BOLD.line(typing.size) + typing.size).meet(&self.image.bounds());
        if area.is_empty() {
            return;
        }
        let under = self.keep(&area);
        Canvas::new(&mut self.image).text(cache, &BOLD, typing.size, x, y, &typing.entry.text, typing.brush.color);
        self.dirty = self.dirty.join(&area);
        self.done(under, self.number);
    }
}
impl Typing {
    /// Linke obere Ecke des Texts. Geklickt wird auf seine halbe Höhe.
    pub fn corner(&self) -> (i32, i32) {
        (self.at.0 >> 8, (self.at.1 >> 8) - BOLD.line(self.size) / 2)
    }
}
/// Wo das Lineal seine Zahl zeigt und wie sie heißt
fn label(live: &Live) -> (String, Rect, i32) {
    let (a, b) = (live.points[0], live.points[live.points.len() - 1]);
    let text = format!("{} px", (far(a, b) + 128) >> 8);
    let size = live.brush.dots(140).max(9);
    let (wide, high) = (BOLD.width(&text, size) + live.brush.dots(160), live.brush.dots(260));
    let middle = ((a.0 + b.0) / 512, (a.1 + b.1) / 512);
    (text, Rect::sized(middle.0 - wide / 2, middle.1 - high / 2, wide, high), size)
}
/// Was der Zug höchstens berührt
fn reach(live: &Live, _number: u32) -> Rect {
    let brush = &live.brush;
    let points = &live.points[..];
    match brush.tool {
        Tool::Pen => around(points, brush.size(10 * brush.wide)),
        Tool::Marker => around(points, brush.size(50 * brush.wide)),
        Tool::Arrow => around(points, 2 * brush.size(130 + 24 * brush.wide)),
        Tool::Frame => around(points, brush.size(10 * brush.wide)),
        Tool::Ruler => around(points, brush.size(220)).join(&label(live).1.grown(2)),
        Tool::Number => around(&points[points.len() - 1..], 2 * brush.size(230 + 8 * brush.wide)),
        _ => around(points, 0),
    }
}
fn paint(image: &mut Surface, area: &Rect, live: &Live, number: u32, cache: &mut TextCache) {
    let (brush, points) = (&live.brush, &live.points[..]);
    let (a, b) = (points[0], points[points.len() - 1]);
    let wide = brush.size(10 * brush.wide);
    let mut cover = Cover::new(*area);
    match brush.tool {
        Tool::Pen => {
            cover.line(&smooth(points), wide, false);
            cover.put(image, brush.color, 255, false);
        }
        Tool::Marker => {
            cover.line(&smooth(points), 5 * wide, points.len() > 1);
            cover.put(image, brush.color, 92, true);
        }
        Tool::Arrow => {
            let long = far(a, b).max(1);
            let head = i64::from(brush.size(100 + 24 * brush.wide)).min(long);
            // Richtung in 4096steln, und dasselbe um 150 Grad gedreht für die beiden hinteren Ecken der Spitze
            let (x, y) = (i64::from(b.0 - a.0) * 4096 / long, i64::from(b.1 - a.1) * 4096 / long);
            let corner = |side: i64| (b.0 + ((-3555 * x - side * 2034 * y) / 4096 * head / 4096) as i32, b.1 + ((side * 2034 * x - 3555 * y) / 4096 * head / 4096) as i32);
            cover.line(&[a, (b.0 - (x * head * 7 / 40960) as i32, b.1 - (y * head * 7 / 40960) as i32)], wide, false);
            let tip = [b, corner(1), corner(-1), b];
            let mut path = Path::default();
            path.polygon(tip[..3].iter().copied());
            cover.path(path);
            cover.line(&tip, brush.size(20), false);
            cover.put(image, brush.color, 255, false);
        }
        Tool::Frame => {
            cover.line(&frame(a, b, brush.size(60)), wide, false);
            cover.put(image, brush.color, 255, false);
        }
        Tool::Ruler => {
            let long = far(a, b).max(1);
            let end = |at: Place, side: i64| {
                let by = i64::from(brush.size(80)) * side;
                (at.0 - (i64::from(b.1 - a.1) * by / long) as i32, at.1 + (i64::from(b.0 - a.0) * by / long) as i32)
            };
            let thin = brush.size(25);
            cover.line(&[a, b], thin, false);
            [a, b].iter().for_each(|&at| cover.line(&[end(at, 1), end(at, -1)], thin, false));
            cover.put(image, brush.color, 255, false);
            let (text, place, size) = label(live);
            let mut canvas = Canvas::new(image);
            canvas.rounded(&place, brush.dots(80), brush.color);
            canvas.text(cache, &BOLD, size, place.left + (place.width() - BOLD.width(&text, size)) / 2, place.top + (place.height() - BOLD.line(size)) / 2, &text, on(brush.color));
        }
        Tool::Number => {
            let round = brush.dots(130 + 8 * brush.wide);
            let place = Rect::sized((b.0 >> 8) - round, (b.1 >> 8) - round, 2 * round, 2 * round);
            let mut canvas = Canvas::new(image);
            plate(&mut canvas, &place, round, (brush.color, 255), (0, 0), Some(Shadow { color: 0, alpha: 90, blur: brush.dots(70), down: 0 }));
            let text = number.to_string();
            let size = (6..=round * 115 / 100).rev().find(|size| BOLD.width(&text, *size) <= round * 8 / 5).unwrap_or(6);
            canvas.text(cache, &BOLD, size, place.left + round - BOLD.width(&text, size) / 2, place.top + round - BOLD.line(size) / 2, &text, on(brush.color));
        }
        Tool::Black => Canvas::new(image).fill(&whole(a, b, area), BLACK),
        Tool::Pixels => pixels(image, &whole(a, b, area), brush.dots(110).max(8), brush.seed),
        Tool::Blur => blur(image, &whole(a, b, area), brush.dots(90).max(6)),
        Tool::Text | Tool::Dropper | Tool::Crop => {}
    }
}
/// Schrift auf dieser Farbe
fn on(color: Color) -> Color {
    let bright = (color >> 16 & 255) * 299 + (color >> 8 & 255) * 587 + (color & 255) * 114;
    if bright > 170_000 { 0x1b1a1f } else { WHITE }
}
fn next(seed: &mut u64) -> u32 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 24) as u32
}
/// Große Kästchen aus dem Mittel darunter. Damit sich Schrift nicht zurückrechnen lässt, liegt das Raster zufällig, die Farben sind
/// grob und schwanken, und manches Kästchen nimmt die Farbe seines Nachbarn.
fn pixels(image: &mut Surface, area: &Rect, side: i32, seed: u64) {
    let mut seed = seed | 1;
    let shift = [next(&mut seed), next(&mut seed)].map(|value| value as i32 & 0xffff).map(|value| value % side);
    let mut last = None;
    for top in (area.top - shift[0]..area.bottom).step_by(side as usize) {
        for left in (area.left - shift[1]..area.right).step_by(side as usize) {
            let cell = Rect::sized(left, top, side, side).meet(area);
            if cell.is_empty() {
                continue;
            }
            let mut sums = [0u64; 3];
            for y in cell.top..cell.bottom {
                for &pixel in image.span(y, cell.left, cell.right) {
                    sums.iter_mut().zip([16, 8, 0]).for_each(|(sum, by)| *sum += u64::from(pixel >> by & 255));
                }
            }
            let count = cell.width() as u64 * cell.height() as u64;
            let sway = (next(&mut seed) % 37) as i32 - 18;
            let own = sums.iter().fold(0, |all, sum| all << 8 | (((sum / count) as i32 / 12 * 12 + 6 + sway).clamp(0, 255)) as u32);
            let color = if next(&mut seed) % 4 == 0 { last.unwrap_or(own) } else { own };
            last = Some(own);
            (cell.top..cell.bottom).for_each(|y| image.row(y)[cell.left as usize..cell.right as usize].fill(color));
        }
    }
}
/// Dreimal das Mittel über `reach` Punkte nach beiden Seiten. Von außerhalb fließt nichts hinein.
fn blur(image: &mut Surface, area: &Rect, reach: i32) {
    if area.is_empty() {
        return;
    }
    let (width, height) = (area.width() as usize, area.height() as usize);
    let mut all: Vec<Color> = Vec::with_capacity(width * height);
    (area.top..area.bottom).for_each(|y| all.extend_from_slice(image.span(y, area.left, area.right)));
    let mut line = Vec::new();
    for _ in 0..3 {
        (0..height).for_each(|y| soften(&mut all, y * width, 1, width, reach as usize, &mut line));
        (0..width).for_each(|x| soften(&mut all, x, width, height, reach as usize, &mut line));
    }
    for (y, row) in (area.top..).zip(all.chunks(width)) {
        image.row(y)[area.left as usize..area.right as usize].copy_from_slice(row);
    }
}
fn soften(all: &mut [Color], first: usize, step: usize, count: usize, reach: usize, line: &mut Vec<Color>) {
    line.clear();
    line.extend((0..count).map(|at| all[first + at * step]));
    let parts = |color: Color| [color >> 16 & 255, color >> 8 & 255, color & 255];
    let (mut sums, mut many) = ([0u32; 3], 0);
    for &color in &line[..reach.min(count)] {
        sums.iter_mut().zip(parts(color)).for_each(|(sum, part)| *sum += part);
        many += 1;
    }
    for at in 0..count {
        if at + reach < count {
            sums.iter_mut().zip(parts(line[at + reach])).for_each(|(sum, part)| *sum += part);
            many += 1;
        }
        if at > reach {
            sums.iter_mut().zip(parts(line[at - reach - 1])).for_each(|(sum, part)| *sum -= part);
            many -= 1;
        }
        all[first + at * step] = sums.iter().fold(0, |all, sum| all << 8 | (sum + many / 2) / many);
    }
}
/// Ein Kreis, der zeigt, wie dick der Strich wird
pub fn ring(points: Place, wide: i32) -> Vec<Place> {
    (0..=32).map(|step| grafik::around(step * TURN / 32, i64::from(wide) / 2)).map(|(x, y)| (points.0 + x as i32, points.1 + y as i32)).collect()
}
/// Legt ein Bild in Punkten auf ein anderes, gemischt mit `amount` von 255
pub fn lay(image: &mut Surface, over: &Surface, at: (i32, i32), amount: u32) {
    let place = over.bounds().moved(at.0, at.1).meet(&image.bounds());
    for y in place.top..place.bottom {
        let from = over.span(y - at.1, place.left - at.0, place.right - at.0);
        image.row(y)[place.left as usize..place.right as usize].iter_mut().zip(from).for_each(|(to, &new)| *to = mix(*to, new, amount));
    }
}
