// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder zu Alben: in passenden Größen bereitgehalten, dazu die Farben daraus. Hat ein Lied keins, entsteht eins aus seinem Namen.
use alloc::{vec, vec::Vec};
use grafik::{mix, png::Picture, Canvas, Color, Pixels, Rect, Surface};
use tonleser::math;

/// Zeichnet in echten Punkten mit Kommazahlen: eine dicke Linie mit runden Enden.
pub fn bar(canvas: &mut Canvas, a: (f32, f32), b: (f32, f32), half: f32, color: Color) {
    let half = half.max(0.4);
    let low = |a: f32, b: f32| (a.min(b) - half) as i32 - 2;
    let high = |a: f32, b: f32| (a.max(b) + half) as i32 + 2;
    let (x, y) = (b.0 - a.0, b.1 - a.1);
    let long = (x * x + y * y).max(1e-6);
    canvas.rows(&Rect::new(low(a.0, b.0), low(a.1, b.1), high(a.0, b.0), high(a.1, b.1)), |row, first, pixels| {
        let down = row as f32 + 0.5 - a.1;
        for (at, pixel) in (first..).zip(pixels) {
            let across = at as f32 + 0.5 - a.0;
            let part = ((across * x + down * y) / long).clamp(0.0, 1.0);
            let (dx, dy) = (across - part * x, down - part * y);
            let away = dx * dx + dy * dy;
            if away < (half + 0.5) * (half + 0.5) {
                let cover = (half + 0.5 - math::root(away)).clamp(0.0, 1.0);
                *pixel = mix(*pixel, color, (cover * 255.0) as u32);
            }
        }
    });
}
pub struct Art {
    /// Quadrate, das größte zuerst, jedes halb so breit wie das davor
    steps: Vec<(i32, Vec<Color>)>,
    /// Dunkel, kräftig, hell
    pub colors: [Color; 3],
}
/// Farben für Lieder ohne Bild
const COLORS: [[Color; 3]; 5] = [[0x22305e, 0x5c8df2, 0xf2c36b], [0x3a1f4f, 0xe05fb0, 0xffb48a], [0x14384a, 0x35c9b4, 0xf4e3b1], [0x4a2440, 0xf0646c, 0xffd9a0], [0x1f2f5c, 0x7c68f0, 0xa8d8ff]];

