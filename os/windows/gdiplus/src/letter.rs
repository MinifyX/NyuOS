// SPDX-License-Identifier: GPL-2.0-or-later
//! Schrift. Es gibt nur die des Systems, jeder andere Name bekommt sie auch. Größen wie bei GDI+: die Höhe des Gevierts.
use crate::{brush::Brush, draw::Graphics, *};
use base::text::{from_utf16, slice};
use alloc::{string::String, vec::Vec};
use grafik::{Path as Shape, Rect, BOLD, NORMAL};

pub struct Family;
#[derive(Clone)]
pub struct Font {
    size: f32,
    unit: i32,
    bold: bool,
    slant: bool,
}
/// Ausrichtung: 0 Anfang, 1 Mitte, 2 Ende
#[derive(Clone, Default)]
pub struct Format {
    flags: u32,
    along: i32,
    across: i32,
}
const NO_WRAP: u32 = 0x1000;

/// Unbekannte Namen gibt es für uns nicht: Fehlte die Schrift, stünde gar nichts da.
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFontFamilyFromName(name: *const u16, _collection: u64, family: *mut u64) -> Status {
    match () {
        _ if !ready() => NOT_STARTED,
        _ if name.is_null() => INVALID,
        _ => give(family, Family),
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetGenericFontFamilySansSerif(family: *mut u64) -> Status {
    if ready() { give(family, Family) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteFontFamily(family: u64) -> Status {
    if family == 0 { INVALID } else { drop_of::<Family>(family) }
}
/// `style`: 1 fett, 2 kursiv
#[bridge::export]
pub unsafe extern "system" fn GdipCreateFont(family: u64, size: f32, style: i32, unit: i32, font: *mut u64) -> Status {
    if family == 0 || !(size.is_finite() && size > 0.0) || unit == 1 || !(0..=6).contains(&unit) {
        return INVALID;
    }
    give(font, Font { size, unit, bold: style & 1 != 0, slant: style & 2 != 0 })
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteFont(font: u64) -> Status {
    drop_of::<Font>(font)
}
/// Das übliche Format gehört GDI+ selbst, hier bekommt jeder ein eigenes.
#[bridge::export]
pub unsafe extern "system" fn GdipStringFormatGetGenericDefault(format: *mut u64) -> Status {
    if ready() { give(format, Format::default()) } else { NOT_STARTED }
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneStringFormat(format: u64, clone: *mut u64) -> Status {
    take::<Format>(format).map_or(INVALID, |format| give(clone, format.clone()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDeleteStringFormat(format: u64) -> Status {
    drop_of::<Format>(format)
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetStringFormatAlign(format: u64, align: i32) -> Status {
    let Some(format) = take::<Format>(format).filter(|_| (0..=2).contains(&align)) else { return INVALID };
    format.along = align;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetStringFormatLineAlign(format: u64, align: i32) -> Status {
    let Some(format) = take::<Format>(format).filter(|_| (0..=2).contains(&align)) else { return INVALID };
    format.across = align;
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetTextRenderingHint(graphics: u64, hint: i32) -> Status {
    // Die Kanten sind immer weich, der Wunsch ändert daran nichts.
    if graphics != 0 && (0..=5).contains(&hint) { OK } else { INVALID }
}

/// Teilt an Leerzeichen. Ein zu langes Wort bekommt eine Zeile für sich.
fn lines(text: &str, most: i32, width: impl Fn(&str) -> i32) -> Vec<String> {
    let mut all = Vec::new();
    for part in text.split('\n') {
        let mut line = String::new();
        for word in part.trim_end_matches('\r').split(' ') {
            if !line.is_empty() {
                let long = alloc::format!("{line} {word}");
                if width(&long) <= most {
                    line = long;
                    continue;
                }
                all.push(core::mem::take(&mut line));
            }
            line.push_str(word);
        }
        all.push(line);
    }
    all
}
/// `area`: links, oben, Breite, Höhe. Ohne Breite oder Höhe gibt es dort keine Grenze.
#[bridge::export]
pub unsafe extern "system" fn GdipDrawString(graphics: u64, text: *const u16, length: i32, font: u64, area: *const [f32; 4], format: u64, brush: u64) -> Status {
    let (Some(graphics), Some(font), Some(brush)) = (take::<Graphics>(graphics), take::<Font>(font), take::<Brush>(brush)) else { return INVALID };
    if text.is_null() || area.is_null() || length < -1 {
        return INVALID;
    }
    let area = area.read_unaligned();
    if !area.iter().all(|value| value.is_finite()) {
        return INVALID;
    }
    let units = if length < 0 { slice(text) } else { core::slice::from_raw_parts(text, length as usize) };
    let text: String = from_utf16(units).collect();
    let format = take::<Format>(format).cloned().unwrap_or_default();
    let scale = if font.unit == 0 { graphics.scale() } else { draw::unit(font.unit).unwrap_or(1.0) };
    let size = ((f64::from(font.size) * scale + 0.5) as i32).clamp(1, 2000);
    let whole = |value: f32| (f64::from(value) * graphics.scale()).clamp(-1e6, 1e6) as i32;
    let [left, top, width, height] = area.map(whole);
    let face = if font.bold { &BOLD } else { &NORMAL };
    let most = if width <= 0 || format.flags & NO_WRAP != 0 { i32::MAX } else { width };
    let rows = lines(&text, most, |text| face.width(text, size));
    let line = face.line(size);
    let aligned = |start: i32, room: i32, used: i32, how: i32| start + (room - used) * how / 2;
    // Unter dem Text lässt GDI+ ein Stück frei, je nach Schrift ein Zehntel bis ein Achtel ihrer Größe.
    let mut y = aligned(top, height.max(0), line * rows.len() as i32 + size / 10, format.across);
    let bounds = graphics.bounds();
    // Was über den Kasten hinausgeht, fehlt.
    let clip = Rect::new(if width > 0 { left } else { bounds.left }, if height > 0 { top } else { bounds.top },
        if width > 0 { left + width } else { bounds.right }, if height > 0 { top + height } else { bounds.bottom }).meet(&bounds);
    for row in rows {
        let mut x = aligned(left, width.max(0), face.width(&row, size), format.along);
        for c in row.chars() {
            let (dx, dy) = (x * 256, (y + face.ascent(size)) * 256);
            let shape: Shape = face.outline(c, size, font.slant).mapped(|(x, y)| (x + dx, y + dy));
            if !clip.is_empty() {
                let status = graphics.fill_mask(&shape.fill(&clip), brush);
                if status != OK {
                    return status;
                }
            }
            x += face.advance(c, size);
        }
        y += line;
    }
    OK
}
