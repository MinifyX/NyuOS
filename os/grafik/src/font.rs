// SPDX-License-Identifier: GPL-2.0-or-later
//! Schriften im Format von `schrift/umrisse.swift`. Sie sind fest eingebaut, deshalb wird
//! ihr Inhalt nicht misstrauisch geprüft.
use crate::{far::{self, Far}, Mask, Path, Rect, Scale};
use alloc::{collections::BTreeMap, vec::Vec};

/// UwU Sans aus dem Design der UwUSuite
pub static NORMAL: Font = Font(include_bytes!("../schrift/UwUSans-normal.schrift"));
pub static BOLD: Font = Font(include_bytes!("../schrift/UwUSans-fett.schrift"));
/// UwU Console, alle Zeichen gleich breit
pub static CONSOLE: Font = Font(include_bytes!("../schrift/UwUConsole.schrift"));

/// Noto Sans, springt ein für Zeichen, die unsere Schriften nicht haben, siehe `schrift/mehr.py`
static MORE: Font = Font(include_bytes!("../schrift/NotoSans-mehr.schrift"));

pub struct Font(&'static [u8]);

pub struct Glyph {
    /// Lage zum Anfang der Zeile, y = 0 ist die Grundlinie
    pub mask: Mask,
    /// Ein buntes Zeichen, dann ist die Maske leer.
    pub image: Option<Image>,
}
/// Ein Zeichen als Bild, gemalt für eine Schriftgröße. Lage wie bei `mask`.
pub struct Image {
    pub size: i32,
    pub left: i32,
    pub top: i32,
    pub width: i32,
    pub height: i32,
    /// 0xAARRGGBB
    pub pixels: Vec<u32>,
}

const HEAD: usize = 12;
const ENTRY: usize = 12;

/// Ein Zeichen, das fast gleich aussieht, für welche, die der Schrift fehlen
fn similar(c: char) -> Option<char> {
    match c {
        // Breite Fassungen lateinischer Zeichen
        '\u{ff01}'..='\u{ff5e}' => char::from_u32(u32::from(c) - 0xfee0),
        '✕' | '✖' | '✗' | '✘' | '╳' => Some('×'),
        '➕' => Some('+'),
        '➖' => Some('−'),
        '⤴' => Some('↑'),
        '⤵' => Some('↓'),
        _ => None,
    }
}
/// Einfache Zeichen, die der Schrift fehlen: Flächen in Tausendsteln der Schriftgröße, im Uhrzeigersinn
fn drawn(c: char) -> &'static [&'static [(i32, i32)]] {
    match c {
        '▲' | '▴' => &[&[(300, -600), (550, -150), (50, -150)]],
        '▼' | '▾' => &[&[(50, -550), (550, -550), (300, -100)]],
        '▶' | '▸' | '►' => &[&[(100, -600), (550, -350), (100, -100)]],
        '◀' | '◂' | '◄' => &[&[(500, -600), (500, -100), (50, -350)]],
        '˄' | '⌃' => &[&[(300, -500), (550, -250), (500, -200), (300, -400), (100, -200), (50, -250)]],
        '˅' | '⌄' => &[&[(300, -200), (50, -450), (100, -500), (300, -300), (500, -500), (550, -450)]],
        '⌘' => &[
            // Vier Schlingen um ein Quadrat
            &[(100, -700), (230, -700), (310, -620), (310, -420), (110, -420), (30, -500), (30, -630)], &[(100, -620), (100, -510), (130, -480), (250, -480), (250, -610), (220, -640), (120, -640)],
            &[(30, -70), (30, -200), (110, -280), (310, -280), (310, -80), (230, 0), (100, 0)], &[(120, -60), (220, -60), (250, -90), (250, -220), (130, -220), (100, -190), (100, -80)],
            &[(750, -630), (750, -500), (670, -420), (470, -420), (470, -620), (550, -700), (680, -700)], &[(660, -640), (560, -640), (530, -610), (530, -480), (650, -480), (680, -510), (680, -620)],
            &[(680, 0), (550, 0), (470, -80), (470, -280), (670, -280), (750, -200), (750, -70)], &[(680, -80), (680, -190), (650, -220), (530, -220), (530, -90), (560, -60), (660, -60)],
            &[(310, -480), (470, -480), (470, -420), (310, -420)], &[(310, -280), (470, -280), (470, -220), (310, -220)], &[(250, -420), (310, -420), (310, -280), (250, -280)], &[(470, -420), (530, -420), (530, -280), (470, -280)],
        ],
        '⌥' => &[&[(40, -630), (270, -630), (530, -130), (740, -130), (740, -60), (490, -60), (230, -560), (40, -560)], &[(480, -630), (740, -630), (740, -560), (480, -560)]],
        '⇧' => &[&[(390, -700), (730, -350), (550, -350), (550, -40), (230, -40), (230, -350), (50, -350)], &[(390, -606), (208, -415), (295, -415), (295, -105), (485, -105), (485, -415), (572, -415)]],
        '⇅' => &[
            &[(180, -650), (330, -470), (210, -470), (210, -50), (150, -50), (150, -470), (30, -470)],
            &[(420, -50), (270, -230), (390, -230), (390, -650), (450, -650), (450, -230), (570, -230)],
        ],
        _ => &[],
    }
}

