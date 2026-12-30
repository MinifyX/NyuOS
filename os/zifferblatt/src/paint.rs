// SPDX-License-Identifier: GPL-2.0-or-later
//! Bausteine der Ansicht: Flächen aus Glas mit Schatten, der große Ring, Schrift und Zeichen. Jeder Knopf merkt sich gleich, wo er liegt und was er tut.
use crate::state::Act;
use alloc::vec::Vec;
use grafik::{around, mix, sign::{drawn, Stroke}, Canvas, Color, Font, Rect, TextCache, BOLD, NORMAL, TURN};

/// Farbe mit Deckkraft bis 255
pub type Tint = (Color, u32);

pub struct Hit {
    pub area: Rect,
    pub act: Act,
}
/// Womit auf dieser Seite gezeichnet wird. Auf hellem und dunklem Grund ist das jeweils anders.
#[derive(Clone, Copy)]
pub struct Palette {
    pub ink: Color,
    /// Text zweiter Ordnung, so viel davon deckt
    pub muted: u32,
    pub glass: Tint,
    pub glass_hot: Tint,
    pub edge: Tint,
    pub track: Tint,
    pub line: Tint,
    pub accent: Color,
    pub on_accent: Color,
    pub shadow: u32,
    /// Seitenfläche und Menüs, die Karten darauf, Schrift und Schrift zweiter Ordnung
    pub panel: Color,
    pub card: Color,
    pub text: Color,
    pub soft: Color,
}
pub struct Ui<'a, 'b> {
    pub canvas: &'a mut Canvas<'b>,
    pub cache: &'a mut TextCache,
    pub hits: Vec<Hit>,
    pub hot: Option<Act>,
    pub down: Option<Act>,
    /// Nur, wenn mit der Tastatur bedient wird
    pub focus: Option<Act>,
    pub look: Palette,
}
fn root(value: i64) -> i64 {
    (value.max(0) as u64).isqrt() as i64
}
/// Wie weit ein Punkt vom Rand eines abgerundeten Rechtecks weg ist, innen negativ. Alles in 1/256 echten Punkten.
/// Näher an der Mitte einer Ecke als `sure` ist sicher innen, dann wird nicht genau gerechnet.
fn away((x, y): (i64, i64), area: &[i64; 4], radius: i64, sure: i64) -> i64 {
    let dx = (area[0] + radius - x).max(x - (area[2] - radius));
    let dy = (area[1] + radius - y).max(y - (area[3] - radius));
    if dx <= 0 || dy <= 0 {
        return dx.max(dy) - radius;
    }
    let square = dx * dx + dy * dy;
    if sure > 0 && square < sure * sure { sure - radius } else { root(square) - radius }
}
/// So viel von einem Punkt liegt in der Form, bis 256.
fn cover(away: i64) -> i64 {
    (128 - away).clamp(0, 256)
}
/// Winkel im Uhrzeigersinn von oben, `TURN` ist ein Kreis.
pub fn angle(x: i64, y: i64) -> i64 {
    let (long, short) = (x.abs().max(y.abs()).max(1), x.abs().min(y.abs()));
    let ratio = short * 4096 / long;
    let part = ratio * 2 + ratio * (4096 - ratio) * 2847 / (4096 * 4096);
    let part = if x.abs() > y.abs() { TURN / 4 - part } else { part };
    let half = if y > 0 { TURN / 2 - part } else { part };
    if x < 0 { (TURN - half) % TURN } else { half }
}
/// Weicher Schein um einen Bogen, Farbe und wie viele Punkte weit
pub struct Arc {
    pub from: i64,
    pub length: i64,
    /// Halbe Dicke in 1/256 Punkten
    pub half: i32,
    pub glow: Option<(Color, u32, i32)>,
}
#[derive(Clone, Copy)]
pub struct Shadow {
    pub color: Color,
    pub alpha: u32,
    pub blur: i32,
    pub down: i32,
}
impl Ui<'_, '_> {
    pub fn hit(&mut self, area: Rect, act: Act) {
        self.hits.push(Hit { area, act });
    }
    pub fn is_hot(&self, act: Act) -> bool {
        self.hot == Some(act) || self.focus == Some(act)
    }
    /// Farbe des Grunds an dieser Stelle
    fn under(&mut self, x: i32, y: i32) -> Color {
        let scale = self.canvas.scale();
        let (x, y, mut found) = (scale.to(x), scale.to(y), 0);
        self.canvas.real().rows(&Rect::sized(x, y, 1, 1), |_, _, row| found = row[0]);
        found
    }
    /// Fläche mit runden Ecken. Der Schatten liegt nur darum herum, denn durch Glas sieht man hindurch.
    pub fn plate(&mut self, area: &Rect, radius: i32, fill: Tint, edge: Tint, shadow: Option<Shadow>) {
        let scale = self.canvas.scale();
        let real = scale.rect(area);
        let fine = [real.left, real.top, real.right, real.bottom].map(|value| i64::from(value) * 256);
        let radius = (i64::from(scale.size(radius)) * 256).min((fine[2] - fine[0]).min(fine[3] - fine[1]) / 2);
        let line = i64::from(scale.line(1)) * 256;
        let (blur, down) = shadow.map_or((0, 0), |shadow| (scale.size(shadow.blur).max(1), scale.size(shadow.down)));
        let all = if shadow.is_some() { real.join(&real.grown(blur).moved(0, down)) } else { real };
        self.canvas.real().rows(&all, |y, first, row| {
            let at = i64::from(y) * 256 + 128;
            // Weit genug von Rand und Ecken weg ist alles gleich, dort wird nur gemischt.
            let rim = (line >> 8) as i32 + 3;
            let side = if at > fine[1] + radius && at < fine[3] - radius { rim } else { rim.max((radius >> 8) as i32 + 1) };
            let clear = if at > fine[1] + line + 640 && at < fine[3] - line - 640 { real.left + side..real.right - side } else { 0..0 };
            if fill.1 > 0 && !clear.is_empty() {
                let long = row.len() as i32;
                let (from, to) = ((clear.start - first).clamp(0, long), (clear.end - first).clamp(0, long));
                if from < to {
                    row[from as usize..to as usize].iter_mut().for_each(|pixel| *pixel = if fill.1 >= 255 { fill.0 } else { mix(*pixel, fill.0, fill.1) });
                }
            }
            for (x, pixel) in (first..).zip(row) {
                if clear.contains(&x) {
                    continue;
                }
                let x = i64::from(x) * 256 + 128;
                let gone = away((x, at), &fine, radius, radius - line - 256);
                let inside = cover(gone);
                if let Some(shadow) = shadow.filter(|_| inside < 256) {
                    let (reach, gone) = (i64::from(blur) * 256, away((x, at - i64::from(down) * 256), &fine, radius, 0));
                    let part = ((reach - gone) * 128 / reach).clamp(0, 256);
                    let part = part * part * (768 - 2 * part) >> 16;
                    *pixel = mix(*pixel, shadow.color, (part * i64::from(shadow.alpha) * (256 - inside) >> 16) as u32);
                }
                if inside > 0 {
                    *pixel = mix(*pixel, fill.0, (inside * i64::from(fill.1) >> 8) as u32);
                    let rim = inside - cover(gone + line);
                    if rim > 0 && edge.1 > 0 {
                        *pixel = mix(*pixel, edge.0, (rim * i64::from(edge.1) >> 8) as u32);
                    }
                }
            }
        });
    }
    /// Glas mit leichtem Schatten, unter dem Mauszeiger heller
    pub fn glass(&mut self, area: &Rect, radius: i32, act: Option<Act>) {
        let look = self.look;
        let fill = if act.is_some_and(|act| self.is_hot(act)) { look.glass_hot } else { look.glass };
        self.plate(area, radius, fill, look.edge, Some(Shadow { color: 0x1b1a1f, alpha: look.shadow, blur: 12, down: 5 }));
    }
    /// Ein Bogen mit runden Enden um die Mitte. `color` kann nach dem Winkel fragen und bekommt die Höhe von 0 bis 256.
    pub fn arc(&mut self, middle: (i32, i32), radius: i32, arc: &Arc, color: impl Fn(&dyn Fn() -> i64, i64) -> Tint) {
        let scale = self.canvas.scale();
        let real = |value: i32| i64::from(value) * 256 * i64::from(scale.percent()) / 100;
        let (cx, cy, radius, half) = (real(middle.0), real(middle.1), real(radius), i64::from(arc.half) * i64::from(scale.percent()) / 100);
        let reach = arc.glow.map_or(0, |glow| real(glow.2));
        let outer = radius + half + reach + 256;
        let area = Rect::new(((cx - outer) >> 8) as i32, ((cy - outer) >> 8) as i32, ((cx + outer) >> 8) as i32 + 1, ((cy + outer) >> 8) as i32 + 1);
        let ends = [arc.from, arc.from + arc.length].map(|angle| around(angle, radius));
        let sure = if half > 256 { ((radius - half + 256).max(0).pow(2), (radius + half - 256).pow(2)) } else { (0, 0) };
        let (least, most) = ((radius - half - reach - 256).max(0), radius + half + reach + 256);
        self.canvas.real().rows(&area, |y, first, row| {
            let y = i64::from(y) * 256 + 128 - cy;
            // Das Loch in der Mitte überspringt es am Stück.
            let hole = ((root(least * least - y * y) - 256).max(0) / 256) as i32;
            let hole = (cx >> 8) as i32 - hole + 1..(cx >> 8) as i32 + hole;
            for (x, pixel) in (first..).zip(row) {
                if hole.contains(&x) {
                    continue;
                }
                let x = i64::from(x) * 256 + 128 - cx;
                let square = x * x + y * y;
                if square < least * least || square > most * most {
                    continue;
                }
                let angle = || angle(x, y);
                // Mitten im Band braucht es keinen genauen Abstand.
                let gone = if arc.length >= TURN || (angle() - arc.from).rem_euclid(TURN) <= arc.length { if square > sure.0 && square < sure.1 { half - 256 } else { (root(square) - radius).abs() } }
                    else { ends.iter().map(|end| root((x - end.0) * (x - end.0) + (y - end.1) * (y - end.1))).min().unwrap_or(0) } - half;
                let inside = cover(gone);
                if let Some((glow, alpha, _)) = arc.glow.filter(|_| inside < 256 && gone < reach) {
                    let part = ((reach - gone) * 256 / reach).clamp(0, 256);
                    *pixel = mix(*pixel, glow, (part * part * i64::from(alpha) * (256 - inside) >> 24) as u32);
                }
                if inside > 0 {
                    let (color, alpha) = color(&angle, (y + outer) * 128 / outer);
                    *pixel = mix(*pixel, color, (inside * i64::from(alpha) >> 8) as u32);
                }
            }
        });
    }
    /// Ein Ring mit Spur, `part` von 65536 ist voll. Ganz am Ende wird er dünner, statt zu verschwinden.
    pub fn ring(&mut self, middle: (i32, i32), size: i32, thick: i32, part: i64) {
        let (look, radius) = (self.look, (size - thick) / 2);
        self.arc(middle, radius, &Arc { from: 0, length: TURN, half: thick * 128, glow: None }, |_, _| look.track);
        if part > 0 {
            let half = (i64::from(thick) * 128 * part / (TURN / 80)).min(i64::from(thick) * 128) as i32;
            let (top, bottom) = (mix(look.accent, 0xffffff, 36), look.accent);
            let glow = (thick > 20).then_some((look.accent, 105, thick * 7 / 10));
            self.arc(middle, radius, &Arc { from: 0, length: part.min(TURN), half, glow }, |_, y| (mix(top, bottom, y.clamp(0, 255) as u32), 255));
        }
    }
    /// Schrift mit so viel Deckkraft bis 255. Der Grund darunter ist weich, deshalb reicht seine Farbe an einer Stelle.
    pub fn faded(&mut self, x: i32, y: i32, color: Color, alpha: u32) -> Color {
        if alpha >= 255 { color } else { mix(self.under(x, y), color, alpha) }
    }
    /// Text, senkrecht in der Mitte um `y`, und wo er aufhört
    pub fn text(&mut self, font: &'static Font, size: i32, x: i32, y: i32, text: &str, color: Color) -> i32 {
        self.canvas.text(self.cache, font, size, x, y - font.line(size) / 2, text, color)
    }
    pub fn within(&mut self, font: &'static Font, size: i32, (x, y): (i32, i32), width: i32, text: &str, color: Color) {
        self.canvas.text_within(self.cache, font, size, x, y - font.line(size) / 2, width, text, color);
    }
    pub fn center(&mut self, font: &'static Font, size: i32, (x, y): (i32, i32), text: &str, color: Color) {
        self.text(font, size, x - font.width(text, size) / 2, y, text, color);
    }
    pub fn right(&mut self, font: &'static Font, size: i32, (x, y): (i32, i32), text: &str, color: Color) {
        self.text(font, size, x - font.width(text, size), y, text, color);
    }
    /// Ziffern, die beim Zählen nicht wackeln. `place` sagt, ob `x` links, in der Mitte oder rechts ist: 0, 1, 2
    pub fn digits(&mut self, font: &'static Font, size: i32, (x, y): (i32, i32), place: i32, text: &str, color: Color) {
        // Große Ziffern stehen im Entwurf enger als normaler Text.
        let (cell, top) = (font.width("0", size) - size / 24, y - font.line(size) / 2);
        let wide = |c: char| if c.is_ascii_digit() { cell } else { font.width(c.encode_utf8(&mut [0; 4]), size) - size / 24 };
        let mut left = x - Self::digits_width(font, size, text) * place / 2;
        for c in text.chars() {
            let (all, mut room) = (wide(c), [0; 4]);
            let one = c.encode_utf8(&mut room);
            self.canvas.text(self.cache, font, size, left + (all - font.width(one, size)) / 2, top, one, color);
            left += all;
        }
    }
    pub fn digits_width(font: &'static Font, size: i32, text: &str) -> i32 {
        text.chars().map(|c| font.width(if c.is_ascii_digit() { '0' } else { c }.encode_utf8(&mut [0; 4]), size) - size / 24).sum()
    }
    /// Was `draw` malt, deckt nur so viel bis 255.
    pub fn dim(&mut self, area: &Rect, alpha: u32, draw: impl FnOnce(&mut Self)) {
        let real = self.canvas.scale().rect(area);
        let mut before = Vec::new();
        self.canvas.real().rows(&real, |_, _, row| before.extend_from_slice(row));
        draw(self);
        let mut old = before.iter();
        self.canvas.real().rows(&real, |_, _, row| row.iter_mut().zip(&mut old).for_each(|(new, &old)| *new = mix(old, *new, alpha)));
    }
    /// Text zweiter Ordnung auf dem Grund der Seite
    pub fn soft(&mut self, size: i32, x: i32, y: i32, text: &str) {
        let color = self.faded(x + 4, y, self.look.ink, self.look.muted);
        self.text(&NORMAL, size, x, y, text, color);
    }
    pub fn sign(&mut self, strokes: &[Stroke], (x, y): (i32, i32), size: i32, color: Color) {
        drawn(self.canvas, strokes, x - size / 2, y - size / 2, size, color, 16);
    }
    /// Runder Knopf aus Glas, der große in der Mitte ist farbig.
    pub fn round(&mut self, middle: (i32, i32), size: i32, act: Act, main: bool) -> Color {
        let size = if self.down == Some(act) { size * 95 / 100 } else if self.is_hot(act) { size * 104 / 100 } else { size };
        let area = Rect::sized(middle.0 - size / 2, middle.1 - size / 2, size, size);
        let look = self.look;
        self.hit(area, act);
        if main {
            self.plate(&area, size / 2, (look.accent, 255), (0, 0), Some(Shadow { color: look.accent, alpha: 128, blur: 24, down: 14 }));
            return look.on_accent;
        }
        self.glass(&area, size / 2, Some(act));
        look.ink
    }
    /// Länglicher Knopf mit Zeichen und Wort. Liefert, wo er aufhört.
    pub fn chip(&mut self, left: i32, middle: i32, height: i32, sign: &[Stroke], word: &str, act: Act) -> i32 {
        let width = Self::chip_width(word);
        let area = Rect::sized(left, middle - height / 2, width, height);
        self.glass(&area, height / 2, Some(act));
        self.hit(area, act);
        let ink = self.look.ink;
        self.sign(sign, (left + 24, middle), 20, ink);
        self.text(&BOLD, 15, left + 40, middle, word, ink);
        left + width
    }
    pub fn chip_width(word: &str) -> i32 {
        BOLD.width(word, 15) + 58
    }
    pub fn switch(&mut self, right: i32, middle: i32, on: bool, act: Act, off: Tint) {
        let area = Rect::sized(right - 58, middle - 17, 58, 34);
        self.plate(&area, 17, if on { (0x4f6bd8, 255) } else { off }, (0, 0), None);
        let left = if on { area.right - 31 } else { area.left + 3 };
        self.plate(&Rect::sized(left, middle - 14, 28, 28), 14, (0xffffff, 255), (0, 0), Some(Shadow { color: 0, alpha: 60, blur: 3, down: 1 }));
        self.hit(area.grown(6), act);
    }
}
