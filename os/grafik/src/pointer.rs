// SPDX-License-Identifier: GPL-2.0-or-later
//! Mauszeiger. Jeder besteht aus wenigen Strichen und Flächen mit runden Ecken. Gerechnet wird der Abstand jedes
//! Punktes zu ihnen, dadurch ist der helle Rand überall gleich breit.
use crate::{logo::{angle, around, length, logo_at, LOGO_TIME, TURN}, mix, theme::{DANGER, INK}, Canvas, Color, Mask, Rect, Scale};
use alloc::{vec, vec::Vec};
use nt::window::*;

/// Alle Maße in Zehntelpunkten ab der Stelle, auf die der Zeiger zeigt
type Point = (i32, i32);
enum Part {
    /// Strich mit runden Enden: von, nach, halbe Breite
    Line(Point, Point, i32),
    /// Kreisbogen mit runden Enden: Mitte, Radius, halbe Breite, Anfang und Länge in Grad im Uhrzeigersinn von oben
    Arc(Point, i32, i32, i64, i64),
    /// Fläche, deren Ecken um so viel nach außen gerundet sind
    Shape(&'static [Point], i32),
    /// Heller Strich darin
    Gap(Point, Point, i32),
}
use Part::*;

/// Breite des hellen Randes
const EDGE: i32 = 11;
const WHITE: u32 = 0xffffff;
/// Was ein Zeiger in jeder Form höchstens bedeckt
const AREA: Rect = Rect { left: -15, top: -15, right: 29, bottom: 29 };

pub fn pointer_area((x, y): Point) -> Rect {
    AREA.moved(x, y)
}

/// Was er in so viel Prozent seiner Größe bedeckt
pub fn pointer_area_sized((x, y): Point, percent: i32) -> Rect {
    let out = |at: i32| at * percent / 100 + at.signum();
    Rect::new(out(AREA.left), out(AREA.top), out(AREA.right), out(AREA.bottom)).moved(x, y)
}

/// Ring um eine Stelle, mit Radius 0 eine Scheibe. Radius und halbe Breite in 1/256 Punkt, `amount` bis 255
pub fn halo(canvas: &mut Canvas, (x, y): Point, radius: i64, half: i64, color: Color, amount: u32) {
    let scale = canvas.scale();
    let (x, y, percent) = (scale.to(x), scale.to(y), i64::from(scale.percent()));
    let [radius, half] = [radius, half].map(|size| size * percent / 100);
    let far = ((radius + half) / 256 + 2) as i32;
    canvas.real().rows(&Rect::new(x - far, y - far, x + far + 1, y + far + 1), |row_y, first, row| {
        for (at, pixel) in row.iter_mut().enumerate() {
            let away = length(i64::from(first + at as i32 - x) * 256, i64::from(row_y - y) * 256);
            let cover = (128 - ((away - radius).abs() - half)).clamp(0, 255) as u32;
            *pixel = mix(*pixel, color, cover * amount / 255);
        }
    });
}
/// So weich ist der Rand des hellen Kreises, in Punkten
pub const SPOT_EDGE: i32 = 20;
/// Dunkelt alles ab, was weiter als `radius` Punkte von der Stelle weg ist, und hellt darin um `light` auf. Beides geht bis 255.
pub fn spot(canvas: &mut Canvas, area: &Rect, (x, y): Point, radius: i32, amount: u32, light: u32) {
    let scale = canvas.scale();
    let (x, y, inner, outer) = (scale.to(x), scale.to(y), scale.to(radius), scale.to(radius + SPOT_EDGE));
    canvas.real().rows(&scale.around(area), |row_y, first, row| {
        // Nur im Kreis selbst zählt jeder Punkt einzeln.
        let (down, outer_square) = (i64::from(row_y - y), i64::from(outer) * i64::from(outer));
        let half = (outer_square - down * down).max(0).isqrt() as i32;
        let [from, to] = [x - half, x + half].map(|at| (at - first).clamp(0, row.len() as i32) as usize);
        for (at, pixel) in row.iter_mut().enumerate() {
            let part = if at < from || at >= to {
                255
            } else {
                let across = i64::from(first + at as i32 - x);
                let away = (across * across + down * down).isqrt() as i32;
                255 * (away - inner).clamp(0, outer - inner) as u32 / (outer - inner).max(1) as u32
            };
            let lit = if light > 0 && part < 255 { mix(*pixel, WHITE, light * (255 - part) / 255) } else { *pixel };
            *pixel = mix(lit, 0, amount * part / 255);
        }
    });
}

/// Fertig gerechneter Zeiger: heller Rand, Farbe und Deckung je Punkt, dunkle Teile
struct Look {
    step: u32,
    scale: Scale,
    edge: Mask,
    paint: Vec<(Color, u8)>,
    ink: Mask,
}
#[derive(Default)]
pub struct Pointers([Option<Look>; CURSOR_NONE as usize]);
impl Pointers {
    /// So viele Bilder hat eine Runde des Logos beim Warten.
    pub const STEPS: u32 = 25;
    pub fn moves(kind: u32) -> bool {
        matches!(kind, CURSOR_WAIT | CURSOR_BUSY)
    }
    /// `step` zählt nur bei Zeigern, die sich bewegen.
    pub fn draw(&mut self, canvas: &mut Canvas, at: Point, kind: u32, step: u32) {
        self.draw_sized(canvas, at, kind, step, 100);
    }
    /// Dasselbe in so viel Prozent der üblichen Größe. Er wird dafür neu gerechnet und bleibt scharf.
    pub fn draw_sized(&mut self, canvas: &mut Canvas, (x, y): Point, kind: u32, step: u32, percent: i32) {
        if kind == CURSOR_NONE {
            return;
        }
        let kind = if kind < CURSOR_NONE { kind } else { CURSOR_ARROW };
        let step = if Self::moves(kind) { step % Self::STEPS } else { 0 };
        let (known, usual) = (&mut self.0[kind as usize], canvas.scale());
        let scale = usual.part(percent);
        if known.as_ref().is_none_or(|look| (look.step, look.scale) != (step, scale)) {
            *known = Some(look(kind, step, scale));
        }
        let (x, y) = (usual.to(x), usual.to(y));
        let mut canvas = canvas.real();
        let Some(look) = known else { return };
        canvas.mask(&look.edge, x, y, WHITE);
        let area = look.edge.bounds;
        canvas.rows(&area.moved(x, y), |row_y, first, row| {
            let start = (row_y - y - area.top) * area.width() + first - x - area.left;
            for (pixel, &(color, amount)) in row.iter_mut().zip(&look.paint[start as usize..]) {
                *pixel = mix(*pixel, color, amount.into());
            }
        });
        canvas.mask(&look.ink, x, y, INK);
    }
}

/// Die bunten Farben, sie gehen im Kreis ineinander über.
const RAINBOW: [Color; 6] = [0xff4d8d, 0xff9a3c, 0xffd93b, 0x3ddc84, 0x38b6ff, 0x9b5cff];
/// Farbe an einer Stelle des Kreises, 256 ist von einer Farbe zur nächsten
pub fn rainbow(place: i64) -> Color {
    let place = place.rem_euclid(256 * 6) as usize;
    mix(RAINBOW[place / 256], RAINBOW[(place / 256 + 1) % 6], (place % 256) as u32)
}

const ARROW: Part = Shape(&[(7, 10), (7, 171), (43, 135), (101, 133)], 7);

fn parts(kind: u32) -> Vec<Part> {
    match kind {
        CURSOR_TEXT => vec![Line((0, -68), (0, 68), 5), Line((0, -68), (-24, -82), 5), Line((0, -68), (24, -82), 5),
            Line((0, 68), (-24, 82), 5), Line((0, 68), (24, 82), 5)],
        CURSOR_HAND => vec![Line((0, 16), (0, 110), 15), Line((32, 80), (32, 130), 15), Line((64, 87), (64, 130), 15),
            Line((95, 98), (95, 140), 14), Line((-40, 104), (-12, 142), 14),
            Shape(&[(0, 110), (94, 115), (94, 146), (76, 186), (20, 186), (-12, 142)], 15),
            Gap((16, 82), (16, 116), 4), Gap((48, 87), (48, 118), 4), Gap((80, 95), (80, 120), 4)],
        CURSOR_WAIT => vec![],
        CURSOR_CROSS => vec![Line((-84, 0), (-30, 0), 5), Line((30, 0), (84, 0), 5), Line((0, -84), (0, -30), 5),
            Line((0, 30), (0, 84), 5), Line((0, 0), (0, 0), 7)],
        CURSOR_LEFT_RIGHT => both(28, |along, across| (along, across)),
        CURSOR_UP_DOWN => both(28, |along, across| (across, along)),
        // Um 45 Grad gedreht, 181/256 ist 1 durch Wurzel 2
        CURSOR_DIAGONAL => both(28, |along, across| ((along - across) * 181 / 256, (along + across) * 181 / 256)),
        CURSOR_OTHER_DIAGONAL => both(28, |along, across| ((along + across) * 181 / 256, (across - along) * 181 / 256)),
        CURSOR_MOVE => {
            let mut all = both(20, |along, across| (along * 11 / 10, across));
            all.extend(both(20, |along, across| (across, along * 11 / 10)));
            all
        }
        CURSOR_NO => vec![],
        CURSOR_HELP | CURSOR_BUSY => vec![ARROW],
        CURSOR_UP => vec![Line((0, 10), (0, 160), 7), Line((0, 10), (-36, 46), 7), Line((0, 10), (36, 46), 7)],
        _ => vec![ARROW],
    }
}
/// Bunte Teile
fn tinted(kind: u32) -> Vec<Part> {
    match kind {
        CURSOR_NO => {
            vec![Arc((0, 0), 74, 10, 0, 360), Line((-52, -52), (52, 52), 10)]
        }
        CURSOR_HELP => vec![Arc((155, 98), 22, 8, 275, 235), Arc((177, 136), 22, 8, 270, 60), Line((155, 163), (155, 163), 10)],
        _ => vec![],
    }
}
/// Pfeil in beide Richtungen, `head` ist die Größe der Spitzen
fn both(head: i32, place: impl Fn(i32, i32) -> Point) -> Vec<Part> {
    let line = |a: Point, b: Point| Line(place(a.0, a.1), place(b.0, b.1), 7);
    vec![line((-88, 0), (88, 0)), line((-88, 0), (head - 88, -head)), line((-88, 0), (head - 88, head)), line((88, 0), (88 - head, -head)),
        line((88, 0), (88 - head, head))]
}

/// Ab hier in 1/256 Punkt
fn fine(tenths: i32) -> i64 {
    i64::from(tenths) * 256 / 10
}
fn to_line((x, y): (i64, i64), a: Point, b: Point) -> i64 {
    let [ax, ay, bx, by] = [a.0, a.1, b.0, b.1].map(fine);
    let (dx, dy, px, py) = (bx - ax, by - ay, x - ax, y - ay);
    let length = (dx * dx + dy * dy).max(1);
    // Nächste Stelle auf dem Strich, 0 bis 4096
    let along = ((px * dx + py * dy) * 4096 / length).clamp(0, 4096);
    let (x, y) = (px - dx * along / 4096, py - dy * along / 4096);
    ((x * x + y * y) as u64).isqrt() as i64
}
fn to_arc((x, y): (i64, i64), middle: Point, radius: i64, from: i64, long: i64) -> i64 {
    let (x, y) = (x - fine(middle.0), y - fine(middle.1));
    let [from, long] = [from, long].map(|degrees| degrees * TURN / 360);
    if (angle(x, y) - from).rem_euclid(TURN) <= long {
        return (length(x, y) - radius).abs();
    }
    let end = |at| { let (ex, ey) = around(at, radius); length(x - ex, y - ey) };
    end(from).min(end(from + long))
}
fn to_shape(at: (i64, i64), points: &[Point]) -> i64 {
    let (mut nearest, mut inside) = (i64::MAX, false);
    for (i, &a) in points.iter().enumerate() {
        let b = points[(i + 1) % points.len()];
        nearest = nearest.min(to_line(at, a, b));
        let [ax, ay, bx, by] = [a.0, a.1, b.0, b.1].map(fine);
        if (ay > at.1) != (by > at.1) {
            // Kreuzt der Strahl nach rechts diese Kante?
            let side = (bx - ax) * (at.1 - ay) - (at.0 - ax) * (by - ay);
            inside ^= (side > 0) == (by > ay);
        }
    }
    if inside { -nearest } else { nearest }
}
fn to_parts(at: (i64, i64), parts: &[Part]) -> i64 {
    let (mut form, mut gap) = (FAR, FAR);
    for part in parts {
        match *part {
            Line(a, b, half) => form = form.min(to_line(at, a, b) - fine(half)),
            Arc(middle, radius, half, from, long) => form = form.min(to_arc(at, middle, fine(radius), from, long) - fine(half)),
            Shape(points, round) => form = form.min(to_shape(at, points) - fine(round)),
            Gap(a, b, half) => gap = gap.min(to_line(at, a, b) - fine(half)),
        }
    }
    form.max(-gap)
}
/// Weiter weg als alles, was ein Zeiger bedeckt
const FAR: i64 = 1 << 20;

/// Drehendes Logo, solange gewartet wird: Mitte, Radius, halbe Strichbreite und Radius des Punkts in der Mitte
fn spinner(kind: u32) -> Option<(i32, i32, i32, i32)> {
    match kind {
        CURSOR_WAIT => Some((0, 80, 15, 19)),
        CURSOR_BUSY => Some((156, 48, 11, 13)),
        _ => None,
    }
}

fn look(kind: u32, step: u32, scale: Scale) -> Look {
    let area = scale.rect(&AREA);
    let count = (area.width() * area.height()) as usize;
    let empty = || Mask { bounds: area, cover: Vec::with_capacity(count) };
    let (mut edge, mut ink, mut paint) = (empty(), empty(), Vec::with_capacity(count));
    let (dark, bright) = (parts(kind), tinted(kind));
    let percent = i64::from(scale.percent());
    for y in area.top..area.bottom {
        for x in area.left..area.right {
            // Von Mitte zu Mitte, so bleiben Striche durch die Mitte scharf.
            let at = (i64::from(x) * 25600 / percent, i64::from(y) * 25600 / percent);
            let (mut dark, mut bright) = (to_parts(at, &dark), to_parts(at, &bright));
            let mut whole = dark.min(bright);
            let mut color = match kind {
                CURSOR_NO => DANGER,
                // Schräg über die ganze Höhe einmal durch alle Farben
                _ => rainbow((at.0 + 2 * at.1) / 8),
            };
            let spins = spinner(kind);
            if let Some((middle, radius, half, dot)) = spins {
                let from = (at.0 - fine(middle), at.1 - fine(middle));
                let turn = i64::from(step) * LOGO_TIME / i64::from(Pointers::STEPS);
                let (ring, arc, tint) = logo_at(from, fine(radius), turn);
                let ring = (ring - fine(half)).min(length(from.0, from.1) - fine(dot));
                let arc = arc - fine(half);
                // Innen weiß, sonst blieben auf Dunkel nur Umrisse übrig.
                let plate = length(from.0, from.1) - fine(radius);
                (dark, bright, whole, color) = (dark.min(ring), arc, whole.min(ring).min(arc).min(plate), tint);
            }
            let cover = |distance: i64| (128 - distance * percent / 100).clamp(0, 255) as u8;
            edge.cover.push(cover(whole - fine(EDGE)));
            let (mut dark, mut bright) = (u32::from(cover(dark)), u32::from(cover(bright)));
            if spins.is_some() {
                // Dunkel kommt zuletzt, darf aber nur zeigen, was der bunte Bogen frei lässt.
                dark = dark.saturating_sub(bright);
                bright = bright * 255 / (255 - dark).max(1);
            }
            paint.push((color, bright.min(255) as u8));
            ink.cover.push(dark as u8);
        }
    }
    Look { step, scale, edge, paint, ink }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Color, Surface};
    extern crate std;

