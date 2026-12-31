// SPDX-License-Identifier: GPL-2.0-or-later
//! Wie ein Bildpunkt im Speicher liegt, und das Umrechnen zwischen den Formaten. Die Ergebnisse sind an echtem Windows gemessen.
use crate::*;
use com::{guid, Guid};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    /// Nummer in der Farbtafel
    Index,
    /// Eine Helligkeit
    Gray,
    /// Helligkeit und Farben als Kommazahl, gleichmäßig mit dem Licht
    GrayFloat,
    /// Farben in dieser Reihenfolge, je so viele Bits: Blau oder Rot zuerst, danach vielleicht die Deckung oder ein leerer Platz
    Color { red_first: bool, alpha: Alpha },
    Float(Alpha),
    Packed555,
    Packed565,
    Packed1010102,
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Alpha {
    No,
    /// Ein Platz ohne Bedeutung
    Spare,
    Straight,
    /// Die Farben sind schon mit ihr malgenommen.
    Ready,
}
use Alpha::*;
pub struct Format {
    pub id: Guid,
    pub name: &'static str,
    pub bits: u32,
    /// Bits je Kanal
    pub depth: u32,
    pub kind: Kind,
}
const fn usual(last: u8) -> Guid {
    guid(0x6fdd_c324, 0x4e03, 0x4bfe, [0xb1, 0x85, 0x3d, 0x77, 0x76, 0x8d, 0xc9, last])
}
const fn format(id: Guid, name: &'static str, bits: u32, depth: u32, kind: Kind) -> Format {
    Format { id, name, bits, depth, kind }
}
const BLUE: Kind = Kind::Color { red_first: false, alpha: No };
const fn color(red_first: bool, alpha: Alpha) -> Kind {
    Kind::Color { red_first, alpha }
}
pub const INDEXED: Guid = usual(4);
pub const BLACK_WHITE: Guid = usual(5);
pub const GRAY: Guid = usual(8);
pub const BGR: Guid = usual(0xc);
pub const BGR32: Guid = usual(0xe);
pub const BGRA: Guid = usual(0xf);
pub const READY: Guid = usual(0x10);
static FORMATS: [Format; 32] = [
    format(usual(1), "1bpp Indexed", 1, 1, Kind::Index), format(usual(2), "2bpp Indexed", 2, 2, Kind::Index), format(usual(3), "4bpp Indexed", 4, 4, Kind::Index),
    format(INDEXED, "8bpp Indexed", 8, 8, Kind::Index),
    format(BLACK_WHITE, "BlackWhite", 1, 1, Kind::Gray), format(usual(6), "2bpp Gray", 2, 2, Kind::Gray), format(usual(7), "4bpp Gray", 4, 4, Kind::Gray),
    format(GRAY, "8bpp Gray", 8, 8, Kind::Gray), format(usual(0xb), "16bpp Gray", 16, 16, Kind::Gray),
    format(usual(9), "16bpp BGR555", 16, 5, Kind::Packed555), format(usual(0xa), "16bpp BGR565", 16, 5, Kind::Packed565),
    format(BGR, "24bpp BGR", 24, 8, BLUE), format(usual(0xd), "24bpp RGB", 24, 8, color(true, No)),
    format(BGR32, "32bpp BGR", 32, 8, color(false, Spare)), format(BGRA, "32bpp BGRA", 32, 8, color(false, Straight)),
    format(READY, "32bpp PBGRA", 32, 8, color(false, Ready)),
    format(guid(0xd98c_6b95, 0x3efe, 0x47d6, [0xbb, 0x25, 0xeb, 0x17, 0x48, 0xab, 0x0c, 0xf1]), "32bpp RGB", 32, 8, color(true, Spare)),
    format(guid(0xf5c7_ad2d, 0x6a8d, 0x43dd, [0xa7, 0xa8, 0xa2, 0x99, 0x35, 0x26, 0x1a, 0xe9]), "32bpp RGBA", 32, 8, color(true, Straight)),
    format(guid(0x3cc4_a650, 0xa527, 0x4d37, [0xa9, 0x16, 0x31, 0x42, 0xc7, 0xeb, 0xed, 0xba]), "32bpp PRGBA", 32, 8, color(true, Ready)),
    format(usual(0x14), "32bpp BGR101010", 32, 10, Kind::Packed1010102),
    format(usual(0x15), "48bpp RGB", 48, 16, color(true, No)),
    format(guid(0xe605_a384, 0xb468, 0x46ce, [0xbb, 0x2e, 0x36, 0xf1, 0x80, 0xe6, 0x43, 0x13]), "48bpp BGR", 48, 16, BLUE),
    format(guid(0xa118_2111, 0x186d, 0x4d42, [0xbc, 0x6a, 0x9c, 0x83, 0x03, 0xa8, 0xdf, 0xf9]), "64bpp RGB", 64, 16, color(true, Spare)),
    format(usual(0x16), "64bpp RGBA", 64, 16, color(true, Straight)),
    format(guid(0x1562_ff7c, 0xd352, 0x46f9, [0x97, 0x9e, 0x42, 0x97, 0x6b, 0x79, 0x22, 0x46]), "64bpp BGRA", 64, 16, color(false, Straight)),
    format(usual(0x17), "64bpp PRGBA", 64, 16, color(true, Ready)),
    format(guid(0x8c51_8e8e, 0xa4ec, 0x468b, [0xae, 0x70, 0xc9, 0xa3, 0x5a, 0x9c, 0x55, 0x30]), "64bpp PBGRA", 64, 16, color(false, Ready)),
    format(usual(0x11), "32bpp Gray Float", 32, 32, Kind::GrayFloat),
    format(usual(0x1b), "128bpp RGB Float", 128, 32, Kind::Float(Spare)), format(usual(0x19), "128bpp RGBA Float", 128, 32, Kind::Float(Straight)),
    format(usual(0x1a), "128bpp PRGBA Float", 128, 32, Kind::Float(Ready)),
    format(guid(0xe3fe_d78f, 0xe8db, 0x4acf, [0x84, 0xc1, 0xe9, 0x7f, 0x61, 0x36, 0xb3, 0x27]), "96bpp RGB Float", 96, 32, Kind::Float(No)),
];
pub fn find(id: &Guid) -> Result<&'static Format, u32> {
    FORMATS.iter().find(|format| format.id == *id).ok_or(NO_COMPONENT)
}
impl Format {
    /// So viele Bytes braucht eine Zeile mindestens.
    pub fn row(&self, width: u32) -> usize {
        (width as usize * self.bits as usize).div_ceil(8)
    }
    pub fn channels(&self) -> u32 {
        match self.kind {
            Kind::Index | Kind::Gray | Kind::GrayFloat => 1,
            Kind::Color { alpha: Straight | Ready, .. } | Kind::Float(Straight | Ready) => 4,
            _ => 3,
        }
    }
    /// Welche Bits zum Kanal gehören, die niedrigen zuerst
    pub fn mask(&self, channel: u32) -> Vec<u8> {
        let (start, count) = match (self.kind, channel) {
            (Kind::Packed555, _) => (5 * channel, 5),
            (Kind::Packed565, _) => ([0, 5, 11][channel as usize], if channel == 1 { 6 } else { 5 }),
            _ => (channel * self.depth, self.depth),
        };
        (0..self.bits.div_ceil(8)).map(|byte| (0..8).filter(|bit| (start..start + count).contains(&(byte * 8 + bit))).fold(0, |all, bit| all | 1 << bit)).collect()
    }
}

