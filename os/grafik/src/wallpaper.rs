// SPDX-License-Identifier: GPL-2.0-or-later
//! Die gezeichneten Hintergrundbilder: der offene Ring des Logos, groß und angeschnitten in der rechten Hälfte. Dazu das
//! Einpassen von Bildern, die der Benutzer ausgesucht hat.
use crate::{logo::{ends, length}, mix, png::Picture, pointer::rainbow, theme::DESKTOP_COLORS, Canvas, Color, Rect};
use alloc::{vec, vec::Vec};

/// Der Entwurf ist 1280 mal 800 groß, gerechnet wird in 1/64 davon. Andere Bildschirme zeigen ihn in derselben Höhe.
const ONE: i64 = 64;
const SIZE: (i64, i64) = (1280, 800);
const CENTER: (i64, i64) = (930, 470);
const RADIUS: i64 = 330 * ONE;
const HALF: i64 = 48 * ONE;
/// Enden des weißen Rings bei 94 und 356 Grad, des bunten Bogens bei 30 und 60 Grad
const RING_ENDS: [(i64, i64); 2] = [(21069, 1473), (-1473, -21069)];
const ARC_ENDS: [(i64, i64); 2] = [(10560, -18291), (18291, -10560)];
/// Der Schatten liegt so viel tiefer und läuft auf beiden Seiten der Kante so weit aus.
const DROP: i64 = 22 * ONE;
const BLUR: i64 = 55 * ONE;

/// Farben eines Hintergrunds, jeweils oben und unten. Der bunte Bogen ist überall gleich.
pub struct Ring {
    /// So steht es in der Registry.
    pub key: &'static str,
    pub name: &'static str,
    pub sky: (Color, Color),
    pub ring: (Color, Color),
    /// Farbe und Stärke
    pub shadow: (Color, i64),
}
/// Der erste gilt, solange niemand etwas anderes wählt.
pub const RINGS: [Ring; 5] = [
    Ring { key: "ring-hell", name: "Ring hell", sky: DESKTOP_COLORS, ring: (0xffffff, 0xe3e6ec), shadow: (0x3a4152, 56) },
    Ring { key: "ring-dunkel", name: "Ring dunkel", sky: (0x2b2a31, 0x131217), ring: (0x4a4852, 0x33323a), shadow: (0x000000, 120) },
    Ring { key: "ring-rosa", name: "Ring rosa", sky: (0xfdeef4, 0xf0c6d8), ring: (0xffffff, 0xfbe3ed), shadow: (0x7a2f50, 56) },
    Ring { key: "ring-nacht", name: "Ring Nacht", sky: (0x2c3566, 0x111530), ring: (0x56629f, 0x3b467e), shadow: (0x04061a, 120) },
    Ring { key: "ring-beere", name: "Ring Beere", sky: (0x5b2744, 0x260f20), ring: (0x95496f, 0x6d2f51), shadow: (0x16040f, 120) },
];
/// Wohin ein heller Ring von selbst übergeht, wenn es dunkel wird. Die dunklen bleiben, wie sie sind.
pub fn evening(key: &str) -> Option<&'static Ring> {
    match key {
        "ring-hell" => Some(&RINGS[3]),
        "ring-rosa" => Some(&RINGS[4]),
        _ => None,
    }
}