    /// Kein Zeiger darf an den Rand seines Bereichs stoßen, sonst bliebe beim Bewegen etwas stehen.
    #[test]
    fn pointers_fit() {
        let all = Scale::STEPS.into_iter().flat_map(|percent| (0..CURSOR_NONE).flat_map(move |kind| (0..Pointers::STEPS).map(move |step| (percent, kind, step))));
        for (percent, kind, step) in all {
            if step > 0 && !Pointers::moves(kind) {
                continue;
            }
            let Look { edge, ink, paint, .. } = look(kind, step, Scale::new(percent));
            let area = edge.bounds;
            let covers = ink.cover.iter().copied().chain(paint.iter().map(|paint| paint.1));
            assert!(covers.into_iter().any(|cover| cover > 180), "{kind}");
            for y in area.top..area.bottom {
                let row = edge.row(y);
                let border = y == area.top || y == area.bottom - 1;
                assert!(row[0] == 0 && row[row.len() - 1] == 0 && !(border && row.iter().any(|&c| c != 0)), "{kind}");
            }
        }
    }
    /// Zeigt alle: `cargo test -p grafik -- --ignored`, danach `target/zeiger.ppm`.
    #[test]
    #[ignore]
    fn sample() {
        const STEP: i32 = 48;
        let mut image = Surface::new(STEP * 7, STEP * 4, 1).unwrap();
        let mut pointers = Pointers::default();
        {
            let mut canvas = Canvas::new(&mut image);
            canvas.fill(&Rect::new(0, 0, STEP * 7, STEP * 2), 0xd4d7e0 as Color);
            canvas.fill(&Rect::new(0, STEP * 2, STEP * 7, STEP * 4), 0x17161c as Color);
            for i in 0..28 {
                let (column, row) = (i % 7, i / 7);
                pointers.draw(&mut canvas, (column * STEP + 17, row * STEP + 17), (i % 14) as u32, 24);
            }
        }
        write_image("zeiger", &mut image, STEP * 7, STEP * 4);
    }
    fn write_image(name: &str, image: &mut Surface, width: i32, height: i32) {
        let mut out = std::format!("P6 {width} {height} 255\n").into_bytes();
        for y in 0..height {
            out.extend(image.read(y).iter().flat_map(|c| [(c >> 16) as u8, (c >> 8) as u8, *c as u8]));
        }
        std::fs::write(std::format!("{}/../target/{name}.ppm", env!("CARGO_MANIFEST_DIR")), out).unwrap();
    }
}
