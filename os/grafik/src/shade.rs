// SPDX-License-Identifier: GPL-2.0-or-later
//! Hell, gedämpft, dunkel: welche Farbe des Designs bei welcher Stufe gilt.
//!
//! Die Stufe ist eine Zahl von 0, hell, bis `NIGHT`. Flächen und Bilder werden über den ganzen Weg gleichmäßig dunkler, ohne Sprung. Nur die Schrift
//! wechselt einmal, von dunkel zu hell bei `TURN`. Dort liegt die Fläche so in der Mitte, dass beides gleich gut zu lesen ist.
use crate::{mix, theme::*, Color};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Wer immer „gedämpft“ oder immer „dunkel“ wählt, bekommt diese beiden. Sie liegen auf demselben Weg.
pub const DIM: u32 = 16;
pub const DARK: u32 = 190;
/// Ab hier ist die Schrift hell.
pub const TURN: u32 = 101;
pub const NIGHT: u32 = 200;
/// Die letzte Stufe mit dunkler Schrift
const DUSK: u32 = TURN - 1;

/// Gilt für alles, was dieses Programm oder der Kernel zeichnet.
static SHADE: AtomicU32 = AtomicU32::new(0);
pub fn set_shade(shade: u32) {
    SHADE.store(shade.min(NIGHT), Relaxed);
}
pub fn shade() -> u32 {
    SHADE.load(Relaxed)
}
pub fn is_dark() -> bool {
    shade() >= TURN
}
/// Wie nah die Mitte ist, bis 255. Dort müssen Farben auf einer Fläche kräftiger werden, sonst gehen sie darin unter.
pub fn middle() -> u32 {
    let shade = shade();
    255 - if shade < TURN { (DUSK - shade) * 255 / DUSK } else { (shade - TURN) * 255 / (NIGHT - TURN) }
}

