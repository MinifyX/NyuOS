// SPDX-License-Identifier: GPL-2.0-or-later
//! Schwebende Flächen für „Fenster mit Tiefe“: Karten und Knöpfe mit weichem Schatten statt Rahmen, dazu der Schein oben auf einer Seite.
//! Die Bilder sind durchsichtig, sie passen auf jeden Grund.
use crate::{is_dark, mix, theme, Color, Rect, Scale};
use alloc::vec::Vec;

/// Wie hoch eine Fläche schwebt. Je Schatten: Versatz nach unten, Unschärfe, beide in Punkten, und Deckkraft bis 255
type Fall = [(i32, i32, u32); 2];
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Height {
    /// Karte auf einer Seite
    Card,
    /// Knopf oder gewählte Zeile
    Button,
}
impl Height {
    const fn fall(self) -> Fall {
        match self {
            Height::Card => [(1, 2, 20), (6, 18, 18)],
            Height::Button => [(1, 2, 24), (2, 6, 18)],
        }
    }
    /// So weit reicht das Bild über die Fläche hinaus, in Punkten.
    pub const fn reach(self) -> i32 {
        let [near, far] = self.fall();
        let (near, far) = (near.0 + near.1, far.0 + far.1);
        if near > far { near } else { far }
    }
}

/// Farbe von etwas zum Anklicken, unter der Maus eine andere. Einen Schatten sieht man im Dunkeln kaum, dort hebt sich ein Knopf durch seine Farbe ab.
pub fn back(hot: bool, height: Height) -> Color {
    match (hot, is_dark() && height == Height::Button) {
        (false, false) => theme::SURFACE,
        (true, true) => theme::BORDER,
        _ => theme::ELEVATED,
    }
}
/// Ein Bild mit Durchsichtigkeit, in echten Punkten
pub struct Tile {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}

/// Abstand vom Rand einer Fläche mit runden Ecken in 1/256 Punkten, innen negativ
fn away(x: i32, y: i32, area: &Rect, radius: i32) -> i64 {
    let beside = |at: i32, low: i32, high: i32| i64::from((low + radius - at).max(at + 1 - high + radius)) * 256 - 128;
    let (x, y) = (beside(x, area.left, area.right), beside(y, area.top, area.bottom));
    let far = if x > 0 && y > 0 { (x * x + y * y).isqrt() } else { x.max(y) };
    far - i64::from(radius) * 256
}

/// Eine Fläche von `size` Punkten samt Schatten. Rundherum kommt `Height::reach` dazu.
pub fn floating(size: (i32, i32), radius: i32, scale: Scale, fill: Color, height: Height) -> Tile {
    let reach = scale.size(height.reach());
    let face = Rect::sized(reach, reach, scale.size(size.0), scale.size(size.1));
    let (width, tall) = (face.right + reach, face.bottom + reach);
    let radius = scale.size(radius).min(face.width() / 2).min(face.height() / 2);
    let falls = height.fall().map(|(drop, blur, strength)| (face.moved(0, scale.size(drop)), i64::from(scale.size(blur)) * 256, strength));
    let at = |x: i32, y: i32| {
        let own = (128 - away(x, y, &face, radius)).clamp(0, 256) as u32;
        if own == 256 {
            return fill | 0xff00_0000;
        }
        // Zwei Schatten übereinander, danach die Fläche darauf
        let clear = falls.iter().fold(65_536, |clear, (area, blur, strength)| {
            let step = ((blur - away(x, y, area, radius)) * 2048 / blur).clamp(0, 4096);
            let soft = (step * step / 4096 * (3 * 4096 - 2 * step) / 4096) as u32;
            clear - clear / 256 * (strength * soft / 4096) * 256 / 255
        });
        let shade = (65_536 - clear) / 256 * (256 - own) / 256;
        let alpha = (own + shade).min(255);
        if alpha == 0 { 0 } else { mix(0, fill, (own * 255 / alpha).min(255)) | alpha << 24 }
    };
    Tile { width, height: tall, pixels: (0..tall).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect() }
}

