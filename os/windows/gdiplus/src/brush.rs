// SPDX-License-Identifier: GPL-2.0-or-later
//! Pinsel und Stifte. Farben sind 0xAARRGGBB.
use crate::{path::*, *};

#[derive(Clone)]
pub enum Brush {
    Solid(u32),
    /// Verlauf quer zu der Strecke von `from` nach `to`. Danach fängt er von vorn an, oder er läuft gespiegelt zurück.
    Line { from: Point, to: Point, colors: [u32; 2], mirrored: bool },
}
pub struct Pen {
    pub color: u32,
    pub width: f64,
    /// Liegt der Strich ganz im Umriss statt mitten darauf?
    pub inside: bool,
    /// Anfang und Ende offener Linien
    pub ends: [End; 2],
}
#[derive(Clone, Copy, PartialEq)]
pub enum End {
    Flat,
    Square,
    Round,
    Pointed,
}
/// Pfeile und andere Anker gibt es noch nicht, sie bleiben gerade. Ablehnen kann das hier niemand, Windows nimmt jeden Wert.
fn end(value: i32) -> End {
    match value {
        1 => End::Square,
        2 => End::Round,
        3 => End::Pointed,
        _ => End::Flat,
    }
}
/// Farbe mit eingerechneter Durchsicht, so wird gemischt.
pub fn premultiplied(color: u32) -> u32 {
    let alpha = color >> 24;
    if alpha == 255 {
        return color;
    }
    let part = |shift: u32| ((color >> shift & 255) * alpha + 127) / 255 << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}
impl Brush {
    /// Eingerechnete Farbe an dieser Stelle
    pub fn color(&self, point: Point) -> u32 {
        match self {
            Brush::Solid(color) => premultiplied(*color),
            Brush::Line { from, to, colors, mirrored } => {
                let (way, here) = (*to - *from, point - *from);
                let place = (here.x * way.x + here.y * way.y) / (way.x * way.x + way.y * way.y);
                let whole = place as i64 - i64::from(place < 0.0);
                let part = place - whole as f64;
                let part = if *mirrored && whole % 2 != 0 { 1.0 - part } else { part };
                let mixed = [24, 16, 8, 0].map(|shift| {
                    let [a, b] = colors.map(|color| f64::from(color >> shift & 255));
                    ((a + (b - a) * part + 0.5) as u32) << shift
                });
                premultiplied(mixed[0] | mixed[1] | mixed[2] | mixed[3])
            }
        }
    }
}

#[bridge::export]
pub unsafe extern "system" fn GdipCreateSolidFill(color: u32, brush: *mut u64) -> Status {
    if ready() { give(brush, Brush::Solid(color)) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateLineBrushI(from: *const [i32; 2], to: *const [i32; 2], first: u32, second: u32, wrap: i32, brush: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    // Ohne Wiederholung (4) gibt es keinen Verlauf.
    if from.is_null() || to.is_null() || !(0..=3).contains(&wrap) {
        return INVALID;
    }
    let point = |[x, y]: [i32; 2]| at(x.into(), y.into());
    let (from, to) = (point(from.read_unaligned()), point(to.read_unaligned()));
    if from == to {
        return NO_MEMORY; // Das meldet auch Windows für eine leere Strecke.
    }
    give(brush, Brush::Line { from, to, colors: [first, second], mirrored: wrap & 1 != 0 })
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneBrush(brush: u64, clone: *mut u64) -> Status {
    take::<Brush>(brush).map_or(INVALID, |brush| give(clone, brush.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteBrush(brush: u64) -> Status {
    drop_of::<Brush>(brush)
}
/// Einheit 0 und 2: Punkte auf dem Bildschirm. Andere sind für Stifte selten.
#[bridge::export]
pub unsafe extern "system" fn GdipCreatePen1(color: u32, width: f32, unit: i32, pen: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    match unit {
        0 | 2 if width.is_finite() => give(pen, Pen { color, width: f64::from(width), inside: false, ends: [End::Flat; 2] }),
        3..=6 => NOT_IMPLEMENTED,
        _ => INVALID,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeletePen(pen: u64) -> Status {
    drop_of::<Pen>(pen)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenMode(pen: u64, mode: i32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| (pen.inside = mode == 1, OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenStartCap(pen: u64, cap: i32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| (pen.ends[0] = end(cap), OK).1)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPenEndCap(pen: u64, cap: i32) -> Status {
    take::<Pen>(pen).map_or(INVALID, |pen| (pen.ends[1] = end(cap), OK).1)
}