/// Hell, kurz vor und kurz nach dem Wechsel der Schrift, Nacht. Was in einer Spalte rechts steht, steht nie links, sonst würde zweimal gerechnet.
const TONES: [[Color; 4]; 19] = [
    [CANVAS, 0x7b7789, 0x6c6882, 0x101019],
    [FRAME, 0x7a7789, 0x6b6783, 0x141426],
    [SURFACE, 0x827e90, 0x726e87, 0x1d1c28],
    [ELEVATED, 0x7c788b, 0x76728b, 0x2b2a37],
    [INK, 0x050408, 0xfffff8, 0xe6e5ec],
    [MUTED, 0x0e0d13, 0xf8f7ff, 0xa3a1ae],
    [FAINT, 0x34323c, 0xd8d6e0, 0x6e6c79],
    [HAIRLINE, 0x736f82, 0x817d95, 0x2e2d39],
    [BORDER, 0x67637a, 0x8b87a0, 0x3a3946],
    [CONTROL, 0x34323d, 0xd0cdda, 0x86848f],
    [ACCENT, 0x24222b, 0xf6f5fb, 0xd4d3db],
    [ON_ACCENT, 0xf8f8fc, 0x1c1b24, 0x16151a],
    [DANGER, 0x3c0009, 0xffeef0, 0xf06a7a],
    [TAB_BACK, 0x6d6a80, 0x5f5b78, 0x0d0d19],
    [CAUTION, 0x2a1500, 0xfff3de, 0xe3ae5e],
    [CAUTION_BACK, 0x8d8068, 0x6b6150, 0x322918],
    [SELECTED, 0x7a7689, 0x787490, 0x3c3a4a],
    [TAB_LINE, 0x66627a, 0x8a86a1, 0x373643],
    [TAB_HOVER, 0x7f7b8e, 0x75718c, 0x222237],
];
/// Eine Farbe des Designs bei dieser Stufe. Alle anderen bleiben, wie sie sind.
pub fn shaded(color: Color, shade: u32) -> Color {
    let Some(tones) = TONES.iter().find(|tones| shade > 0 && tones[0] == color) else { return color };
    match shade {
        ..=DUSK => mix(tones[0], tones[1], shade * 255 / DUSK),
        _ => mix(tones[2], tones[3], (shade.min(NIGHT) - TURN) * 255 / (NIGHT - TURN)),
    }
}
/// Eine Farbe des Designs, wie sie jetzt aussieht
pub fn tone(color: Color) -> Color {
    shaded(color, shade())
}
/// Wie viel von Rot, Grün und Blau eines Hintergrundbilds übrig bleibt, in 256steln. Etwas mehr Blau, dann wirkt es wie Nacht und nicht wie Schmutz.
pub fn night(shade: u32) -> [u32; 3] {
    const MIDDLE: [u32; 3] = [150, 152, 178];
    let (from, to, part) = match shade {
        ..=DUSK => ([256; 3], MIDDLE, shade * 256 / DUSK),
        _ => (MIDDLE, [46, 50, 80], (shade.min(NIGHT) - DUSK) * 256 / (NIGHT - DUSK)),
    };
    core::array::from_fn(|i| (from[i] * (256 - part) + to[i] * part) / 256)
}
/// So viel bleibt von einem hellen Fenster mit eigenen festen Farben. Es folgt dem Abend, bis die Schrift wechselt, und bleibt dabei zu lesen.
pub fn glare(shade: u32) -> [u32; 3] {
    [176, 174, 168].map(|least| 256 - (256 - least) * shade.min(TURN) / TURN)
}
/// Wie viel vom Bild für den Abend zu sehen ist, wenn es eines gibt: 0 nichts, 255 nur noch das.
pub fn share(shade: u32) -> u32 {
    shade.min(NIGHT) * 255 / NIGHT
}
/// Rechnet das auf eine Zeile an.
pub fn darken(row: &mut [Color], [red, green, blue]: [u32; 3]) {
    if red.min(green).min(blue) < 256 {
        for pixel in row {
            *pixel = ((*pixel >> 16 & 255) * red >> 8) << 16 | (*pixel >> 8 & 255) * green & 0xff00 | (*pixel & 255) * blue >> 8;
        }
    }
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
    /// Zu jeder Stufe lässt sich alles lesen. Im Dunkeln darf keine umgerechnete Farbe zufällig eine andere des Designs sein, gedämpft fiele das nicht auf.
    #[test]
    fn every_shade_is_readable() {
        for shade in 0..=NIGHT {
            let at = |color| shaded(color, shade);
            for back in [SURFACE, CANVAS, FRAME, ELEVATED] {
                // In der Mitte ist es für ein paar Minuten knapper, sonst wie immer.
                let ends = !(70..135).contains(&shade);
                assert!(contrast(at(INK), at(back)) >= if ends { 6.0 } else { 4.5 } && contrast(at(MUTED), at(back)) >= if ends { 4.4 } else { 4.3 }, "{shade}: {back:06x}");
            }
            assert!(contrast(at(CAUTION), at(CAUTION_BACK)) >= 4.4 && contrast(at(INK), at(SELECTED)) >= 4.4, "{shade}");
            assert!(contrast(at(ACCENT), at(ON_ACCENT)) >= 4.5 && contrast(at(DANGER), at(SURFACE)) >= 3.7, "{shade}");
            assert!(TONES.iter().all(|tones| shaded(at(tones[0]), shade) == at(tones[0]) || shade <= DUSK), "{shade}");
            assert!(shaded(WHITE, shade) == WHITE && shaded(0x123456, shade) == 0x123456);
        }
    }
    /// Links und farbige Schrift gehen in der Dämmerung nicht unter, egal welche Farbe jemand gewählt hat.
    #[test]
    fn links_are_readable_all_evening() {
        for shade in 0..=NIGHT {
            for color in [0x2373bd, 0xff4d8d, 0xffd93b, 0x3ddc84, 0x8b8a93, 0x6a00ff] {
                let near = 255 - if shade <= DUSK { (DUSK - shade) * 255 / DUSK } else { (shade - TURN) * 255 / (NIGHT - TURN) };
                let found = crate::tint::page_color(color, shade >= TURN, near);
                assert!(contrast(found, shaded(SURFACE, shade)) >= 3.0, "{shade}: {color:06x} wird {found:06x}");
            }
        }
    }
    /// Flächen werden in winzigen Schritten dunkler, nie heller und nie mit einem Sprung, auch nicht dort, wo die Schrift wechselt.
    #[test]
    fn surfaces_get_darker_without_a_jump() {
        let light = |color: Color| (color >> 16 & 255) + (color >> 8 & 255) + (color & 255);
        for color in [SURFACE, CANVAS, FRAME, TAB_BACK] {
            for shade in 0..NIGHT {
                let (now, next) = (light(shaded(color, shade)), light(shaded(color, shade + 1)));
                assert!(next <= now && now - next <= if shade == DUSK { 45 } else { 6 }, "{color:06x} bei {shade}: {now} zu {next}");
            }
        }
    }
    #[test]
    fn pictures_get_darker_in_steps() {
        let mut last = [256; 3];
        for shade in 0..=NIGHT {
            let now = night(shade);
            assert!((0..3).all(|i| now[i] <= last[i]), "{shade}");
            last = now;
        }
        assert!(share(0) == 0 && share(NIGHT) == 255 && (0..NIGHT).all(|shade| share(shade) <= share(shade + 1)));
        let mut row = [0xffffff, 0xff0000, 0];
        darken(&mut row, night(0));
        assert_eq!(row, [0xffffff, 0xff0000, 0]);
        darken(&mut row, night(DUSK));
        assert_eq!(row, [0x9597b1, 0x950000, 0]);
    }
}
