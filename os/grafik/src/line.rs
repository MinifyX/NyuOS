// SPDX-License-Identifier: GPL-2.0-or-later
//! Kurven im Systemmonitor und in den Einstellungen
use crate::{Canvas, Color, Path};

/// Linie durch diese Punkte, `half` ist die halbe Dicke in 1/256 Punkt.
pub fn stroke(canvas: &mut Canvas, points: &[(i32, i32)], half: i32, color: Color, dashed: bool) {
    let mut path = Path::default();
    for (i, pair) in points.windows(2).enumerate() {
        if dashed && i % 2 == 1 {
            continue;
        }
        let [(x, y), (to_x, to_y)] = [pair[0], pair[1]];
        let (across, down) = (i64::from(to_x - x), i64::from(to_y - y));
        let length = (across * across + down * down).isqrt().max(1);
        let (side_x, side_y) = ((-down * i64::from(half) / length) as i32, (across * i64::from(half) / length) as i32);
        path.polygon([(x + side_x, y + side_y), (to_x + side_x, to_y + side_y), (to_x - side_x, to_y - side_y), (x - side_x, y - side_y)]);
        // Nur ein Knick braucht eine runde Ecke. Auf einer geraden Linie wären die Punkte als Perlen zu sehen.
        if !dashed && i > 0 && ((to_y - y) - (y - points[i - 1].1)).abs() > 128 {
            canvas.dot((x, y), half, color, 255);
        }
    }
    canvas.path(path, color);
}
