// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet, was es zu sehen gibt: neben der Liste klein, nach der Leertaste groß. Beide zeigen dasselbe.
use crate::{doc::{Align, Doc, Drawn, Picture, Sheet, NONE}, page::{self, Op, Set}};
use alloc::{format, string::{String, ToString}, vec::Vec};
use grafik::{glowing, is_dark, mix, plate::{plate, Shadow}, readable, theme::*, tone, Canvas, Color, Font, Rect, Scale, Surface, TextCache, BOLD, CONSOLE, NORMAL};
use schreibblatt::page::{Op as Mark, Page as Marks, LINK};

/// Höhe der Auswahl am unteren Rand
const CHIPS: i32 = 34;
const GAP: i32 = 14;
/// So viele fertig gezeichnete Seiten bleiben liegen.
const KEPT: usize = 6;
/// Farbe von Tabellen
pub const TABLE: Color = 0x1c8150;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    /// Markdown fertig oder als Text
    Plain(bool),
    Sheet(usize),
}
/// Wie das Fenster dazu geformt sein sollte
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    Usual,
    Tall,
    Wide,
    /// Genau dieses Verhältnis
    Exact(i32, i32),
}
enum Kind {
    Text(Vec<String>),
    Marks(String, Marks),
    Pages(Pages),
    Sheets(Vec<Sheet>),
    Drawn(Ready),
    Picture(Picture),
}
struct Pages {
    set: Set,
    pictures: Vec<Picture>,
    slides: bool,
    /// Seite, Größe in Prozent und das fertige Bild, das älteste vorn
    ready: Vec<(usize, i32, Surface)>,
}
/// Fertige Seiten, dazu die zuletzt gezeigten in der gezeigten Größe: Seite, Breite, Höhe und Punkte, die älteste vorn
struct Ready {
    drawn: Drawn,
    kept: Vec<(usize, i32, i32, Vec<Color>)>,
}
pub struct View {
    kind: Kind,
    plain: bool,
    sheet: usize,
    scroll: (i32, i32),
    /// Wie weit man rollen kann und wie viel zu sehen ist, vom letzten Zeichnen
    limit: (i32, i32),
    room: i32,
    /// Wo man zuletzt klicken konnte
    pub hits: Vec<(Rect, Act)>,
}
impl View {
    fn new(kind: Kind) -> Self {
        View { kind, plain: false, sheet: 0, scroll: (0, 0), limit: (0, 0), room: 0, hits: Vec::new() }
    }
    pub fn text(text: &str) -> Self {
        Self::new(Kind::Text(text.lines().map(|line| line.replace('\t', "    ")).collect()))
    }
    pub fn markdown(text: String) -> Self {
        Self::new(Kind::Marks(text, Marks::default()))
    }
    /// Punkte in 0xRRGGBB oder mit Durchsichtigkeit darüber
    pub fn picture(picture: Picture) -> Self {
        Self::new(Kind::Picture(picture))
    }
    pub fn doc(doc: Doc) -> Self {
        Self::new(match doc {
            Doc::Pages(mut doc) => {
                let set = page::set(&doc);
                Kind::Pages(Pages { set, slides: doc.slides, pictures: core::mem::take(&mut doc.pictures), ready: Vec::new() })
            }
            Doc::Sheets(sheets) => Kind::Sheets(sheets),
            Doc::Drawn(drawn) => Kind::Drawn(Ready { drawn, kept: Vec::new() }),
        })
    }
    /// `2 Seiten`, `3 Blätter`, wenn es mehr als eins gibt
    pub fn count(&self) -> Option<String> {
        match &self.kind {
            Kind::Pages(pages) if pages.set.pages.len() > 1 => Some(format!("{}{} {}", if pages.set.cut { "Mehr als " } else { "" }, pages.set.pages.len(), if pages.slides { "Folien" } else { "Seiten" })),
            Kind::Drawn(ready) if ready.drawn.count > 1 => Some(format!("{} Seiten", ready.drawn.count)),
            Kind::Sheets(sheets) if sheets.len() > 1 => Some(format!("{} Blätter", sheets.len())),
            _ => None,
        }
    }
    pub fn shape(&self) -> Shape {
        match &self.kind {
            Kind::Pages(pages) if pages.set.size.0 < pages.set.size.1 => Shape::Tall,
            Kind::Drawn(ready) if ready.drawn.pages[0].width < ready.drawn.pages[0].height => Shape::Tall,
            Kind::Pages(_) | Kind::Sheets(_) | Kind::Drawn(_) => Shape::Wide,
            Kind::Picture(picture) => Shape::Exact(picture.width, picture.height),
            _ => Shape::Usual,
        }
    }
    /// Dreht ein Bild um ein Viertel nach rechts, nur für die Ansicht.
    pub fn turn_picture(&mut self) {
        if let Kind::Picture(Picture { width, height, pixels }) = &mut self.kind {
            let (wide, high) = (*width as usize, *height as usize);
            if pixels.len() == wide * high {
                *pixels = (0..wide).flat_map(|x| (0..high).rev().map(move |y| y * wide + x)).map(|at| pixels[at]).collect();
                (*width, *height) = (*height, *width);
            }
        }
    }
    pub fn is_picture(&self) -> bool {
        matches!(self.kind, Kind::Picture(_))
    }
    pub fn act(&mut self, act: Act) {
        match act {
            Act::Plain(plain) => self.plain = plain,
            Act::Sheet(at) => self.sheet = at,
        }
        self.scroll = (0, 0);
    }
    /// `false`, wenn es nicht weiter geht
    pub fn roll(&mut self, across: i32, down: i32) -> bool {
        let new = ((self.scroll.0 + across).clamp(0, self.limit.0.max(0)), (self.scroll.1 + down).clamp(0, self.limit.1.max(0)));
        core::mem::replace(&mut self.scroll, new) != new
    }
    /// Eine Seite weiter oder zurück, bei Folien genau eine
    pub fn turn(&mut self, forward: bool) -> bool {
        self.roll(0, if forward { self.room * 9 / 10 } else { -self.room * 9 / 10 })
    }
    pub fn end(&mut self, last: bool) -> bool {
        self.roll(0, if last { i32::MAX / 2 } else { i32::MIN / 2 })
    }
    /// `back` ist die Fläche darunter. Liefert, wo man klicken kann.
    pub fn draw(&mut self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, big: bool) -> Vec<(Rect, Act)> {
        let mut canvas = canvas.clipped(area);
        let canvas = &mut canvas;
        let mut chips: Vec<(String, Act, bool)> = Vec::new();
        let mut color = 0x1f6fc2;
        let mut left = false;
        self.room = area.height();
        match &mut self.kind {
            Kind::Text(lines) => {
                canvas.fill(area, tone(SURFACE));
                self.limit = lines_in(canvas, cache, area, lines.iter().map(String::as_str), lines.len(), self.scroll, big);
            }
            Kind::Marks(text, marks) => {
                canvas.fill(area, tone(SURFACE));
                chips.extend([("Fertig".to_string(), Act::Plain(false), !self.plain), ("Text".to_string(), Act::Plain(true), self.plain)]);
                if self.plain {
                    self.limit = lines_in(canvas, cache, area, text.lines(), text.lines().count(), self.scroll, big);
                } else {
                    let edge = if big { 70.min(area.width() / 10) } else { 16 };
                    marks.set(1, (area.width() - 2 * edge).max(40), || text.clone());
                    self.limit = (0, (marks.height + 2 * edge.min(24) + CHIPS - area.height()).max(0));
                    self.scroll.1 = self.scroll.1.min(self.limit.1);
                    self.scroll.0 = 0;
                    draw_marks(canvas, cache, marks, (area.left + edge, area.top + edge.min(24) - self.scroll.1), area);
                }
            }
            Kind::Pages(pages) => {
                canvas.fill(area, mix(tone(FRAME), if is_dark() { 0 } else { 0x8a8a94 }, 40));
                let at = pages.draw(canvas, cache, area, &mut self.scroll, &mut self.limit, big);
                draw_count(canvas, area, cache, at, pages.set.pages.len());
            }
            Kind::Drawn(ready) => {
                canvas.fill(area, mix(tone(FRAME), if is_dark() { 0 } else { 0x8a8a94 }, 40));
                let at = ready.draw(canvas, cache, area, &mut self.scroll, &mut self.limit, big);
                draw_count(canvas, area, cache, at, ready.drawn.count as usize);
            }
            Kind::Sheets(sheets) => {
                self.sheet = self.sheet.min(sheets.len() - 1);
                if sheets.len() > 1 {
                    chips.extend(sheets.iter().enumerate().map(|(at, sheet)| (sheet.name.chars().take(24).collect(), Act::Sheet(at), at == self.sheet)));
                }
                draw_sheet(canvas, cache, &sheets[self.sheet], area, &mut self.scroll, &mut self.limit, big);
                (color, left) = (TABLE, true);
            }
            Kind::Picture(picture) => {
                canvas.fill(area, tone(CANVAS));
                self.limit = (0, 0);
                let (wide, high) = (i64::from(picture.width.max(1)), i64::from(picture.height.max(1)));
                let scale = canvas.scale();
                // Kleine Bilder bleiben so groß, wie sie sind.
                let (most, down) = (i64::from(area.width()).min(i64::from(scale.covering(picture.width))), i64::from(area.height()).min(i64::from(scale.covering(picture.height))));
                let (width, height) = if most * high > down * wide { (down * wide / high, down) } else { (most, most * high / wide) };
                let (width, height) = (width.max(1) as i32, height.max(1) as i32);
                blend(canvas, picture, &Rect::sized(area.left + (area.width() - width) / 2, area.top + (area.height() - height) / 2, width, height));
            }
        }
        self.hits = draw_chips(canvas, cache, area, &chips, left, color);
        self.hits.clone()
    }
}
/// `2 von 5` unten rechts
fn draw_count(canvas: &mut Canvas, area: &Rect, cache: &mut TextCache, at: usize, count: usize) {
    if count > 1 {
        let text = format!("{} von {count}", at + 1);
        let wide = NORMAL.width(&text, 12) + 20;
        let chip = Rect::sized(area.right - wide - 8, area.bottom - 32, wide, 24);
        plate(canvas, &chip, 12, (0x1b1a1f, 170), (0, 0), None);
        canvas.text(cache, &NORMAL, 12, chip.left + 10, chip.top + (24 - NORMAL.line(12)) / 2, &text, WHITE);
    }
}
/// Das Blatt unter einer Seite
fn sheet_of_paper(canvas: &mut Canvas, place: &Rect) {
    plate(canvas, place, 2, (0xffffff, 255), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 110 } else { 50 }, blur: 7, down: 2 }));
}
impl Ready {
    /// Liefert, welche Seite gerade die Mitte füllt.
    fn draw(&mut self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, scroll: &mut (i32, i32), limit: &mut (i32, i32), big: bool) -> usize {
        const NOTE: i32 = 44;
        let edge = if big { 24 } else { 12 };
        let (pages, count) = (&self.drawn.pages, self.drawn.count as usize);
        let widest = i64::from(pages.iter().map(|page| page.width).max().unwrap_or(1).max(1));
        let room = i64::from((area.width() - 2 * edge).max(20));
        let size = |own: i32| (i64::from(own) * room / widest).max(1) as i32;
        let rest = if pages.len() < count { NOTE } else { 0 };
        let all: i32 = pages.iter().map(|page| size(page.height) + GAP).sum();
        *limit = (0, (all - GAP + rest + 2 * edge - area.height()).max(0));
        *scroll = (0, scroll.1.min(limit.1));
        let scale = canvas.scale();
        let (mut top, mut middle) = (area.top + edge - scroll.1, 0);
        for (at, page) in pages.iter().enumerate() {
            let (width, height) = (size(page.width), size(page.height));
            let place = Rect::sized(area.left + (area.width() - width) / 2, top, width, height);
            if place.top <= (area.top + area.bottom) / 2 {
                middle = at;
            }
            top = place.bottom + GAP;
            if place.bottom + 10 < area.top || place.top - 10 > area.bottom {
                continue;
            }
            sheet_of_paper(canvas, &place);
            let real = scale.rect(&place);
            let (wide, high) = (real.width().max(1), scale.to(height).max(1));
            let pixels = match self.kept.iter().position(|one| (one.0, one.1, one.2) == (at, wide, high)) {
                Some(found) => self.kept.remove(found).3,
                None => {
                    // Dieselbe Seite in anderer Größe braucht niemand mehr.
                    self.kept.retain(|one| one.0 != at);
                    grafik::cover(&grafik::png::Picture { width: page.width, height: page.height, pixels: page.pixels.clone() }, wide, high)
                }
            };
            canvas.rows(&place, |y, first, row| {
                let from = ((y - real.top).clamp(0, high - 1) * wide + (first - real.left).max(0)) as usize;
                if let Some(line) = pixels.get(from..from + row.len()) {
                    row.copy_from_slice(line);
                }
            });
            self.kept.push((at, wide, high, pixels));
            if self.kept.len() > KEPT {
                self.kept.remove(0);
            }
        }
        if rest > 0 && top < area.bottom {
            let text = if big { format!("Die Vorschau zeigt die ersten {} Seiten.", pages.len()) } else { format!("Ab Seite {} bitte öffnen", pages.len() + 1) };
            let text = if pages.len() == 1 { "Die Vorschau zeigt nur die erste Seite.".to_string() } else { text };
            let size = if big { 13 } else { 11 };
            canvas.text(cache, &NORMAL, size, area.left + (area.width() - NORMAL.width(&text, size)) / 2, top + 6, &text, tone(MUTED));
        }
        middle
    }
}
/// Rundet die Ecken einer Fläche ab. `back` ist die Farbe dahinter in dieser Höhe, in echten Punkten.
pub fn round_corners(canvas: &mut Canvas, area: &Rect, radius: i32, back: impl Fn(i32) -> Color) {
    let real = canvas.scale().rect(area);
    let side = canvas.scale().size(radius).max(1);
    for (top, down) in [(area.top, false), (area.bottom - radius, true)] {
        for (left, across) in [(area.left, false), (area.right - radius, true)] {
            canvas.rows(&Rect::sized(left, top, radius, radius), |y, first, row| {
                let far = |at: i32, start: i32, end: i32, last: bool| i64::from(side * 256 - (if last { end - 1 - at } else { at - start }) * 256 - 128).max(0);
                let v = far(y, real.top, real.bottom, down);
                for (x, pixel) in (first..).zip(row.iter_mut()) {
                    let h = far(x, real.left, real.right, across);
                    let over = ((h * h + v * v).isqrt() as i32 - side * 256 + 128).clamp(0, 255) as u32;
                    *pixel = mix(*pixel, back(y), over);
                }
            });
        }
    }
}
/// Weißer, runder Streifen mit einer Auswahl darin
fn draw_chips(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, chips: &[(String, Act, bool)], left: bool, color: Color) -> Vec<(Rect, Act)> {
    if chips.is_empty() {
        return Vec::new();
    }
    let widths: Vec<i32> = chips.iter().map(|chip| BOLD.width(&chip.0, 12) + 22).collect();
    // Passen nicht alle hinein, ist der gewählte immer dabei.
    let most = area.width() - 24;
    let chosen = chips.iter().position(|chip| chip.2).unwrap_or(0);
    let mut first = 0;
    while first < chosen && widths[first..=chosen].iter().sum::<i32>() > most * 2 / 3 && widths[first..].iter().sum::<i32>() > most {
        first += 1;
    }
    let mut all = 0;
    let shown = widths[first..].iter().take_while(|&&wide| { all += wide; all <= most }).count().max(1);
    let wide = widths[first..first + shown].iter().sum::<i32>() + 6;
    let strip = Rect::sized(if left { area.left + 8 } else { area.right - wide - 8 }, area.bottom - CHIPS - 4, wide, 30);
    plate(canvas, &strip, 9, (tone(if is_dark() { ELEVATED } else { SURFACE }), 245), (0, 0), Some(Shadow { color: 0x1b1a1f, alpha: if is_dark() { 90 } else { 46 }, blur: 8, down: 2 }));
    let mut out = Vec::new();
    let mut x = strip.left + 3;
    for ((text, act, on), wide) in chips.iter().zip(&widths).skip(first).take(shown) {
        let chip = Rect::sized(x, strip.top + 3, *wide, 24);
        if *on {
            canvas.rounded(&chip, 7, color);
        }
        let font: &'static Font = if *on { &BOLD } else { &NORMAL };
        canvas.text(cache, font, 12, chip.left + (wide - font.width(text, 12)) / 2, chip.top + (24 - font.line(12)) / 2, text, if *on { WHITE } else { tone(INK) });
        out.push((chip, *act));
        x += wide;
    }
    out
}
/// Text Zeile für Zeile. Liefert, wie weit man rollen kann.
fn lines_in<'a>(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, lines: impl Iterator<Item = &'a str>, count: usize, scroll: (i32, i32), big: bool) -> (i32, i32) {
    let (size, high, edge) = if big { (14, 21, 24) } else { (11, 17, 12) };
    let inside = area.grown(-edge / 2);
    let mut canvas = canvas.clipped(&inside);
    let first = scroll.1 / high;
    let step = CONSOLE.advance('x', size).max(1);
    let fits = ((area.width() - 2 * edge) / step).max(1);
    let mut longest = 0;
    for (at, line) in lines.enumerate() {
        let length = line.chars().take(4000).count() as i32;
        longest = longest.max(length);
        let y = area.top + edge + at as i32 * high - scroll.1;
        if (at as i32) < first - 1 || y > area.bottom {
            continue;
        }
        let from = scroll.0 / step;
        let text: String = line.chars().skip(from as usize).take(fits as usize + 3).collect();
        canvas.text(cache, &CONSOLE, size, area.left + edge, y, &text, tone(INK));
    }
    (((longest - fits) * step).max(0), (count as i32 * high + 2 * edge + CHIPS - area.height()).max(0))
}
fn slanted(canvas: &mut Canvas, cache: &mut TextCache, font: &'static Font, size: i32, x: i32, y: i32, text: &str, color: Color) {
    let scale = canvas.scale();
    let (big, base) = (scale.size(size), scale.to(y + font.ascent(size)));
    let mut real = canvas.real();
    font.spread(scale, x, text.chars().map(|c| (c, font.advance(c, size))), |c, x| real.mask(&cache.glyph(font, big, true, c).mask, x, base, color));
}
fn draw_marks(canvas: &mut Canvas, cache: &mut TextCache, page: &Marks, (left, top): (i32, i32), area: &Rect) {
    let link_color = if is_dark() { glowing(readable(0x1f6fc2)) } else { 0x1f6fc2 };
    let seen = |y: i32, high: i32| y + high > area.top && y < area.bottom;
    let ink = |color: Color| if color == LINK { link_color } else { tone(color) };
    for op in &page.ops {
        match op {
            Mark::Plate { area, radius, color } => if seen(area.top + top, area.height()) {
                canvas.rounded(&area.moved(left, top), *radius, ink(*color));
            },
            Mark::Word { x, y, font, size, text, slant, strike, link, color } => {
                let (x, y, high) = (x + left, y + top, font.line(*size));
                if !seen(y, high) {
                    continue;
                }
                let color = ink(*color);
                if *slant { slanted(canvas, cache, font, *size, x, y, text, color) } else { _ = canvas.text(cache, font, *size, x, y, text, color) }
                let wide = font.width(text, *size);
                if *strike {
                    canvas.fill(&Rect::sized(x, y + high * 11 / 20, wide, 1), color);
                }
                if link.is_some() {
                    canvas.fill(&Rect::sized(x, y + font.ascent(*size) + 2, wide, 1), color);
                }
            }
            Mark::Check { x, y, on, .. } => {
                let place = Rect::sized(x + left, y + top, 18, 18);
                if seen(place.top, 18) {
                    if *on {
                        canvas.rounded(&place, 5, link_color);
                        tick(canvas, &place);
                    } else {
                        canvas.field(&place, 5, tone(CONTROL), tone(SURFACE));
                    }
                }
            }
            // Bilder darin liegen in anderen Dateien, und die bekommt der Prozess nicht, der hier liest.
            Mark::Picture { x, y, .. } => {
                let place = Rect::sized(x + left, y + top + 2, 16, 13);
                if seen(place.top, 13) {
                    canvas.field(&place, 3, link_color, tone(ELEVATED));
                    canvas.dot((place.left + 5, place.top + 5), 1, link_color, 255);
                }
            }
        }
    }
}
fn tick(canvas: &mut Canvas, place: &Rect) {
    use grafik::sign::{drawn, Stroke};
    drawn(canvas, &[Stroke::Line(&[(58, 104), (88, 134), (144, 70)])], place.left, place.top, 18, WHITE, 20);
}
/// Streckt ein Bild auf `area` und mischt es mit dem, was dort schon ist.
fn blend(canvas: &mut Canvas, picture: &Picture, area: &Rect) {
    let real = canvas.scale().rect(area);
    let (wide, high) = (i64::from(real.width().max(1)), i64::from(real.height().max(1)));
    let (own_wide, own_high) = (i64::from(picture.width), i64::from(picture.height));
    if own_wide * own_high == 0 || picture.pixels.len() as i64 != own_wide * own_high {
        return;
    }
    let start = canvas.scale().rect(area);
    canvas.rows(area, |y, first, row| {
        let y = i64::from(y - start.top);
        let rows = y * own_high / high..((y + 1) * own_high / high).max(y * own_high / high + 1).min(own_high);
        for (at, pixel) in row.iter_mut().enumerate() {
            let x = i64::from(first - start.left) + at as i64;
            let columns = x * own_wide / wide..((x + 1) * own_wide / wide).max(x * own_wide / wide + 1).min(own_wide);
            // Beim Verkleinern das Mittel. Mehr als acht Punkte je Richtung sieht niemand.
            let (mut sums, mut clear, mut count) = ([0u32; 3], 0u32, 0u32);
            let step = |range: &core::ops::Range<i64>| ((range.end - range.start + 7) / 8).max(1) as usize;
            for row in rows.clone().step_by(step(&rows)) {
                for column in columns.clone().step_by(step(&columns)) {
                    let Some(&one) = picture.pixels.get((row * own_wide + column) as usize) else { continue };
                    let solid = one >> 24;
                    clear += solid;
                    count += 1;
                    (0..3).for_each(|part| sums[part] += (one >> (8 * part) & 255) * solid);
                }
            }
            if clear > 0 {
                let color = (0..3).fold(0, |all, part| all | (sums[part] / clear) << (8 * part));
                *pixel = mix(*pixel, color, clear / count);
            }
        }
    });
}
impl Pages {
    /// Liefert, welche Seite gerade die Mitte füllt.
    fn draw(&mut self, canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, scroll: &mut (i32, i32), limit: &mut (i32, i32), big: bool) -> usize {
        let edge = if big { 24 } else { 12 };
        let (wide, high) = self.set.size;
        // Eine Folie soll ganz zu sehen sein, eine Seite füllt die Breite.
        let mut width = (area.width() - 2 * edge).max(20);
        if self.slides && big {
            width = width.min(((area.height() - 2 * edge).max(20) as i64 * i64::from(wide) / i64::from(high)) as i32);
        }
        let scale = canvas.scale();
        let percent = (i64::from(scale.to(width)) * 100 / i64::from(wide)).clamp(5, 300) as i32;
        let own = Scale::small(percent);
        let (width, height) = (scale.covering(own.to(wide)), scale.covering(own.to(high)));
        let count = self.set.pages.len() as i32;
        *limit = (0, (count * (height + GAP) - GAP + 2 * edge - area.height()).max(0));
        *scroll = (0, scroll.1.min(limit.1));
        let left = area.left + (area.width() - width) / 2;
        for at in 0..count {
            let place = Rect::sized(left, area.top + edge + at * (height + GAP) - scroll.1, width, height);
            if place.bottom + 10 < area.top || place.top - 10 > area.bottom {
                continue;
            }
            sheet_of_paper(canvas, &place);
            let found = self.ready.iter().position(|one| one.0 == at as usize && one.1 == percent);
            let image = match found {
                Some(found) => self.ready.remove(found).2,
                None => {
                    let Some(image) = draw_page(&self.set, &self.pictures, at as usize, own, cache) else { continue };
                    image
                }
            };
            let (corner, bounds) = (scale.rect(&place), image.bounds());
            canvas.rows(&place, |y, first, row| {
                let (y, x) = (y - corner.top, first - corner.left);
                if y < bounds.bottom && x >= 0 {
                    let end = (x + row.len() as i32).min(bounds.right);
                    if x < end {
                        row[..(end - x) as usize].copy_from_slice(image.span(y, x, end));
                    }
                }
            });
            self.ready.push((at as usize, percent, image));
            if self.ready.len() > KEPT {
                self.ready.remove(0);
            }
        }
        ((scroll.1 + area.height() / 2 - edge) / (height + GAP)).clamp(0, count - 1) as usize
    }
}
fn draw_page(set: &Set, pictures: &[Picture], at: usize, scale: Scale, cache: &mut TextCache) -> Option<Surface> {
    let mut image = Surface::scaled(set.size.0, set.size.1, scale, 0xffffff)?;
    let mut canvas = Canvas::new(&mut image);
    for op in set.pages.get(at)? {
        match op {
            Op::Fill { area, color } => {
                // Eine dünne Linie bleibt auch verkleinert zu sehen.
                let mut area = *area;
                for _ in 0..20 {
                    let real = scale.rect(&area);
                    area.right += i32::from(real.width() == 0);
                    area.bottom += i32::from(real.height() == 0);
                }
                canvas.fill(&area, *color);
            }
            Op::Picture { area, at } => if let Some(picture) = pictures.get(*at as usize) {
                blend(&mut canvas, picture, area);
            },
            // Winzige Schrift wird ein Strich, so sieht man noch, wo etwas steht.
            Op::Word { x, y, font, size, text, color, .. } if scale.size(*size) < 3 => canvas.blend(&Rect::sized(*x, y + size / 2, font.width(text, *size), (size / 4).max(1)), *color, 110),
            Op::Word { x, y, font, size, slant: true, text, color } => slanted(&mut canvas, cache, font, *size, *x, *y, text, *color),
            Op::Word { x, y, font, size, text, color, .. } => _ = canvas.text(cache, font, *size, *x, *y, text, *color),
        }
    }
    Some(image)
}
/// `A`, `Z`, `AA`
pub fn column_name(mut at: u32) -> String {
    let mut out = Vec::new();
    loop {
        out.push((b'A' + (at % 26) as u8) as char);
        if at < 26 {
            break;
        }
        at = at / 26 - 1;
    }
    out.iter().rev().collect()
}
fn draw_sheet(canvas: &mut Canvas, cache: &mut TextCache, sheet: &Sheet, area: &Rect, scroll: &mut (i32, i32), limit: &mut (i32, i32), big: bool) {
    let (size, high, part) = if big { (13, 26, 100) } else { (11, 22, 82) };
    let columns = sheet.rows.iter().filter_map(|row| row.cells.last()).map(|cell| cell.column + cell.span.max(1)).max().unwrap_or(0).min(400);
    // Fehlt die Breite, entscheidet der Inhalt der ersten Zeilen.
    let mut widths: Vec<i32> = (0..columns).map(|_| -1).collect();
    for &(at, wide) in &sheet.widths {
        if let Some(own) = widths.get_mut(at as usize) {
            *own = wide * part / 100;
        }
    }
    let mut natural: Vec<i32> = widths.iter().map(|_| if big { 64 } else { 40 }).collect();
    for cell in sheet.rows.iter().take(200).flat_map(|row| &row.cells).filter(|cell| cell.span <= 1) {
        if let Some(own) = natural.get_mut(cell.column as usize) {
            let font: &Font = if cell.bold { &BOLD } else { &NORMAL };
            *own = (*own).max(font.width(cell.text.lines().next().unwrap_or(""), size) + 20).min(if big { 360 } else { 190 });
        }
    }
    widths.iter_mut().zip(&natural).filter(|one| *one.0 < 0).for_each(|(own, natural)| *own = *natural);
    let last = sheet.rows.last().map_or(0, |row| row.number + 1);
    let head = NORMAL.width(&last.max(99).to_string(), size) + 14;
    let all: i32 = widths.iter().sum();
    *limit = ((all + head - area.width()).max(0), (((last as i32 + 2) * high).max(0) + CHIPS - area.height()).max(0));
    *scroll = (scroll.0.min(limit.0), scroll.1.min(limit.1));
    // Hinter der letzten Spalte geht es leer weiter bis zum Rand.
    let mut at = area.left + head - scroll.0;
    let mut edges = Vec::new();
    for &wide in &widths {
        edges.push(at);
        at += wide;
    }
    while at < area.right {
        edges.push(at);
        at += if big { 84 } else { 60 };
    }
    edges.push(at);
    canvas.fill(area, tone(SURFACE));
    let first = scroll.1 / high;
    let top = |row: i32| area.top + high * (row + 1) - scroll.1;
    let body = Rect { left: area.left + head, top: area.top + high, ..*area };
    let grid = tone(HAIRLINE);
    // Eine erste Zeile aus Überschriften hebt sich ab, wenn die Datei das nicht selbst tut.
    let titles = sheet.rows.first().is_some_and(|row| row.number == 0 && row.cells.len() > 1 && row.cells.iter().all(|cell| cell.fill == NONE && !cell.text.is_empty() && cell.align == Align::Left)) && sheet.rows.len() > 1;
    {
        let mut canvas = canvas.clipped(&body);
        let shown = area.height() / high + 1;
        if titles {
            canvas.fill(&Rect::new(area.left, top(0), area.right, top(1)), mix(tone(SURFACE), TABLE, if is_dark() { 70 } else { 34 }));
        }
        for row in first..=first + shown {
            canvas.fill(&Rect::new(area.left, top(row) + high - 1, area.right, top(row) + high), grid);
        }
        for &x in &edges {
            canvas.fill(&Rect::new(x - 1, area.top, x, area.bottom), grid);
        }
        let from = sheet.rows.partition_point(|row| (row.number as i32) < first);
        for row in sheet.rows[from..].iter().take_while(|row| row.number as i32 <= first + shown) {
            for (at, cell) in row.cells.iter().enumerate() {
                let (Some(&left), Some(&right)) = (edges.get(cell.column as usize), edges.get((cell.column + cell.span.max(1)) as usize)) else { continue };
                if right <= left {
                    continue;
                }
                let place = Rect::new(left, top(row.number as i32), right, top(row.number as i32 + 1));
                if cell.fill != NONE {
                    canvas.fill(&Rect { left: place.left - 1, ..place }, cell.fill);
                } else if cell.span > 1 {
                    canvas.fill(&Rect { right: place.right - 1, bottom: place.bottom - 1, ..place }, tone(SURFACE));
                }
                let bold = cell.bold || titles && row.number == 0;
                let font: &'static Font = if bold { &BOLD } else { &NORMAL };
                let text = cell.text.lines().next().unwrap_or("");
                let ink = ink_on(cell.color, cell.fill);
                let wide = font.width(text, size);
                let room = place.width() - 16;
                let y = place.top + (high - font.line(size)) / 2;
                // Langer Text ragt in leere Nachbarn hinein, Zahlen nie.
                let free = if cell.align == Align::Left && wide > room {
                    let next = row.cells.get(at + 1).map_or(edges.len() as u32 - 1, |next| next.column);
                    edges.get(next as usize).map_or(area.right, |&edge| edge) - place.left - 16
                } else {
                    room
                };
                let x = match cell.align {
                    _ if wide > room => place.left + 8,
                    Align::Left => place.left + 8,
                    Align::Middle => place.left + (place.width() - wide) / 2,
                    Align::Right => place.right - 9 - wide,
                };
                if free > room && cell.fill == NONE {
                    canvas.fill(&Rect::new(place.right - 1, place.top, (place.left + 16 + wide.min(free)).max(place.right), place.bottom - 1), if titles && row.number == 0 { mix(tone(SURFACE), TABLE, if is_dark() { 70 } else { 34 }) } else { tone(SURFACE) });
                }
                if cell.align == Align::Right && wide > room + 6 {
                    canvas.text(cache, font, size, place.left + 8, y, &"#".repeat((room / font.advance('#', size).max(1)).max(1) as usize), ink);
                } else if cell.italic && wide <= free {
                    slanted(&mut canvas, cache, font, size, x, y, text, ink);
                } else {
                    canvas.text_within(cache, font, size, x, y, free.max(room), text, ink);
                }
            }
        }
    }
    let shade = tone(ELEVATED);
    canvas.fill(&Rect { bottom: body.top, ..*area }, shade);
    canvas.fill(&Rect { right: body.left, ..*area }, shade);
    let muted = tone(MUTED);
    {
        let mut canvas = canvas.clipped(&Rect { left: body.left, ..*area });
        for (at, pair) in edges.windows(2).enumerate().filter(|one| one.1[1] > area.left && one.1[0] < area.right && one.1[1] > one.1[0]) {
            let name = column_name(at as u32);
            canvas.text(cache, &NORMAL, size, (pair[0] + pair[1] - NORMAL.width(&name, size)) / 2, area.top + (high - NORMAL.line(size)) / 2, &name, muted);
        }
    }
    let mut canvas = canvas.clipped(&Rect { top: body.top, ..*area });
    for row in first..=first + area.height() / high {
        let name = (row + 1).to_string();
        canvas.text(cache, &NORMAL, size, area.left + (head - NORMAL.width(&name, size)) / 2, top(row) + (high - NORMAL.line(size)) / 2, &name, muted);
    }
}
/// Schrift, die auf dieser Fläche zu lesen ist
fn ink_on(color: Color, fill: Color) -> Color {
    let light = |color: Color| 299 * (color >> 16 & 255) + 587 * (color >> 8 & 255) + 114 * (color & 255);
    if fill == NONE {
        let plain = color == NONE || color == 0;
        return if plain { tone(INK) } else if is_dark() { glowing(color) } else if light(color) > 215_000 { tone(INK) } else { color };
    }
    let usual = if light(fill) < 120_000 { 0xffffff } else { 0x1b1a1f };
    if color == NONE || light(color).abs_diff(light(fill)) < 50_000 { usual } else { color }
}
