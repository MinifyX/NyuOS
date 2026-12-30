// SPDX-License-Identifier: GPL-2.0-or-later
//! Bildchen für die Karten im Editor: ein kleines Stück Nacht mit dem darauf, was die Karte tut
use crate::{lock::TEMPLATES, stage, wallpaper};
use alloc::string::String;
use grafik::{mix, show::{Flake, Shape}, sign::{self, Stroke}, trail::{self, Anchor, Scenery, Trail}, Canvas, Color, Path, Pixels, Rect, Surface, TextCache, BOLD, NORMAL};
use nt::lock::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    Clock,
    Date,
    Ring,
    Seconds,
}
#[derive(Clone, Copy)]
pub enum Thumb<'a> {
    /// Mit Uhrzeit und Datum von jetzt
    Part(Kind, &'a [String; 2]),
    Show(u32),
    Brush(u8),
    /// Ein gezogener Effekt, `trail::PRISM` bis `trail::GLOW`
    Drawn(u8),
    Template(usize),
    Bar,
}
const NIGHT: (Color, Color) = (0x39427a, 0x1b1d40);

/// Zeichnet es mit runden Ecken. Fehlt der Speicher, bleibt die Stelle leer.
pub fn draw(canvas: &mut Canvas, cache: &mut TextCache, area: &Rect, radius: i32, thumb: Thumb) {
    let scale = wallpaper::scale();
    let (width, height) = (area.width(), area.height());
    let real = scale.rect(area);
    let Some(mut image) = Surface::scaled(width, height, scale, 0) else { return };
    let bottom = image.bounds().bottom;
    (0..bottom).for_each(|y| image.row(y).fill(mix(NIGHT.0, NIGHT.1, (y * 255 / bottom.max(1)) as u32)));
    let small = &mut Canvas::new(&mut image);
    let mut middle = |canvas: &mut Canvas, size: i32, text: &str| canvas.text(cache, &BOLD, size, (width - BOLD.width(text, size)) / 2, (height - BOLD.line(size)) / 2, text, 0xffffff);
    match thumb {
        Thumb::Part(Kind::Clock, time) => {
            let text = time[0].split(' ').next().unwrap_or("");
            middle(small, 15, text.get(..5).unwrap_or(text));
        }
        Thumb::Part(Kind::Date, time) => {
            middle(small, 15, time[1].split(' ').nth(1).unwrap_or(""));
        }
        Thumb::Part(Kind::Seconds, _) => {
            middle(small, 15, ":37");
        }
        Thumb::Part(Kind::Ring, _) => ring(small, (width / 2, height / 2), height * 7 / 10),
        Thumb::Show(kind) => flakes(small, (width, height), kind),
        Thumb::Brush(0) => {
            let turn = |(x, y): (i32, i32)| (width * 128 + (x * 13 + y * 7) / 15, height * 128 + (y * 13 - x * 7) / 15);
            for (rect, color) in [(Rect::new(-15, -8, -3, 8), 0xff8fb0), (Rect::new(-5, -8, 15, 8), 0xffffff)] {
                let mut path = Path::default();
                path.rounded(rect, 3, 3);
                small.path(path.mapped(turn), color);
            }
        }
        Thumb::Brush(BRUSH_GLITTER) => for (x, y, size) in [(30, 32, 11), (60, 58, 9), (74, 26, 7)] {
            put(small, (width, height), (x, y), Shape::Star(size * 256), 0xffffff, 255);
        },
        Thumb::Brush(BRUSH_FIRE) => for (size, color) in [(17, 0xff7a2a), (10, 0xffd93b)] {
            let (x, low) = (width * 128, (height - 7) * 256);
            let to = |dx: i32, dy: i32| (x + dx * size * 16, low - dy * size * 16);
            let mut path = Path::default();
            path.go(to(0, 34).0, to(0, 34).1);
            path.curve(to(3, 24), to(12, 20), to(11, 9));
            path.curve(to(10, 2), to(5, 0), to(0, 0));
            path.curve(to(-6, 0), to(-11, 3), to(-11, 10));
            path.curve(to(-11, 16), to(-7, 18), to(-5, 22));
            path.curve(to(-3, 26), to(-1, 28), to(0, 34));
            path.close();
            small.path(path, color);
        },
        Thumb::Brush(brush) => flakes(small, (width, height), match brush {
            BRUSH_FOG => SHOW_FOG,
            BRUSH_DUST => SHOW_DUST,
            BRUSH_SNOW => SHOW_SNOW,
            BRUSH_RAIN => SHOW_RAIN,
            _ => SHOW_FIREFLIES,
        }),
        Thumb::Drawn(kind) => drawn(small, (width, height), kind),
        Thumb::Template(i) => {
            let (_, place, size, flags) = TEMPLATES[i];
            let (x, y) = (place[0] as i32 * width / 1000, place[1] as i32 * height / 1000);
            if flags & LOCK_RING != 0 {
                ring(small, (x, y), height * 74 / 100);
            }
            let (text, size) = (if flags & LOCK_SECONDS != 0 { "21:14:37" } else { "21:14" }, 12 + size as i32);
            small.text(cache, &NORMAL, size, x - NORMAL.width(text, size) / 2, y - NORMAL.line(size) / 2, text, 0xffffff);
        }
        Thumb::Bar => crate::preview::bar(small, &Rect::new(0, 0, width, height).grown(-5), crate::taskbar::look(), 11, true),
    }
    let size = (image.bounds().right, image.bounds().bottom);
    let pixels: alloc::vec::Vec<Color> = (0..size.1).flat_map(|y| image.read(y)).copied().collect();
    stage::stamp(canvas, &real, scale.size(radius), &pixels, size);
}
fn drawn(canvas: &mut Canvas, size: (i32, i32), kind: u8) {
    match kind {
        // Beide bewegen nur das Bild. Auf dem Bildchen steht, wie.
        trail::WAVES => for row in 0..4 {
            for x in 0..=48 {
                let up = grafik::around(i64::from(x * 4096 + row * 14_000), 900).0 as i32;
                Flake { at: (x * size.0 * 256 / 48, (28 + row * 15) * size.1 * 256 / 100 + up), shape: Shape::Dot(330), color: 0x9fd4ff, amount: (230 - 40 * row) as u8 }.draw(canvas);
            }
        },
        trail::WIND => for (x, y, long) in [(20, 30, 60), (44, 48, 48), (14, 66, 52), (56, 80, 34)] {
            Flake { at: (x * size.0 * 256 / 100, y * size.1 * 256 / 100), shape: Shape::Streak((long * size.0 * 256 / 100, -size.1 * 12), 420, true), color: 0xe6efff, amount: 230 }.draw(canvas);
        },
        _ => {
            let anchors = [Anchor { at: (-9000, 8200), into: (0, 0), out: (5000, 600) }, Anchor { at: (9000, 2200), into: (-6000, 0), out: (0, 0) }].to_vec();
            let width = match kind { trail::PRISM => 300, trail::GLOW => 240, _ => 420 };
            let one = Trail { on: 0, kind, mirrored: false, strength: 80, bend: 100, width, number: 3, shape: trail::Shape::Path { anchors, closed: false } };
            // Zwanzigfach verkleinert wären Sterne und Blätter nur Punkte, deshalb ist es ein Ausschnitt.
            let scenery = Scenery::new(&[one], 0, size);
            scenery.light_into(canvas, 255);
            let mut all = alloc::vec::Vec::new();
            scenery.flakes(61_300, 255, 40, &mut all);
            all.iter().for_each(|flake| flake.draw(canvas));
        }
    }
}
fn ring(canvas: &mut Canvas, (x, y): (i32, i32), side: i32) {
    let (left, top) = (x - side / 2, y - side / 2);
    sign::drawn(canvas, &[Stroke::Arc((100, 100), 84, 0, 360)], left, top, side, 0x7d84ad, 22);
    for (from, color) in [(0, 0xff4d8d), (22, 0xff9a3c), (44, 0xffd93b), (66, 0x4cd38a)] {
        sign::drawn(canvas, &[Stroke::Arc((100, 100), 84, from, 20)], left, top, side, color, 22);
    }
}
/// `at` in Hundertsteln
fn put(canvas: &mut Canvas, (width, height): (i32, i32), at: (i32, i32), shape: Shape, color: Color, amount: u8) {
    Flake { at: (at.0 * width * 256 / 100, at.1 * height * 256 / 100), shape, color, amount }.draw(canvas);
}
fn flakes(canvas: &mut Canvas, size: (i32, i32), kind: u32) {
    const SPREAD: [(i32, i32); 14] = [(12, 22), (31, 60), (52, 14), (70, 44), (88, 20), (20, 84), (45, 38), (62, 74), (82, 88), (92, 58), (8, 52), (38, 92), (75, 8), (55, 55)];
    let mut all = |count: usize, work: &dyn Fn(usize) -> (Shape, Color, u8)| for (i, &at) in SPREAD.iter().take(count).enumerate() {
        let (shape, color, amount) = work(i);
        put(canvas, size, at, shape, color, amount);
    };
    let part = |i: usize, from: i32, to: i32| from + (to - from) * (i as i32 * 5 % 7) / 6;
    match kind {
        SHOW_SNOW => all(14, &|i| (Shape::Dot(part(i, 230, 560)), 0xffffff, part(i, 150, 255) as u8)),
        SHOW_RAIN => all(10, &|i| (Shape::Streak((part(i, 300, 700), -part(i, 1600, 3200)), 360, false), 0xdfe8ff, 200)),
        SHOW_STARS => {
            all(12, &|i| (if i % 4 == 0 { Shape::Star(900) } else { Shape::Dot(170) }, 0xffffff, part(i, 130, 255) as u8));
            put(canvas, size, (30, 66), Shape::Streak((22 * 256, -12 * 256), 420, true), 0xffffff, 255);
        }
        SHOW_FIREFLIES => {
            all(6, &|i| (Shape::Soft(1900, 1900), 0xffe27a, part(i, 60, 130) as u8));
            all(6, &|i| (Shape::Dot(part(i, 380, 680)), 0xffe27a, part(i, 150, 255) as u8));
        }
        SHOW_DUST => all(14, &|i| (Shape::Dot(part(i, 150, 330)), 0xffe2b0, part(i, 100, 230) as u8)),
        SHOW_FOG => for (at, across) in [((30, 58), 24), ((66, 46), 26), ((54, 68), 30)] {
            put(canvas, size, at, Shape::Soft(across * 256, across * 90), 0xffffff, 190);
        },
        SHOW_LEAVES => all(7, &|i| (Shape::Leaf(part(i, 1000, 1700), i as i64 * 9000), [0xd9822b, 0xc2452d, 0xe0b03a][i % 3], 255)),
        _ => all(11, &|i| (Shape::Dot(part(i, 180, 460)), mix(0xffd93b, 0xff4a20, part(i, 0, 220) as u32), 240)),
    }
}
