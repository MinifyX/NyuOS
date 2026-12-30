// SPDX-License-Identifier: GPL-2.0-or-later
//! Bausteine der Ansicht: Bilder mit runden Ecken, Knöpfe, Zeichen. Jeder Knopf merkt sich gleich, wo er liegt und was er tut.
use crate::{field::Field, state::Act};
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};
use grafik::{depth::{back, floating, Height, Tile}, mix, png::Picture, sign::{sign, Stroke}, theme::*, washed, Canvas, Color, Font, Path, Rect, TextCache, BOLD, NORMAL};

/// Farbe, die der Benutzer für das System gewählt hat, sonst `NONE`
static TINT: AtomicU32 = AtomicU32::new(NONE);
const NONE: u32 = u32::MAX;
pub fn set_tint(tint: Option<Color>) {
    TINT.store(tint.unwrap_or(NONE), Relaxed);
}
pub fn tint() -> Option<Color> {
    Some(TINT.load(Relaxed)).filter(|&tint| tint != NONE)
}
/// Farbe aus dem Design, wie sie jetzt aussieht
pub fn tone(color: Color) -> Color {
    washed(color, tint())
}
/// Eine schwebende Fläche und wofür sie gilt: Größe in echten Punkten, Ecken, Farbe, Höhe
pub type Floating = ([i32; 3], Color, Height, Tile);

pub const HEART: &[Stroke] = &[Stroke::Curve([(100, 164), (14, 104), (28, 42), (68, 42)]), Stroke::Curve([(68, 42), (84, 42), (96, 54), (100, 66)]),
    Stroke::Curve([(100, 66), (104, 54), (116, 42), (132, 42)]), Stroke::Curve([(132, 42), (172, 42), (186, 104), (100, 164)])];
pub const PICTURE: &[Stroke] = &[Stroke::Line(&[(44, 40), (156, 40), (168, 52), (168, 148), (156, 160), (44, 160), (32, 148), (32, 52), (44, 40)]), Stroke::Arc((72, 78), 12, 0, 360),
    Stroke::Line(&[(36, 146), (84, 106), (110, 130), (134, 108), (166, 138)])];
pub const ALBUM: &[Stroke] = &[Stroke::Line(&[(44, 74), (156, 74), (166, 84), (166, 158), (156, 168), (44, 168), (34, 158), (34, 84), (44, 74)]), Stroke::Line(&[(48, 53), (152, 53)]),
    Stroke::Line(&[(62, 32), (138, 32)])];
pub const MONITOR: &[Stroke] = &[Stroke::Line(&[(40, 38), (160, 38), (170, 48), (170, 126), (160, 136), (40, 136), (30, 126), (30, 48), (40, 38)]), Stroke::Line(&[(100, 136), (100, 164)]),
    Stroke::Line(&[(68, 166), (132, 166)])];
pub const FOLDER: &[Stroke] = &[Stroke::Line(&[(32, 146), (32, 50), (42, 40), (80, 40), (98, 60), (158, 60), (168, 70), (168, 146), (158, 156), (42, 156), (32, 146)])];
pub const CLOCK: &[Stroke] = &[Stroke::Arc((100, 100), 70, 0, 360), Stroke::Line(&[(100, 58), (100, 102), (128, 118)])];
pub const SEARCH: &[Stroke] = &[Stroke::Arc((88, 88), 50, 0, 360), Stroke::Line(&[(125, 125), (164, 164)])];
pub const ZOOM: &[Stroke] = &[Stroke::Arc((88, 88), 50, 0, 360), Stroke::Line(&[(125, 125), (164, 164)]), Stroke::Line(&[(66, 88), (110, 88)]), Stroke::Line(&[(88, 66), (88, 110)])];
pub const CROSS: &[Stroke] = &[Stroke::Line(&[(58, 58), (142, 142)]), Stroke::Line(&[(142, 58), (58, 142)])];