/// Zeichnet es für einen Bildschirm dieser Größe.
pub fn wallpaper(canvas: &mut Canvas, width: i32, height: i32, look: &Ring) {
    let (width, height) = (i64::from(width.max(1)), i64::from(height.max(1)));
    let place = |at: i32| (i64::from(at) * 2 + 1) * ONE / 2 * SIZE.1 / height;
    let middle = width * ONE * SIZE.1 / height * CENTER.0 / SIZE.0;
    let cover = |distance: i64| (128 + distance * height * 255 / (SIZE.1 * ONE)).clamp(0, 255) as u32;
    // Beide Bögen liegen um dieselbe Richtung, 45 Grad. Mit ihr reichen Produkte statt Winkeln.
    let along = |x: i64, y: i64| (x - y) * 2896 / 4096;
    let across = |x: i64, y: i64| (x + y) * 2896 / 4096;
    // Abstand zur Mittellinie des Rings, offen ist er 49 Grad nach beiden Seiten.
    let ring = |x: i64, y: i64| {
        let far = length(x, y);
        if along(x, y) * 4096 > far * 2687 { ends((x, y), RING_ENDS).into_iter().min().unwrap_or(0) } else { (far - RADIUS).abs() }
    };
    let reach = RADIUS + HALF + BLUR + DROP;
    canvas.rows(&Rect::new(0, 0, width as i32, height as i32), |row_y, first, row| {
        let back = mix(look.sky.0, look.sky.1, (i64::from(row_y) * 255 / height) as u32);
        let y = place(row_y) - CENTER.1 * ONE;
        let white = mix(look.ring.0, look.ring.1, ((y + RADIUS) * 255 / (2 * RADIUS)).clamp(0, 255) as u32);
        for (x, pixel) in (first..).zip(row) {
            *pixel = back;
            let x = place(x) - middle;
            if x.abs() > reach || y.abs() > reach {
                continue;
            }
            let soft = (HALF - ring(x, y - DROP) + BLUR).clamp(0, 2 * BLUR) * 1024 / (2 * BLUR);
            let soft = soft * soft * (3 * 1024 - 2 * soft) / (1024 * 1024);
            *pixel = mix(*pixel, look.shadow.0, (soft * look.shadow.1 / 1024) as u32);
            *pixel = mix(*pixel, white, cover(HALF - ring(x, y)));
            let far = length(x, y);
            let distance = if along(x, y) * 4096 > far * 3956 {
                (far - RADIUS).abs()
            } else {
                ends((x, y), ARC_ENDS).into_iter().min().unwrap_or(0)
            };
            // Auf 15 Grad ist der Sinus so gut wie gerade.
            let turned = (across(x, y) * 4096 / far.max(1)).clamp(-1060, 1060);
            *pixel = mix(*pixel, rainbow((turned + 1060) * 5 * 256 / 2120), cover(HALF - distance));
        }
    });
}