/// Holt oder setzt einen Punkt mit weniger als acht Bits. Links liegen die höchsten.
pub fn narrow(row: &[u8], x: usize, bits: usize) -> u8 {
    row[x * bits / 8] >> (8 - bits - x * bits % 8) & ((1u16 << bits) - 1) as u8
}
pub fn set_narrow(row: &mut [u8], x: usize, bits: usize, value: u8) {
    let (shift, mask) = (8 - bits - x * bits % 8, ((1u16 << bits) - 1) as u8);
    let place = &mut row[x * bits / 8];
    *place = *place & !(mask << shift) | value << shift;
}
/// sRGB zu Licht und zurück, beides von 0 bis 1
fn light(value: f32) -> f32 {
    let value = f64::from(value);
    (if value <= 0.04045 { value / 12.92 } else { unsafe { pow((value + 0.055) / 1.055, 2.4) } }) as f32
}
fn dark(value: f32) -> f32 {
    let value = f64::from(value.clamp(0.0, 1.0));
    (if value <= 0.003_130_8 { value * 12.92 } else { 1.055 * unsafe { pow(value, 1.0 / 2.4) } - 0.055 }) as f32
}
fn to_long(value: f32) -> u16 {
    (value.clamp(0.0, 1.0) * 65535.0 + 0.5) as u16
}
fn to_short(value: u16) -> u8 {
    (value >> 8) as u8
}
/// Eine Zahl mit so vielen Bits auf 16, die hohen wiederholen sich unten.
fn wide(value: u16, bits: u32) -> u16 {
    let mut all = u32::from(value) << (16 - bits);
    let mut done = bits;
    while done < 16 {
        all |= all >> done;
        done *= 2;
    }
    all as u16
}
/// Dasselbe über acht Bits, so kommt später genau dieser Wert heraus.
fn over_eight(value: u16, bits: u32) -> u16 {
    ((value << (8 - bits) | value >> (2 * bits - 8)) & 255) * 257
}
/// Rot, Grün, Blau und Deckung mit 16 Bit, nicht malgenommen
type Point = [u16; 4];