/// Verbindet Zeichen oder wählt ihre Form oder Hautfarbe, zu sehen ist es nie.
fn is_unseen(c: char) -> bool {
    matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{fe00}'..='\u{fe0f}' | '\u{feff}' | '\u{1f3fb}'..='\u{1f3ff}' | '\u{e0020}'..='\u{e01ef}')
}
/// Breite eines Zeichens, das jeder Schrift fehlt, in Tausendsteln. Die für ⌘, ⌥ und ⇧ sind so groß wie Großbuchstaben.
fn missing(c: char) -> i32 {
    match c {
        '⌘' | '⌥' | '⇧' => 780,
        _ if is_unseen(c) => 0,
        _ if drawn(c).is_empty() => far::width(c).unwrap_or(600),
        _ => 600,
    }
}

impl Font {
    fn u16(&self, at: usize) -> i32 {
        u16::from_le_bytes([self.0[at], self.0[at + 1]]).into()
    }
    fn u32(&self, at: usize) -> u32 {
        u32::from_le_bytes([self.0[at], self.0[at + 1], self.0[at + 2], self.0[at + 3]])
    }
    fn count(&self) -> usize {
        self.u16(10) as usize
    }
    /// Rechnet Maße der Schrift in Punkte um, aufgerundet.
    fn scaled(&self, value: i32, size: i32) -> i32 {
        (value * size + self.u16(4) - 1) / self.u16(4)
    }
    /// Abstand vom oberen Rand der Zeile zur Grundlinie
    pub fn ascent(&self, size: i32) -> i32 {
        self.scaled(self.u16(6), size)
    }
    pub fn descent(&self, size: i32) -> i32 {
        self.scaled(self.u16(8), size)
    }
    pub fn line(&self, size: i32) -> i32 {
        self.ascent(size) + self.descent(size)
    }
    pub fn has(&self, c: char) -> bool {
        self.find(c).is_some()
    }
    fn find(&self, c: char) -> Option<usize> {
        self.entry(c).or_else(|| self.entry(similar(c)?))
    }
    fn entry(&self, c: char) -> Option<usize> {
        let (mut low, mut high) = (0, self.count());
        while low < high {
            let middle = low + (high - low) / 2;
            let at = HEAD + ENTRY * middle;
            match self.u32(at).cmp(&c.into()) {
                core::cmp::Ordering::Less => low = middle + 1,
                core::cmp::Ordering::Greater => high = middle,
                core::cmp::Ordering::Equal => return Some(at),
            }
        }
        None
    }
    /// Wo das Zeichen in `MORE` steht, wenn es hier fehlt und wir es auch nicht selbst zeichnen
    fn elsewhere(&self, c: char) -> Option<usize> {
        if drawn(c).is_empty() { MORE.entry(c) } else { None }
    }
    /// Breite in Einheiten der Schrift. In der Konsole passen auch fremde Zeichen genau in ihr Feld oder in zwei.
    fn units(&self, c: char) -> i32 {
        if let Some(at) = self.find(c) {
            return self.u16(at + 4);
        }
        let cells = if far::is_wide(c) { 2 } else { 1 };
        match self.elsewhere(c) {
            Some(_) if core::ptr::eq(self, &CONSOLE) => cells * self.units('x'),
            Some(at) => MORE.u16(at + 4) * self.u16(4) / MORE.u16(4),
            _ if core::ptr::eq(self, &CONSOLE) && missing(c) > 600 => cells * self.units('x'),
            _ => missing(c) * self.u16(4) / 1000,
        }
    }
    /// Breite eines Zeichens in ganzen Punkten. Fehlt es, zählt der Platzhalter.
    pub fn advance(&self, c: char, size: i32) -> i32 {
        let width = self.units(c);
        (width * size + self.u16(4) / 2) / self.u16(4)
    }
    pub fn width(&self, text: &str, size: i32) -> i32 {
        text.chars().map(|c| self.advance(c, size)).sum()
    }

