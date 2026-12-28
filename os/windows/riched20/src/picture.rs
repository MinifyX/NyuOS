// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder im Text: PNG, JPEG, Bitmaps und Metadateien.
//!
//! Der Inhalt gilt als feindlich. Was sich nicht lesen lässt, behält seinen Platz und geht beim Speichern nicht verloren.
use crate::{metafile, ole::Item};
use alloc::{sync::Arc, vec, vec::Vec};
use grafik::{jpeg, png};

/// Dieses Zeichen steht im Text für ein Bild.
pub const PICTURE: u16 = 0xfffc;
/// Größere Bilder zeigt das Feld nicht.
const SIDE: u32 = 8192;
/// So viele Punkte dürfen alle Bilder eines Felds zusammen haben.
pub const MOST_PIXELS: usize = 1 << 25;

#[derive(Clone, Copy, PartialEq, Default)]
pub enum Kind {
    Png,
    Jpeg,
    #[default]
    Dib,
    Wmf,
    Emf,
}
/// Kopien teilen sich Datei und Punkte, etwa wenn sich nur die Größe ändert.
#[derive(Clone, Default)]
pub struct Picture {
    pub kind: Kind,
    /// So stand es in der Datei.
    pub data: Arc<Vec<u8>>,
    /// Größe im Text in Twips
    pub size: (i32, i32),
    /// Punkte (0xAARRGGBB) mit Breite und Höhe, leer, wenn das Bild nicht zu lesen war
    pub pixels: Arc<Vec<u32>>,
    pub wide: i32,
    pub high: i32,
    /// Ein eingebettetes Objekt, es zeichnet sich selbst. `data` ist dann eine Metadatei davon für RTF.
    pub object: Option<Arc<Item>>,
}
impl Picture {
    /// `size` 0 heißt: so groß, wie das Bild selbst ist.
    pub fn new(kind: Kind, data: Vec<u8>, size: (i32, i32), room: usize) -> Self {
        if matches!(kind, Kind::Wmf | Kind::Emf) {
            let played = if kind == Kind::Wmf { metafile::wmf(&data, size, room) } else { metafile::emf(&data, size, room) };
            if let Some(metafile::Played { size, found: (wide, high, pixels) }) = played {
                return Picture { kind, data: Arc::new(data), size, pixels: Arc::new(pixels), wide, high, object: None };
            }
        }
        let found = match kind {
            Kind::Png => png::read_up_to(&data, SIDE).map(|found| (found.width, found.height, found.pixels)),
            Kind::Jpeg => jpeg::read_up_to(&data, SIDE).map(|found| (found.width, found.height, found.pixels)),
            Kind::Dib => bitmap(&data, None, false),
            Kind::Wmf | Kind::Emf => None,
        };
        let (wide, high, pixels) = found.filter(|(_, _, pixels)| pixels.len() <= room).unwrap_or_default();
        let side = |given: i32, own: i32| if given > 0 { given } else { own.max(1) * 15 }.clamp(15, crate::format::FAR);
        Picture { kind, data: Arc::new(data), size: (side(size.0, wide), side(size.1, high)), pixels: Arc::new(pixels), wide, high, object: None }
    }
}

pub fn half(data: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(data.get(at..at.checked_add(2)?)?.try_into().ok()?).into())
}
pub fn number(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at.checked_add(4)?)?.try_into().ok()?))
}
pub type Found = (i32, i32, Vec<u32>);
/// Bitmap mit Kopf (BITMAPINFO). Die Punkte stehen dahinter oder in `bits`. `alpha`: Bei 32 Bit zählt auch die Deckkraft.
pub fn bitmap(data: &[u8], bits: Option<&[u8]>, alpha: bool) -> Option<Found> {
    let head = number(data, 0)? as usize;
    let (wide, tall) = (number(data, 4)? as i32, number(data, 8)? as i32);
    let (depth, packing, used) = (half(data, 14)?, number(data, 16)?, number(data, 32)?);
    let high = tall.checked_abs()?;
    if !(40..1024).contains(&head) || !(1..=SIDE as i32).contains(&wide) || !(1..=SIDE as i32).contains(&high) {
        return None;
    }
    // Eigene Masken gibt es nur bei 16 und 32 Bit. Im kurzen Kopf stehen sie dahinter.
    let masks = match (packing, depth) {
        (0, 16) => [0x7c00, 0x3e0, 0x1f],
        (0, 32) => [0xff_0000, 0xff00, 0xff],
        (3, 16 | 32) => [number(data, 40)?, number(data, 44)?, number(data, 48)?],
        (0, 1 | 4 | 8 | 24) => [0; 3],
        _ => return None,
    };
    let count = if depth <= 8 { if used == 0 { 1 << depth } else { used.min(1 << depth) } } else { 0 } as usize;
    let table = head + if packing == 3 && head == 40 { 12 } else { 0 };
    let colors = (0..count).map(|i| number(data, table + 4 * i)).collect::<Option<Vec<u32>>>()?;
    let bits = match bits {
        Some(bits) => bits,
        None => data.get(table + 4 * count..)?,
    };
    let stride = (wide as usize * depth as usize).div_ceil(32) * 4;
    if bits.len() < stride.checked_mul(high as usize)? {
        return None;
    }
    let part = |value: u32, mask: u32| if mask == 0 { 0 } else {
        let top = mask >> mask.trailing_zeros();
        (u64::from((value & mask) >> mask.trailing_zeros()) * 255 / u64::from(top)) as u32
    };
    let mut pixels = vec![0; wide as usize * high as usize];
    for (y, target) in pixels.chunks_mut(wide as usize).enumerate() {
        let row = &bits[if tall < 0 { y } else { high as usize - 1 - y } * stride..][..stride];
        for (x, pixel) in target.iter_mut().enumerate() {
            let color = match depth {
                24 => u32::from_le_bytes([row[3 * x], row[3 * x + 1], row[3 * x + 2], 0]),
                16 | 32 => {
                    let value = if depth == 16 { half(row, 2 * x)? } else { number(row, 4 * x)? };
                    part(value, masks[0]) << 16 | part(value, masks[1]) << 8 | part(value, masks[2])
                }
                _ => {
                    let depth = depth as usize;
                    let index = usize::from(row[x * depth / 8]) >> (8 - depth - x * depth % 8) & ((1 << depth) - 1);
                    colors.get(index).copied().unwrap_or(0)
                }
            };
            let cover = if alpha && depth == 32 { number(row, 4 * x)? & 0xff00_0000 } else { 0xff00_0000 };
            *pixel = cover | color & 0xff_ffff;
        }
    }
    Some((wide, high, pixels))
}
