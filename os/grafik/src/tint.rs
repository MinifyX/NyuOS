// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles in einer Farbe, wenn der Benutzer das will. Kernel und Programme rechnen damit gleich.
use crate::{mix, shade::{shaded, shade, DARK}, theme::*, Color};

/// So dunkel, dass weiße Schrift darauf gut zu lesen ist, mindestens 4,5 zu 1. Der Farbton bleibt.
pub fn readable(color: Color) -> Color {
    let part = |color: Color, shift: u32| (color >> shift & 255) as u64;
    // Helligkeit mal eine Million, mit dem Quadrat statt der genauen Kurve. Das schätzt eher zu hell.
    let bright = |color| (2126 * part(color, 16).pow(2) + 7152 * part(color, 8).pow(2) + 722 * part(color, 0).pow(2)) * 100 / (255 * 255);
    (0..=64).map(|step| mix(color, 0, step * 4)).find(|&color| bright(color) <= 183_000).unwrap_or(0)
}
/// Helligkeit von 0 bis 255
fn light(color: Color) -> u32 {
    ((color >> 16 & 255) * 77 + (color >> 8 & 255) * 151 + (color & 255) * 28) >> 8
}
/// Ein Punkt eines Symbols: Dunkles wird dunkel in dieser Farbe, Helles fast weiß. So bleibt die Form zu erkennen.
pub fn tinted(pixel: Color, tint: Color) -> Color {
    let light = light(pixel);
    if light < 128 { mix(mix(tint, 0, 160), tint, light * 2) } else { mix(tint, mix(tint, 0xffffff, 232), light * 2 - 255) }
}
/// Farbe der wichtigsten Aktion
pub fn accent(tint: Option<Color>) -> Color {
    tint.map_or_else(|| shaded(ACCENT, shade()), readable)
}
/// Schrift und Zeichen darauf. Auf einer eigenen Farbe sind sie immer weiß.
pub fn on_accent(tint: Option<Color>) -> Color {
    if tint.is_some() { WHITE } else { shaded(ON_ACCENT, shade()) }
}
/// Wie eine Farbe des Designs jetzt aussieht, siehe `shade`. Flächen und Ränder bekommen einen Hauch von `tint`, Schrift und alle anderen Farben bleiben.
pub fn washed(color: Color, tint: Option<Color>) -> Color {
    let shade = shade();
    let Some(tint) = tint else { return shaded(color, shade) };
    if color == ACCENT || color == ON_ACCENT {
        return if shade >= DARK && color == ACCENT { shaded(color, shade) } else if shade >= DARK { on_accent(Some(tint)) } else { color };
    }
    let amount = match color {
        SURFACE => 9,
        CANVAS => 22,
        FRAME => 34,
        ELEVATED => 40,
        HAIRLINE => 44,
        BORDER => 72,
        CONTROL => 150,
        _ => 0,
    };
    // Eine dunkle Farbe zählt hier heller, sonst wäre graue Schrift auf der Fläche schlecht zu lesen.
    let soft = (0..=64).map(|step| mix(tint, 0xffffff, step * 4)).find(|&color| light(color) >= 144).unwrap_or(0xffffff);
    // Im Dunkeln fällt derselbe Hauch viel mehr auf.
    if shade >= DARK { mix(shaded(color, shade), readable(tint), amount / 2) } else { mix(shaded(color, shade), soft, amount) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(one: Color, two: Color) -> f64 {
        let light = |color: Color| [(16, 0.2126), (8, 0.7152), (0, 0.0722)].map(|(shift, weight)| {
            let part = f64::from(color >> shift & 255) / 255.0;
            weight * if part <= 0.04045 { part / 12.92 } else { ((part + 0.055) / 1.055).powf(2.4) }
        }).iter().sum::<f64>() + 0.05;
        light(one).max(light(two)) / light(one).min(light(two))
    }
    /// Egal welche Farbe jemand wählt, lesen lässt sich alles.
    #[test]
    fn every_color_stays_readable() {
        for (r, g, b) in (0..=17).flat_map(|r| (0..=17).flat_map(move |g| (0..=17).map(move |b| (r * 15, g * 15, b * 15)))) {
            let tint = r << 16 | g << 8 | b;
            assert!(contrast(readable(tint), ON_ACCENT) >= 4.5, "{tint:06x}");
            for back in [SURFACE, CANVAS, ELEVATED] {
                let back = washed(back, Some(tint));
                assert!(contrast(back, INK) >= 7.0 && contrast(back, MUTED) >= 3.9, "{tint:06x} {back:06x} {:.2}", contrast(back, MUTED));
            }
            // Helles bleibt heller als Dunkles.
            let light = |pixel| { let c = tinted(pixel, tint); (c >> 16 & 255) + (c >> 8 & 255) + (c & 255) };
            assert!(light(0) <= light(0x808080) && light(0x808080) <= light(0xffffff) && light(0) < light(0xffffff), "{tint:06x}");
        }
    }
    #[test]
    fn nothing_changes_without() {
        assert!(accent(None) == ACCENT && [SURFACE, CANVAS, BORDER, 0x123456].iter().all(|&color| washed(color, None) == color));
    }
}
