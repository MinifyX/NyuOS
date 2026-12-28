// SPDX-License-Identifier: GPL-2.0-or-later
//! Glatter Winkel zum Aufklappen, Blättern und Sortieren, überall derselbe
use alloc::{vec, vec::Vec};

/// So groß ist die Fläche um die Mitte, auf die das Bild gehört.
pub const CHEVRON: i32 = 16;
/// Seitenlänge des Bilds. Es ist viermal so fein und wird beim Zeichnen gemittelt.
pub const CHEVRON_FINE: i32 = 4 * CHEVRON;

/// Linie durch Punkte um eine Mitte herum, 1,4 stark und mit runden Enden, höchstens 7 weit. Die Deckkraft steht oben.
pub fn chevron(points: &[(i32, i32)], ink: u32) -> Vec<u32> {
    // Gerechnet wird in Achteln eines Punkts.
    let mut pixels = vec![0u32; (CHEVRON_FINE * CHEVRON_FINE) as usize];
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let part = |at: i32| at * 2 + 1 - CHEVRON_FINE - 4;
        let place = (part(at as i32 % CHEVRON_FINE), part(at as i32 / CHEVRON_FINE));
        let near = points.windows(2).any(|pair| {
            let (from, to) = ((8 * pair[0].0, 8 * pair[0].1), (8 * pair[1].0, 8 * pair[1].1));
            let (way, off) = ((to.0 - from.0, to.1 - from.1), (place.0 - from.0, place.1 - from.1));
            let (length, along) = (way.0 * way.0 + way.1 * way.1, way.0 * off.0 + way.1 * off.1);
            if along <= 0 {
                off.0 * off.0 + off.1 * off.1 <= 31
            } else if along >= length {
                (place.0 - to.0).pow(2) + (place.1 - to.1).pow(2) <= 31
            } else {
                (way.0 * off.1 - way.1 * off.0).pow(2) <= 31 * length
            }
        });
        if near {
            *pixel = 0xff00_0000 | ink;
        }
    }
    pixels
}
