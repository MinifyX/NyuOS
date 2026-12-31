// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder auf einer Fläche, in mehreren Größen bereitgehalten, damit sie auch von weit weg ruhig aussehen
use alloc::{vec, vec::Vec};
use grafik::{jpeg, mix, plate::root, png, Canvas, Color, Rect};

/// Größer wird auf einer Fläche kein Bild gebraucht.
const MOST: i32 = 1600;
pub struct Picture {
    /// Breite, Höhe und Punkte, jedes halb so groß wie das davor
    steps: Vec<(i32, i32, Vec<Color>)>,
}
impl Picture {
    pub fn read(data: &[u8]) -> Option<Picture> {
        let picture = if jpeg::is_jpeg(data) { jpeg::read_at_least(data, 16_000, MOST as u32)?.0 } else if png::is_png(data) { png::read_up_to(data, 16_000)? } else { return None };
        let long = picture.width.max(picture.height).max(1);
        let to = |side: i32| if long > MOST { (i64::from(side) * i64::from(MOST) / i64::from(long)).max(1) as i32 } else { side };
        let (width, height) = (to(picture.width), to(picture.height));
        Some(Self::new(width, height, grafik::cover(&picture, width, height).iter().map(|color| color & 0xff_ffff).collect()))
    }
    pub fn new(width: i32, height: i32, pixels: Vec<Color>) -> Picture {
        let mut steps = vec![(width, height, pixels)];
        while let Some((width, height, last)) = steps.last().filter(|step| step.0.min(step.1) >= 32) {
            let (wide, half) = (*width as usize, ((width / 2) as usize, (height / 2) as usize));
            let mut next = Vec::with_capacity(half.0 * half.1);
            for y in 0..half.1 {
                for x in 0..half.0 {
                    let at = 2 * y * wide + 2 * x;
                    let four = [last[at], last[at + 1], last[at + wide], last[at + wide + 1]];
                    next.push([16, 8, 0].iter().fold(0, |all, &shift| all | (four.iter().map(|color| color >> shift & 255).sum::<u32>() + 2) / 4 << shift));
                }
            }
            steps.push((half.0 as i32, half.1 as i32, next));
        }
        Picture { steps }
    }
    pub fn size(&self) -> (i32, i32) {
        (self.steps[0].0, self.steps[0].1)
    }
    /// Füllt `area` mit runden Ecken.
    pub fn draw(&self, canvas: &mut Canvas, area: &Rect, radius: i32) {
        let scale = canvas.scale();
        let (area, radius) = (scale.rect(area), i64::from(scale.size(radius)) * 256);
        if area.is_empty() {
            return;
        }
        let (width, height, pixels) = self.steps.iter().rev().find(|step| step.0 >= area.width()).unwrap_or(&self.steps[0]);
        // Von Mitte zu Mitte, in 1/256 Punkten
        let place = |at: i32, wide: i32, own: i32| ((2 * i64::from(at) + 1) * 128 * i64::from(own) / i64::from(wide) - 128).clamp(0, i64::from(own - 1) * 256) as i32;
        // Wie weit eine Stelle in eine Ecke hineinragt
        let corner = |at: i32, wide: i32| (radius - (2 * i64::from(at.min(wide - 1 - at)) + 1) * 128).max(0);
        canvas.real().rows(&area, |y, first, row| {
            let y = y - area.top;
            let (from, down) = (place(y, area.height(), *height), corner(y, area.height()));
            let line = |line: i32| &pixels[(line.min(height - 1) * width) as usize..][..*width as usize];
            let (one, two) = (line(from >> 8), line((from >> 8) + 1));
            for (x, pixel) in (first - area.left..).zip(row) {
                let from_x = place(x, area.width(), *width);
                let (at, part) = ((from_x >> 8) as usize, (from_x & 255) as u32);
                let next = (at + 1).min(*width as usize - 1);
                let color = mix(mix(one[at], one[next], part), mix(two[at], two[next], part), (from & 255) as u32);
                let across = corner(x, area.width());
                *pixel = if across > 0 && down > 0 { mix(*pixel, color, (radius + 128 - root(across * across + down * down)).clamp(0, 255) as u32) } else { color };
            }
        });
    }
}
