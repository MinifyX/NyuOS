// SPDX-License-Identifier: GPL-2.0-or-later
//! Die farbigen Felder mit weißem Zeichen, an denen man die Bereiche der Einstellungen erkennt, in jeder Größe scharf
use crate::{sign::{self, Stroke}, Canvas, Color, Path, Rect};

/// Kopf und eine Figur mit ausgebreiteten Armen
pub const HUMAN: &[Stroke] = &[Stroke::Dot((100, 54), 16), Stroke::Line(&[(50, 85), (100, 93), (150, 85)]), Stroke::Line(&[(100, 92), (100, 121), (77, 163)]), Stroke::Line(&[(100, 121), (123, 163)])];

/// `page` zählt die Bereiche in der Reihenfolge, in der sie dort links stehen: Aussehen, Bildschirm, Konto, Speicher, Netzwerk, Datum und Uhrzeit,
/// Energie, Bedienungshilfen, Standardprogramme, Datenschutz, Über dieses System. Entworfen sind sie 24 mal 24 groß.
pub fn badge(canvas: &mut Canvas, page: usize, left: i32, top: i32, side: i32, back: Color) {
    const WHITE: Color = 0xffffff;
    let scale = canvas.scale();
    let (x, y, size) = (scale.to(left), scale.to(top), scale.size(side));
    // Aus Zehnteln der 24 Punkte
    let to = |(px, py): (i32, i32)| (x * 256 + (i64::from(px) * i64::from(size) / 240) as i32, y * 256 + (i64::from(py) * i64::from(size) / 240) as i32);
    let round = |canvas: &mut Canvas, [left, top, right, bottom]: [i32; 4], radius: i32, color: Color| {
        let mut path = Path::default();
        path.rounded(Rect::new(left, top, right, bottom), radius, radius);
        canvas.real().path(path.mapped(to), color);
    };
    let shape = |canvas: &mut Canvas, points: &[(i32, i32)], color: Color| {
        let mut path = Path::default();
        path.polygon(points.iter().map(|&(x, y)| to((x * 256, y * 256))));
        canvas.real().path(path, color);
    };
    round(canvas, [0, 0, 240, 240], 70, back);
    match page {
        0 => {
            round(canvas, [50, 60, 190, 180], 30, WHITE);
            round(canvas, [130, 80, 170, 120], 20, back);
            shape(canvas, &[(60, 170), (95, 130), (130, 170)], back);
        }
        // Bildschirm auf einem Fuß
        1 => {
            round(canvas, [50, 60, 190, 160], 20, WHITE);
            round(canvas, [110, 155, 130, 185], 2, WHITE);
            round(canvas, [80, 180, 160, 190], 2, WHITE);
        }
        2 => {
            round(canvas, [80, 50, 160, 130], 40, WHITE);
            // Die Schultern enden unten gerade.
            let mut path = Path::default();
            path.rounded(Rect::new(50, 140, 190, 260), 50, 50);
            canvas.clipped(&Rect::new(left, top, left + side, top + side * 19 / 24)).real().path(path.mapped(to), WHITE);
        }
        3 => (0..3).for_each(|i| {
            round(canvas, [60, 60 + 40 * i, 180, 90 + 40 * i], 5, WHITE);
            round(canvas, [150, 70 + 40 * i, 170, 80 + 40 * i], 2, back);
        }),
        4 => {
            for (left, top) in [(90, 50), (50, 140), (130, 140)] {
                round(canvas, [left, top, left + 60, top + 50], 10, WHITE);
            }
            shape(canvas, &[(110, 98), (130, 98), (130, 120), (170, 120), (170, 142), (150, 142), (150, 130), (90, 130), (90, 142), (70, 142), (70, 120), (110, 120)], WHITE);
        }
        5 => {
            round(canvas, [50, 50, 190, 190], 70, WHITE);
            round(canvas, [110, 80, 130, 130], 2, back);
            round(canvas, [110, 110, 160, 130], 2, back);
        }
        6 => shape(canvas, &[(130, 45), (70, 130), (115, 130), (110, 195), (170, 110), (125, 110)], WHITE),
        7 => sign::drawn(canvas, HUMAN, left, top, side, WHITE, 14),
        8 => {
            round(canvas, [50, 50, 140, 190], 20, WHITE);
            round(canvas, [70, 80, 120, 90], 2, back);
            round(canvas, [70, 110, 100, 120], 2, back);
            shape(canvas, &[(120, 130), (170, 130), (170, 115), (202, 140), (170, 165), (170, 150), (120, 150)], WHITE);
        }
        9 => shape(canvas, &[(120, 50), (180, 70), (180, 120), (160, 160), (120, 190), (80, 160), (60, 120), (60, 70)], WHITE),
        _ => {
            round(canvas, [110, 60, 130, 80], 3, WHITE);
            round(canvas, [110, 100, 130, 180], 3, WHITE);
        }
    }
}