/// Farben 0xAARRGGBB
fn from_color(color: u32) -> Point {
    [color >> 16, color >> 8, color, color >> 24].map(|part| u16::from(part as u8) * 257)
}
fn distance(a: u32, b: u32) -> i32 {
    (0..3).map(|i| ((a >> (8 * i)) as u8 as i32 - (b >> (8 * i)) as u8 as i32).pow(2)).sum()
}
fn load(format: &Format, row: &[u8], x: usize, palette: &[u32]) -> Point {
    const FULL: u16 = u16::MAX;
    let short = |at: usize| u16::from_le_bytes([row[at], row[at + 1]]);
    let float = |at: usize| f32::from_le_bytes([row[at], row[at + 1], row[at + 2], row[at + 3]]);
    let size = format.bits as usize / 8;
    match format.kind {
        Kind::Index => {
            let index = if format.bits == 8 { row[x] } else { narrow(row, x, format.bits as usize) };
            from_color(palette.get(usize::from(index)).copied().unwrap_or(255 << 24))
        }
        Kind::Gray => {
            let value = match format.bits { 16 => short(2 * x), 8 => u16::from(row[x]) * 257, bits => wide(narrow(row, x, bits as usize).into(), bits) };
            [value, value, value, FULL]
        }
        Kind::GrayFloat => {
            let value = to_long(dark(float(4 * x)));
            [value, value, value, FULL]
        }
        Kind::Color { red_first, alpha } => {
            let part = |i: usize| if format.depth == 8 { u16::from(row[size * x + i]) * 257 } else { short(size * x + 2 * i) };
            let mut point = [part(0), part(1), part(2), if matches!(alpha, Straight | Ready) { part(3) } else { FULL }];
            if !red_first {
                point.swap(0, 2);
            }
            if alpha == Ready && point[3] != FULL {
                for i in 0..3 {
                    // Gerechnet wird mit acht oder sechzehn Bits wie im Bild, abgerundet.
                    let unit = if format.depth == 8 { 257 } else { 1 };
                    let (value, whole) = (u32::from(point[i]) / unit, u32::from(point[3]) / unit);
                    let most = u32::from(FULL) / unit;
                    point[i] = ((value * most).checked_div(whole).unwrap_or(0).min(most) * unit) as u16;
                }
            }
            point
        }
        Kind::Float(alpha) => {
            let whole = if matches!(alpha, Straight | Ready) { float(size * x + 12).clamp(0.0, 1.0) } else { 1.0 };
            let part = |i: usize| {
                let value = float(size * x + 4 * i);
                to_long(dark(if alpha == Ready && whole > 0.0 { value / whole } else { value }))
            };
            [part(0), part(1), part(2), to_long(whole)]
        }
        Kind::Packed555 => {
            let value = short(2 * x);
            [over_eight(value >> 10 & 31, 5), over_eight(value >> 5 & 31, 5), over_eight(value & 31, 5), FULL]
        }
        Kind::Packed565 => {
            let value = short(2 * x);
            [over_eight(value >> 11, 5), over_eight(value >> 5 & 63, 6), over_eight(value & 31, 5), FULL]
        }
        Kind::Packed1010102 => {
            let value = u32::from_le_bytes([row[4 * x], row[4 * x + 1], row[4 * x + 2], row[4 * x + 3]]);
            [20, 10, 0].map(|shift| wide((value >> shift & 1023) as u16, 10)).into_iter().chain([FULL]).collect::<Vec<_>>().try_into().unwrap_or_default()
        }
    }
}
/// Helligkeit nach dem Licht, wie Windows sie bildet
fn gray(point: &Point) -> u16 {
    if point[0] == point[1] && point[1] == point[2] {
        return point[0];
    }
    to_long(dark(gray_light(point)))
}
/// Dasselbe mit acht Bits, gerundet
fn gray_short(point: &Point) -> u8 {
    let value = u32::from(gray(point));
    if value == u32::from(point[0]) { (value >> 8) as u8 } else { ((value + 128) / 257) as u8 }
}
fn gray_light(point: &Point) -> f32 {
    let [red, green, blue] = [0, 1, 2].map(|i| light(f32::from(point[i]) / 65535.0));
    0.2126 * red + 0.7152 * green + 0.0722 * blue
}
/// Farbtafel und ab welcher Deckung ein Punkt sichtbar ist, von 0 bis 100
pub struct Target<'a> {
    pub palette: &'a [u32],
    pub threshold: f64,
}
fn store(format: &Format, row: &mut [u8], x: usize, point: &Point, target: &Target) {
    let size = format.bits as usize / 8;
    match format.kind {
        Kind::Index => {
            let color = point.iter().take(3).fold(0, |all, &part| all << 8 | u32::from(to_short(part)));
            let hidden = f64::from(to_short(point[3])) < target.threshold * 2.55;
            let clear = target.palette.iter().position(|color| color >> 24 == 0).filter(|_| hidden);
            let index = clear.unwrap_or_else(|| {
                let known = target.palette.iter().enumerate().filter(|(_, color)| *color >> 24 != 0);
                known.min_by_key(|(_, &known)| distance(known, color)).map_or(0, |(index, _)| index)
            }) as u8;
            if format.bits == 8 { row[x] = index } else { set_narrow(row, x, format.bits as usize, index) }
        }
        Kind::Gray => {
            let value = gray(point);
            match format.bits {
                16 => row[2 * x..2 * x + 2].copy_from_slice(&value.to_le_bytes()),
                8 => row[x] = gray_short(point),
                // Vier Bits werden abgeschnitten, zwei und eines gerundet.
                4 => set_narrow(row, x, 4, gray_short(point) >> 4),
                bits => {
                    let most = (1u32 << bits) - 1;
                    set_narrow(row, x, bits as usize, ((u32::from(value) * most + 32767) / 65535) as u8);
                }
            }
        }
        Kind::GrayFloat => row[4 * x..4 * x + 4].copy_from_slice(&gray_light(point).to_le_bytes()),
        Kind::Color { red_first, alpha } => {
            let mut point = *point;
            if format.depth == 8 {
                let mut parts = point.map(to_short);
                if alpha == Ready {
                    let whole = u32::from(parts[3]);
                    parts[..3].iter_mut().for_each(|part| *part = ((u32::from(*part) * whole + 127) / 255) as u8);
                }
                if !red_first {
                    parts.swap(0, 2);
                }
                row[size * x..size * (x + 1)].copy_from_slice(&parts[..size]);
                return;
            }
            if alpha == Ready {
                let whole = u32::from(point[3]);
                if whole != 65535 {
                    (0..3).for_each(|i| point[i] = (u32::from(point[i]) * whole >> 16) as u16);
                }
            }
            if !red_first {
                point.swap(0, 2);
            }
            for (i, place) in row[size * x..size * (x + 1)].chunks_exact_mut(2).enumerate() {
                place.copy_from_slice(&point[i].to_le_bytes());
            }
        }
        Kind::Float(alpha) => {
            let whole = f32::from(point[3]) / 65535.0;
            for (i, place) in row[size * x..size * (x + 1)].chunks_exact_mut(4).enumerate() {
                let value = if i == 3 { whole } else { light(f32::from(point[i]) / 65535.0) * if alpha == Ready { whole } else { 1.0 } };
                place.copy_from_slice(&value.to_le_bytes());
            }
        }
        Kind::Packed555 | Kind::Packed565 => {
            let green = if format.kind == Kind::Packed555 { 5 } else { 6 };
            let value = (point[0] >> 11) << (5 + green) | point[1] >> (16 - green) << 5 | point[2] >> 11;
            row[2 * x..2 * x + 2].copy_from_slice(&value.to_le_bytes());
        }
        Kind::Packed1010102 => {
            let value = 3 << 30 | u32::from(point[0] >> 6) << 20 | u32::from(point[1] >> 6) << 10 | u32::from(point[2] >> 6);
            row[4 * x..4 * x + 4].copy_from_slice(&value.to_le_bytes());
        }
    }
}
/// Rechnet eine Zeile um. `palette` gehört zur Quelle.
pub fn convert(from: &Format, palette: &[u32], source: &[u8], to: &Format, target: &Target, out: &mut [u8], width: usize) {
    if from.id == to.id && from.kind != Kind::Index {
        let bytes = from.row(width as u32);
        out[..bytes].copy_from_slice(&source[..bytes]);
        return;
    }
    // Der leere vierte Platz behält, was dort stand.
    let spare = |format: &Format| from.depth == 8 && format.bits == 32 && matches!(format.kind, Kind::Color { alpha: Spare | Straight, .. });
    for x in 0..width {
        store(to, out, x, &load(from, source, x, palette), target);
        if spare(from) && spare(to) && matches!(to.kind, Kind::Color { alpha: Spare, .. }) {
            out[4 * x + 3] = source[4 * x + 3];
        }
    }
}
