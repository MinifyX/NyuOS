// SPDX-License-Identifier: GPL-2.0-or-later
//! TIFF 6.0: Graustufen, RGB und Palette mit 8 oder 16 Bit, auch durchsichtig, in Streifen oder Kacheln. Gepackt mit PackBits, LZW oder
//! Deflate, oder gar nicht. Von mehreren Seiten gilt die erste.
//!
//! Nicht gelesen werden: weniger als 8 Bit, Fax, JPEG im TIFF, CMYK, Kommazahlen, getrennte Farbebenen und BigTIFF.
use alloc::vec::Vec;
use grafik::{jpeg::turned, png::Picture};

const WIDTH: usize = 256;
const HEIGHT: usize = 257;
const DEPTH: usize = 258;
const PACKING: usize = 259;
const MEANING: usize = 262;
const STRIPS: usize = 273;
const TURN: usize = 274;
const SAMPLES: usize = 277;
const STRIP_ROWS: usize = 278;
const STRIP_BYTES: usize = 279;
const PLANES: usize = 284;
const PREDICTOR: usize = 317;
const PALETTE: usize = 320;
const TILE_WIDTH: usize = 322;
const TILE_HEIGHT: usize = 323;
const TILES: usize = 324;
const TILE_BYTES: usize = 325;
const EXTRA: usize = 338;
const FORMAT: usize = 339;
const PROFILE: usize = 34675;

/// Das erste Verzeichnis einer Datei
struct File<'a> {
    data: &'a [u8],
    big: bool,
    first: usize,
}
impl<'a> File<'a> {
    fn new(data: &'a [u8]) -> Option<Self> {
        let mut file = File { data, big: data.starts_with(b"MM\0*"), first: 0 };
        if !is_tiff(data) {
            return None;
        }
        file.first = file.number(4, 4)?;
        Some(file)
    }
    fn number(&self, at: usize, size: usize) -> Option<usize> {
        let bytes = self.data.get(at..at.checked_add(size)?)?;
        let add = |sum: usize, &byte: &u8| sum << 8 | usize::from(byte);
        Some(if self.big { bytes.iter().fold(0, add) } else { bytes.iter().rev().fold(0, add) })
    }
    /// Stelle der Werte, ihre Zahl und wie viele Bytes einer hat
    fn entry(&self, tag: usize) -> Option<(usize, usize, usize)> {
        let at = (0..self.number(self.first, 2)?).map_while(|i| self.first.checked_add(2 + 12 * i)).find(|&at| self.number(at, 2) == Some(tag))?;
        let count = self.number(at + 4, 4)?;
        let size = match self.number(at + 2, 2)? {
            1 | 7 => 1,
            3 => 2,
            4 => 4,
            _ => return None,
        };
        Some((if count.checked_mul(size)? <= 4 { at + 8 } else { self.number(at + 8, 4)? }, count, size))
    }
    fn nth(&self, (at, count, size): (usize, usize, usize), i: usize) -> Option<usize> {
        if i >= count {
            return None;
        }
        self.number(at.checked_add(i.checked_mul(size)?)?, size)
    }
    fn value(&self, tag: usize) -> Option<usize> {
        self.nth(self.entry(tag)?, 0)
    }
    fn turn(&self) -> u16 {
        self.value(TURN).filter(|turn| (1..=8).contains(turn)).unwrap_or(1) as u16
    }
}

pub fn is_tiff(data: &[u8]) -> bool {
    data.starts_with(b"II*\0") || data.starts_with(b"MM\0*")
}
/// Wie die Kamera gehalten wurde, 1 bis 8. Gilt auch für die Angaben (EXIF) in anderen Formaten, sie sind aufgebaut wie ein TIFF.
pub fn orientation(data: &[u8]) -> u16 {
    File::new(data).map_or(1, |file| file.turn())
}
/// Breite und Höhe, schon aufgerichtet. Das Verzeichnis kann auch am Ende der Datei stehen, dann reicht ihr Anfang nicht.
pub fn size(data: &[u8]) -> Option<(u32, u32)> {
    let file = File::new(data)?;
    let (width, height) = (file.value(WIDTH)? as u32, file.value(HEIGHT)? as u32);
    Some(if file.turn() >= 5 { (height, width) } else { (width, height) })
}
/// Das Farbprofil (ICC)
pub fn profile(data: &[u8]) -> Option<&[u8]> {
    let file = File::new(data)?;
    let (at, count, size) = file.entry(PROFILE)?;
    data.get(at..at.checked_add(count.checked_mul(size)?)?)
}

