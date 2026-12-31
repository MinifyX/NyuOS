// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Farbpipette für den ganzen Bildschirm: eine Lupe am Zeiger, der Farbcode darunter und oben die letzten Farben
use crate::{card::{clear, Card, ROOM}, pick::{picture, Act}, signs, ICON};
use alloc::{format, string::String, vec::Vec};
use blatt::{ui::CROSS, Ui};
use grafik::{mix, plate::{plate, Shadow}, sign, theme::*, tone, Pixels, Rect, Scale, Surface, TextCache, BOLD, NORMAL};

/// So viele Punkte zeigt die Lupe in jeder Richtung, so groß ist jeder davon, und so weit ist sie vom Zeiger weg.
const CELLS: i32 = 13;
const CELL: i32 = 10;
const AWAY: i32 = 22;
const EDGE: i32 = 6;
const FOOT: i32 = 40;
/// So viele letzte Farben bleiben.
pub const KEPT: usize = 8;

#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub enum Format {
    #[default]
    Hex,
    Rgb,
    Hsl,
}
pub const FORMATS: [(Format, &str); 3] = [(Format::Hex, "HEX"), (Format::Rgb, "RGB"), (Format::Hsl, "HSL")];
impl Format {
    /// So kommt sie in die Zwischenablage.
    pub fn text(self, color: u32) -> String {
        let [red, green, blue] = [16, 8, 0].map(|by| (color >> by & 255) as i32);
        match self {
            Format::Hex => format!("#{:06X}", color & 0xff_ffff),
            Format::Rgb => format!("rgb({red}, {green}, {blue})"),
            Format::Hsl => {
                let (most, least) = (red.max(green).max(blue), red.min(green).min(blue));
                let (sum, span) = (most + least, most - least);
                let near = |value: i32, by: i32| (2 * value + by) / (2 * by);
                let turn = match span {
                    0 => 0,
                    _ if most == red => near((green - blue) * 60 + 360 * span, span) % 360,
                    _ if most == green => near((blue - red) * 60 + 120 * span, span),
                    _ => near((red - green) * 60 + 240 * span, span),
                };
                let full = if span == 0 { 0 } else { near(span * 100, if sum > 255 { 510 - sum } else { sum }) };
                format!("hsl({turn}, {full} %, {} %)", near(sum * 100, 510)).replace(" %", "%")
            }
        }
    }
}
/// Die gemerkten Farben und das Format als Text, und zurück. Was nicht passt, fällt weg.
pub fn write(format: Format, recent: &[u32]) -> String {
    let name = FORMATS.iter().find(|one| one.0 == format).map_or("", |one| one.1);
    recent.iter().fold(format!("{name}\n"), |all, &color| all + &Format::Hex.text(color) + "\n")
}
pub fn read(text: &str) -> (Format, Vec<u32>) {
    let mut lines = text.lines();
    let first = lines.next().unwrap_or("");
    let format = FORMATS.iter().find(|one| one.1 == first).map_or(Format::Hex, |one| one.0);
    (format, lines.filter_map(|line| u32::from_str_radix(line.strip_prefix('#').filter(|code| code.len() == 6)?, 16).ok()).take(KEPT).collect())
}
/// Merkt sich diese Farbe als letzte. Jede steht nur einmal da.
pub fn keep(recent: &mut Vec<u32>, color: u32) {
    recent.retain(|&other| other != color);
    recent.insert(0, color);
    recent.truncate(KEPT);
}
/// Heller oder dunkler Strich, der auf dieser Farbe zu sehen ist
fn beside(color: u32) -> u32 {
    let light = (color >> 16 & 255) * 299 + (color >> 8 & 255) * 587 + (color & 255) * 114;
    if light > 140_000 { 0x141422 } else { WHITE }
}
/// Der Ausschnitt um `at`, jeder Punkt als Kästchen aus `cell` echten Punkten. Außerhalb des Bildes ist es grau.
pub fn enlarged(image: &Surface, at: (i32, i32), cell: i32) -> Option<Surface> {
    let mut new = Surface::new(CELLS * cell, CELLS * cell, 0)?;
    let bounds = image.bounds();
    for row in 0..CELLS {
        let y = at.1 + row - CELLS / 2;
        let line: Vec<u32> = (0..CELLS).map(|column| {
            let x = at.0 + column - CELLS / 2;
            if bounds.contains(x, y) { image.read(y)[x as usize] & 0xff_ffff } else { 0x5f5d66 }
        }).collect();
        for down in 0..cell {
            for (pixel, x) in new.row(row * cell + down).iter_mut().zip(0..) {
                let own = line[(x / cell) as usize];
                // Ein feines Gitter, damit man die Punkte zählen kann
                *pixel = if cell > 4 && (down == cell - 1 || x % cell == cell - 1) { mix(own, beside(own), 26) } else { own };
            }
        }
    }
    // Der Punkt in der Mitte zählt.
    let (from, to) = (CELLS / 2 * cell - 1, (CELLS / 2 + 1) * cell);
    let ink = beside(line_color(image, at));
    for y in from - 1..=to {
        for x in from - 1..=to {
            if y <= from || x <= from || y >= to - 1 || x >= to - 1 {
                new.row(y)[x as usize] = ink;
            }
        }
    }
    Some(new)
}
pub fn line_color(image: &Surface, at: (i32, i32)) -> u32 {
    let bounds = image.bounds();
    let (x, y) = (at.0.clamp(0, bounds.right - 1), at.1.clamp(0, bounds.bottom - 1));
    image.read(y)[x as usize] & 0xff_ffff
}
/// Lupe und Farbcode neben dem Zeiger, `at` in echten Punkten
pub fn lens(ui: &mut Ui<Act>, image: &Surface, at: (i32, i32), format: Format, (width, height): (i32, i32)) {
    let scale = ui.canvas.scale();
    let color = line_color(image, at);
    let text = format.text(color);
    let big = CELLS * CELL;
    let wide = (big + 2 * EDGE).max(BOLD.width(&text, 14) + 56);
    let high = big + EDGE + FOOT;
    let (x, y) = (scale.from(at.0), scale.from(at.1));
    // Rechts unten vom Zeiger, am Rand auf der anderen Seite
    let left = if x + AWAY + wide + 8 > width { x - AWAY - wide } else { x + AWAY };
    let top = if y + AWAY + high + 8 > height { y - AWAY - high } else { y + AWAY };
    let area = Rect::sized(left, top, wide, high);
    ui.plate(&area, 14, (tone(SURFACE), 255), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 110, blur: 26, down: 9 }));
    let place = Rect::sized(area.left + (wide - big) / 2, area.top + EDGE, big, big);
    let real = scale.rect(&place);
    if let Some(shown) = enlarged(image, at, (real.width() / CELLS).max(1)) {
        let rest = (real.width() - shown.bounds().width()) / 2;
        picture(&mut ui.canvas, &shown, (real.left + rest, real.top + rest), scale.size(9));
    }
    let foot = Rect { top: place.bottom, ..area };
    let dot = Rect::sized(area.left + (wide - BOLD.width(&text, 14) - 28) / 2, foot.top + (foot.height() - 18) / 2, 18, 18);
    ui.plate(&dot, 6, (color, 255), (mix(color, tone(INK), 60), 255), None);
    ui.line(&BOLD, 14, dot.right + 10, &foot, &text, tone(INK));
}
/// Oben: das Format, die letzten Farben und das Kreuz
pub fn bar(ui: &mut Ui<Act>, width: i32, format: Format, recent: &[u32]) {
    let name = FORMATS.iter().find(|one| one.0 == format).map_or("", |one| one.1);
    const HINT: &str = "Klicken kopiert die Farbe";
    let hint = NORMAL.width(HINT, 14);
    let row = recent.len() as i32 * 34;
    let long = 52 + hint + 14 + 86 + if recent.is_empty() { 0 } else { 17 + row } + 17 + 38 + 8;
    let area = Rect::sized((width - long) / 2, 22, long, 52);
    ui.plate(&area, 15, (mix(tone(SURFACE), tone(CANVAS), 90), 240), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 110, blur: 26, down: 9 }));
    ui.hit(area, Act::Bar);
    let icon = Rect::sized(area.left + 8, area.top + 11, 30, 30);
    ui.plate(&icon, 9, (ICON, 255), (mix(ICON, 0, 40), 255), None);
    ui.sign(signs::DROPPER, &icon, 19, WHITE);
    ui.line(&NORMAL, 14, area.left + 52, &area, HINT, tone(INK));
    let place = Rect::sized(area.left + 52 + hint + 14, area.top + 7, 86, 38);
    ui.hover(&place, 10, Act::Formats);
    ui.line(&BOLD, 14, place.left + 14, &place, name, tone(INK));
    ui.sign(sign::DOWN, &Rect { left: place.right - 30, right: place.right - 12, ..place }, 14, tone(INK));
    ui.hit(place, Act::Formats);
    let mut x = place.right;
    let line = |ui: &mut Ui<Act>, x: &mut i32| {
        ui.canvas.fill(&Rect::sized(*x + 8, area.top + 16, 1, 20), tone(HAIRLINE));
        *x += 17;
    };
    if !recent.is_empty() {
        line(ui, &mut x);
        for (at, &color) in recent.iter().enumerate() {
            let place = Rect::sized(x, area.top + 9, 34, 34);
            ui.hover(&place, 10, Act::Recent(at));
            ui.plate(&place.grown(-5), 12, (color, 255), (mix(color, tone(INK), 60), 255), None);
            ui.hit(place, Act::Recent(at));
            x = place.right;
        }
    }
    line(ui, &mut x);
    let place = Rect::sized(x, area.top + 7, 38, 38);
    ui.hover(&place, 10, Act::Cancel);
    ui.sign(CROSS, &place, 18, tone(INK));
    ui.hit(place, Act::Cancel);
}
/// Danach unten rechts: diese Farbe liegt in der Zwischenablage.
pub fn copied(cache: &mut TextCache, scale: Scale, color: u32, text: &str, good: bool) -> Option<Card> {
    let wide = (BOLD.width(text, 15).max(NORMAL.width("Nicht kopiert", 13)) + 88).max(210);
    let area = Rect::sized(ROOM, ROOM, wide, 72);
    let size = (scale.size(wide + 2 * ROOM), scale.size(72 + 2 * ROOM));
    let pixels = clear(size, scale, |canvas| {
        plate(canvas, &area, 14, (mix(tone(SURFACE), tone(CANVAS), 70), 255), (tone(BORDER), 255), Some(Shadow { color: 0x0c0c1a, alpha: 90, blur: 22, down: 7 }));
        let round = Rect::sized(area.left + 14, area.top + 14, 44, 44);
        plate(canvas, &round, 13, (color, 255), (mix(color, tone(INK), 60), 255), None);
        canvas.text(cache, &BOLD, 15, round.right + 14, area.top + 15, text, tone(INK));
        canvas.text(cache, &NORMAL, 13, round.right + 14, area.top + 38, if good { "Kopiert" } else { "Nicht kopiert" }, tone(MUTED));
    })?;
    Some(Card { pixels, size, close: Rect::default() })
}
