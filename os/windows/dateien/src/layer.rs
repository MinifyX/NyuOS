// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder mit eigener Deckkraft je Punkt, für die Symbole auf dem Schreibtisch und den Stapel am Zeiger. Gezeichnet wird mit denselben
//! Mitteln wie überall, einmal auf Schwarz und einmal auf Weiß: Am Unterschied ist zu sehen, wie viel vom Hintergrund durchscheint.
use crate::{art, folder::Entry, ui, App};
use alloc::{format, string::String, vec, vec::Vec};
use grafik::{theme::*, Canvas, Path, Rect, Scale, Surface, TextCache, BOLD, NORMAL};
use gui::{DeleteObject, GetIconInfo, NyuCopyBitmap, NyuPercent};

/// So fein wie das letzte Fenster, das ein Bild bekam
pub fn scale() -> Scale {
    Scale::new(unsafe { NyuPercent(0) })
}
/// Echte Punkte, die Farben sind schon mit der Deckkraft malgenommen.
#[derive(Default)]
pub struct Layer {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}
/// Vier Bytes auf einmal mal `by` / 255
fn times(pixel: u32, by: u32) -> u32 {
    let pair = |two: u32| {
        let sum = two * by + 0x80_0080;
        (sum + (sum >> 8 & 0xff_00ff)) >> 8 & 0xff_00ff
    };
    pair(pixel & 0xff_00ff) | pair(pixel >> 8 & 0xff_00ff) << 8
}
impl Layer {
    /// In echten Punkten
    pub fn new(width: i32, height: i32) -> Self {
        Layer { width, height, pixels: vec![0; (width * height) as usize] }
    }
    /// `width` und `height` in den Punkten von `work`
    pub fn draw(width: i32, height: i32, scale: Scale, mut work: impl FnMut(&mut Canvas)) -> Self {
        let [Some(mut black), Some(mut white)] = [0, 0xff_ffff].map(|back| Surface::scaled(width, height, scale, back)) else { return Self::default() };
        work(&mut Canvas::new(&mut black));
        work(&mut Canvas::new(&mut white));
        let Rect { right, bottom, .. } = black.bounds();
        let mut pixels = Vec::with_capacity((right * bottom) as usize);
        for y in 0..bottom {
            pixels.extend(black.read(y).iter().zip(white.read(y)).map(|(&black, &white)| {
                let alpha = 255 - (white >> 8 & 255).saturating_sub(black >> 8 & 255);
                (0..3).fold(alpha << 24, |all, i| all | (black >> (8 * i) & 255).min(alpha) << (8 * i))
            }));
        }
        Layer { width: right, height: bottom, pixels }
    }
    /// Legt ein anderes darüber, dessen Ecke bei `x`, `y` liegt.
    pub fn over(&mut self, other: &Layer, x: i32, y: i32) {
        let (left, right) = (x.max(0), (x + other.width).min(self.width));
        if left >= right {
            return;
        }
        for row in y.max(0)..(y + other.height).min(self.height) {
            let to = &mut self.pixels[(row * self.width + left) as usize..(row * self.width + right) as usize];
            let from = &other.pixels[((row - y) * other.width + left - x) as usize..];
            to.iter_mut().zip(from).filter(|pixel| *pixel.1 != 0).for_each(|(to, &from)| *to = from + times(*to, 255 - (from >> 24)));
        }
    }
    /// Legt es auf ein fertiges Bild, oben links.
    pub fn on(&self, canvas: &mut Canvas) {
        canvas.real().rows(&Rect::new(0, 0, self.width, self.height), |y, first, row| {
            let from = &self.pixels[(y * self.width + first) as usize..];
            row.iter_mut().zip(from).for_each(|(to, &from)| *to = (from + times(*to, 255 - (from >> 24))) & 0xff_ffff);
        });
    }
    pub fn faded(mut self, by: u32) -> Self {
        self.pixels.iter_mut().for_each(|pixel| *pixel = times(*pixel, by));
        self
    }
    /// Weicher Schatten in der Form dieses Bilds. `strength` 255 lässt ihn in der Mitte so dicht wie das Bild, mehr macht ihn kräftiger.
    pub fn shadow(&self, radius: i32, color: u32, strength: u32) -> Self {
        let mut cover: Vec<u8> = self.pixels.iter().map(|pixel| (pixel >> 24) as u8).collect();
        let (width, height) = (self.width as usize, self.height as usize);
        for _ in 0..2 {
            (0..height).for_each(|y| blur(&mut cover, y * width, 1, width, radius));
            (0..width).for_each(|x| blur(&mut cover, x, width, height, radius));
        }
        let pixels = cover.into_iter().map(|cover| times(0xff00_0000 | color, (u32::from(cover) * strength / 255).min(255))).collect();
        Layer { pixels, ..*self }
    }
    /// Gedreht um `turn` (Sinus und Cosinus mal 65536) auf ein Bild in `scale`. `place` rechnet dessen Stellen auf die in diesem Bild zurück,
    /// beides in 1/65536 Punkt, `fine` ist die Größe dieses Bilds in Prozent.
    fn sampled(&self, width: i32, height: i32, scale: Scale, fine: i32, place: impl Fn(i64, i64) -> (i64, i64)) -> Self {
        let mut to = Layer::new(scale.to(width), scale.to(height));
        let percent = i64::from(scale.percent());
        for (at, pixel) in to.pixels.iter_mut().enumerate() {
            let (x, y) = ((at as i64 % i64::from(to.width)), at as i64 / i64::from(to.width));
            let point = |at: i64| (at * 65536 + 32768) * 100 / percent;
            let (x, y) = place(point(x), point(y));
            let (x, y) = (x * i64::from(fine) / 100 - 32768, y * i64::from(fine) / 100 - 32768);
            let (left, top, across, down) = (x >> 16, y >> 16, (x >> 8 & 255) as u32, (y >> 8 & 255) as u32);
            if left < -1 || top < -1 || left >= i64::from(self.width) || top >= i64::from(self.height) {
                continue;
            }
            let read = |x: i64, y: i64| if x < 0 || y < 0 || x >= i64::from(self.width) || y >= i64::from(self.height) { 0 } else { self.pixels[(y * i64::from(self.width) + x) as usize] };
            let four = [(read(left, top), (256 - across) * (256 - down)), (read(left + 1, top), across * (256 - down)),
                (read(left, top + 1), (256 - across) * down), (read(left + 1, top + 1), across * down)];
            *pixel = (0..4).map(|i| (four.iter().map(|(color, share)| (color >> (8 * i) & 255) * share).sum::<u32>() >> 16) << (8 * i)).sum();
        }
        to
    }
}
/// Mittelt jeden Wert mit seinen Nachbarn, entlang einer Zeile oder Spalte.
fn blur(cover: &mut [u8], start: usize, step: usize, count: usize, radius: i32) {
    let radius = radius.max(0) as usize;
    let old: Vec<u8> = (0..count).map(|i| cover[start + i * step]).collect();
    let mut sum: u32 = old.iter().take(radius).map(|&value| u32::from(value)).sum();
    for i in 0..count {
        sum += old.get(i + radius).map_or(0, |&value| u32::from(value));
        cover[start + i * step] = (sum / (2 * radius as u32 + 1)) as u8;
        sum -= if i >= radius { u32::from(old[i - radius]) } else { 0 };
    }
}

