// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbton im Kreis (`TURN` ist einmal herum, 0 ist Rot), Sättigung und Helligkeit in Tausendsteln
use grafik::{Color, TURN};

pub type Hue = [i64; 3];
pub fn color([hue, rich, light]: Hue) -> Color {
    let hue = hue.rem_euclid(TURN) * 6;
    [5, 3, 1].iter().fold(0, |all, start| {
        let k = (start * TURN + hue) % (6 * TURN);
        let part = k.min(4 * TURN - k).clamp(0, TURN);
        // Hell mal (1 - Sättigung mal Anteil)
        let value = light * (1000 * TURN - rich * part) / TURN;
        all << 8 | ((value * 255 + 500_000) / 1_000_000) as Color
    })
}
/// `old` gibt den Farbton her, wenn die Farbe selbst keinen hat.
pub fn hue(color: Color, old: i64) -> Hue {
    let [red, green, blue] = [16, 8, 0].map(|shift| i64::from(color >> shift & 255));
    let most = red.max(green).max(blue);
    let span = most - red.min(green).min(blue);
    let hue = if span == 0 { old } else if most == red { (6 * TURN + (green - blue) * TURN / span) / 6 % TURN } else if most == green { (2 * TURN + (blue - red) * TURN / span) / 6 } else { (4 * TURN + (red - green) * TURN / span) / 6 };
    [hue, if most == 0 { 0 } else { span * 1000 / most }, most * 1000 / 255]
}
/// Farben, die dazu passen: gegenüber, daneben, im Dreieck, blasser und dunkler
pub fn fitting([hue, rich, light]: Hue) -> [Color; 7] {
    [[hue + TURN / 2, rich, light], [hue + TURN / 12, rich, light], [hue - TURN / 12, rich, light], [hue + TURN / 3, rich, light], [hue - TURN / 3, rich, light], [hue, rich * 45 / 100, (light * 115 / 100).min(1000)],
        [hue, (rich * 11 / 10).min(1000), light * 6 / 10]].map(color)
}
