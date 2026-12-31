// SPDX-License-Identifier: GPL-2.0-or-later
//! Farbtafeln (`IWICPalette`)
use crate::{format::Kind, source::Any, *};

pub const PALETTE: Guid = wic(0x40);
/// WICBitmapPaletteType
const MEDIAN: u32 = 1;
const WHOLE: u32 = 255 << 24;

/// Farben 0xAARRGGBB und welche Art Tafel es ist. Ohne Farben ist sie noch leer.
pub struct Palette(pub Mutex<(u32, Vec<u32>)>);
impl Default for Palette {
    fn default() -> Self {
        Palette(Mutex::new((0, Vec::new())))
    }
}
kind!(Palette, [PALETTE], 13, [predefine, customize, from_bitmap, from_palette, get_kind, count, colors, is_black_white, is_gray, has_alpha]);

/// Eine Farbtafel vom Programm. Meist ist es unsere, sonst fragen wir sie aus.
pub unsafe fn read(object: *mut ()) -> Result<(u32, Vec<u32>), u32> {
    if object.is_null() {
        return Err(INVALID);
    }
    if let Some(own) = Ref::<Palette>::known(object) {
        return Some(own.0.lock().clone()).filter(|(_, colors)| !colors.is_empty()).ok_or(NOT_READY);
    }
    let object = Held::new(object);
    let (mut colors, mut done, mut kind) = (vec![0u32; 256], 0, 0);
    check(object.method::<unsafe extern "system" fn(*mut (), u32, *mut u32, *mut u32) -> u32>(9)(object.raw(), 256, colors.as_mut_ptr(), &mut done))?;
    check(object.method::<unsafe extern "system" fn(*mut (), *mut u32) -> u32>(7)(object.raw(), &mut kind))?;
    colors.truncate(done as usize);
    Ok((kind, colors))
}
/// Füllt eine Farbtafel, die das Programm uns gibt.
pub unsafe fn fill(object: *mut (), (kind, colors): (u32, Vec<u32>)) -> Result<(), u32> {
    if object.is_null() {
        return Err(INVALID);
    }
    if let Some(own) = Ref::<Palette>::known(object) {
        *own.0.lock() = (kind, colors);
        return Ok(());
    }
    check(com::method::<unsafe extern "system" fn(*mut (), *const u32, u32) -> u32>(object as u64, 4)(object, colors.as_ptr(), colors.len() as u32))
}

/// Eine feste Tafel: Stufen für jede Farbe, dahinter die acht alten Farben von Windows, die noch fehlen
fn fixed(kind: u32, clear: bool) -> Option<Vec<u32>> {
    let even = |count: u32| (0..count).map(|i| (i * 255 + (count - 1) / 2) / (count - 1)).collect::<Vec<u32>>();
    let grays = |count: u32| even(count).into_iter().map(|value| WHOLE | value * 0x01_0101).collect::<Vec<u32>>();
    let is_gray = matches!(kind, 2 | 10..=12);
    let mut colors = match kind {
        2 => grays(2),
        10 => grays(4),
        11 => grays(16),
        12 => grays(256),
        3..=9 => {
            let same = |count| [even(count), even(count), even(count)];
            let [reds, greens, blues] = match kind {
                3 => same(2),
                4 => same(3),
                5 => same(4),
                6 => same(5),
                7 => same(6),
                8 => [even(6), even(7), even(6)],
                _ => [even(8), even(8), even(4)],
            };
            let mut colors = Vec::new();
            for red in &reds {
                for green in &greens {
                    colors.extend(blues.iter().map(|blue| WHOLE | red << 16 | green << 8 | blue));
                }
            }
            if kind < 8 {
                for old in [0xc0_c0c0, 0x80_8080, 0x80_0000, 0x00_8000, 0x00_0080, 0x80_8000, 0x80_0080, 0x00_8080] {
                    if !colors.contains(&(WHOLE | old)) {
                        colors.push(WHOLE | old);
                    }
                }
            }
            colors
        }
        _ => return None,
    };
    // In den grauen Tafeln gibt es keine durchsichtige Farbe.
    if clear && !is_gray {
        colors.truncate(255);
        colors.push(0);
    }
    Some(colors)
}
/// Höchstens `count` Farben, die zu diesen Punkten passen: Der Kasten mit der längsten Seite wird in der Mitte geteilt.
fn median(mut points: Vec<u32>, count: usize) -> Vec<u32> {
    points.sort_unstable();
    let mut different = points.clone();
    different.dedup();
    if different.len() <= count {
        return different.into_iter().map(|color| WHOLE | color).collect();
    }
    let part = |color: u32, i: u32| (color >> (8 * i)) as u8;
    let mut boxes = vec![points];
    while boxes.len() < count {
        let longest = |colors: &[u32]| {
            (0..3).map(|i| {
                let (low, high) = colors.iter().fold((255, 0), |(low, high), &color| (part(color, i).min(low), part(color, i).max(high)));
                (high - low.min(high), i)
            }).max().unwrap_or_default()
        };
        let Some((at, (length, side))) = boxes.iter().map(|colors| longest(colors)).enumerate().max_by_key(|(_, (length, _))| *length) else { break };
        if length == 0 {
            break;
        }
        let mut colors = boxes.swap_remove(at);
        colors.sort_unstable_by_key(|&color| part(color, side));
        // Gleiche bleiben zusammen, und beide Hälften haben etwas.
        let middle = part(colors[colors.len() / 2], side).max(part(colors[0], side) + 1);
        let cut = colors.partition_point(|&color| part(color, side) < middle);
        let rest = colors.split_off(cut);
        boxes.extend([colors, rest]);
    }
    boxes.iter().map(|colors| {
        let mean = |i| (colors.iter().map(|&color| u64::from(part(color, i))).sum::<u64>() / colors.len() as u64) as u32;
        WHOLE | mean(2) << 16 | mean(1) << 8 | mean(0)
    }).collect()
}

