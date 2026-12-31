// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Fläche mit runden Ecken, durchsichtig oder deckend, mit Rand und weichem Schatten. Direkt auf das Bild gezeichnet, ohne Zwischenbild.
use crate::{mix, Canvas, Color, Rect};

/// Farbe mit Deckkraft bis 255
pub type Tint = (Color, u32);

#[derive(Clone, Copy)]
pub struct Shadow {
    pub color: Color,
    pub alpha: u32,
    pub blur: i32,
    pub down: i32,
}
pub fn root(value: i64) -> i64 {
    (value.max(0) as u64).isqrt() as i64
}
/// Wie weit ein Punkt vom Rand eines abgerundeten Rechtecks weg ist, innen negativ. Alles in 1/256 echten Punkten.
/// Näher an der Mitte einer Ecke als `sure` ist sicher innen, dann wird nicht genau gerechnet.
fn away((x, y): (i64, i64), area: &[i64; 4], radius: i64, sure: i64) -> i64 {
    let dx = (area[0] + radius - x).max(x - (area[2] - radius));
    let dy = (area[1] + radius - y).max(y - (area[3] - radius));
    if dx <= 0 || dy <= 0 {
        return dx.max(dy) - radius;
    }
    let square = dx * dx + dy * dy;
    if sure > 0 && square < sure * sure { sure - radius } else { root(square) - radius }
}
/// So viel von einem Punkt liegt in der Form, bis 256.
pub fn cover(away: i64) -> i64 {
    (128 - away).clamp(0, 256)
}
/// Fläche mit runden Ecken. Der Schatten liegt nur darum herum, denn durch Glas sieht man hindurch.
pub fn plate(canvas: &mut Canvas, area: &Rect, radius: i32, fill: Tint, edge: Tint, shadow: Option<Shadow>) {
    let scale = canvas.scale();
    let real = scale.rect(area);
    let fine = [real.left, real.top, real.right, real.bottom].map(|value| i64::from(value) * 256);
    let radius = (i64::from(scale.size(radius)) * 256).min((fine[2] - fine[0]).min(fine[3] - fine[1]) / 2);
    let line = i64::from(scale.line(1)) * 256;
    let (blur, down) = shadow.map_or((0, 0), |shadow| (scale.size(shadow.blur).max(1), scale.size(shadow.down)));
    let all = if shadow.is_some() { real.join(&real.grown(blur).moved(0, down)) } else { real };
    canvas.real().rows(&all, |y, first, row| {
        let at = i64::from(y) * 256 + 128;
        // Weit genug von Rand und Ecken weg ist alles gleich, dort wird nur gemischt.
        let rim = (line >> 8) as i32 + 3;
        let side = if at > fine[1] + radius && at < fine[3] - radius { rim } else { rim.max((radius >> 8) as i32 + 1) };
        let clear = if at > fine[1] + line + 640 && at < fine[3] - line - 640 { real.left + side..real.right - side } else { 0..0 };
        if fill.1 > 0 && !clear.is_empty() {
            let long = row.len() as i32;
            let (from, to) = ((clear.start - first).clamp(0, long), (clear.end - first).clamp(0, long));
            if from < to {
                row[from as usize..to as usize].iter_mut().for_each(|pixel| *pixel = if fill.1 >= 255 { fill.0 } else { mix(*pixel, fill.0, fill.1) });
            }
        }
        for (x, pixel) in (first..).zip(row) {
            if clear.contains(&x) {
                continue;
            }
            let x = i64::from(x) * 256 + 128;
            let gone = away((x, at), &fine, radius, radius - line - 256);
            let inside = cover(gone);
            if let Some(shadow) = shadow.filter(|_| inside < 256) {
                let (reach, gone) = (i64::from(blur) * 256, away((x, at - i64::from(down) * 256), &fine, radius, 0));
                let part = ((reach - gone) * 128 / reach).clamp(0, 256);
                let part = part * part * (768 - 2 * part) >> 16;
                *pixel = mix(*pixel, shadow.color, (part * i64::from(shadow.alpha) * (256 - inside) >> 16) as u32);
            }
            if inside > 0 {
                *pixel = mix(*pixel, fill.0, (inside * i64::from(fill.1) >> 8) as u32);
                let rim = inside - cover(gone + line);
                if rim > 0 && edge.1 > 0 {
                    *pixel = mix(*pixel, edge.0, (rim * i64::from(edge.1) >> 8) as u32);
                }
            }
        }
    });
}