/// Eine Fläche, die etwas tut
#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub area: Rect,
    pub act: Act,
    /// Mit der Tabulatortaste zu erreichen
    pub stop: bool,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Look {
    Plain,
    /// Der wichtigste Knopf
    Main,
    Danger,
}
pub struct Ui<'a, 'b> {
    pub canvas: &'a mut Canvas<'b>,
    pub cache: &'a mut TextCache,
    pub hits: Vec<Hit>,
    pub hot: Option<Act>,
    /// Nur, wenn mit der Tastatur bedient wird
    pub focus: Option<Act>,
    /// Farbe des Bereichs, dunkel genug für weiße Schrift
    pub accent: Color,
    pub floats: &'a mut Vec<Floating>,
}
impl Ui<'_, '_> {
    /// Schwebende Fläche mit weichem Schatten statt Rahmen. `fill` ist schon die fertige Farbe.
    pub fn float(&mut self, area: &Rect, radius: i32, fill: Color, height: Height) {
        if area.is_empty() {
            return;
        }
        let size = [area.width(), area.height(), radius];
        let at = self.floats.iter().position(|one| one.0 == size && one.1 == fill && one.2 == height).unwrap_or_else(|| {
            if self.floats.len() >= 48 {
                self.floats.remove(0);
            }
            self.floats.push((size, fill, height, floating((size[0], size[1]), radius, self.canvas.scale(), fill, height)));
            self.floats.len() - 1
        });
        tile(self.canvas, area.left - height.reach(), area.top - height.reach(), &self.floats[at].3);
    }
    pub fn hit(&mut self, area: Rect, act: Act) {
        self.hits.push(Hit { area, act, stop: true });
    }
    /// Text in einer Zeile, senkrecht in der Mitte von `area`
    pub fn text(&mut self, font: &'static Font, size: i32, area: &Rect, text: &str, color: Color) {
        let y = area.top + (area.height() - font.line(size)) / 2;
        self.canvas.text_within(self.cache, font, size, area.left, y, area.width(), text, color);
    }
    pub fn right(&mut self, font: &'static Font, size: i32, area: &Rect, text: &str, color: Color) {
        let width = font.width(text, size).min(area.width());
        self.text(font, size, &Rect { left: area.right - width, ..*area }, text, color);
    }
    /// Mehrere Zeilen, umgebrochen an Leerzeichen. Liefert, wo es darunter weitergeht.
    pub fn lines(&mut self, size: i32, left: i32, top: i32, width: i32, text: &str, color: Color) -> i32 {
        let (mut y, mut line) = (top, alloc::string::String::new());
        let high = NORMAL.line(size) + 3;
        for word in text.split(' ').map(Some).chain([None]) {
            let next = word.map(|word| if line.is_empty() { word.into() } else { alloc::format!("{line} {word}") });
            match next {
                Some(next) if line.is_empty() || NORMAL.width(&next, size) <= width => line = next,
                _ => {
                    self.canvas.text_within(self.cache, &NORMAL, size, left, y, width, &line, color);
                    y += high;
                    line = word.unwrap_or("").into();
                }
            }
        }
        y
    }
    fn ring(&mut self, area: &Rect, radius: i32, act: Act) {
        if self.focus == Some(act) {
            self.canvas.rounded(&area.grown(3), radius + 3, tone(INK));
            self.canvas.rounded(&area.grown(1), radius + 1, tone(SURFACE));
        }
    }
    /// So breit wird ein Knopf mit diesem Text.
    pub fn wide(text: &str, has_sign: bool) -> i32 {
        NORMAL.width(text, TEXT_SIZE) + 28 + if has_sign { 22 } else { 0 }
    }
    pub fn button(&mut self, area: Rect, mark: Option<&[Stroke]>, text: &str, look: Look, act: Act) {
        self.ring(&area, CONTROL_RADIUS, act);
        let hot = self.hot == Some(act);
        let ink = match look {
            Look::Main => {
                self.float(&area, CONTROL_RADIUS, if hot { mix(self.accent, 0, 40) } else { self.accent }, Height::Button);
                WHITE
            }
            _ => {
                self.float(&area, CONTROL_RADIUS, tone(back(hot, Height::Button)), Height::Button);
                if look == Look::Danger { tone(DANGER) } else { tone(INK) }
            }
        };
        let mut left = area.left + (area.width() - Self::wide(text, mark.is_some())) / 2 + 14;
        if let Some(mark) = mark {
            sign(self.canvas, mark, left - 2, area.top + (area.height() - 16) / 2, 16, ink);
            left += 22;
        }
        self.text(&NORMAL, TEXT_SIZE, &Rect { left, right: area.right - 8, ..area }, text, ink);
        self.hit(area, act);
    }
    /// Runder Knopf nur mit Zeichen, auf dunklem Grund
    pub fn round(&mut self, area: Rect, mark: &[Stroke], filled: bool, act: Act) {
        if self.focus == Some(act) {
            self.canvas.pill(&area.grown(2), 0xffffff);
        }
        self.canvas.pill(&area, if self.hot == Some(act) { 0x4a4952 } else { DARK });
        let place = (area.left + (area.width() - 20) / 2, area.top + (area.height() - 20) / 2);
        if filled {
            heart(self.canvas, place.0, place.1, 20, 0xff6b81);
        } else {
            sign(self.canvas, mark, place.0, place.1, 20, 0xf2f1f6);
        }
        self.hit(area, act);
    }
    /// Zeile zum Tippen. `typing` = die Marke ist zu sehen.
    pub fn field(&mut self, area: Rect, mark: Option<&[Stroke]>, hint: &str, field: &Field, typing: bool, act: Act) {
        self.float(&area, CONTROL_RADIUS, tone(back(false, Height::Button)), Height::Button);
        if typing {
            self.canvas.field(&area, CONTROL_RADIUS, self.accent, self.accent);
            self.canvas.rounded(&area.grown(-2), CONTROL_RADIUS - 2, tone(back(false, Height::Button)));
        }
        let room = Rect { left: area.left + 12, right: area.right - if mark.is_some() { 34 } else { 12 }, ..area };
        if let Some(mark) = mark {
            sign(self.canvas, mark, area.right - 28, area.top + (area.height() - 18) / 2, 18, tone(MUTED));
        }
        let (text, before) = (field.text(), NORMAL.width(&field.before(), TEXT_SIZE));
        let y = area.top + (area.height() - NORMAL.line(TEXT_SIZE)) / 2;
        // Die Marke bleibt immer zu sehen, langer Text rutscht nach links.
        let shift = (before - room.width() + 2).max(0);
        let mut inner = self.canvas.clipped(&room);
        if text.is_empty() {
            inner.text(self.cache, &NORMAL, TEXT_SIZE, room.left, y, hint, tone(MUTED));
        }
        inner.text(self.cache, &NORMAL, TEXT_SIZE, room.left - shift, y, &text, tone(INK));
        if typing {
            inner.fill(&Rect::sized(room.left + before - shift, y, 1, NORMAL.line(TEXT_SIZE)), tone(INK));
        }
        self.hit(area, act);
    }
    /// Zeile der Seitenleiste oder einer Liste, mit Zeichen, Text und einer Zahl rechts
    pub fn row(&mut self, area: Rect, mark: (&[Stroke], Option<Color>), text: &str, more: &str, chosen: bool, act: Act) {
        self.back(&area, chosen, self.hot == Some(act), act);
        self.mark((area.left + 7, area.top + (area.height() - 24) / 2), mark);
        let room = NORMAL.width(more, SMALL_SIZE);
        self.text(&NORMAL, TEXT_SIZE, &Rect { left: area.left + 38, right: area.right - 18 - room, ..area }, text, tone(INK));
        self.right(&NORMAL, SMALL_SIZE, &Rect { right: area.right - 10, ..area }, more, tone(MUTED));
        self.hit(area, act);
    }
    /// Grund einer Zeile auf dem Glas. Die gewählte liegt als helle Karte darauf.
    pub fn back(&mut self, area: &Rect, chosen: bool, hot: bool, act: Act) {
        self.ring(area, CONTROL_RADIUS, act);
        if chosen {
            self.float(area, CONTROL_RADIUS, tone(back(false, Height::Button)), Height::Button);
        } else if hot {
            self.canvas.rounded(area, CONTROL_RADIUS, tone(HAIRLINE));
        }
    }
    /// Farbiges Feld mit weißem Zeichen, ohne Farbe nur das Zeichen
    pub fn mark(&mut self, (left, top): (i32, i32), (mark, color): (&[Stroke], Option<Color>)) {
        if let Some(color) = color {
            self.canvas.rounded(&Rect::sized(left, top, 24, 24), 7, color);
        }
        sign(self.canvas, mark, left + 3, top + 3, 18, if color.is_some() { WHITE } else { tone(MUTED) });
    }
    pub fn head(&mut self, left: i32, top: i32, width: i32, text: &str) {
        self.text(&BOLD, TEXT_SIZE, &Rect::sized(left, top, width, 22), text, tone(INK));
    }
}
/// Hintergrund eines geöffneten Fotos und seiner Knöpfe
pub const NIGHT: Color = 0x16151a;
pub const DARK: Color = 0x2b2a31;