impl Art {
    fn steps(side: i32, pixels: Vec<Color>) -> Vec<(i32, Vec<Color>)> {
        let mut steps = vec![(side, pixels)];
        while let Some((side, last)) = steps.last().filter(|step| step.0 >= 48) {
            let (half, wide) = (side / 2, *side as usize);
            let next = (0..half as usize).flat_map(|y| (0..half as usize).map(move |x| (x, y))).map(|(x, y)| {
                let four = [last[2 * y * wide + 2 * x], last[2 * y * wide + 2 * x + 1], last[(2 * y + 1) * wide + 2 * x], last[(2 * y + 1) * wide + 2 * x + 1]];
                [16, 8, 0].iter().fold(0, |all, &shift| all | (four.iter().map(|color| color >> shift & 255).sum::<u32>() + 2) / 4 << shift)
            }).collect();
            steps.push((half, next));
        }
        steps
    }
    /// Der größte quadratische Ausschnitt aus der Mitte, höchstens `most` breit
    pub fn new(picture: &Picture, most: i32) -> Option<Art> {
        let side = most.min(picture.width.min(picture.height));
        if side < 8 {
            return None;
        }
        let pixels: Vec<Color> = grafik::cover(picture, side, side).iter().map(|color| color & 0xff_ffff).collect();
        let strong = grafik::liveliest(&pixels).unwrap_or(0x8d8f9c);
        let light = [16, 8, 0].map(|shift| strong >> shift & 255);
        let bright = (light[0] * 77 + light[1] * 150 + light[2] * 29) >> 8;
        // Auf dunklem Grund muss die kräftige Farbe leuchten.
        let strong = if bright < 110 { mix(strong, 0xffffff, (110 - bright) * 2) } else { strong };
        Some(Art { colors: [mix(strong, 0x0a0a18, 190), strong, mix(strong, 0xffffff, 140)], steps: Self::steps(side, pixels) })
    }
    /// Verlauf mit Bögen. Derselbe Name ergibt immer dasselbe.
    pub fn made(name: &str, side: i32) -> Art {
        let seed = name.bytes().fold(0x811c_9dc5u32, |all, byte| (all ^ u32::from(byte)).wrapping_mul(0x0100_0193));
        let colors = COLORS[seed as usize / 7 % COLORS.len()];
        let mut image = Surface::new(side, side, 0).unwrap_or_default();
        for y in 0..image.bounds().height() {
            image.row(y).iter_mut().enumerate().for_each(|(x, pixel)| *pixel = mix(colors[0], colors[1], ((x as i32 + y) * 215 / (2 * side).max(1)) as u32));
        }
        let (size, mut canvas) = (side as f32, Canvas::new(&mut image));
        let bright = seed as usize / 64 % 5;
        for i in 0..5 {
            let radius = size * (0.13 + 0.085 * i as f32);
            let start = f64::from(seed % 628) / 100.0 + 0.6 + 0.7 * i as f64;
            let point = |part: i32| {
                let angle = start + 3.3 * f64::from(part) / 40.0;
                (size * 0.5 + math::cos(angle) as f32 * radius, size * 0.54 + math::sin(angle) as f32 * radius)
            };
            let color = if i == bright { colors[2] } else { mix(mix(colors[0], colors[1], 110), 0xffffff, 48) };
            (0..40).for_each(|part| bar(&mut canvas, point(part), point(part + 1), size * 0.0225, color));
        }
        let pixels = (0..side).flat_map(|y| image.read(y).iter().copied()).collect();
        Art { colors, steps: Self::steps(side, pixels) }
    }
    /// Füllt `area`, außerhalb des Runds bleibt alles, wie es ist. Maße in echten Punkten; ist `area` breiter als hoch, fehlt oben und unten etwas.
    pub fn draw(&self, canvas: &mut Canvas, (left, top, width, height): (f32, f32, f32, f32), radius: f32) {
        let side = width.max(height).max(1.0);
        let (own, pixels) = self.steps.iter().rev().find(|step| step.0 as f32 >= side * 0.9).unwrap_or(&self.steps[0]);
        let (own, scale) = (*own, *own as f32 / side);
        let shift = ((side - width) / 2.0, (side - height) / 2.0);
        let (middle, half) = ((left + width / 2.0, top + height / 2.0), (width / 2.0 - radius, height / 2.0 - radius));
        canvas.rows(&Rect::new(left as i32 - 1, top as i32 - 1, (left + width) as i32 + 2, (top + height) as i32 + 2), |y, first, row| {
            let down = ((y as f32 + 0.5 - middle.1).abs() - half.1).max(0.0);
            // Zwischen vier Punkten gemischt, in 256steln
            let from = (((y as f32 + 0.5 - top + shift.1) * scale - 0.5) * 256.0).max(0.0) as i32;
            let (line, part_y) = ((from >> 8).min(own - 1), (from & 255) as u32);
            let (one, two) = (&pixels[(line * own) as usize..], &pixels[((line + 1).min(own - 1) * own) as usize..]);
            for (x, pixel) in (first..).zip(row) {
                let across = ((x as f32 + 0.5 - middle.0).abs() - half.0).max(0.0);
                let away = across * across + down * down;
                if away >= (radius + 0.5) * (radius + 0.5) {
                    continue;
                }
                let from = (((x as f32 + 0.5 - left + shift.0) * scale - 0.5) * 256.0).max(0.0) as i32;
                let (at, part) = ((from >> 8).min(own - 1) as usize, (from & 255) as u32);
                let next = (at + 1).min(own as usize - 1);
                let color = mix(mix(one[at], one[next], part), mix(two[at], two[next], part), part_y);
                let inside = (radius - 0.5).max(0.0);
                *pixel = if away <= inside * inside { color } else { mix(*pixel, color, ((radius + 0.5 - math::root(away)).clamp(0.0, 1.0) * 255.0) as u32) };
            }
        });
    }
}
