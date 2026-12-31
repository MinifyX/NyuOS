// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder ins Fenster zeichnen, auch durchsichtige
use alloc::vec::Vec;
use grafik::{mix, theme::*, tone, Canvas, Rect};

/// Ein Bild zum Ansehen, 0xAARRGGBB
pub struct Shot {
    pub size: (i32, i32),
    pub pixels: Vec<u32>,
}
impl Shot {
    /// Zeichnet `part` des Bilds in `area`. Außerhalb von `bright` ist es abgedunkelt.
    pub fn draw(&self, canvas: &mut Canvas, area: &Rect, part: &Rect, bright: &Rect) {
        let scale = canvas.scale();
        let (area, bright) = (scale.rect(area), scale.rect(bright));
        if area.is_empty() || part.is_empty() || part.meet(&Rect::sized(0, 0, self.size.0, self.size.1)) != *part {
            return;
        }
        // Von Mitte zu Mitte, in 1/256 Punkten
        let place = |at: i32, wide: i32, from: i32, own: i32| from * 256 + ((2 * i64::from(at) + 1) * 128 * i64::from(own) / i64::from(wide) - 128).clamp(0, i64::from(own - 1) * 256) as i32;
        let cell = scale.size(8).max(1);
        let board = [tone(SURFACE), mix(tone(SURFACE), tone(INK), 24)];
        canvas.real().rows(&area, |y, first, row| {
            let down = place(y - area.top, area.height(), part.top, part.height());
            let line = |line: i32| &self.pixels[(line.min(part.bottom - 1) * self.size.0) as usize..][..self.size.0 as usize];
            let (one, two) = (line(down >> 8), line((down >> 8) + 1));
            for (x, pixel) in (first..).zip(row) {
                let right = place(x - area.left, area.width(), part.left, part.width());
                let (at, share) = ((right >> 8) as usize, (right & 255) as u32);
                let next = (at + 1).min(part.right as usize - 1);
                let four = [one[at], one[next], two[at], two[next]];
                // Durchsichtiges liegt auf einem Schachbrett.
                let under = board[((x / cell + y / cell) & 1) as usize];
                let four = four.map(|color| mix(under, color & 0xff_ffff, color >> 24));
                let color = mix(mix(four[0], four[1], share), mix(four[2], four[3], share), (down & 255) as u32);
                *pixel = if bright.contains(x, y) { color } else { mix(color, tone(CANVAS), 190) };
            }
        });
    }
}