/// Die vier Ecken neben einer runden Fläche, `2 * radius` im Quadrat. Damit bekommt nachträglich runde Ecken, was eckig gemalt wurde.
pub fn corners(radius: i32, scale: Scale, fill: Color) -> Tile {
    let radius = scale.size(radius).max(1);
    let side = 2 * radius;
    let face = Rect::sized(0, 0, side, side);
    let at = |x: i32, y: i32| {
        let outside = (128 + away(x, y, &face, radius)).clamp(0, 255) as u32;
        if outside == 0 { 0 } else { fill | outside << 24 }
    };
    Tile { width: side, height: side, pixels: (0..side).flat_map(|y| (0..side).map(move |x| (x, y))).map(|(x, y)| at(x, y)).collect() }
}

/// Macht die Ecken eines quadratischen, deckenden Bilds durchsichtig. `side` und `radius` sind echte Punkte.
pub fn cut(pixels: &mut [u32], side: i32, radius: i32) {
    let face = Rect::sized(0, 0, side, side);
    for (at, pixel) in pixels.iter_mut().enumerate() {
        let own = (128 - away(at as i32 % side, at as i32 / side, &face, radius)).clamp(0, 255) as u32;
        *pixel = *pixel & 0xff_ffff | own << 24;
    }
}

/// Der zarte Schein oben auf einer Seite: `ground` mit etwas `color`, am stärksten links oben. Deckend.
pub fn glow(size: (i32, i32), scale: Scale, ground: Color, color: Color) -> Tile {
    let (width, height) = (scale.size(size.0).max(1), scale.size(size.1).max(1));
    let (middle, wide) = (i64::from(width) / 3, i64::from(width) * 3 / 4);
    let mut pixels = Vec::with_capacity((width * height) as usize);
    for y in 0..i64::from(height) {
        let down = y * 4096 / i64::from(height);
        for x in 0..i64::from(width) {
            let across = (x - middle) * 4096 / wide.max(1);
            let rest = (4096 - (across * across + down * down).isqrt()).clamp(0, 4096);
            // Etwas versetzt gerundet, sonst sieht man in der blassen Fläche Stufen.
            let grain = (x * 7 + y * 11 & 15) * 256;
            let amount = (rest * rest / 4096 * (3 * 4096 - 2 * rest) / 4096 * 52 + grain) / 4096;
            pixels.push(mix(ground, color, amount as u32) | 0xff00_0000);
        }
    }
    Tile { width, height, pixels }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn floats() {
        for percent in [100, 125, 150, 200] {
            for height in [Height::Card, Height::Button] {
                let scale = Scale::new(percent);
                let tile = floating((90, 60), 17, scale, 0xffffff, height);
                let at = |x: i32, y: i32| tile.pixels[(y * tile.width + x) as usize];
                assert_eq!(tile.pixels.len() as i32, tile.width * tile.height);
                assert_eq!(at(tile.width / 2, tile.height / 2), 0xffff_ffff);
                // Am Rand des Bildes ist der Schatten zu Ende, sonst sähe man eine Kante.
                let edge = (0..tile.width).flat_map(|x| [at(x, 0), at(x, tile.height - 1)]).chain((0..tile.height).flat_map(|y| [at(0, y), at(tile.width - 1, y)]));
                assert!(edge.map(|pixel| pixel >> 24).max().unwrap() <= 1, "{percent} {height:?}");
                // Unter der Fläche ist er dunkler als darüber.
                let reach = scale.size(height.reach());
                assert!(at(tile.width / 2, tile.height - reach + 1) >> 24 > at(tile.width / 2, reach - 2) >> 24);
                // Links und rechts gleich
                assert!((0..tile.height).all(|y| (0..tile.width).all(|x| at(x, y) == at(tile.width - 1 - x, y))));
            }
        }
    }
    #[test]
    fn rounds() {
        let tile = corners(14, Scale::new(125), 0xe9ecf2);
        let at = |x: i32, y: i32| tile.pixels[(y * tile.width + x) as usize];
        let last = tile.width - 1;
        assert!([at(0, 0), at(last, 0), at(0, last), at(last, last)].iter().all(|&pixel| pixel == 0xffe9_ecf2));
        assert!(at(last / 2, last / 2) == 0 && at(last / 2, 0) >> 24 <= 8);
    }
    #[test]
    fn glows() {
        let tile = glow((300, 100), Scale::new(100), 0xf6f7fb, 0xe8628f);
        assert!(tile.pixels[100] != 0xfff6_f7fb && tile.pixels[99 * 300 + 299] & 0xff_ffff == 0xf6f7fb);
    }
}
