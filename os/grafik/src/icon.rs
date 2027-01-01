// SPDX-License-Identifier: GPL-2.0-or-later
//! Symbole und Bilder, wie sie in Ressourcen von Programmen stehen
use crate::png::{self, Picture};
use alloc::vec::Vec;

fn word(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}
fn long(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}
/// Bild aus Kopf, Farbtabelle und Punkten, wie es in Ressourcen steht. Bei Symbolen folgt
/// darauf die Maske, die Höhe zählt dann beides.
pub fn read(bytes: &[u8], masked: bool) -> Option<Picture> {
    if png::is_png(bytes) {
        return png::read(bytes);
    }
    let (header, depth, used) = (long(bytes, 0)? as usize, word(bytes, 14)? as usize, long(bytes, 32)? as usize);
    let (width, whole) = (long(bytes, 4)? as i32, long(bytes, 8)? as i32);
    let (down, height) = (whole < 0, whole.checked_abs()? / if masked { 2 } else { 1 });
    if header < 40 || !(1..=1024).contains(&width) || !(1..=1024).contains(&height) || long(bytes, 16)? & !3 != 0 {
        return None;
    }
    let colors = match depth {
        1 | 4 | 8 if used == 0 => 1 << depth,
        1 | 4 | 8 => used.min(1 << depth),
        16 | 24 | 32 => 0,
        _ => return None,
    };
    let start = header + 4 * colors + if long(bytes, 16)? == 3 && header == 40 { 12 } else { 0 };
    let (w, h) = (width as usize, height as usize);
    let stride = (w * depth).div_ceil(32) * 4;
    let (mask, mask_stride) = (start + stride * h, w.div_ceil(32) * 4);
    let mut pixels = Vec::with_capacity(w * h);
    for y in 0..h {
        let row = start + stride * if down { y } else { h - 1 - y };
        for x in 0..w {
            pixels.push(match depth {
                32 => long(bytes, row + 4 * x)?,
                24 => long(bytes, row + 3 * x).or_else(|| Some(word(bytes, row + 3 * x)? | u32::from(*bytes.get(row + 3 * x + 2)?) << 16))? & 0xff_ffff,
                16 => {
                    let value = word(bytes, row + 2 * x)?;
                    let part = |shift: u32| (value >> shift & 31) * 255 / 31;
                    part(10) << 16 | part(5) << 8 | part(0)
                }
                _ => {
                    let byte = usize::from(*bytes.get(row + x * depth / 8)?);
                    let index = byte >> (8 - depth - x * depth % 8) & ((1 << depth) - 1);
                    if index < colors { long(bytes, header + 4 * index)? & 0xff_ffff } else { 0 }
                }
            });
        }
    }
    // Ohne eigene Durchsichtigkeit entscheidet die Maske.
    if masked && pixels.iter().all(|pixel| pixel >> 24 == 0) {
        for (i, pixel) in pixels.iter_mut().enumerate() {
            let (x, y) = (i % w, i / w);
            let byte = bytes.get(mask + mask_stride * (h - 1 - y) + x / 8).copied().unwrap_or(0);
            if byte >> (7 - x % 8) & 1 == 0 {
                *pixel |= 0xff00_0000;
            }
        }
    }
    Some(Picture { width, height, pixels })
}

/// In dieser Größe, jeder Punkt gemittelt aus allem, was unter ihm liegt
pub fn scaled(width: i32, height: i32, pixels: &[u32], side: i32) -> Vec<u32> {
    fitted((width, height), pixels, (side, side))
}
/// Dasselbe für ein Ziel, das nicht quadratisch ist
pub fn fitted((width, height): (i32, i32), pixels: &[u32], (wide, high): (i32, i32)) -> Vec<u32> {
    // Anteile, mit denen ein Punkt des Ziels die des Bilds bedeckt
    let parts = |at: i32, whole: i32, side: i32| {
        let (from, to) = (at * whole, (at + 1) * whole);
        (from / side..(to + side - 1) / side).map(move |i| (i, (to.min((i + 1) * side) - from.max(i * side)) as u64))
    };
    let mut result = Vec::with_capacity((wide * high) as usize);
    for (y, x) in (0..high).flat_map(|y| (0..wide).map(move |x| (y, x))) {
        // Farben zählen so viel, wie sie decken, sonst bekämen Kanten dunkle Ränder.
        let (mut sums, mut all) = ([0u64; 4], 0);
        for ((row, high), (column, wide)) in parts(y, height, high).flat_map(|v| parts(x, width, wide).map(move |h| (v, h))) {
            let pixel = pixels[(row * width + column) as usize];
            let share = high * wide * u64::from(pixel >> 24);
            all += high * wide;
            sums[3] += share;
            (0..3).for_each(|i| sums[i] += share * u64::from(pixel >> (8 * i) & 255));
        }
        let color = (0..3).map(|i| ((sums[i] / sums[3].max(1)) as u32) << (8 * i)).sum::<u32>();
        result.push(color | ((sums[3] / all.max(1)) as u32) << 24);
    }
    result
}

/// Dunkle Symbole gehen auf dunklem Grund unter. Dort bekommt ihr Umriss eine feine helle Linie, helle und bunte bleiben, wie sie sind.
pub fn rim(icon: &mut [u32]) {
    let side = icon.len().isqrt();
    let thick = (side / 48).max(1);
    // Zuerst nur merken, sonst zählte ein schon aufgehellter Punkt für seinen Nachbarn mit.
    let seen: Vec<u8> = icon.iter().map(|&pixel| (pixel >> 24) as u8).collect();
    let empty = |x: Option<usize>, y: Option<usize>| match (x, y) {
        (Some(x), Some(y)) if x < side && y < side => seen[y * side + x] < 128,
        _ => true,
    };
    for (at, pixel) in icon.iter_mut().enumerate().take(side * side) {
        let (x, y) = (at % side, at / side);
        let bright = (*pixel >> 16 & 255).max(*pixel >> 8 & 255).max(*pixel & 255);
        if *pixel >> 24 > 0 && bright < 80 && (empty(x.checked_sub(thick), Some(y)) || empty(Some(x + thick), Some(y)) || empty(Some(x), y.checked_sub(thick)) || empty(Some(x), Some(y + thick))) {
            *pixel = *pixel & 0xff00_0000 | crate::mix(*pixel & 0xff_ffff, 0xff_ffff, 64);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_dark_icons_get_a_rim() {
        for side in [16usize, 32, 256] {
            for (color, rimmed) in [(0xff16_151au32, true), (0xff2f_8fe0, false), (0xffff_ffff, false)] {
                let mut icon = alloc::vec![0u32; side * side];
                (2..side - 2).for_each(|y| icon[y * side + 2..][..side - 4].fill(color));
                rim(&mut icon);
                assert!((icon[2 * side + 2] != color) == rimmed && icon[side / 2 * side + side / 2] == color && icon[0] == 0, "{side}: {color:x}");
            }
        }
        rim(&mut []);
    }
}
