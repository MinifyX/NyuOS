// SPDX-License-Identifier: GPL-2.0-or-later
//! Hell, gedämpft, dunkel: welche Farbe des Designs bei welcher Stufe gilt.
//!
//! Die Stufe ist eine Zahl: 0 hell, bis `DIM` immer gedämpfter, ab `DARK` dunkel und bis `NIGHT` immer dunkler. Zwischen `DIM` und `DARK` tauschen
//! Schrift und Fläche, dazwischen gibt es nichts.
use crate::{mix, theme::*, Color};
use core::sync::atomic::{AtomicU32, Ordering::Relaxed};

pub const DIM: u32 = 100;
pub const DARK: u32 = 101;
pub const NIGHT: u32 = 200;

/// Gilt für alles, was dieses Programm oder der Kernel zeichnet.
static SHADE: AtomicU32 = AtomicU32::new(0);
pub fn set_shade(shade: u32) {
    SHADE.store(shade.min(NIGHT), Relaxed);
}
pub fn shade() -> u32 {
    SHADE.load(Relaxed)
}
pub fn is_dark() -> bool {
    shade() >= DARK
}

/// Hell, ganz gedämpft, dunkel, ganz dunkel. Was in einer Spalte rechts steht, steht nie links, sonst würde zweimal gerechnet.
const TONES: [[Color; 4]; 19] = [
    [CANVAS, 0xdedfe5, 0x1a1a28, 0x101019],
    [FRAME, 0xcaced8, 0x20203c, 0x141426],
    [SURFACE, 0xeaebef, 0x2a2938, 0x1d1c28],
    [ELEVATED, 0xdbdce0, 0x393846, 0x2b2a37],
    [INK, 0x1a191e, 0xf3f2f6, 0xe6e5ec],
    [MUTED, 0x5a5962, 0xb3b1bd, 0xa3a1ae],
    [FAINT, 0x8a8994, 0x807e8c, 0x6e6c79],
    [HAIRLINE, 0xd3d4da, 0x3d3c49, 0x2e2d39],
    [BORDER, 0xc3c4cc, 0x4a4957, 0x3a3946],
    [CONTROL, 0x767580, 0x9a98a6, 0x86848f],
    [ACCENT, 0x57555e, 0xe4e3ea, 0xd4d3db],
    [ON_ACCENT, 0xf4f4f8, 0x1a191e, 0x16151a],
    [DANGER, 0xc92a40, 0xff7485, 0xf06a7a],
    [TAB_BACK, 0xbdc2ce, 0x161627, 0x0d0d19],
    [CAUTION, 0x764509, 0xf2bd6b, 0xe3ae5e],
    [CAUTION_BACK, 0xe9dcc3, 0x40351f, 0x322918],
    [SELECTED, 0xcdccd5, 0x4b495a, 0x3c3a4a],
    [TAB_LINE, 0xb1b1bb, 0x474654, 0x373643],
    [TAB_HOVER, 0xd8dbe3, 0x2d2d47, 0x222237],
];
/// Eine Farbe des Designs bei dieser Stufe. Alle anderen bleiben, wie sie sind.
pub fn shaded(color: Color, shade: u32) -> Color {
    let Some(tones) = TONES.iter().find(|tones| shade > 0 && tones[0] == color) else { return color };
    match shade {
        ..=DIM => mix(tones[0], tones[1], shade * 255 / DIM),
        _ => mix(tones[2], tones[3], (shade.min(NIGHT) - DARK) * 255 / (NIGHT - DARK)),
    }
}
/// Eine Farbe des Designs, wie sie jetzt aussieht
pub fn tone(color: Color) -> Color {
    shaded(color, shade())
}
/// Wie viel von Rot, Grün und Blau eines Hintergrundbilds übrig bleibt, in 256steln. Etwas mehr Blau, dann wirkt es wie Nacht und nicht wie Schmutz.
pub fn night(shade: u32) -> [u32; 3] {
    let (from, to, part) = match shade {
        ..=DIM => ([256; 3], [204, 207, 217], shade * 256 / DIM),
        _ => ([76, 82, 122], [46, 50, 80], (shade.min(NIGHT) - DARK) * 256 / (NIGHT - DARK)),
    };
    core::array::from_fn(|i| (from[i] * (256 - part) + to[i] * part) / 256)
}
/// Wie viel vom Bild für den Abend zu sehen ist, wenn es eines gibt: 0 nichts, 255 nur noch das. Den Sprung macht das ganze System zusammen.
pub fn share(shade: u32) -> u32 {
    match shade {
        ..=DIM => shade * 70 / DIM,
        _ => 185 + (shade.min(NIGHT) - DARK) * 70 / (NIGHT - DARK),
    }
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
                assert!(contrast(at(INK), at(back)) >= 7.0 && contrast(at(MUTED), at(back)) >= 4.2, "{shade}: {back:06x}");
            }
            assert!(contrast(at(CAUTION), at(CAUTION_BACK)) >= 4.5 && contrast(at(INK), at(SELECTED)) >= 7.0, "{shade}");
            assert!(contrast(at(ACCENT), at(ON_ACCENT)) >= 4.5 && contrast(at(DANGER), at(SURFACE)) >= 3.7, "{shade}");
            assert!(TONES.iter().all(|tones| shaded(at(tones[0]), shade) == at(tones[0]) || shade <= DIM), "{shade}");
            assert!(shaded(WHITE, shade) == WHITE && shaded(0x123456, shade) == 0x123456);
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
        darken(&mut row, night(DARK));
        assert_eq!(row, [0x4b5179, 0x4b0000, 0]);
    }
}