/// Gefülltes Herz
pub fn heart(canvas: &mut Canvas, left: i32, top: i32, size: i32, color: Color) {
    let to = |(x, y): (i32, i32)| (left * 256 + x * size * 256 / 200, top * 256 + y * size * 256 / 200);
    let mut path = Path::default();
    path.go(to((100, 170)).0, to((100, 170)).1);
    for stroke in HEART {
        if let Stroke::Curve([_, a, b, end]) = *stroke {
            path.curve(to(a), to(b), to(end));
        }
    }
    path.close();
    canvas.path(path, color);
}
/// Legt ein durchsichtiges Bild in echten Punkten auf die Fläche.
pub fn tile(canvas: &mut Canvas, left: i32, top: i32, tile: &Tile) {
    let scale = canvas.scale();
    let (left_edge, top_edge) = (scale.to(left), scale.to(top));
    let area = Rect::sized(left, top, scale.covering(tile.width), scale.covering(tile.height));
    canvas.rows(&area, |y, first, row| {
        let (y, from) = (y - top_edge, (first - left_edge).max(0));
        if y < 0 || y >= tile.height || from >= tile.width {
            return;
        }
        for (pixel, &new) in row.iter_mut().zip(&tile.pixels[(y * tile.width + from) as usize..((y + 1) * tile.width) as usize]) {
            *pixel = match new >> 24 {
                0 => *pixel,
                255 => new & 0xff_ffff,
                alpha => mix(*pixel, new & 0xff_ffff, alpha),
            };
        }
    });
}
/// Zeichnet `picture` in `area`, gestreckt und mit weichen Ecken. `part` ist der Ausschnitt daraus in 1/256 Punkt: Stelle, Breite, Höhe.
pub fn picture(canvas: &mut Canvas, area: &Rect, radius: i32, picture: &Picture, part: [i64; 4]) {
    let scale = canvas.scale();
    let (width, height, radius) = (i64::from(scale.to(area.width()).max(1)), i64::from(scale.to(area.height()).max(1)), i64::from(scale.size(radius)));
    let (left, top) = (scale.to(area.left), scale.to(area.top));
    let [from_x, from_y, wide, high] = part;
    let is_same = part == [0, 0, width * 256, height * 256];
    let (most_x, most_y) = (i64::from(picture.width) - 1, i64::from(picture.height) - 1);
    if most_x < 0 || most_y < 0 {
        return;
    }
    let line = |y: i64| &picture.pixels[(y * (most_x + 1)) as usize..][..most_x as usize + 1];
    canvas.rows(area, |row_y, first, row| {
        let y = i64::from(row_y - top);
        // Mitte auf Mitte
        let at_y = (from_y + (2 * y + 1) * high / (2 * height) - 128).clamp(0, most_y * 256);
        let (above, below, down) = (line(at_y >> 8), line((at_y >> 8).min(most_y - 1).max(0) + i64::from(most_y > 0)), (at_y & 255) as u32);
        for (x, pixel) in (i64::from(first - left)..).zip(row) {
            let new = if is_same {
                above[x.clamp(0, most_x) as usize]
            } else {
                let at_x = (from_x + (2 * x + 1) * wide / (2 * width) - 128).clamp(0, most_x * 256);
                let (at, next, across) = ((at_x >> 8) as usize, ((at_x >> 8) + 1).min(most_x) as usize, (at_x & 255) as u32);
                mix(mix(above[at], above[next], across), mix(below[at], below[next], across), down)
            };
            // Abstand vom Mittelpunkt der nächsten Ecke, in Sechzehnteln
            let away = |at: i64, all: i64| (2 * radius - 2 * at - 1).max(2 * at + 1 - 2 * (all - radius)).max(0) * 8;
            let (a, b) = (away(x, width), away(y, height));
            let cover = if a == 0 || b == 0 { 16 } else { (radius * 16 + 8 - (a * a + b * b).isqrt()).clamp(0, 16) };
            *pixel = if cover == 16 { new & 0xff_ffff } else { mix(*pixel, new & 0xff_ffff, cover as u32 * 255 / 16) };
        }
    });
}