unsafe extern "system" fn predefine(this: This<Palette>, kind: u32, clear: i32) -> u32 {
    let Some(colors) = fixed(kind, clear != 0) else { return INVALID };
    *(*this).inner.0.lock() = (kind, colors);
    OK
}
unsafe extern "system" fn customize(this: This<Palette>, colors: *const u32, count: u32) -> u32 {
    if count > 256 || count != 0 && colors.is_null() {
        return INVALID;
    }
    *(*this).inner.0.lock() = (0, if count == 0 { Vec::new() } else { core::slice::from_raw_parts(colors, count as usize).to_vec() });
    OK
}
unsafe extern "system" fn from_bitmap(this: This<Palette>, source: *mut (), count: u32, clear: i32) -> u32 {
    if source.is_null() || !(2..=256).contains(&count) {
        return INVALID;
    }
    answer((|| {
        let picture = Any::new(source)?.whole(&format::BGRA)?;
        let points = picture.chunks_exact(4).map(|p| u32::from_le_bytes([p[0], p[1], p[2], 0])).collect();
        let mut colors = median(points, count as usize - usize::from(clear != 0));
        if clear != 0 {
            colors.push(0);
        }
        *(*this).inner.0.lock() = (MEDIAN, colors);
        Ok(())
    })())
}
unsafe extern "system" fn from_palette(this: This<Palette>, other: *mut ()) -> u32 {
    answer(read(other).map(|new| *(*this).inner.0.lock() = new))
}
unsafe extern "system" fn get_kind(this: This<Palette>, result: *mut u32) -> u32 {
    put(result, (*this).inner.0.lock().0)
}
unsafe extern "system" fn count(this: This<Palette>, result: *mut u32) -> u32 {
    put(result, (*this).inner.0.lock().1.len() as u32)
}
unsafe extern "system" fn colors(this: This<Palette>, room: u32, colors: *mut u32, done: *mut u32) -> u32 {
    if colors.is_null() || done.is_null() {
        return INVALID;
    }
    let palette = (*this).inner.0.lock();
    let count = palette.1.len().min(room as usize);
    core::ptr::copy_nonoverlapping(palette.1.as_ptr(), colors, count);
    put(done, count as u32)
}
unsafe extern "system" fn is_black_white(this: This<Palette>, result: *mut i32) -> u32 {
    put(result, ((*this).inner.0.lock().0 == 2).into())
}
unsafe extern "system" fn is_gray(this: This<Palette>, result: *mut i32) -> u32 {
    put(result, matches!((*this).inner.0.lock().0, 2 | 10..=12).into())
}
unsafe extern "system" fn has_alpha(this: This<Palette>, result: *mut i32) -> u32 {
    put(result, (*this).inner.0.lock().1.iter().any(|color| color >> 24 != 255).into())
}
/// Die Tafel, nach der ein Format mit Nummern verlangt. Passt sie nicht hinein, gilt nur ihr Anfang.
pub fn fitting(format: &format::Format, colors: Vec<u32>) -> Vec<u32> {
    let most = if format.kind == Kind::Index { 1 << format.bits } else { 0 };
    colors.into_iter().take(most).collect()
}
