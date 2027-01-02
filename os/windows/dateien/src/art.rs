// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichen für Knöpfe und Leisten. Die Symbole für Dateien liegen in `dateiart`, `shell32` benutzt dieselben.
pub use dateiart::{arrow, draw, Kind};
use grafik::Canvas;

/// Linien eines Knopfs in Zehnteln eines 16 Punkte großen Felds
pub type Lines = &'static [&'static [(i32, i32)]];
pub const LEFT: Lines = &[&[(100, 30), (50, 80), (100, 130)]];
pub const RIGHT: Lines = &[&[(60, 30), (110, 80), (60, 130)]];
pub const DOWN: Lines = &[&[(30, 60), (80, 110), (130, 60)]];
pub const UP: Lines = &[&[(80, 130), (80, 35)], &[(40, 72), (80, 32), (120, 72)]];
pub const SPLIT: Lines = &[&[(25, 35), (135, 35), (135, 125), (25, 125), (25, 35)], &[(80, 35), (80, 125)]];
pub const PREVIEW: Lines = &[&[(25, 35), (135, 35), (135, 125), (25, 125), (25, 35)], &[(100, 35), (100, 125)], &[(112, 60), (123, 60)], &[(112, 80), (123, 80)]];
pub const LIST: Lines = &[&[(30, 45), (32, 45)], &[(55, 45), (130, 45)], &[(30, 80), (32, 80)], &[(55, 80), (130, 80)], &[(30, 115), (32, 115)], &[(55, 115), (130, 115)]];
pub const CROSS: Lines = &[&[(50, 50), (110, 110)], &[(110, 50), (50, 110)]];
pub const MORE: Lines = &[&[(35, 80), (37, 80)], &[(79, 80), (81, 80)], &[(123, 80), (125, 80)]];
pub const PAGE: Lines = &[&[(40, 25), (95, 25), (120, 50), (120, 135), (40, 135), (40, 25)], &[(62, 75), (98, 75)], &[(62, 100), (98, 100)]];
pub const LOAD: Lines = &[&[(80, 25), (80, 95)], &[(50, 68), (80, 98), (110, 68)], &[(30, 130), (130, 130)]];
pub const DRIVE: Lines = &[&[(25, 60), (135, 60), (135, 110), (25, 110), (25, 60)], &[(108, 85), (112, 85)]];
pub const BIN: Lines = &[&[(30, 45), (130, 45)], &[(62, 45), (66, 28), (94, 28), (98, 45)], &[(42, 45), (50, 132), (110, 132), (118, 45)]];
pub const PEN: Lines = &[&[(28, 132), (36, 100), (104, 32), (128, 56), (60, 124), (28, 132)], &[(88, 48), (112, 72)]];
pub const HOME: Lines = &[&[(28, 74), (80, 28), (132, 74)], &[(42, 64), (42, 128), (68, 128), (68, 92), (92, 92), (92, 128), (118, 128), (118, 64)]];
/// Verlauf
pub const PULSE: Lines = &[&[(20, 82), (50, 82), (68, 42), (94, 122), (112, 82), (140, 82)]];
pub const PAUSE: Lines = &[&[(60, 45), (60, 115)], &[(100, 45), (100, 115)]];
pub const PLAY: Lines = &[&[(60, 40), (115, 80), (60, 120), (60, 40)]];
pub const EYE: Lines = &[&[(20, 80), (45, 54), (80, 44), (115, 54), (140, 80), (115, 106), (80, 116), (45, 106), (20, 80)], &[(80, 66), (92, 72), (95, 80), (92, 88), (80, 94), (68, 88), (65, 80), (68, 72), (80, 66)]];
pub const EYE_SHUT: Lines = &[&[(22, 70), (48, 95), (80, 104), (112, 95), (138, 70)], &[(46, 94), (34, 112)], &[(80, 104), (80, 126)], &[(114, 94), (126, 112)]];

pub fn lines(canvas: &mut Canvas, lines: Lines, x: i32, y: i32, side: i32, color: u32) {
    for line in lines {
        for pair in line.windows(2) {
            let steps = ((pair[0].0 - pair[1].0).abs().max((pair[0].1 - pair[1].1).abs()) * side / 60).max(1);
            for i in 0..=steps {
                let at = |from: i32, to: i32| (from * (steps - i) + to * i) * side * 256 / steps / 160;
                canvas.dot((x * 256 + at(pair[0].0, pair[1].0), y * 256 + at(pair[0].1, pair[1].1)), 175 * side / 16, color, 255);
            }
        }
    }
}