/// Fläche mit Rand, beide lassen etwas durchscheinen: Farbe und Deckkraft. `edge` ist die Dicke des Rands in 1/256 Punkt.
pub fn panel(width: i32, height: i32, scale: Scale, radius: i32, fill: (u32, u32), border: (u32, u32), edge: i32) -> Layer {
    let shape = |inset: i32| Layer::draw(width, height, scale, |canvas| {
        let mut path = Path::default();
        path.rounded(Rect::new(0, 0, width, height), radius, radius);
        // Etwas kleiner, damit innen der Rand übrig bleibt.
        let shrink = |at: i32, size: i32| (i64::from(at) * i64::from(256 * size - 2 * inset) / i64::from(256 * size)) as i32 + inset;
        canvas.path(path.mapped(|(x, y)| (shrink(x, width), shrink(y, height))), 0xff_ffff);
    });
    let (mut outer, inner) = (shape(0), shape(edge));
    outer.pixels.iter_mut().zip(&inner.pixels).for_each(|(outer, inner)| {
        let inside = inner >> 24;
        *outer = times(0xff00_0000 | border.0, ((*outer >> 24) - inside.min(*outer >> 24)) * border.1 / 255) + times(0xff00_0000 | fill.0, inside * fill.1 / 255);
    });
    outer
}
/// Schrift mit einem Schein darum, damit sie auf jedem Bild lesbar bleibt
pub fn label(cache: &mut TextCache, width: i32, lines: &[String], scale: Scale, light: bool) -> Layer {
    let ink = if light { INK } else { 0xff_ffff };
    let height = 17 * lines.len() as i32 + 8;
    let text = Layer::draw(width, height, scale, |canvas| {
        for (line, at) in lines.iter().zip(0..) {
            canvas.text(cache, &NORMAL, SMALL_SIZE, (width - NORMAL.width(line, SMALL_SIZE)) / 2, 4 + 17 * at + (17 - NORMAL.line(SMALL_SIZE)) / 2, line, ink);
        }
    });
    let mut all = Layer::new(text.width, text.height);
    if light {
        all.over(&text.shadow(scale.size(2), 0xff_ffff, 700), 0, 0);
    } else {
        all.over(&text.shadow(scale.size(1), 0, 330), 0, scale.size(1));
    }
    all.over(&text, 0, 0);
    all
}
/// Bricht einen Namen um, am liebsten vor der Endung oder nach einem Leerzeichen, sonst mitten im Wort. Was nicht passt, kürzt „…“.
pub fn wrapped(name: &str, width: i32, most: usize) -> Vec<String> {
    let fits = |text: &str| NORMAL.width(text, SMALL_SIZE) <= width;
    let (mut lines, mut rest) = (Vec::new(), name);
    while !rest.is_empty() {
        if fits(rest) {
            lines.push(rest.into());
            break;
        }
        let end = rest.char_indices().map(|(at, _)| at).skip(1).take_while(|&at| fits(&rest[..at])).last().unwrap_or(rest.chars().next().map_or(1, char::len_utf8));
        if lines.len() + 1 == most {
            let mut line: String = rest.into();
            while !fits(&format!("{line}…")) && line.pop().is_some() {}
            line.truncate(line.trim_end().len());
            lines.push(line + "…");
            break;
        }
        let good = rest[..end].char_indices().filter(|&(_, c)| c == ' ' || c == '-').map(|(at, _)| at + 1).last();
        // Passt alles vor der Endung, steht sie allein darunter.
        let dot = rest.rfind('.').filter(|&at| at > 0 && at <= end);
        let cut = dot.or(good).unwrap_or(end);
        lines.push(rest[..cut].trim_end().into());
        rest = rest[cut..].trim_start();
    }
    lines
}
/// Symbol eines Eintrags mit einem Punkt Rand darum, so weit steht der Pfeil einer Verknüpfung über.
pub fn icon(app: &App, entry: &Entry, side: i32, scale: Scale) -> Layer {
    let own = app.icons.get(&entry.path).copied().filter(|&icon| icon != 0).and_then(|icon| pixels(icon, scale.to(side)));
    let mut all = match own {
        Some(own) => {
            let mut all = Layer::new(scale.to(side + 2), scale.to(side + 2));
            all.over(&own, scale.to(1), scale.to(1));
            all
        }
        None => Layer::draw(side + 2, side + 2, scale, |canvas| art::draw(canvas, entry.kind, 1, 1, side, ui::tint())),
    };
    if entry.link.is_some() {
        all.over(&Layer::draw(side + 2, side + 2, scale, |canvas| art::arrow(canvas, 1, 1, side)), 0, 0);
    }
    all
}
/// Ein Symbol des Systems in dieser Größe
fn pixels(icon: u64, side: i32) -> Option<Layer> {
    let mut info = [0u32; 8];
    if unsafe { GetIconInfo(icon, &mut info) } == 0 {
        return None;
    }
    // Hinter Art und Zeiger stehen die Handles von Maske und Bild, je acht Bytes.
    let handle = |at: usize| u64::from(info[at]) | u64::from(info[at + 1]) << 32;
    let mut size = [0i32; 8];
    let mut found = None;
    unsafe {
        if gui::GetObjectW(handle(6), gui::BITMAP_SIZE, size.as_mut_ptr().cast()) != 0 {
            let (width, height) = (size[1], size[2]);
            if (1..=1024).contains(&width) && (1..=1024).contains(&height) {
                let mut all = vec![0u32; (width * height) as usize];
                if NyuCopyBitmap(handle(6), all.as_mut_ptr(), width, height) != 0 {
                    found = Some(grafik::icon::scaled(width, height, &all, side));
                }
            }
        }
        DeleteObject(handle(4));
        DeleteObject(handle(6));
    }
    let pixels = found?.into_iter().map(|pixel| times(0xff00_0000 | pixel, pixel >> 24)).collect();
    Some(Layer { width: side, height: side, pixels })
}