/// Entpackt ein Stück auf genau `size` Bytes.
fn unpack(packing: usize, data: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    // Mehr gibt kein Verfahren her. So kostet eine kleine Datei auch nur wenig Speicher.
    if size > data.len().saturating_mul(most(packing)?) {
        return None;
    }
    out.clear();
    out.try_reserve_exact(size).ok()?;
    match packing {
        1 => out.extend_from_slice(&data[..size]),
        5 => lzw(data, size, out)?,
        32773 => {
            let mut input = data.iter();
            while out.len() < size {
                let left = size - out.len();
                match *input.next()? {
                    128 => {}
                    count @ 0..=127 => {
                        let count = usize::from(count) + 1;
                        let (now, after) = input.as_slice().split_at_checked(count)?;
                        out.extend_from_slice(&now[..count.min(left)]);
                        input = after.iter();
                    }
                    count => out.resize(out.len() + (257 - usize::from(count)).min(left), *input.next()?),
                }
            }
        }
        _ => {
            // Vorn stehen zwei Bytes von zlib.
            let mut pieces = data.get(2..)?.chunks(32 << 10);
            let mut more = |piece: &mut Vec<u8>| {
                piece.extend_from_slice(pieces.next().unwrap_or_default());
                Ok(())
            };
            // Ist alles da, hört es auf, was auch noch käme.
            let mut put = |piece: &[u8]| {
                out.extend_from_slice(&piece[..piece.len().min(size - out.len())]);
                if out.len() == size { Err(()) } else { Ok(()) }
            };
            let _ = ordner::deflate::inflate(&mut more, &mut put);
        }
    }
    (out.len() == size).then_some(())
}
/// Auf wie viele Bytes sich eines höchstens entpacken lässt, zugleich die Liste der Verfahren
fn most(packing: usize) -> Option<usize> {
    Some(match packing {
        1 => 1,
        5 => 2600,
        8 | 32946 => 1100,
        32773 => 64,
        _ => return None,
    })
}
/// Jede Zeichenkette der Tabelle steht schon einmal im Ergebnis, also merkt sie sich nur Stelle und Länge.
fn lzw(data: &[u8], size: usize, out: &mut Vec<u8>) -> Option<()> {
    let mut table = [(0usize, 0usize); 4096];
    let (mut next, mut width, mut before) = (258, 9, None);
    let (mut store, mut count) = (0u32, 0);
    let mut input = data.iter();
    while out.len() < size {
        while count < width {
            store = store << 8 | u32::from(*input.next()?);
            count += 8;
        }
        count -= width;
        let code = (store >> count) as usize & ((1 << width) - 1);
        match code {
            256 => {
                (next, width, before) = (258, 9, None);
                continue;
            }
            257 => return None,
            _ => {}
        }
        if let (Some((start, length)), true) = (before, next < table.len()) {
            table[next] = (start, length + 1);
            next += 1;
            // Der Code wird schon einen Eintrag früher breiter, so will es TIFF.
            if width < 12 && next == (1 << width) - 1 {
                width += 1;
            }
        }
        let start = out.len();
        if code < 256 {
            out.push(code as u8);
        } else if code < next {
            let (from, length) = table[code];
            for i in from..from + length.min(size - start) {
                out.push(out[i]);
            }
        } else {
            return None;
        }
        before = Some((start, out.len() - start));
    }
    Some(())
}