    /// Für Uhren und Zähler: Alle Ziffern sind so breit wie die breiteste, damit nichts wackelt. Liefert, wie weit das Zeichen darin
    /// einrückt, und den ganzen Schritt.
    pub fn steady(&self, c: char, size: i32) -> (i32, i32) {
        let own = self.advance(c, size);
        let step = if c.is_ascii_digit() { ('0'..='9').map(|c| self.advance(c, size)).max().unwrap_or(own) } else { own };
        ((step - own) / 2, step)
    }
    pub fn steady_width(&self, text: &str, size: i32) -> i32 {
        text.chars().map(|c| self.steady(c, size).1).sum()
    }

    /// Ruft `put` für jedes Zeichen mit seiner Stelle in echten Punkten auf und liefert die Stelle dahinter, die zählt wie `x`.
    /// `glyphs` sind Zeichen mit Breite. Jedes Wort bleibt so breit, wie das Programm es gemessen hat, darin stehen die
    /// Zeichen aber so, wie die Schrift es will: Auf ganze Punkte gerundete Abstände fallen auf feinen Bildschirmen auf.
    pub fn spread(&self, scale: Scale, mut x: i32, mut glyphs: impl Iterator<Item = (char, i32)> + Clone, mut put: impl FnMut(char, i32)) -> i32 {
        if scale == Scale::ONE {
            for (c, width) in glyphs {
                put(c, x);
                x = x.saturating_add(width);
            }
            return x;
        }
        let units = |c: char| i64::from(self.units(c));
        loop {
            let rest = glyphs.clone();
            let (mut count, mut width, mut all) = (0, 0i32, 0);
            for (c, step) in rest.clone() {
                if count > 0 && c.is_whitespace() {
                    break;
                }
                (count, width, all) = (count + 1, width.saturating_add(step), all + units(c));
                if c.is_whitespace() {
                    break;
                }
            }
            if count == 0 {
                return x;
            }
            let (start, wide) = (scale.to(x), i64::from(width) * i64::from(scale.percent()));
            let mut before = 0;
            for (c, _) in rest.take(count) {
                put(c, start.saturating_add((before * wide / (100 * all.max(1))) as i32));
                before += units(c);
            }
            x = x.saturating_add(width);
            glyphs.nth(count - 1);
        }
    }

    /// Ein Umriss aus einer anderen Schrift, dort `own` Tausendstel breit: in die Mitte seines Felds
    fn fitted(&self, path: Path, c: char, own: i32, size: i32) -> Path {
        let cell = self.units(c) * 1000 / self.u16(4);
        if own <= cell || own == 0 {
            let shift = if own == 0 { 0 } else { (cell - own) * size * 128 / 1000 };
            return path.mapped(|(x, y)| (x + shift, y));
        }
        // Zu breit für sein Feld: kleiner, aber mit der Mitte auf derselben Höhe
        let by = |value: i32| (i64::from(value) * i64::from(cell) / i64::from(own)) as i32;
        let middle = -size * 256 * 38 / 100;
        path.mapped(|(x, y)| (by(x), middle + by(y - middle)))
    }
    fn image(&self, c: char, size: i32) -> Option<Image> {
        if self.find(c).is_some() || self.elsewhere(c).is_some() || !drawn(c).is_empty() || is_unseen(c) {
            return None;
        }
        let Far::Image(image) = far::get(c) else { return None };
        let (own, cell) = (far::width(c)?, self.units(c) * 1000 / self.u16(4));
        if own <= cell {
            return Some(image.at(size));
        }
        let small = image.at((size * cell / own).max(1));
        // Wie bei Umrissen bleibt die Mitte auf ihrer Höhe.
        Some(Image { top: small.top - size * 38 * (own - cell) / (100 * own), ..small })
    }