/// Größe des Bilds am Zeiger, und wo der darin steht
const STACK: (i32, i32) = (300, 200);
const HAND: (i32, i32) = (20, 150);
/// Breite und Höhe einer Karte, und der Rand für die Anzahl an der Ecke
const CARD: (i32, i32) = (212, 52);
const PAD: i32 = 14;

/// Sinus und Cosinus mal 65536, `angle` in Zehntelgrad. Für kleine Winkel reichen zwei Glieder der Reihe.
fn turn(angle: i64) -> (i64, i64) {
    let x = angle * 205_887 / 1800;
    (x - ((x * x >> 16) * x >> 16) / 6, 65536 - (x * x >> 16) / 2)
}
/// Was beim Ziehen am Zeiger hängt: ein herausgezogener Tab oder vorn die angefasste Datei, dahinter bis zu zwei weitere, dazu die Anzahl. Liefert auch die Ecke ab dem
/// Zeiger in echten Punkten. `tilt` in Zehntelgrad kommt von der Bewegung.
pub fn stack(app: &mut App, note: &str, tilt: i64) -> (Layer, (i32, i32)) {
    let scale = scale();
    // Doppelt so fein gezeichnet bleibt die Schrift auch gedreht sauber.
    let fine = Scale::new(2 * scale.percent());
    let mut cache = core::mem::take(&mut app.cache);
    let pane = app.pane();
    let tab = app.shift.pulled().then_some(&pane.place);
    let front = pane.at(pane.cursor).filter(|entry| entry.selected).or(pane.selected().next());
    let count = if tab.is_some() { 1 } else { pane.selected().count() };
    let face = match (tab, front) {
        (Some(place), _) => Some((place.title(), Layer::draw(32, 32, fine, |canvas| crate::view::sign_of(canvas, place, 1, 1, 30)))),
        (_, front) => front.map(|entry| (entry.title(), icon(app, entry, 30, fine))),
    };
    let behind: Vec<&Entry> = pane.selected().filter(|entry| front.is_none_or(|front| front.path != entry.path)).take(if tab.is_some() { 0 } else { 2 }).collect();
    let mut all = Layer::new(scale.to(STACK.0), scale.to(STACK.1));
    let mut lay = |card: Layer, (x, y): (i64, i64), angle: i64| {
        let ((sin, cos), (own_sin, own_cos)) = (turn(tilt - 20), turn(angle));
        let one = 65536i64;
        // Rückwärts: erst die Drehung aller um den Zeiger, dann die eigene um die Mitte der Karte
        let hand = (i64::from(HAND.0) * one, i64::from(HAND.1 - 6) * one);
        let corner = (i64::from(HAND.0 + 12) * one, i64::from(HAND.1 - 66) * one);
        let center = (corner.0 + (x + i64::from(CARD.0) / 2) * one, corner.1 + (y + i64::from(CARD.1) / 2) * one);
        let back = |(x, y): (i64, i64), at: (i64, i64), sin: i64, cos: i64| {
            let (x, y) = (x - at.0, y - at.1);
            (at.0 + (x * cos + y * sin >> 16), at.1 + (y * cos - x * sin >> 16))
        };
        let pad = i64::from(PAD) * one;
        let turned = card.sampled(STACK.0, STACK.1, scale, fine.percent(), |px, py| {
            let point = back(back((px, py), hand, sin, cos), center, own_sin, own_cos);
            (point.0 - corner.0 - x * one + pad, point.1 - corner.1 - y * one + pad)
        });
        all.over(&turned.shadow(scale.size(9), 0, 51), 0, scale.size(8));
        all.over(&turned, 0, 0);
    };
    let blank = |canvas: &mut Canvas, back: u32| canvas.field(&Rect::sized(PAD, PAD, CARD.0, CARD.1), 12, ui::washed(BORDER), ui::washed(back));
    let (width, height) = (CARD.0 + 2 * PAD, CARD.1 + 2 * PAD);
    for (entry, (place, angle)) in behind.iter().zip([((7, -25), 30), ((-2, -49), -15)]).rev() {
        let mut card = Layer::draw(width, height, fine, |canvas| {
            blank(canvas, 0xf7f7f9);
            canvas.text_within(&mut cache, &NORMAL, 12, PAD + 41, PAD + 5 + (20 - NORMAL.line(12)) / 2, CARD.0 - 54, &entry.title(), ui::washed(MUTED));
        });
        card.over(&icon(app, entry, 20, fine), fine.to(PAD + 12), fine.to(PAD + 4));
        lay(card, place, angle);
    }
    if let Some((title, sign)) = face {
        let mut card = Layer::draw(width, height, fine, |canvas| {
            blank(canvas, SURFACE);
            let top = PAD + if note.is_empty() { 17 } else { 9 };
            canvas.text_within(&mut cache, &BOLD, SMALL_SIZE, PAD + 53, top + (17 - BOLD.line(SMALL_SIZE)) / 2, CARD.0 - 66, &title, ui::washed(INK));
            canvas.text_within(&mut cache, &NORMAL, 12, PAD + 53, PAD + 26 + (17 - NORMAL.line(12)) / 2, CARD.0 - 66, note, ui::washed(MUTED));
        });
        card.over(&sign, fine.to(PAD + 11), fine.to(PAD + 10));
        if count > 1 {
            let text = format!("{count}");
            let wide = (BOLD.width(&text, SMALL_SIZE) + 14).max(24);
            let badge = Rect::sized(PAD + CARD.0 + 9 - wide, PAD - 11, wide, 24);
            card.over(&Layer::draw(width, height, fine, |canvas| {
                canvas.rounded(&badge.grown(2), 14, 0xff_ffff);
                canvas.rounded(&badge, 12, ui::washed(ACCENT));
                canvas.text(&mut cache, &BOLD, SMALL_SIZE, badge.left + (wide - BOLD.width(&text, SMALL_SIZE)) / 2, badge.top + (24 - BOLD.line(SMALL_SIZE)) / 2, &text, 0xff_ffff);
            }), 0, 0);
        }
        lay(card, (0, 0), 0);
    }
    app.cache = cache;
    (all, (-scale.to(HAND.0), -scale.to(HAND.1)))
}