/// Höchstens `side` breit und hoch
pub fn read_up_to(data: &[u8], side: u32) -> Option<Picture> {
    let file = File::new(data)?;
    let (width, height) = (file.value(WIDTH)?, file.value(HEIGHT)?);
    if !(1..=side as usize).contains(&width) || !(1..=side as usize).contains(&height) {
        return None;
    }
    let or = |tag, usual| file.entry(tag).map_or(Some(usual), |entry| file.nth(entry, 0));
    let (samples, packing, meaning) = (or(SAMPLES, 1)?, or(PACKING, 1)?, file.value(MEANING)?);
    let depths = file.entry(DEPTH)?;
    let depth = file.nth(depths, 0)?;
    // Farben je Punkt, danach kann die Deckkraft kommen
    let colors = match meaning {
        0 | 1 => 1,
        2 => 3,
        3 if depth == 8 => 1,
        _ => return None,
    };
    if !matches!(depth, 8 | 16) || (1..samples.min(depths.1)).any(|i| file.nth(depths, i) != Some(depth))
        || !(colors..=8).contains(&samples) || or(FORMAT, 1)? != 1 || or(PLANES, 1)? != 1 && samples > 1 {
        return None;
    }
    // Ohne Angabe gilt der Wert hinter den Farben als Deckkraft. 1 heißt, dass die Farben schon damit malgenommen sind.
    let extra = if samples > colors { or(EXTRA, 2)? } else { 0 };
    let (has_alpha, is_multiplied) = (matches!(extra, 1 | 2), extra == 1);
    let palette = if meaning == 3 { Some(palette(&file)?) } else { None };

    let is_tiled = file.entry(TILE_WIDTH).is_some();
    let (across, down) = if is_tiled { (file.value(TILE_WIDTH)?, file.value(TILE_HEIGHT)?) } else { (width, or(STRIP_ROWS, height)?.min(height)) };
    // Kacheln dürfen über das Bild hinausragen, aber nicht beliebig weit.
    if across == 0 || down == 0 || is_tiled && (across % 16 != 0 || down % 16 != 0 || across > width.max(4096) + 15 || down > height.max(4096) + 15) {
        return None;
    }
    let (places, lengths) = if is_tiled { (file.entry(TILES)?, file.entry(TILE_BYTES)?) } else { (file.entry(STRIPS)?, file.entry(STRIP_BYTES)?) };
    let bytes = depth / 8;
    let line = across.checked_mul(samples * bytes)?;
    if width.checked_mul(height)?.checked_mul(samples * bytes)? > data.len().saturating_mul(most(packing)?) {
        return None;
    }
    let full = (1u32 << depth) - 1;
    let mut pixels = crate::filled(width * height, 0u32)?;
    let (columns, mut part) = (width.div_ceil(across), Vec::new());
    for i in 0..columns * height.div_ceil(down) {
        let (left, top) = (i % columns * across, i / columns * down);
        let at = file.nth(places, i)?;
        let packed = data.get(at..at.checked_add(file.nth(lengths, i)?)?)?;
        unpack(packing, packed, line.checked_mul(down.min(height - top))?, &mut part)?;
        for (row, line) in part.chunks_exact_mut(line).enumerate() {
            if packing != 1 && packing != 32773 && or(PREDICTOR, 1)? != 1 {
                add_up(line, samples, bytes, file.big, or(PREDICTOR, 1)?)?;
            }
            let target = &mut pixels[(top + row) * width + left..][..across.min(width - left)];
            for (pixel, point) in target.iter_mut().zip(line.chunks_exact(samples * bytes)) {
                let value = |i: usize| match point[i * bytes..][..bytes] {
                    [high, low] if file.big => u32::from(high) << 8 | u32::from(low),
                    [low, high] => u32::from(high) << 8 | u32::from(low),
                    ref only => u32::from(only[0]),
                };
                // Von 16 Bit zählt am Ende das obere Byte.
                let byte = |value: u32| value >> (depth - 8);
                let alpha = if has_alpha { value(colors) } else { full };
                let color = |i: usize| {
                    let value = if meaning == 0 { full - value(i) } else { value(i) };
                    byte(if is_multiplied { (value * full).checked_div(alpha).unwrap_or(0).min(full) } else { value })
                };
                *pixel = byte(alpha) << 24 | match &palette {
                    Some(palette) => palette[usize::from(point[0])],
                    None if colors == 1 => color(0) * 0x1_0101,
                    None => color(0) << 16 | color(1) << 8 | color(2),
                };
            }
        }
    }
    turned(Picture { width: width as i32, height: height as i32, pixels }, file.turn())
}
/// Erst alle roten, dann alle grünen, dann alle blauen Werte, mit 16 Bit
fn palette(file: &File) -> Option<[u32; 256]> {
    let entry = file.entry(PALETTE)?;
    if entry.1 != 768 || entry.2 != 2 {
        return None;
    }
    // Manche Programme schreiben nur 8 Bit hinein.
    let is_small = (0..768).all(|i| file.nth(entry, i).is_some_and(|value| value < 256));
    let mut all = [0; 256];
    for (i, color) in all.iter_mut().enumerate() {
        for part in 0..3 {
            let value = file.nth(entry, part * 256 + i)?;
            *color = *color << 8 | if is_small { value } else { value >> 8 } as u32;
        }
    }
    Some(all)
}
/// Statt der Werte steht ihr Abstand zum Punkt davor da.
fn add_up(line: &mut [u8], samples: usize, bytes: usize, big: bool, predictor: usize) -> Option<()> {
    if predictor != 2 {
        return None;
    }
    if bytes == 1 {
        for i in samples..line.len() {
            line[i] = line[i].wrapping_add(line[i - samples]);
        }
        return Some(());
    }
    let (read, write): (fn([u8; 2]) -> u16, fn(u16) -> [u8; 2]) =
        if big { (u16::from_be_bytes, u16::to_be_bytes) } else { (u16::from_le_bytes, u16::to_le_bytes) };
    for i in (2 * samples..line.len()).step_by(2) {
        let before = read([line[i - 2 * samples], line[i - 2 * samples + 1]]);
        let sum = write(read([line[i], line[i + 1]]).wrapping_add(before));
        line[i..i + 2].copy_from_slice(&sum);
    }
    Some(())
}
