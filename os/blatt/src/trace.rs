// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeichnet einen Linienzug, etwa eine Kurve
use alloc::vec;
use grafik::{mix, plate::root, Canvas, Color, Rect};

/// `points` in 1/256 echten Punkten, `None` ist eine Lücke. Gezeichnet wird nur in `area`, `wide` ist die Breite in 1/256.
pub fn trace(canvas: &mut Canvas, area: &Rect, points: &[Option<(i64, i64)>], wide: i64, color: Color) {
    let (width, height) = (area.width().max(0) as usize, area.height().max(0) as usize);
    let mut cover = vec![0u8; width * height];
    let (half, reach) = (wide / 2, wide / 2 + 130);
    for two in points.windows(2) {
        let [Some(a), Some(b)] = *two else { continue };
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let whole = (dx * dx + dy * dy).max(1);
        let first = |low: i64, edge: i32| ((low - reach >> 8) - i64::from(edge)).max(0) as usize;
        let last = |high: i64, edge: i32, most: usize| ((high + reach >> 8) + 1 - i64::from(edge)).clamp(0, most as i64) as usize;
        for y in first(a.1.min(b.1), area.top)..last(a.1.max(b.1), area.top, height) {
            for x in first(a.0.min(b.0), area.left)..last(a.0.max(b.0), area.left, width) {
                let at = ((i64::from(area.left) + x as i64) * 256 + 128 - a.0, (i64::from(area.top) + y as i64) * 256 + 128 - a.1);
                let part = (at.0 * dx + at.1 * dy).clamp(0, whole);
                let (x_away, y_away) = (at.0 - dx * part / whole, at.1 - dy * part / whole);
                let strong = (128 + half - root(x_away * x_away + y_away * y_away)).clamp(0, 255) as u8;
                let cell = &mut cover[y * width + x];
                *cell = (*cell).max(strong);
            }
        }
    }
    canvas.real().rows(area, |y, left, row| {
        let line = &cover[(y - area.top) as usize * width + (left - area.left) as usize..];
        row.iter_mut().zip(line).filter(|one| *one.1 > 0).for_each(|(pixel, &strong)| *pixel = mix(*pixel, color, strong.into()));
    });
}
