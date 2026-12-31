// SPDX-License-Identifier: GPL-2.0-or-later
//! Bitmaps, wie Windows sie speichert
use alloc::vec::Vec;
use grafik::png::Picture;

/// BMP ohne Packen: mit Palette oder 16, 24 und 32 Bit je Punkt
pub fn read_up_to(data: &[u8], side: u32) -> Option<Picture> {
    let most = i32::try_from(side).ok()?;
    let long = |at: usize| Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?));
    let word = |at: usize| Some(u16::from_le_bytes(data.get(at..at + 2)?.try_into().ok()?));
    if !data.starts_with(b"BM") {
        return None;
    }
    let (start, head) = (long(10)? as usize, long(14)? as usize);
    let (width, height) = (long(18)? as i32, long(22)? as i32);
    let (bits, packed) = (usize::from(word(28)?), long(30)?);
    let rows = height.checked_abs().filter(|rows| (1..=most).contains(rows))?;
    if head < 40 || !(1..=most).contains(&width) || !matches!(bits, 1 | 4 | 8 | 16 | 24 | 32) || !(packed == 0 || packed == 3 && matches!(bits, 16 | 32)) {
        return None;
    }
    // Bei `packed` 3 stehen die Bits jeder Farbe dabei, in neueren Köpfen auch die der Durchsicht.
    let masks = if packed == 3 { [long(54)?, long(58)?, long(62)?, if head >= 56 { long(66)? } else { 0 }] } else if bits == 16 { [0x7c00, 0x3e0, 0x1f, 0] } else { [0xff_0000, 0xff00, 0xff, 0] };
    let colors = 14 + head;
    let line = (width as usize * bits).div_ceil(32) * 4;
    let body = data.get(start..)?;
    if body.len() < line * rows as usize {
        return None;
    }
    let part = |value: u32, mask: u32| if mask == 0 { 255 } else { (u64::from((value & mask) >> mask.trailing_zeros()) * 255 / u64::from(mask >> mask.trailing_zeros())) as u32 };
    let mut pixels = Vec::with_capacity(width as usize * rows as usize);
    for y in 0..rows as usize {
        let row = &body[if height > 0 { rows as usize - 1 - y } else { y } * line..][..line];
        for x in 0..width as usize {
            pixels.push(match bits {
                1 | 4 | 8 => {
                    let at = x * bits;
                    let index = row[at / 8] >> (8 - bits - at % 8) & (255 >> (8 - bits)) as u8;
                    long(colors + 4 * usize::from(index))? | 0xff00_0000
                }
                24 => 0xff00_0000 | u32::from(row[3 * x + 2]) << 16 | u32::from(row[3 * x + 1]) << 8 | u32::from(row[3 * x]),
                _ => {
                    let value = if bits == 16 { u32::from(u16::from_le_bytes([row[2 * x], row[2 * x + 1]])) } else { u32::from_le_bytes([row[4 * x], row[4 * x + 1], row[4 * x + 2], row[4 * x + 3]]) };
                    masks.iter().fold(0, |all, &mask| all << 8 | part(value, mask)).rotate_right(8)
                }
            });
        }
    }
    Some(Picture { width, height: rows, pixels })
}
