// SPDX-License-Identifier: GPL-2.0-or-later
//! Alles in einer Farbe, wenn der Benutzer das will. Kernel und Programme rechnen damit gleich.
use crate::{mix, shade::{is_dark, middle, shaded, shade, TURN}, theme::*, Color};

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
/// Auf dunklem Grund zu lesen, mindestens 4,5 zu 1. Der Farbton bleibt.
pub fn glowing(color: Color) -> Color {
    let part = |color: Color, shift: u32| u64::from(color >> shift & 255).pow(2);
    let bright = |color| (2126 * part(color, 16) + 7152 * part(color, 8) + 722 * part(color, 0)) * 100 / (255 * 255);
    (0..=64).map(|step| mix(color, 0xff_ffff, step * 4)).find(|&color| bright(color) >= 400_000).unwrap_or(0xff_ffff)
}
/// Farbe für Schrift und Links auf einer Fläche, zu jeder Tageszeit zu lesen
pub fn on_page(color: Color) -> Color {
    page_color(color, is_dark(), middle())
}
pub(crate) fn page_color(color: Color, dark: bool, middle: u32) -> Color {
    if dark { mix(glowing(color), 0xff_ffff, middle * 200 / 255) } else { mix(readable(color), 0, middle * 200 / 255) }
}
/// Ein Punkt eines Symbols: Dunkles wird dunkel in dieser Farbe, Helles fast weiß. So bleibt die Form zu erkennen.
pub fn tinted(pixel: Color, tint: Color) -> Color {
    let light = light(pixel);
    if light < 128 { mix(mix(tint, 0, 160), tint, light * 2) } else { mix(tint, mix(tint, 0xffffff, 232), light * 2 - 255) }
}
/// Farbe der wichtigsten Aktion
pub fn accent(tint: Option<Color>) -> Color {
    // Mitten in der Dämmerung ist die Fläche fast so hell wie ein Knopf, darum wird er dort tiefer.
    tint.map_or_else(|| shaded(ACCENT, shade()), |tint| mix(readable(tint), 0, middle() * 120 / 255))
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
        return if shade >= TURN && color == ACCENT { shaded(color, shade) } else if shade >= TURN { on_accent(Some(tint)) } else { color };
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
    if shade >= TURN { mix(shaded(color, shade), readable(tint), amount / 2) } else { mix(shaded(color, shade), soft, amount) }
}
/// Der kräftigste Farbton eines Bilds. `None`, wenn es fast nur grau ist.
pub fn liveliest(pixels: &[Color]) -> Option<Color> {
    const PARTS: usize = 36;
    // Je Abschnitt des Farbkreises: Gewicht und die Farben mal Gewicht. Kräftiges zählt im Quadrat, sonst gewinnt immer der Himmel.
    let mut parts = [[0u64; 4]; PARTS];
    for &pixel in pixels {
        let [r, g, b] = [16, 8, 0].map(|shift| (pixel >> shift & 255) as i32);
        let most = r.max(g).max(b);
        let strong = most - r.min(g).min(b);
        if strong < 24 || most < 40 {
            continue;
        }
        let around = if most == r { (g - b) * 60 / strong + 360 } else if most == g { (b - r) * 60 / strong + 120 } else { (r - g) * 60 / strong + 240 };
        let part = &mut parts[(around % 360) as usize * PARTS / 360];
        let weight = (strong * strong) as u64;
        for (sum, add) in part.iter_mut().zip([1, r as u64, g as u64, b as u64]) {
            *sum += weight * add;
        }
    }
    // Mit beiden Nachbarn, damit eine Farbe auf der Grenze nicht halbiert wird.
    let near = |at: usize| [PARTS - 1, 0, 1].iter().fold([0; 4], |all: [u64; 4], step| {
        let part = &parts[(at + step) % PARTS];
        [0, 1, 2, 3].map(|i| all[i] + part[i])
    });
    let [weight, sums @ ..] = (0..PARTS).map(near).max_by_key(|part| part[0])?;
    // Etwa ein Fünfzigstel des Bilds muss Farbe haben.
    if weight < pixels.len() as u64 * 70 || weight == 0 {
        return None;
    }
    let mut color = sums.map(|sum| (sum / weight) as i32);
    let most = color[0].max(color[1]).max(color[2]);
    let strong = most - color[0].min(color[1]).min(color[2]);
    // Gemischt wird es matter und in dunklen Bildern zu dunkel. Der Farbton bleibt dabei gleich.
    let (wanted, top) = ((most * 6 / 10).max(strong), most.max(150));
    color.iter_mut().for_each(|part| *part = (most - (most - *part) * wanted / strong.max(1)).max(0) * top / most);
    Some(color.iter().fold(0, |all, &part| all << 8 | part.clamp(0, 255) as u32))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_strongest_color() {
        let picture = |parts: &[(Color, usize)]| parts.iter().flat_map(|&(color, count)| core::iter::repeat_n(color, count)).collect::<alloc::vec::Vec<_>>();
        let near = |one: Color, two: Color| [16, 8, 0].iter().all(|shift| (one >> shift & 255).abs_diff(two >> shift & 255) < 40);
        // Ein wenig kräftiges Rot schlägt viel blassen Himmel.
        let red = liveliest(&picture(&[(0xc8d8e8, 900), (0xd02030, 100)])).unwrap();
        assert!(near(red, 0xd02030), "{red:06x}");
        // Rot liegt am Anfang und am Ende des Farbkreises.
        let around = liveliest(&picture(&[(0xe02028, 50), (0xe02820, 50), (0x2060c0, 60)])).unwrap();
        assert!(near(around, 0xe02424), "{around:06x}");
        // Dunkles wird heller, bleibt aber derselbe Ton.
        let dark = liveliest(&picture(&[(0x102050, 1000)])).unwrap();
        assert!(dark & 255 == 150 && (dark >> 16) < 40, "{dark:06x}");
        for gray in [&[][..], &[(0x808080, 100)], &[(0x101018, 50), (0xf0eeee, 50)], &[(0x808080, 1000), (0xff0000, 1)]] {
            assert_eq!(liveliest(&picture(gray)), None);
        }
    }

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
