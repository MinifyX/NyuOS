// SPDX-License-Identifier: GPL-2.0-or-later
//! VP8L, das verlustfreie WebP (RFC 9649, Abschnitt 3)
use crate::{filled, tafeln::NEAR};
use alloc::vec::Vec;
use grafik::png::Picture;

const BLACK: u32 = 0xff00_0000;

/// Bits vom niedrigsten Ende her
struct Bits<'a> {
    rest: core::slice::Iter<'a, u8>,
    store: u64,
    count: u32,
}
impl Bits<'_> {
    fn fill(&mut self) {
        while self.count <= 56 {
            let Some(&byte) = self.rest.next() else { return };
            self.store |= u64::from(byte) << self.count;
            self.count += 8;
        }
    }
    fn drop(&mut self, count: u32) -> Option<()> {
        self.count = self.count.checked_sub(count)?;
        self.store >>= count;
        Some(())
    }
    /// Höchstens 18 auf einmal
    fn take(&mut self, count: u32) -> Option<usize> {
        self.fill();
        let value = self.store & ((1 << count) - 1);
        self.drop(count)?;
        Some(value as usize)
    }
    fn is_set(&mut self) -> Option<bool> {
        Some(self.take(1)? == 1)
    }
}

/// So viele Bits schlägt die Tabelle auf einmal nach, längere Codes werden Bit für Bit gesucht.
const SHORT: usize = 8;
const LONG: u8 = u8::MAX;
struct Code {
    /// Zeichen und Länge
    short: Vec<(u16, u8)>,
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Option<Code> {
        let mut counts = [0u16; 16];
        lengths.iter().for_each(|&length| counts[usize::from(length)] += 1);
        counts[0] = 0;
        let mut starts = [0u16; 16];
        for i in 1..16 {
            starts[i] = starts[i - 1] + counts[i - 1];
        }
        let mut symbols = filled(usize::from(counts.iter().sum::<u16>()), 0u16)?;
        for (symbol, &length) in lengths.iter().enumerate().filter(|(_, length)| **length > 0) {
            let start = &mut starts[usize::from(length)];
            symbols[usize::from(*start)] = symbol as u16;
            *start += 1;
        }
        // Ein einziges Zeichen braucht keine Bits.
        if let [only] = symbols[..] {
            return Some(Code { short: alloc::vec![(only, 0)], counts, symbols });
        }
        let longest = counts.iter().rposition(|&count| count > 0)?;
        // Jede Bitfolge muss genau ein Zeichen meinen.
        if (1..16).map(|i| u32::from(counts[i]) << (15 - i)).sum::<u32>() != 1 << 15 {
            return None;
        }
        let bits = longest.min(SHORT);
        let mut short = filled(1 << bits, (0u16, LONG))?;
        let (mut code, mut next) = (0usize, symbols.iter());
        for length in 1..=bits {
            code <<= 1;
            for &symbol in next.by_ref().take(usize::from(counts[length])) {
                // Das erste Bit des Codes steht ganz unten.
                let first = code.reverse_bits() >> (usize::BITS as usize - length);
                short[first..].iter_mut().step_by(1 << length).for_each(|entry| *entry = (symbol, length as u8));
                code += 1;
            }
        }
        Some(Code { short, counts, symbols })
    }
    fn read(&self, bits: &mut Bits) -> Option<usize> {
        bits.fill();
        let (symbol, length) = self.short[bits.store as usize & (self.short.len() - 1)];
        if length != LONG {
            bits.drop(u32::from(length))?;
            return Some(usize::from(symbol));
        }
        let (mut code, mut first, mut index) = (0, 0, 0);
        for length in 1..16 {
            code |= bits.store as usize >> (length - 1) & 1;
            let count = usize::from(self.counts[length]);
            if code < first + count {
                bits.drop(length as u32)?;
                return Some(usize::from(self.symbols[index + code - first]));
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
    /// Der Code steht selbst gepackt in der Datei.
    fn load(bits: &mut Bits, size: usize) -> Option<Code> {
        let mut lengths = filled(size, 0u8)?;
        if bits.is_set()? {
            let two = bits.is_set()?;
            let wide = if bits.is_set()? { 8 } else { 1 };
            *lengths.get_mut(bits.take(wide)?)? = 1;
            if two {
                *lengths.get_mut(bits.take(8)?)? = 1;
            }
            return Code::new(&lengths);
        }
        let mut outer = [0u8; 19];
        let count = bits.take(4)? + 4;
        for i in [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15].into_iter().take(count) {
            outer[i] = bits.take(3)? as u8;
        }
        let outer = Code::new(&outer)?;
        let mut left = size;
        if bits.is_set()? {
            let wide = 2 + 2 * bits.take(3)? as u32;
            left = 2 + bits.take(wide)?;
            if left > size {
                return None;
            }
        }
        let (mut at, mut before) = (0, 8);
        while at < size && left > 0 {
            left -= 1;
            let (length, count) = match outer.read(bits)? {
                16 => (before, 3 + bits.take(2)?),
                17 => (0, 3 + bits.take(3)?),
                18 => (0, 11 + bits.take(7)?),
                length => (length as u8, 1),
            };
            if length > 0 {
                before = length;
            }
            lengths.get_mut(at..at + count)?.fill(length);
            at += count;
        }
        Code::new(&lengths)
    }
}

/// Was der Packer vorher mit den Farben gemacht hat, samt der Breite des Bildes in dem Moment
enum Change {
    Predict { bits: usize, modes: Vec<u32> },
    Mix { bits: usize, factors: Vec<u32> },
    Green,
    Palette { bits: usize, colors: Vec<u32> },
}

/// Breite und Höhe
pub fn size(data: &[u8]) -> Option<(usize, usize)> {
    let [0x2f, a, b, c, d, ..] = *data else { return None };
    let bits = u32::from_le_bytes([a, b, c, d]) as usize;
    // Darüber stehen ein Hinweis auf Durchsichtiges und die Fassung, bisher immer 0.
    (bits >> 29 == 0).then_some(((bits & 0x3fff) + 1, (bits >> 14 & 0x3fff) + 1))
}
pub fn read(data: &[u8]) -> Option<Picture> {
    let (width, height) = size(data)?;
    let mut pixels = stream(data.get(5..)?, width, height)?;
    if data[4] & 0x10 == 0 {
        pixels.iter_mut().for_each(|pixel| *pixel |= BLACK);
    }
    Some(Picture { width: width as i32, height: height as i32, pixels })
}
/// Der Inhalt ohne die Größe davor, so steht auch die Deckkraft eines Bildes mit Verlust da.
pub fn stream(data: &[u8], width: usize, height: usize) -> Option<Vec<u32>> {
    let mut bits = Bits { rest: data.iter(), store: 0, count: 0 };
    let bits = &mut bits;
    let (mut changes, mut seen, mut now) = (Vec::new(), [false; 4], width);
    while bits.is_set()? {
        let kind = bits.take(2)?;
        if core::mem::replace(&mut seen[kind], true) {
            return None;
        }
        let change = match kind {
            2 => Change::Green,
            3 => {
                let count = bits.take(8)? + 1;
                let mut colors = image(bits, count, 1, false)?;
                for i in 1..count {
                    colors[i] = add(colors[i], colors[i - 1]);
                }
                let bits = match count {
                    0..=2 => 3,
                    3..=4 => 2,
                    5..=16 => 1,
                    _ => 0,
                };
                Change::Palette { bits, colors }
            }
            _ => {
                let size = bits.take(3)? + 2;
                let part = image(bits, now.div_ceil(1 << size), height.div_ceil(1 << size), false)?;
                if kind == 0 { Change::Predict { bits: size, modes: part } } else { Change::Mix { bits: size, factors: part } }
            }
        };
        let before = now;
        if let Change::Palette { bits, .. } = change {
            now = now.div_ceil(1 << bits);
        }
        changes.push((change, before));
    }
    let mut pixels = image(bits, now, height, true)?;
    for (change, width) in changes.into_iter().rev() {
        match change {
            Change::Green => pixels.iter_mut().for_each(|pixel| {
                let green = *pixel >> 8 & 0xff;
                *pixel = add(*pixel, green << 16 | green);
            }),
            Change::Mix { bits, factors } => mix(&mut pixels, width, bits, &factors),
            Change::Predict { bits, modes } => predict(&mut pixels, width, bits, &modes),
            Change::Palette { bits, colors } => pixels = look_up(&pixels, width, height, bits, &colors)?,
        }
    }
    Some(pixels)
}

/// Rot, Grün, Blau und Deckkraft einzeln zusammengezählt, ohne Übertrag
fn add(a: u32, b: u32) -> u32 {
    const ODD: u32 = 0x00ff_00ff;
    (a & ODD).wrapping_add(b & ODD) & ODD | (a & !ODD).wrapping_add(b & !ODD) & !ODD
}
fn mix(pixels: &mut [u32], width: usize, bits: usize, factors: &[u32]) {
    let across = width.div_ceil(1 << bits);
    let part = |factor: u32, color: u32| (i32::from(factor as i8) * i32::from(color as i8) >> 5) as u32;
    for (y, row) in pixels.chunks_exact_mut(width).enumerate() {
        for (x, pixel) in row.iter_mut().enumerate() {
            let factor = factors[(y >> bits) * across + (x >> bits)];
            let green = *pixel >> 8;
            let red = (*pixel >> 16).wrapping_add(part(factor, green)) & 0xff;
            let blue = pixel.wrapping_add(part(factor >> 8, green)).wrapping_add(part(factor >> 16, red)) & 0xff;
            *pixel = *pixel & 0xff00_ff00 | red << 16 | blue;
        }
    }
}
fn predict(pixels: &mut [u32], width: usize, bits: usize, modes: &[u32]) {
    let across = width.div_ceil(1 << bits);
    pixels[0] = add(pixels[0], BLACK);
    for i in 1..width {
        pixels[i] = add(pixels[i], pixels[i - 1]);
    }
    for y in 1..pixels.len() / width {
        let row = y * width;
        pixels[row] = add(pixels[row], pixels[row - width]);
        for x in 1..width {
            let at = row + x;
            // Rechts außen ist „oben rechts“ der erste Punkt derselben Zeile.
            let (left, corner, top, right) = (pixels[at - 1], pixels[at - width - 1], pixels[at - width], pixels[at - width + 1]);
            let guess = match modes[(y >> bits) * across + (x >> bits)] >> 8 & 15 {
                1 => left,
                2 => top,
                3 => right,
                4 => corner,
                5 => middle(middle(left, right), top),
                6 => middle(left, corner),
                7 => middle(left, top),
                8 => middle(corner, top),
                9 => middle(top, right),
                10 => middle(middle(left, corner), middle(top, right)),
                11 => {
                    let far = |a: u32| (0..4).map(|i| (a >> (8 * i) & 0xff).abs_diff(corner >> (8 * i) & 0xff)).sum::<u32>();
                    if far(top) < far(left) { left } else { top }
                }
                12 => each(|i| part(left, i) + part(top, i) - part(corner, i)),
                13 => {
                    let middle = middle(left, top);
                    each(|i| part(middle, i) + (part(middle, i) - part(corner, i)) / 2)
                }
                _ => BLACK,
            };
            pixels[at] = add(pixels[at], guess);
        }
    }
}
fn part(color: u32, i: u32) -> i32 {
    (color >> (8 * i) & 0xff) as i32
}
fn each(value: impl Fn(u32) -> i32) -> u32 {
    (0..4).fold(0, |all, i| all | (value(i).clamp(0, 255) as u32) << (8 * i))
}
fn middle(a: u32, b: u32) -> u32 {
    ((a ^ b) >> 1 & 0x7f7f_7f7f) + (a & b)
}
/// Bei wenigen Farben stehen mehrere Punkte in einem.
fn look_up(packed: &[u32], width: usize, height: usize, bits: usize, colors: &[u32]) -> Option<Vec<u32>> {
    let mut pixels = filled(width * height, 0)?;
    let deep = 8 >> bits;
    for (row, packed) in pixels.chunks_exact_mut(width).zip(packed.chunks_exact(width.div_ceil(1 << bits))) {
        for (x, pixel) in row.iter_mut().enumerate() {
            let index = packed[x >> bits] >> (8 + (x & ((1 << bits) - 1)) * deep) & ((1 << deep) - 1);
            *pixel = colors.get(index as usize).copied().unwrap_or(0);
        }
    }
    Some(pixels)
}

/// Ein Bild ohne die Änderungen davor. Auch die Angaben zu den Änderungen sind solche Bilder, dann ist `main` aus.
fn image(bits: &mut Bits, width: usize, height: usize, main: bool) -> Option<Vec<u32>> {
    let cache_bits = if bits.is_set()? { bits.take(4).filter(|bits| (1..=11).contains(bits))? } else { 0 };
    let mut cache = if cache_bits > 0 { filled(1 << cache_bits, 0u32)? } else { Vec::new() };
    let (mut tile, mut choice) = (0, Vec::new());
    if main && bits.is_set()? {
        tile = bits.take(3)? + 2;
        choice = image(bits, width.div_ceil(1 << tile), height.div_ceil(1 << tile), false)?;
        choice.iter_mut().for_each(|pixel| *pixel = *pixel >> 8 & 0xffff);
    }
    let across = width.div_ceil(1 << tile);
    let mut groups = Vec::new();
    for _ in 0..=choice.iter().max().copied().unwrap_or(0) {
        groups.push([Code::load(bits, 256 + 24 + cache.len())?, Code::load(bits, 256)?, Code::load(bits, 256)?, Code::load(bits, 256)?, Code::load(bits, 40)?]);
    }
    let total = width * height;
    let mut pixels: Vec<u32> = Vec::new();
    pixels.try_reserve_exact(total).ok()?;
    let hash = |pixel: u32| (0x1e35_a7bdu32.wrapping_mul(pixel) >> (32 - cache_bits)) as usize;
    let (mut x, mut y) = (0, 0);
    while pixels.len() < total {
        let group = if choice.is_empty() { 0 } else { choice[(y >> tile) * across + (x >> tile)] as usize };
        let [green, red, blue, alpha, far] = &groups[group];
        let before = pixels.len();
        match green.read(bits)? {
            value @ 0..256 => {
                let (red, blue, alpha) = (red.read(bits)?, blue.read(bits)?, alpha.read(bits)?);
                pixels.push((alpha << 24 | red << 16 | value << 8 | blue) as u32);
            }
            value @ 256..280 => {
                let length = number(bits, value - 256)?;
                let code = far.read(bits)?;
                let back = match number(bits, code)? {
                    code @ 1..=120 => {
                        let (right, up) = NEAR[code - 1];
                        (up as usize * width).saturating_add_signed(isize::from(right)).max(1)
                    }
                    far => far - 120,
                };
                let from = before.checked_sub(back)?;
                if length > total - before {
                    return None;
                }
                for i in from..from + length {
                    pixels.push(pixels[i]);
                }
            }
            value => pixels.push(cache[value - 280]),
        }
        if cache_bits > 0 {
            for &pixel in &pixels[before..] {
                cache[hash(pixel)] = pixel;
            }
        }
        x += pixels.len() - before;
        while x >= width {
            x -= width;
            y += 1;
        }
    }
    Some(pixels)
}
/// Längen und Abstände: Das Zeichen nennt die Größenordnung, der Rest folgt als Bits.
fn number(bits: &mut Bits, symbol: usize) -> Option<usize> {
    if symbol < 4 {
        return Some(symbol + 1);
    }
    let more = (symbol - 2) >> 1;
    Some(((2 + (symbol & 1)) << more) + bits.take(more as u32)? + 1)
}
