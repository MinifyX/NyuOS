// SPDX-License-Identifier: GPL-2.0-or-later
//! Kleine Bilder, die zeigen, was eine Auswahl tut. Bewegtes läuft nur unter dem Zeiger oder mit dem Fokus der Tastatur ab und rechnet
//! mit denselben Verläufen wie der Kernel.
use crate::{corner, taskbar::time, tint, wallpaper, App, ACCOUNT, CLOCK, LOOK, NETWORK, PAGES};
use alloc::{string::String, vec::Vec};
use core::cell::RefMut;
use grafik::{layer::{Layer, Placed}, motion::*, pane::{self, Backdrop, Glass, Inks}, passage::{self, Passage, Turn, ONE}, png::Picture, sign, theme::*, Canvas, Color, Path, Pixels, Rect, GlassRing, Soft, Surface, TextCache, NORMAL};
use gui::NyuDrawPixels;
use nt::option::*;

const MILLISECOND: u64 = 1_000_000;
/// Daraus entstehen alle kleinen Fassungen eines Hintergrunds.
const BASE: (i32, i32) = (800, 500);
/// Mehr verschiedene Größen braucht keine Seite.
const MOST: usize = 24;
/// Zeilen im kleinen Menü
const ROWS: usize = 5;

/// Das Hintergrundbild in den Größen, die gerade zu sehen sind. Was beim Zeichnen fehlt, steht danach in `wanted`.
#[derive(Default)]
pub struct Grounds {
    bases: Vec<(String, Picture)>,
    ready: Vec<(Want, Vec<Color>)>,
    wanted: Vec<Want>,
}
/// Bild, Größe in echten Punkten, und ob nur ein Ausschnitt zu sehen ist
type Want = (String, (i32, i32), bool);
impl Grounds {
    fn read(&mut self, want: Want) -> Option<&[Color]> {
        match self.ready.iter().position(|ready| ready.0 == want) {
            Some(at) => Some(&self.ready[at].1),
            None => {
                if !self.wanted.contains(&want) {
                    self.wanted.push(want);
                }
                None
            }
        }
    }
    /// Rechnet, was fehlt. Gibt es danach etwas Neues zu sehen?
    pub fn prepare(&mut self) -> bool {
        let wanted = core::mem::take(&mut self.wanted);
        if self.ready.len() > MOST {
            self.ready.clear();
        }
        for want in &wanted {
            let (key, (width, height), near) = want;
            let at = self.bases.iter().position(|base| base.0 == *key).unwrap_or_else(|| {
                let scale = wallpaper::scale();
                let (width, height) = (scale.to(BASE.0), scale.to(BASE.1));
                let pixels = wallpaper::picture(key, width, height).or_else(|| wallpaper::picture(grafik::RINGS[0].key, width, height)).unwrap_or_default();
                // Schreibtisch, sein Bild für den Abend und Sperrbild. Wandert er mit der Sonne, sind es zwei mehr.
                self.bases.truncate(4);
                self.bases.insert(0, (key.clone(), Picture { width, height, pixels: pixels.into_iter().map(|pixel| pixel | 0xff00_0000).collect() }));
                0
            });
            let base = &self.bases[at].1;
            let pixels = if base.pixels.is_empty() { Vec::new() } else if *near && *width <= base.width && *height <= base.height {
                let (left, top) = ((base.width - width) / 2, (base.height - height) * 2 / 3);
                (top..top + height).flat_map(|y| &base.pixels[(y * base.width + left) as usize..][..*width as usize]).copied().collect()
            } else { grafik::cover(base, *width, *height) };
            self.ready.push((want.clone(), pixels));
        }
        !wanted.is_empty()
    }
    pub fn is_missing(&self) -> bool {
        !self.wanted.is_empty()
    }
    /// Was niemand mehr sehen will, muss auch niemand rechnen.
    pub fn begin(&mut self) {
        self.wanted.clear();
    }
    /// Ein anderes Bild ist gewählt, oder es gibt andere Größen.
    pub fn forget(&mut self) {
        *self = Default::default();
    }
}
/// Farbe aus dem Design, eingefärbt wie alles andere
fn own(color: Color) -> Color {
    grafik::washed(color, tint())
}
/// Kleiner Bildschirm mit dem Hintergrundbild `key`
pub fn screen(mut grounds: RefMut<Grounds>, key: &str, (width, height): (i32, i32), near: bool) -> Option<Surface> {
    let mut image = Surface::scaled(width, height, wallpaper::scale(), own(ELEVATED))?;
    let size = (image.bounds().right, image.bounds().bottom);
    if let Some(pixels) = grounds.read((key.into(), size, near)).filter(|pixels| !pixels.is_empty()) {
        pixels.chunks_exact(size.0.max(1) as usize).enumerate().for_each(|(y, row)| image.row(y as i32).copy_from_slice(row));
    }
    Some(image)
}
/// Bringt das fertige Bild mit runden Ecken an seinen Platz. Um sie herum liegt `behind`, und `edge` ist ein dünner Rand.
pub unsafe fn show(dc: u64, area: &Rect, image: &Surface, radius: i32, behind: Color, edge: Option<Color>) {
    let (size, scale) = (image.bounds(), wallpaper::scale());
    let (radius, line) = (scale.size(radius), if edge.is_some() { scale.line(1) } else { 0 });
    let inner = size.grown(-line);
    let pixels: Vec<u32> = (0..size.bottom).flat_map(|y| (0..).zip(image.read(y)).map(move |(x, &pixel)| {
        let back = edge.map_or(behind, |edge| grafik::mix(behind, edge, corner(x, y, size.right, size.bottom, radius)));
        let cover = if inner.contains(x, y) { corner(x - line, y - line, inner.width(), inner.height(), radius - line) } else { 0 };
        grafik::mix(back, pixel, cover) | 0xff00_0000
    })).collect();
    NyuDrawPixels(dc, area, pixels.as_ptr(), size.right, size.bottom);
}
/// Abgerundete Fläche, deren Kanten in 1/256 Punkten liegen, damit sie weich wandert
fn soft(canvas: &mut Canvas, [left, top, right, bottom]: [i32; 4], radius: i32, color: Color) {
    let mut path = Path::default();
    path.rounded(Rect::new(left, top, right, bottom), radius * 256, radius * 256);
    canvas.path(path.mapped(|(x, y)| (x / 256, y / 256)), color);
}
/// Kleines Fenster
pub fn window(canvas: &mut Canvas, area: &Rect) {
    // Der Schatten liegt durchscheinend über dem Bild und wird nach außen schwächer.
    for i in 0..5 {
        let mut path = Path::default();
        path.rounded(Rect::new((area.left - i) * 256, (area.top + 2 - i) * 256, (area.right + i) * 256, (area.bottom + 2 + i) * 256), (5 + i) * 256, (5 + i) * 256);
        path.stretch(wallpaper::scale());
        let mut mask = path.fill(&canvas.real().visible());
        mask.cover.iter_mut().for_each(|cover| *cover /= 20);
        canvas.mask(&mask, 0, 0, INK);
    }
    canvas.field(area, 5, own(BORDER), own(SURFACE));
    canvas.fill(&Rect::new(area.left + 1, area.top + 10, area.right - 1, area.top + 11), own(HAIRLINE));
}

