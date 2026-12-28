// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbige Zeichen, die nur der Dateimanager hat: bekannte Ordner in der Seitenleiste und Laufwerke auf der Startseite
use crate::{art::{Kind, Lines}, ui::{self, Ui}};
use grafik::{mix, stroke, theme::*, Canvas, Path, Rect};

/// Bekannte Ordner tragen in der Seitenleiste eine eigene Farbe und ein Zeichen.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    Desktop,
    Downloads,
    Documents,
    Pictures,
    Music,
    Videos,
}
/// Ausrufezeichen im Kreis: Hier wird der Platz knapp.
pub const WARN: Lines = &[&[(80, 22), (95, 24), (109, 30), (121, 39), (130, 51), (136, 65), (138, 80), (136, 95), (130, 109), (121, 121), (109, 130), (95, 136), (80, 138), (65, 136), (51, 130), (39, 121), (30, 109), (24, 95), (22, 80), (24, 65), (30, 51), (39, 39), (51, 30), (65, 24), (80, 22)],
    &[(80, 50), (80, 86)], &[(80, 108), (80, 110)]];
/// Stellen in Hundertsteln des Felds: eine Linie oder eine gefüllte Fläche
type Strokes = &'static [&'static [(i32, i32)]];
pub fn folder(canvas: &mut Canvas, sign: Sign, x: i32, y: i32, side: i32, tint: Option<u32>) {
    let (color, open, filled, dots): (u32, Strokes, Strokes, &[(i32, i32, i32)]) = match sign {
        Sign::Desktop => (0x2f8fe0, &[&[(33, 48), (67, 48), (67, 70), (33, 70), (33, 48)], &[(42, 78), (58, 78)]], &[], &[]),
        Sign::Downloads => (0x1f9d76, &[&[(50, 44), (50, 72)], &[(38, 61), (50, 73), (62, 61)]], &[], &[]),
        Sign::Documents => (0x5f5d66, &[&[(33, 49), (67, 49)], &[(33, 61), (67, 61)], &[(33, 73), (54, 73)]], &[], &[]),
        Sign::Pictures => (0xe8628f, &[], &[&[(28, 77), (43, 57), (53, 68), (60, 61), (73, 77)]], &[(63, 49, 5)]),
        Sign::Music => (0xe58a2b, &[&[(43, 71), (43, 48), (63, 44), (63, 67)]], &[], &[(39, 71, 6), (59, 67, 6)]),
        Sign::Videos => (0x8a5ce6, &[], &[&[(41, 44), (66, 60), (41, 76)]], &[]),
    };
    dateiart::folder(canvas, tint.map_or(color, grafik::readable), x, y, side);
    let at = |value: i32| value * side * 256 / 100;
    let place = |&(px, py): &(i32, i32)| (x * 256 + at(px), y * 256 + at(py));
    // Auch ganz klein bleibt die Linie zu sehen.
    let half = at(3).max(150);
    for line in open {
        line.windows(2).for_each(|pair| stroke(canvas, &[place(&pair[0]), place(&pair[1])], half, 0xffffff, false));
        line.iter().for_each(|point| canvas.dot(place(point), half, 0xffffff, 255));
    }
    for shape in filled {
        let mut path = Path::default();
        path.polygon(shape.iter().map(place));
        canvas.path(path, 0xffffff);
    }
    dots.iter().for_each(|&(px, py, radius)| canvas.dot(place(&(px, py)), at(radius), 0xffffff, 255));
}
/// Großes Zeichen eines Laufwerks auf seiner Karte, 48 Punkte. Das mit dem System trägt das Zeichen von NyuOS.
pub fn card(ui: &Ui, system: bool, x: i32, y: i32, back: u32) {
    const OUT: i32 = 6;
    ui.picture(Rect::sized(x - OUT, y - OUT, 48 + OUT, 48 + OUT), back, |canvas| {
        let color = ui::tint().map_or(Kind::Folder.color(), grafik::readable);
        let bar = |canvas: &mut Canvas, left: i32, top: i32, width: i32, height: i32, radius: i32, color: u32| canvas.rounded(&Rect::sized(left + OUT, top + OUT, width, height), radius, color);
        bar(canvas, 4, 13, 40, 22, 5, mix(color, 0xffffff, 100));
        bar(canvas, 4, 19, 40, 16, 4, color);
        bar(canvas, 9, 26, 15, 3, 1, 0xffffff);
        canvas.dot(((37 + OUT) * 256, (27 + OUT) * 256 + 128), 560, 0xffffff, 255);
        if system {
            canvas.dot((12 * 256, 14 * 256), 12 * 256, ui::washed(BORDER), 255);
            canvas.dot((12 * 256, 14 * 256), 11 * 256, ui::washed(SURFACE), 255);
            grafik::logo(canvas, 3, 5, 18, ui::washed(INK));
        }
    });
}
