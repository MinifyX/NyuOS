// SPDX-License-Identifier: GPL-2.0-or-later
//! Farben des Himmels zu jeder Uhrzeit, für die Spalten und den Streifen der Weltzeit.
use grafik::{mix, Color};

const DAY: i64 = 24 * 60;
/// Ab dieser Minute oben, in der Mitte, unten
const SKY: [(i64, [Color; 3]); 10] = [(0, [0x12152f, 0x1c2250, 0x3b3a7c]), (300, [0x1d2456, 0x43407f, 0xa8688c]), (372, [0x35407f, 0x9a6a9c, 0xf2a088]),
    (420, [0x3d4f9a, 0xd98a94, 0xffcf9a]), (540, [0x4f9be0, 0x8cc6ef, 0xd5eaf5]), (780, [0x2f8fe0, 0x6db7ec, 0xaed9f5]), (960, [0x4a93d8, 0x9cc3e4, 0xffe0ae]),
    (1110, [0x4a4f9a, 0xd77f8e, 0xffb27a]), (1230, [0x1c2250, 0x3b3a7c, 0x6a4c8a]), (DAY, [0x12152f, 0x1c2250, 0x3b3a7c])];

pub fn colors(minute: i64) -> [Color; 3] {
    let minute = minute.rem_euclid(DAY);
    let at = SKY.iter().rposition(|step| step.0 <= minute).unwrap_or(0).min(SKY.len() - 2);
    let ((from, old), (to, new)) = (SKY[at], SKY[at + 1]);
    let part = ((minute - from) * 256 / (to - from)) as u32;
    [0, 1, 2].map(|i| mix(old[i], new[i], part))
}
/// Farbe auf dieser Höhe, von 0 bis 1000
pub fn at(colors: &[Color; 3], height: i32) -> Color {
    if height < 550 { mix(colors[0], colors[1], (height.max(0) * 255 / 550) as u32) } else { mix(colors[1], colors[2], ((height - 550).min(450) * 255 / 450) as u32) }
}
/// Wie gut man die Sterne sieht, bis 256
pub fn night(minute: i64) -> i64 {
    match minute.rem_euclid(DAY) {
        minute @ 300..=419 => (420 - minute) * 256 / 120,
        420..=1109 => 0,
        minute @ 1110..=1229 => (minute - 1110) * 256 / 120,
        _ => 256,
    }
}