/// Leiste oder Dock an einem Rand. Alle Maße richten sich nach der Dicke, gezeichnet sind sie für 12.
struct Strip {
    area: Rect,
    look: u32,
    thick: i32,
}
impl Strip {
    fn new(screen: &Rect, look: u32, thick: i32) -> Self {
        let area = match look & BAR_SIDE {
            BAR_TOP => Rect { bottom: screen.top + thick, ..*screen },
            BAR_LEFT => Rect { right: screen.left + thick, ..*screen },
            BAR_RIGHT => Rect { left: screen.right - thick, ..*screen },
            _ => Rect { top: screen.bottom - thick, ..*screen },
        };
        Strip { area, look, thick }
    }
    fn is_upright(&self) -> bool {
        self.look & BAR_SIDE >= BAR_LEFT
    }
    fn to(&self, value: i32) -> i32 {
        value * self.thick / 12
    }
    fn long(&self) -> i32 {
        if self.is_upright() { self.area.height() } else { self.area.width() }
    }
    /// Stück der Leiste, in ihrer Mitte
    fn part(&self, from: i32, long: i32, thick: i32) -> Rect {
        let across = (self.thick - thick) / 2;
        if self.is_upright() { Rect::sized(self.area.left + across, self.area.top + from, thick, long) } else { Rect::sized(self.area.left + from, self.area.top + across, long, thick) }
    }
    /// Wo die Uhr anfängt, wenn sie im Dock ihre eigene Fläche hat
    fn status(&self) -> i32 {
        self.long() - self.to(if self.is_upright() { 12 } else { 20 })
    }
    /// Start, dann die Programme, und wo die Fläche des Docks anfängt
    fn places(&self) -> (i32, i32, i32) {
        let (long, to) = (self.long(), |value| self.to(value));
        if self.look & BAR_DOCK != 0 {
            let left = ((long - to(53)) / 2).min(self.status() - to(4) - to(53));
            return (left + to(5), left + to(14), left);
        }
        let row = |count: i32| (long - to(9 * count - 3)) / 2;
        match self.look & BAR_ORDER {
            BAR_APART => (to(5), row(3), 0),
            BAR_FIRST => (to(5), to(14), 0),
            _ => (row(4), row(4) + to(9), 0),
        }
    }
    /// `colored`: Die Programme haben ihre Farben.
    fn draw(&self, canvas: &mut Canvas, colored: bool) {
        let (to, docked) = (|value| self.to(value), self.look & BAR_DOCK != 0);
        let (start, first, left) = self.places();
        let mut pane = |from: i32, long: i32| canvas.field(&self.part(from, long, self.thick), to(4), own(BORDER), own(SURFACE));
        if docked {
            pane(left, to(53));
            pane(self.status(), self.long() - self.status());
        } else {
            pane(0, self.long());
        }
        let ring = self.part(start, to(6), to(6));
        canvas.rounded(&ring, to(3), own(INK));
        canvas.rounded(&ring.grown(-to(2).max(1)), to(1), own(SURFACE));
        for (i, color) in (0..).zip([0x2f8fe0, TERMINAL, ACCENT]) {
            canvas.rounded(&self.part(first + to(9 * i), to(6), to(6)), to(2).max(1), if colored { tint().map_or(color, grafik::readable) } else { own(CONTROL) });
        }
        if docked {
            canvas.rounded(&self.part(first + to(28), to(6), to(6)), to(2).max(1), own(CONTROL));
        }
        // Die Uhr liest sich auch in einer senkrechten Leiste quer.
        let (area, tall) = (&self.area, to(3).max(2));
        let clock = if self.is_upright() { Rect::sized(area.left + to(2), area.bottom - to(6) - tall / 2, to(8), tall) }
            else { Rect::sized(area.right - to(17), area.top + (self.thick - tall) / 2, to(12), tall) };
        canvas.rounded(&clock, 1, own(CONTROL));
    }
}
/// Zeichnet die Leiste, wie sie mit `look` aussähe.
pub fn bar(canvas: &mut Canvas, screen: &Rect, look: u32, thick: i32, colored: bool) {
    Strip::new(screen, look, thick).draw(canvas, colored);
}
/// Wo sie dann liegt
pub fn bar_area(screen: &Rect, look: u32, thick: i32) -> Rect {
    Strip::new(screen, look, thick).area
}
/// Was sich gerade in einer Vorschau bewegt
#[derive(Clone, Copy, PartialEq)]
pub enum Show {
    /// Das Startmenü geht auf, in der Reihenfolge von `BAR_MOTION`.
    Menu(u32),
    /// Vom Sperrbild zum Schreibtisch, in der Reihenfolge von `BAR_UNLOCK`, dazu alles, was gerade gilt.
    Unlock(u32, u32),
}
const STAY: u64 = 900 * MILLISECOND;
const AWAY: u64 = 250 * MILLISECOND;
/// So lange dauert der längste Weg zum Schreibtisch und zurück, bei normalem Tempo.
const OPENS: u64 = 1500 * MILLISECOND;
const LOCKS: u64 = 750 * MILLISECOND;
/// So lange geht ein Menü auf, bis auch die letzte Zeile steht.
fn opening(kind: &Kind) -> u64 {
    if kind.rows { kind.opens.long.max(ROWS_LONG) } else { kind.opens.long }
}
impl Show {
    /// Danach ist wieder Ruhe, auch wenn der Zeiger bleibt.
    pub fn long(self) -> u64 {
        match self {
            Show::Unlock(at, _) if at as usize >= passage::COUNT => 2 * STAY + AWAY,
            Show::Unlock(_, look) => (2 * OPENS + LOCKS) * 20 / passage::pace(look) as u64 + STAY + 2 * AWAY,
            Show::Menu(at) => KINDS.get(at as usize).map_or(AWAY, |kind| 2 * opening(kind) + STAY + kind.closes.long + AWAY),
        }
    }
}
/// Bildschirm mit dem Startmenü. `gone` ist die Zeit seit dem Anfang der Bewegung, `None`: Es steht offen da.
pub fn menu(image: &mut Surface, (width, height): (i32, i32), look: u32, at: u32, gone: Option<u64>) {
    let (screen, scale) = (Rect::new(0, 0, width, height).grown(-5), wallpaper::scale());
    let strip = Strip::new(&screen, look, 10);
    if let Some((state, run)) = stage(at, gone, height) {
        menu_into(image, &strip, &screen, (state, run), at, scale.percent());
    }
    strip.draw(&mut Canvas::new(image), false);
}
/// Auf, eine Weile offen, zu und noch einmal auf. Dahinter steht, wie lange die Zeilen schon laufen. `None`: Es ist zu.
///
/// `behind`: So weit ist es bis ganz hinter die Leiste. Die anderen Wege sind im Kleinen halb so lang.
fn stage(at: u32, gone: Option<u64>, behind: i32) -> Option<(State, u64)> {
    let (Some(mut gone), kind) = (gone, KINDS.get(at as usize)) else { return Some((State::DONE, ROWS_LONG)) };
    let Some(kind) = kind else { return (gone >= AWAY).then_some((State::DONE, ROWS_LONG)) };
    let long = opening(kind);
    let far = |state: State| State { shift: if state.shift == BEHIND { behind * 16 } else { state.shift / 2 }, ..state };
    for _ in 0..2 {
        if gone < long + STAY {
            return Some((kind.opens.between(far(kind.opens.state), State::DONE, gone), gone));
        }
        gone -= long + STAY;
        if gone < kind.closes.long {
            return Some((kind.closes.between(State::DONE, far(kind.closes.state), gone), ROWS_LONG));
        }
        gone -= kind.closes.long;
        if gone < AWAY {
            return None;
        }
        gone -= AWAY;
    }
    Some((State::DONE, ROWS_LONG))
}
fn menu_into(image: &mut Surface, strip: &Strip, screen: &Rect, (state, run): (State, u64), at: u32, percent: i32) {
    let (width, height) = (screen.width() * 46 / 100, screen.height() * 64 / 100);
    let (start, bar) = (strip.part(strip.places().0, strip.to(6), strip.to(6)), strip.area);
    let origin = ((start.left + start.right) / 2, (start.top + start.bottom) / 2);
    // Am Anfang der Leiste, oder über dem Knopf, wenn der in der Mitte steht
    let middle = strip.look & BAR_DOCK != 0 || strip.look & BAR_ORDER == BAR_MIDDLE;
    let along = |origin: i32, long: i32, from: i32, to: i32| if middle { (origin - long / 2).clamp(from, to - long) } else { from };
    let (left, top, toward) = match strip.look & BAR_SIDE {
        BAR_BOTTOM => (along(origin.0, width, screen.left, screen.right), bar.top - 4 - height, (0, 1)),
        BAR_TOP => (along(origin.0, width, screen.left, screen.right), bar.bottom + 4, (0, -1)),
        BAR_LEFT => (bar.right + 4, along(origin.1, height, screen.top, screen.bottom), (-1, 0)),
        _ => (bar.left - 4 - width, along(origin.1, height, screen.top, screen.bottom), (1, 0)),
    };
    let scale = wallpaper::scale();
    let Some(mut menu) = Surface::scaled(width, height, scale, own(BORDER)) else { return };
    let rows = KINDS.get(at as usize).is_some_and(|kind| kind.rows);
    {
        let canvas = &mut Canvas::new(&mut menu);
        canvas.field(&Rect::new(0, 0, width, height), 6, own(BORDER), own(SURFACE));
        let below = origin.1 >= top + height / 2;
        for i in 0..ROWS {
            let part = if rows { row_part(run, if below { ROWS - 1 - i } else { i }, ROWS) } else { WHOLE };
            // Die Wege sind im Kleinen kürzer, aber nicht so kurz, dass man sie nicht mehr sieht.
            let away = ROW_WAY * 256 / 2 * (WHOLE - part) / WHOLE * if below { 1 } else { -1 };
            let row = (height - 8) * 256 * (2 * i as i32 + 1) / (2 * ROWS as i32) + 4 * 256 + away;
            let right = if i % 2 == 0 { width - 6 } else { width - 6 - width / 5 };
            soft(canvas, [6 * 256, row - 512, right * 256, row + 512], 2, grafik::mix(own(SURFACE), own(0xb9b8c1), (part * 255 / WHOLE) as u32));
        }
    }
    let size = menu.bounds();
    for y in 0..size.bottom {
        for (x, pixel) in (0..).zip(menu.row(y)) {
            *pixel = *pixel & 0xff_ffff | corner(x, y, size.right, size.bottom, scale.size(6)) << 24;
        }
    }
    let place = |place: i32, origin: i32, toward: i32| (i64::from(origin * 256) + i64::from((place - origin) * 256 + toward * state.shift * 16) * i64::from(state.scale) / i64::from(WHOLE)) * i64::from(percent) / 100;
    let [from, to] = [(left, top), (left + width, top + height)].map(|(x, y)| (place(x, origin.0, toward.0) as i32, place(y, origin.1, toward.1) as i32));
    let before: Vec<Color> = if state.circle < WHOLE { (0..image.bounds().bottom).flat_map(|y| image.read(y)).copied().collect() } else { Vec::new() };
    placed(&mut Canvas::new(image), &menu, [from.0, from.1, to.0 - from.0, to.1 - from.1], (state.alpha * 255 / WHOLE) as u32, |color| color);
    if state.circle < WHOLE {
        let far = |origin: i32, from: i32, to: i32| i64::from((origin - from).abs().max((origin - to).abs()));
        let (x, y) = (far(origin.0, left, left + width), far(origin.1, top, top + height));
        let radius = ((x * x + y * y) as u64).isqrt() as i64 * 256 * i64::from(state.circle) / i64::from(WHOLE) * i64::from(percent) / 100;
        let (middle, wide) = ((scale.to(origin.0), scale.to(origin.1)), image.bounds().right as usize);
        for y in 0..image.bounds().bottom {
            for (x, pixel) in (0..).zip(image.row(y)) {
                let (dx, dy) = (i64::from(x - middle.0) * 256 + 128, i64::from(y - middle.1) * 256 + 128);
                let cover = (128 + radius - ((dx * dx + dy * dy) as u64).isqrt() as i64).clamp(0, 255) as u32;
                *pixel = grafik::mix(before[y as usize * wide + x as usize], *pixel, cover);
            }
        }
    }
}

