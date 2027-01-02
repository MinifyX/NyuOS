// SPDX-License-Identifier: GPL-2.0-or-later
//! Stifte, Pinsel und was für alle Objekte gilt.
use crate::{dib::Format, *};
use core::{mem::size_of, ptr::null_mut};

#[bridge::export]
pub extern "system" fn GetStockObject(index: i32) -> u64 {
    let _ = gdi();
    // 9 gibt es nicht, 20 ist nur für uns.
    if (0..STOCK as i32).contains(&index) && index != 9 { stock(index as usize) } else { 0 }
}
#[bridge::export]
pub extern "system" fn CreateSolidBrush(color: u32) -> u64 {
    gdi().add(Object::Brush(Brush::Solid(turned(color))))
}
/// LOGBRUSH
#[repr(C)]
pub struct LogBrush {
    pub style: u32,
    pub color: u32,
    pub hatch: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn CreateBrushIndirect(brush: *const LogBrush) -> u64 {
    let LogBrush { style, color, hatch } = brush.read();
    match style {
        0 => CreateSolidBrush(color),
        1 => stock(5),
        2 => CreateHatchBrush(hatch as i32, color),
        3 | 7 => CreatePatternBrush(client::sign(hatch)),
        5 => bitmap::CreateDIBPatternBrush(client::sign(hatch), color),
        6 => bitmap::CreateDIBPatternBrushPt(hatch as usize as *const _, color),
        _ => 0,
    }
}
fn hatched(style: i32, color: u32) -> Option<Brush> {
    let line = |x: i32, y: i32| match style {
        0 => y == 3,
        1 => x == 4,
        2 => x == y,
        3 => x == 7 - y,
        4 => x == 4 || y == 3,
        _ => x == y || x == 7 - y,
    };
    match style {
        0..=5 => Some(Brush::Pattern(Pattern { pixels: (0..64).map(|i| if line(i % 8, i / 8) { 0 } else { 1 }).collect(), size: (8, 8),
            ink: Ink::Hatch(turned(color)), log: (2, color, style as u64) })),
        6 | 7 => Some(Brush::Solid(turned(color))),
        // Schrift- oder Hintergrundfarbe der Zeichenfläche
        8..=11 => Some(Brush::Pattern(Pattern { pixels: vec![u32::from(style > 9)], size: (1, 1), ink: Ink::Text, log: (0, color, 0) })),
        _ => None,
    }
}
#[bridge::export]
pub extern "system" fn CreateHatchBrush(style: i32, color: u32) -> u64 {
    hatched(style, color).map_or(0, |brush| gdi().add(Object::Brush(brush)))
}
fn pattern(gdi: &mut Gdi, handle: u64) -> Option<Brush> {
    let bitmap = gdi.bitmap(handle).filter(|b| b.width > 0 && b.height > 0)?;
    let ink = if bitmap.is_mono() { Ink::Text } else { Ink::Own };
    let pixels = (0..bitmap.logical.1).flat_map(|y| bitmap.read(y).map(|pixel| pixel & 0xff_ffff).collect::<Vec<_>>()).collect();
    Some(Brush::Pattern(Pattern { pixels, size: bitmap.logical, ink, log: (3, 0, handle) }))
}
#[bridge::export]
pub extern "system" fn CreatePatternBrush(bitmap: u64) -> u64 {
    let mut gdi = gdi();
    let brush = pattern(&mut gdi, bitmap);
    brush.map_or(0, |brush| gdi.add(Object::Brush(brush)))
}
#[bridge::export]
pub extern "system" fn CreatePen(style: i32, width: i32, color: u32) -> u64 {
    if style == 5 {
        return stock(8);
    }
    let style = if (0..=6).contains(&style) { style as u32 } else { 0 };
    gdi().add(Object::Pen(Pen::new(style, width.saturating_abs(), turned(color))))
}
/// LOGPEN
#[repr(C)]
pub struct LogPen {
    style: u32,
    width: [i32; 2],
    color: u32,
}
#[bridge::export]
pub unsafe extern "system" fn CreatePenIndirect(pen: *const LogPen) -> u64 {
    CreatePen((*pen).style as i32, (*pen).width[0], (*pen).color)
}
/// Unten das Muster, dann Enden (0xf00) und Ecken (0xf000). Mit 0x10000 wird die Breite mitgestreckt und jeder Pinsel geht.
#[bridge::export]
pub unsafe extern "system" fn ExtCreatePen(style: u32, width: u32, brush: *const LogBrush, count: u32, lengths: *const u32) -> u64 {
    const WIDE: u32 = 0x1_0000;
    const OWN: u32 = 7;
    let (log, user, pattern) = (brush.read(), curves::list(lengths, if count > 16 { 17 } else { count as usize }), style & 0xf);
    let wide = style & WIDE != 0;
    if pattern == OWN && !lengths.is_null() && !(1..1 << 30).contains(&count) {
        return 0;
    }
    // Bei der Breite zählt nur der Betrag.
    let width = (width as i32).unsigned_abs();
    let right = match pattern {
        // Die fertigen Muster brauchen eine Breite, nach der sie sich richten.
        1..=4 if width == 0 => false,
        _ if width >> 31 != 0 && pattern != 5 => false,
        OWN => (1..=16).contains(&user.len()) && user.iter().all(|&length| length as i32 >= 0) && user.iter().any(|&length| length != 0),
        // Ein Rahmen nach innen und nur jeder zweite Punkt gehen je nur auf eine Art.
        0..=6 | 8 => count == 0 && lengths.is_null() && if pattern == 6 { wide } else { pattern != 8 || !wide },
        _ => false,
    };
    let plain = wide || pattern == 5 || width == 1 && log.style == 0;
    if !right || !plain || style & 0xf00 > 0x200 || style & 0xf000 > 0x2000 || style >> 16 > 1 {
        return curves::wrong() as u64;
    }
    if pattern == 5 || log.style == 1 {
        return stock(8);
    }
    let mut gdi = gdi();
    let filling = match log.style {
        0 => Some(Brush::Solid(turned(log.color))),
        2 => hatched(log.hatch as i32, log.color),
        3 => self::pattern(&mut gdi, client::sign(log.hatch)),
        5 | 6 if log.color <= 2 => bitmap::packed(log.hatch as usize as *const _, log.color),
        _ => None,
    };
    let Some(brush) = filling else { return curves::wrong() as u64 };
    let about = (if log.style == 5 { 6 } else { log.style }, if log.style > 2 { 0 } else { log.color }, client::sign(log.hatch));
    gdi.add(Object::Pen(Pen { style, width: width as i32, color: turned(log.color), brush, user: user.to_vec(), extended: Some(about) }))
}
#[bridge::export]
pub extern "system" fn DeleteObject(object: u64) -> i32 {
    let mut gdi = gdi();
    // Ein DC löscht man mit `DeleteDC`.
    if matches!(gdi.get(object), Some(Object::Dc(_) | Object::Picture(_) | Object::OldPicture(_)) | None) {
        return 0;
    }
    gdi.forget(object);
    gdi.remove(object).into()
}
#[bridge::export]
pub extern "system" fn GetObjectType(object: u64) -> u32 {
    match gdi().get(object) {
        Some(Object::Pen(pen)) => if pen.extended.is_some() { 11 } else { 1 },
        Some(Object::Brush(_)) => 2,
        Some(Object::Dc(dc)) => match &dc.record {
            Some(record) => record.kind(),
            None if dc.visible.is_some() || dc.display => 3,
            None => 10,
        },
        Some(Object::Palette(_)) => 5,
        Some(Object::Font(_)) => 6,
        Some(Object::Bitmap(_)) => 7,
        Some(Object::Region(_)) => 8,
        Some(Object::OldPicture(_)) => 9,
        Some(Object::Picture(_)) => 13,
        None => missing_type(),
    }
}

fn missing_type() -> u32 {
    client::set_last_error(6);
    0
}

/// BITMAP
#[repr(C)]
struct BitmapInfo {
    kind: i32,
    width: i32,
    height: i32,
    stride: i32,
    planes: u16,
    depth: u16,
    bits: *mut u32,
}
/// DIBSECTION
#[repr(C)]
struct DibInfo {
    bitmap: BitmapInfo,
    header: bitmap::Info,
    masks: [u32; 3],
    section: nt::Word,
    offset: u32,
}
unsafe fn put<T>(value: T, size: i32, buffer: *mut u8) -> i32 {
    let need = size_of::<T>();
    if buffer.is_null() {
        return need as i32;
    }
    let count = need.min(size.max(0) as usize);
    core::ptr::copy_nonoverlapping((&raw const value).cast(), buffer, count);
    count as i32
}
fn log(brush: &Brush) -> LogBrush {
    let (style, color, hatch) = match brush {
        Brush::Solid(color) => (0, turned(*color), 0),
        Brush::Empty => (1, 0, 0),
        Brush::Pattern(pattern) => pattern.log,
    };
    LogBrush { style, color, hatch: hatch as nt::Word }
}
/// Der alte Stift, ganz oder gar nicht. Den unsichtbaren gibt es auch als EXTLOGPEN, wenn genau so viel Platz ist.
unsafe fn describe_old(pen: &Pen, size: i32, buffer: *mut u8) -> i32 {
    let room = size.max(0) as usize;
    if !buffer.is_null() && pen.style == 5 && room == HEAD + 4 {
        core::ptr::write_bytes(buffer, 0, room);
        buffer.cast::<u32>().write_unaligned(pen.style);
        return size;
    }
    if !buffer.is_null() && room < size_of::<LogPen>() {
        return 0;
    }
    put(LogPen { style: pen.style, width: [pen.width, 0], color: turned(pen.color) }, size, buffer)
}
/// EXTLOGPEN: Art, Breite, Pinsel, Anzahl der Längen und die Längen
#[repr(C)]
struct Head {
    style: u32,
    width: u32,
    brush: LogBrush,
    count: u32,
}
/// So weit reicht der Kopf davor.
const HEAD: usize = core::mem::offset_of!(Head, count) + 4;
unsafe fn describe(pen: &Pen, (style, color, hatch): (u32, u32, u64), size: i32, buffer: *mut u8) -> i32 {
    let need = HEAD + 4 * pen.user.len();
    if buffer.is_null() {
        return need as i32;
    }
    if (size.max(0) as usize) < need {
        return 0;
    }
    // Einzeln: `Head` hat hinten eine Lücke, die nicht mehr in den Puffer passt.
    let head = Head { style: pen.style, width: pen.width as u32, brush: LogBrush { style, color, hatch: hatch as nt::Word }, count: pen.user.len() as u32 };
    core::ptr::copy_nonoverlapping((&raw const head).cast(), buffer, HEAD);
    pen.user.iter().enumerate().for_each(|(i, &length)| buffer.add(HEAD).cast::<u32>().add(i).write_unaligned(length));
    need as i32
}
unsafe fn object(handle: u64, size: i32, buffer: *mut u8, wide: bool) -> i32 {
    match gdi().get(handle) {
        Some(Object::Bitmap(b)) => {
            let info = BitmapInfo { kind: 0, width: b.logical.0, height: b.logical.1, stride: b.stride() as i32, planes: 1, depth: b.depth() as u16, bits: null_mut() };
            let need = if buffer.is_null() { i32::MAX } else { size };
            if need < size_of::<BitmapInfo>() as i32 {
                return 0;
            }
            let Some(dib) = b.dib.as_ref().filter(|_| !b.is_plain) else { return put(info, size, buffer) };
            let info = BitmapInfo { stride: dib.format.stride(b.logical.0) as i32, depth: dib.format.depth() as u16, bits: dib.bits.cast(), ..info };
            if buffer.is_null() || need < size_of::<DibInfo>() as i32 {
                return put(info, size, buffer);
            }
            let masks = match dib.format {
                Format::Masks(_, masks) if dib.header.compression == 3 => masks,
                _ => [0; 3],
            };
            let (section, offset) = dib.section.map_or((0, 0), |(section, offset, _)| (section, offset));
            put(DibInfo { bitmap: info, header: dib.header, masks, section: section as nt::Word, offset }, size, buffer)
        }
        Some(Object::Pen(pen)) => match pen.extended {
            Some(about) => describe(pen, about, size, buffer),
            None => describe_old(pen, size, buffer),
        },
        Some(Object::Brush(brush)) => {
            put(log(brush), size, buffer)
        }
        Some(Object::Font(font)) if wide => put(font.describe_wide(), size, buffer),
        Some(Object::Font(font)) => put(font.describe(), size, buffer),
        _ => 0,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GetObjectW(handle: u64, size: i32, buffer: *mut u8) -> i32 {
    object(handle, size, buffer, true)
}
#[bridge::export]
pub unsafe extern "system" fn GetObjectA(handle: u64, size: i32, buffer: *mut u8) -> i32 {
    object(handle, size, buffer, false)
}