    /// Umriss eines Zeichens. `slant` neigt es, für Kursives.
    pub fn outline(&self, c: char, size: i32, slant: bool) -> Path {
        let mut path = Path::default();
        let units = i64::from(self.u16(4));
        let Some(entry) = self.find(c) else {
            if let Some(at) = self.elsewhere(c) {
                return self.fitted(MORE.outline(c, size, slant), c, MORE.u16(at + 4) * 1000 / MORE.u16(4), size);
            }
            if is_unseen(c) {
                return path;
            }
            let shapes = drawn(c);
            match if shapes.is_empty() { far::get(c) } else { Far::Missing } {
                Far::Outline(shape) => {
                    let to = |value: i32| (i64::from(value) * i64::from(size) / 1000) as i32;
                    let path = (*shape).clone().mapped(|(x, y)| (to(x) - if slant { to(y) / 5 } else { 0 }, to(y)));
                    return self.fitted(path, c, far::width(c).unwrap_or(1000), size);
                }
                Far::Image(_) | Far::Later => return path,
                Far::Missing => {}
            }
            // Leerer Kasten für fehlende Zeichen, Steuerzeichen bleiben unsichtbar
            let to = |value: i32| value * size * 256 / 1000;
            for points in shapes {
                path.polygon(points.iter().map(|&(x, y)| (to(x), to(y))));
            }
            if shapes.is_empty() && !c.is_control() && !c.is_whitespace() {
                for (inset, inside) in [(0, false), (50, true)] {
                    let (l, t, r, b) = (to(70 + inset), to(-700 + inset), to(530 - inset), to(-inset));
                    let mut points = [(l, t), (r, t), (r, b), (l, b)];
                    if inside {
                        points.reverse();
                    }
                    path.polygon(points);
                }
            }
            return path;
        };
        let mut at = HEAD + ENTRY * self.count() + self.u32(entry + 8) as usize;
        let point = |at: &mut usize| {
            let value = |at: usize| i64::from(i16::from_le_bytes([self.0[at], self.0[at + 1]]));
            let (mut x, y) = (value(*at), value(*at + 2));
            *at += 4;
            if slant {
                x += y / 5;
            }
            let to = |value: i64| (value * i64::from(size) * 256 / units) as i32;
            (to(x), -to(y))
        };
        loop {
            let command = self.0[at];
            at += 1;
            match command {
                1 => {
                    let (x, y) = point(&mut at);
                    path.go(x, y);
                }
                2 => {
                    let (x, y) = point(&mut at);
                    path.line(x, y);
                }
                3 => {
                    let (a, end) = (point(&mut at), point(&mut at));
                    path.quad(a, end);
                }
                4 => {
                    let (a, b, end) = (point(&mut at), point(&mut at), point(&mut at));
                    path.curve(a, b, end);
                }
                _ => return path,
            }
        }
    }
}

/// Schon gezeichnete Zeichen. Wird er zu voll, fängt er neu an.
#[derive(Default)]
pub struct TextCache(BTreeMap<(usize, i32, bool, char), Glyph>, u32);
impl TextCache {
    const LIMIT: usize = 1024;

    pub const fn new() -> Self {
        TextCache(BTreeMap::new(), 0)
    }
    pub fn glyph(&mut self, font: &'static Font, size: i32, slant: bool, c: char) -> &Glyph {
        let turn = far::turn();
        if self.0.len() >= Self::LIMIT || self.1 != turn {
            self.0.clear();
            self.1 = turn;
        }
        self.0.entry((font.0.as_ptr() as usize, size, slant, c)).or_insert_with(|| {
            // Mehr als doppelt so groß wie die Schrift ist kein Zeichen.
            let limit = Rect::new(-2 * size, -2 * size, 4 * size, 2 * size);
            Glyph { mask: font.outline(c, size, slant).fill(&limit), image: font.image(c, size) }
        })
    }
}