/// Wo der Übergang nach dieser Zeit ist: Bild davon, und seit wie vielen Mikrosekunden die Farbe des Rings wie läuft
fn way(kind: usize, gone: Option<u64>, look: u32) -> (Passage, i64, bool) {
    let pace = passage::pace(look);
    let (opens, locks) = (OPENS * 20 / pace as u64, LOCKS * 20 / pace as u64);
    let run = |open: bool, past: u64| {
        let (mut way, past) = (Passage::still(kind, !open), passage::paced(past, pace));
        way.send(open);
        way.advance(past);
        (way, past, open)
    };
    match gone {
        // In Ruhe steht das Bild da, an dem man die Art am besten erkennt.
        None => run(true, [430, 560, 170, 150, 300][kind] * MILLISECOND * 20 / pace as u64),
        Some(past) if past < AWAY => run(true, 0),
        Some(past) if past < AWAY + opens + STAY => run(true, past - AWAY),
        Some(past) if past < 2 * AWAY + opens + STAY + locks => run(false, past - AWAY - opens - STAY),
        Some(past) => run(true, past - 2 * AWAY - opens - STAY - locks),
    }
}
/// Ein Teil des Bilds mit eigener Deckkraft, einmal auf Schwarz und einmal auf Weiß gezeichnet
fn layer(size: Rect, work: impl Fn(&mut Canvas)) -> Option<Layer> {
    let mut layer = Layer::new(size)?;
    for ground in [0, 0xff_ffff] {
        let mut image = Surface::new(size.right, size.bottom, ground)?;
        image.set_scale(wallpaper::scale());
        work(&mut Canvas::new(&mut image));
        (0..size.bottom).for_each(|y| if ground == 0 { layer.on_black(y, 0, image.read(y)) } else { layer.on_white(y, 0, image.read(y)) });
    }
    Some(layer)
}
/// Vom Sperrbild zum Schreibtisch, mit denselben Verläufen wie im Kernel. `desk` und `lock` sind die beiden Hintergründe.
pub fn unlock(desk: Surface, mut lock: Surface, (width, height): (i32, i32), look: u32, at: u32, gone: Option<u64>) -> Option<Surface> {
    let (all, kind, scale) = (lock.bounds(), at as usize, wallpaper::scale());
    let edge = Rect::new(0, 0, width, height).grown(-5);
    let windows = layer(all, |canvas| {
        window(canvas, &Rect::sized(width * 16 / 100, height * 14 / 100, width * 44 / 100, height * 46 / 100));
        window(canvas, &Rect::sized(width * 44 / 100, height * 28 / 100, width * 40 / 100, height * 42 / 100));
    })?;
    let strip = Strip::new(&edge, look, 10);
    let bar = layer(all, |canvas| strip.draw(canvas, false))?;
    // Ganz ohne Bewegung ist es erst das eine und dann das andere, in Ruhe beides nebeneinander.
    let none = kind >= passage::COUNT;
    let (way, past, opens) = if none { (Passage::still(passage::FADE, gone.is_some_and(|gone| gone / STAY % 2 == 1 || gone > 2 * STAY)), 0, true) } else { way(kind, gone, look) };
    let view = way.view();
    let soft = Soft::new(&lock)?;
    let light = grafik::is_light(&lock, &all);
    for y in 0..all.bottom {
        lock.row(y).iter_mut().for_each(|pixel| *pixel = grafik::mix(*pixel, if light { 0xff_ffff } else { 0x0a0b20 }, 90));
    }
    let radius = all.bottom * 34 / 100;
    let mut ring = GlassRing { center: (all.right * 66 / 100, all.bottom * 54 / 100), radius, thick: GlassRing::THICK, arc: passage::Arc::REST };
    let turn = if opens { Some(Turn::leaves(0, kind, 20)) } else { Turn::locks(kind, 20) };
    if let Some(turn) = turn.filter(|_| !none) {
        ring.arc = turn.arc(past);
    }
    let start = scale.rect(&strip.part(strip.places().0, strip.to(6), strip.to(6)));
    let far = |place: i32, size: i32| i64::from(place.max(size - place));
    let (x, y) = (far(ring.center.0, all.right), far(ring.center.1, all.bottom));
    let flight = way.ring(&ring, (((start.left + start.right) / 2, (start.top + start.bottom) / 2), start.width() / 2), ((x * x + y * y) as u64).isqrt() as i64 * 125 / 100);
    let front = |image: &mut Surface, pieces: &[(u32, i64); 4]| {
        let canvas = &mut Canvas::new(image);
        ring.draw_at(canvas, &soft, light, flight.alpha, flight.center, flight.radius);
        let ink = if light { INK } else { 0xff_ffff };
        let left = width * 14 / 100;
        let mut piece = |which: usize, area: Rect, radius: i32, color: Color| {
            let (alpha, lift) = pieces[which];
            let mut path = Path::default();
            path.rounded(scale.rect(&area.moved(0, -((lift * i64::from(height) / 540) >> 16) as i32)), scale.size(radius), scale.size(radius));
            let mut canvas = canvas.real();
            let mut mask = path.fill(&canvas.visible());
            mask.cover.iter_mut().for_each(|cover| *cover = (u32::from(*cover) * alpha / 255) as u8);
            canvas.mask(&mask, 0, 0, color);
        };
        piece(passage::CLOCK, Rect::sized(left, height * 16 / 100, 26, 5), 2, ink);
        piece(passage::FACE, Rect::sized(left, height * 40 / 100, 14, 14), 7, tint().map_or(ACCENT, |tint| grafik::accent(Some(tint))));
        piece(passage::FACE, Rect::sized(left + 18, height * 40 / 100 + 5, 24, 4), 2, ink);
        piece(passage::FIELD, Rect::sized(left, height * 40 / 100 + 19, 46, 9), 3, 0xff_ffff);
        piece(passage::LIST, Rect::sized(left, height * 40 / 100 + 33, 28, 3), 1, ink);
    };
    let up = ((i64::from(all.bottom) * view.up + ONE / 2) >> 16) as i32;
    let slides = way.kind() == passage::SLIDE && !none;
    if slides || none {
        front(&mut lock, &[(255, 0); 4]);
    }
    let mut image = Surface::scaled(width, height, scale, 0)?;
    let hole = way.has_hole().then_some(flight);
    let within = |y: i32| match hole {
        _ if none && gone.is_none() => (all.right / 2, all.right),
        None => (0, all.right),
        Some(hole) => {
            let down = i64::from(y) * 256 + 128 - hole.center.1;
            let half = ((hole.radius * hole.radius - down * down).max(0) as u64).isqrt() as i64;
            (((hole.center.0 - half + 128) >> 8).max(0) as i32, ((hole.center.0 + half + 128) >> 8).min(all.right.into()) as i32)
        }
    };
    let back = if none && gone.is_none() { 255 } else { view.back };
    let first = if slides { all.bottom - up } else { 0 };
    for y in 0..all.bottom {
        let row = image.row(y);
        if y < first {
            row.copy_from_slice(lock.read(y + up));
            continue;
        }
        row.copy_from_slice(if slides { desk.read(y) } else { lock.read(y) });
        let (left, right) = within(y);
        if left < right {
            let part = left as usize..right as usize;
            row[part.clone()].iter_mut().zip(&desk.read(y)[part]).for_each(|(pixel, &new)| *pixel = grafik::mix(*pixel, new, back));
        }
    }
    {
        let canvas = &mut Canvas::new(&mut image);
        let canvas = &mut canvas.real();
        let canvas = &mut canvas.clipped(&Rect { top: first, ..all });
        let sized = |away: i64| away * i64::from(all.bottom) / 540;
        let center = (all.right / 2, all.bottom / 2);
        windows.draw(canvas, &all, &Placed { center, scale: view.windows.scale, shift: (0, sized(view.windows.away)), alpha: if back == 255 { view.windows.alpha } else { view.windows.alpha * back / 255 } }, within);
        let away = sized(view.bar.away);
        let shift = match look & BAR_SIDE {
            BAR_BOTTOM => (0, away),
            BAR_TOP => (0, -away),
            BAR_LEFT => (-away, 0),
            _ => (away, 0),
        };
        bar.draw(canvas, &all, &Placed { center, scale: ONE, shift, alpha: back }, within);
    }
    if !slides && !none {
        front(&mut image, &view.pieces);
    }
    Some(image)
}
/// Fläche aus Glas, Milchglas oder ganz dicht, wie Leiste und Dock sie mit `look` haben. Dahinter liegt, was schon im Bild ist.
pub fn pane(image: &mut Surface, area: &Rect, radius: i32, look: u32) -> Inks {
    let (all, scale) = (image.bounds(), wallpaper::scale());
    let ground: Vec<Color> = (0..all.bottom).flat_map(|y| image.read(y)).copied().collect();
    let at = |x: i32, y: i32| ground[(y * all.right + x) as usize];
    let (real, radius, thin) = (scale.rect(area), scale.size(radius), scale.line(1));
    if look & BAR_GLASS != 0 {
        if let Some(mut back) = Backdrop::new(all, scale, if look & BAR_DOCK != 0 { Glass::Dock } else { Glass::Bar }) {
            back.fill(|y, first, row| row.iter_mut().zip(first..).for_each(|(pixel, x)| *pixel = at(x, y)));
            let light = back.is_light(&real, None);
            let mut canvas = Canvas::new(image);
            pane::shadow(&mut canvas, &real, radius, scale, 255);
            back.draw(&mut canvas, &real, radius, light, &[(real.grown(-scale.size(8)), scale.size(8), (radius - scale.size(8)).max(0))]);
            return Inks::glass(light);
        }
    }
    for (area, radius, white) in [(real, radius, 240), (real.grown(-thin), radius - thin, if look & BAR_SOLID != 0 { 255 } else { 190 })] {
        let mut path = Path::default();
        path.rounded(area, radius, radius);
        let mask = path.fill(&all);
        for y in mask.bounds.top..mask.bounds.bottom {
            for (x, &cover) in (mask.bounds.left..).zip(mask.row(y)) {
                let pixel = &mut image.row(y)[x as usize];
                *pixel = grafik::mix(*pixel, grafik::mix(at(x, y), 0xffffff, white), cover.into());
            }
        }
    }
    Inks::MILK
}
/// Netz und Uhr auf einer solchen Fläche, rechts in `area`. In der niedrigen Leiste stehen Datum und Uhrzeit nebeneinander, dann ist sie so lang wie nötig.
pub fn clock(image: &mut Surface, area: &Rect, look: u32) {
    let (flat, seconds) = (bar_is_flat(look), (look & BAR_SECONDS != 0).then_some(5));
    let mut lines = alloc::vec![(time(look & BAR_TWELVE != 0, 20, 47, seconds), 13, false)];
    if look & BAR_NO_DATE == 0 {
        lines.push(("24.12.2026".into(), if flat { 13 } else { 11 }, true));
    }
    let widths = lines.iter().map(|line| NORMAL.width(&line.0, line.1));
    let long = if flat { widths.sum::<i32>() + 12 * (lines.len() as i32 - 1) } else { widths.max().unwrap_or(0) };
    let area = if flat { Rect { left: area.right - long - 50, top: area.top + 4, bottom: area.bottom - 4, ..*area } } else { *area };
    let inks = pane(image, &area, if flat { 11 } else { 13 }, look);
    let (canvas, cache) = (&mut Canvas::new(image), &mut TextCache::new());
    let high = |line: &(String, i32, bool)| NORMAL.line(line.1);
    let (mut right, mut top) = (area.right - 12, area.top + (area.height() - if flat { high(&lines[0]) } else { lines.iter().map(high).sum() }) / 2);
    for (text, size, second) in &lines {
        let left = right - NORMAL.width(text, *size);
        canvas.text(cache, &NORMAL, *size, left, top, text, if *second { inks.second } else { inks.ink });
        if flat { right = left - 12 } else { top += NORMAL.line(*size) }
    }
    sign::network(canvas, area.right - 12 - long - 12 - 14, area.top + (area.height() - 14) / 2, 14, inks.ink);
}

/// Vier Zeichen nebeneinander, jedes in seiner Farbe oder alle in der einen
pub fn badges(image: &mut Surface, (width, height): (i32, i32), single: Option<Color>) {
    const SIDE: i32 = 26;
    let canvas = &mut Canvas::new(image);
    let left = (width - 4 * SIDE - 3 * 10) / 2;
    for (i, page) in (0..).zip([LOOK, ACCOUNT, CLOCK, NETWORK]) {
        let area = Rect::sized(left + i * (SIDE + 10), (height - SIDE) / 2, SIDE, SIDE);
        canvas.rounded(&area, 8, single.map_or(PAGES[page].1, grafik::readable));
        canvas.rounded(&area.grown(-8), 5, 0xffffff);
    }
}

impl App {
    /// Was eine Zeile oder ein Feld vorführt, und wie lange das schon läuft
    pub fn playing(&self, action: crate::Action) -> Option<u64> {
        let play = self.play.as_ref().filter(|play| play.0 == action && crate::taskbar::look() & BAR_CALM == 0);
        play.map(|play| (unsafe { client::kernel32::GetTickCount64() } - play.1) * MILLISECOND)
    }
}