/// Welche Punkte einer Zeile oder Spalte mit welchem Gewicht zu jedem Punkt des Ziels gehören. Zusammen sind es 1024.
/// `from` ist der sichtbare Ausschnitt in 1/1024 Punkten.
fn weights(whole: i64, from: (i64, i64), to: i64) -> Vec<Vec<(usize, u32)>> {
    let step = (from.1 / to).max(1);
    // Beim Verkleinern zählt alles unter dem Punkt, beim Vergrößern wird zwischen den Nachbarn gemischt.
    let reach = step.max(1024);
    (0..to).map(|at| {
        let middle = from.0 + at * from.1 / to + step / 2;
        let near = (middle - reach) / 1024 - 1..=(middle + reach) / 1024 + 1;
        let found: Vec<(usize, i64)> = near
            .map(|i| (i.clamp(0, whole - 1) as usize, reach - (i * 1024 + 512 - middle).abs())).filter(|part| part.1 > 0).collect();
        let sum: i64 = found.iter().map(|part| part.1).sum();
        let mut found: Vec<(usize, u32)> = found.into_iter().map(|(i, part)| (i, (part * 1024 / sum.max(1)) as u32)).collect();
        // Was beim Runden verloren ging, bekommt der mittlere, sonst würde das Bild dunkler.
        let lost = 1024 - found.iter().map(|part| part.1).sum::<u32>();
        let middle = found.len() / 2;
        found[middle].1 += lost;
        found
    }).collect()
}
/// Füllt die ganze Fläche mit dem Bild und schneidet ab, was übersteht. Durchsichtiges wird weiß.
pub fn cover(picture: &Picture, width: i32, height: i32) -> Vec<Color> {
    let (from, to) = ((i64::from(picture.width), i64::from(picture.height)), (i64::from(width.max(1)), i64::from(height.max(1))));
    let visible = if from.0 * to.1 > from.1 * to.0 { (from.1 * 1024 * to.0 / to.1, from.1 * 1024) } else { (from.0 * 1024, from.0 * 1024 * to.1 / to.0) };
    let columns = weights(from.0, ((from.0 * 1024 - visible.0) / 2, visible.0), to.0);
    let lines = weights(from.1, ((from.1 * 1024 - visible.1) / 2, visible.1), to.1);
    let narrow = |y: usize| -> Vec<[u32; 3]> {
        let row = &picture.pixels[y * picture.width as usize..][..picture.width as usize];
        columns.iter().map(|parts| {
            let mut sums = [0; 3];
            for &(x, part) in parts {
                let color = mix(0xffffff, row[x] & 0xffffff, row[x] >> 24);
                (0..3).for_each(|i| sums[i] += (color >> (8 * i) & 255) * part);
            }
            sums.map(|sum| sum / 4) // 18 Bits, mal 1024 passt es noch
        }).collect()
    };
    let mut ready: Vec<(usize, Vec<[u32; 3]>)> = Vec::new();
    let mut result = Vec::with_capacity((to.0 * to.1) as usize);
    for parts in &lines {
        ready.retain(|line| parts.iter().any(|part| part.0 == line.0));
        let mut sums = vec![[0u32; 3]; to.0 as usize];
        for &(y, part) in parts {
            let at = ready.iter().position(|line| line.0 == y).unwrap_or_else(|| {
                ready.push((y, narrow(y)));
                ready.len() - 1
            });
            for (sum, line) in sums.iter_mut().zip(&ready[at].1) {
                (0..3).for_each(|i| sum[i] += line[i] * part);
            }
        }
        result.extend(sums.iter().map(|sum| (0..3).map(|i| (sum[i] + (1 << 17) >> 18).min(255) << (8 * i)).sum::<u32>()));
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Surface;

    #[test]
    fn wallpaper_shows_the_ring() {
        for (width, height) in [(1280, 800), (640, 400), (1920, 1200)] {
            let mut image = Surface::new(width, height, 0).unwrap();
            wallpaper(&mut Canvas::new(&mut image), width, height, &RINGS[0]);
            let at = |x: i32, y: i32| image.read(y * height / 800)[(x * width / 1280) as usize];
            let gray = |color: Color| {
                let parts = [color >> 16, color >> 8 & 255, color & 255];
                parts.iter().max().unwrap() - parts.iter().min().unwrap()
            };
            // Links im Ring weiß, rechts oben bunt, ganz links nur der Verlauf
            assert!(at(600, 470) >> 16 > 0xec && gray(at(600, 470)) < 16);
            assert!(gray(at(930 + 233, 470 - 233)) > 90);
            assert_eq!(at(0, 0), DESKTOP_COLORS.0);
            // In der Mitte und in der Lücke liegt kein Ring.
            assert!(at(930, 470) >> 16 < 0xe4 && at(1240, 400) >> 16 < 0xe4);
        }
    }
    #[test]
    fn cover_fills_and_cuts() {
        let one = |width: i32, height: i32, color: u32| Picture { width, height, pixels: vec![color; (width * height) as usize] };
        for (width, height) in [(1, 1), (7, 900), (900, 7), (64, 40), (1024, 1024)] {
            for (to_width, to_height) in [(64, 40), (1, 1), (333, 5), (200, 300)] {
                let done = cover(&one(width, height, 0xff12_80ff), to_width, to_height);
                assert!(done.len() == (to_width * to_height) as usize && done.iter().all(|&c| c == 0x1280ff), "{width}x{height}: {:x}", done[0]);
            }
        }
        assert_eq!(cover(&one(3, 3, 0x0012_3456), 2, 2), [0xffffff; 4]);
        // Links rot, rechts blau, oben und unten je ein Streifen, der wegfällt
        let pixels = (0..40).flat_map(|y| (0..40).map(move |x| if !(10..30).contains(&y) { 0xff00_ff00 } else if x < 20 { 0xffff_0000 } else { 0xff00_00ff }));
        let done = cover(&Picture { width: 40, height: 40, pixels: pixels.collect() }, 80, 40);
        assert!(done[80 * 20 + 5] == 0xff0000 && done[80 * 20 + 75] == 0x0000ff && done[80 * 3 + 5] == 0xff0000);
    }
    /// Für die Webseite, in allen Formaten: `cargo test -p grafik -- --ignored`, danach `target/ring-…-….ppm`.
    #[test]
    #[ignore]
    fn wallpaper_samples() {
        // Das MacBook-Format passt mit kaum sichtbarem Beschnitt auf alle Air und Pro mit Kerbe.
        for (name, width, height) in [("4k", 3840, 2160), ("ultrawide", 5120, 2160), ("superwide", 5120, 1440), ("macbook", 3456, 2234)] {
            for look in &RINGS {
                // Schmaler als 16:9 klebte der Ring am Rand, deshalb fällt dort links etwas weg.
                let full = width.max(height * 16 / 9);
                let mut image = Surface::new(full, height, 0).unwrap();
                wallpaper(&mut Canvas::new(&mut image), full, height, look);
                let mut out = format!("P6 {width} {height} 255\n").into_bytes();
                for y in 0..height {
                    image.read(y)[(full - width) as usize..].iter().for_each(|p| out.extend(&p.to_be_bytes()[1..]));
                }
                std::fs::write(format!("../target/{}-{name}.ppm", look.key), out).unwrap();
            }
        }
    }
}
