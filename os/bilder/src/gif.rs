// SPDX-License-Identifier: GPL-2.0-or-later
//! GIF, auch bewegte: Jedes Bild kommt fertig zusammengesetzt heraus.
use alloc::{vec, vec::Vec};

pub struct Gif {
    pub width: i32,
    pub height: i32,
    /// Alle Bilder, 0xAARRGGBB, ganz durchsichtig oder ganz gedeckt
    pub frames: Vec<Vec<u32>>,
    /// Wie lange jedes steht, in Hundertstelsekunden
    pub delays: Vec<u16>,
    /// So oft läuft es ab, 0: immer. Fehlt die Angabe, einmal.
    pub rounds: Option<u16>,
}
/// Mehr Punkte behält niemand im Speicher.
const MOST_PIXELS: usize = 64 << 20;

pub fn is_gif(data: &[u8]) -> bool {
    data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a")
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let (part, rest) = self.0.split_at_checked(count)?;
        self.0 = rest;
        Some(part)
    }
    fn byte(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }
    fn short(&mut self) -> Option<usize> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?).into())
    }
    fn colors(&mut self, flags: u8) -> Option<Vec<u32>> {
        if flags & 0x80 == 0 {
            return Some(Vec::new());
        }
        let table = self.take(3 << ((flags & 7) + 1))?;
        Some(table.chunks_exact(3).map(|c| 255 << 24 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])).collect())
    }
    /// Stücke bis zu einem leeren, zusammen. Bricht die Datei ab, zählt, was da ist.
    fn blocks(&mut self) -> Vec<u8> {
        let mut all = Vec::new();
        while let Some(part) = self.byte().filter(|&length| length > 0).and_then(|length| self.take(length.into())) {
            all.extend_from_slice(part);
        }
        all
    }
}
/// LZW mit wachsender Länge der Zeichen, höchstens `most` Werte
fn unpack(data: &[u8], start: u8, most: usize) -> Option<Vec<u8>> {
    if !(2..=8).contains(&start) {
        return None;
    }
    let (clear, end) = (1usize << start, (1usize << start) + 1);
    // Zu jedem Zeichen: das davor, sein letzter Wert und seine Länge
    let mut table: Vec<(u16, u8, u16)> = (0..=end).map(|i| (0, i as u8, 1)).collect();
    let mut all: Vec<u8> = Vec::new();
    let (mut size, mut before, mut bits, mut held) = (start + 1, None::<usize>, 0u32, 0u32);
    for &byte in data {
        bits |= u32::from(byte) << held;
        held += 8;
        while held >= size.into() {
            let code = (bits & (1 << size) - 1) as usize;
            bits >>= size;
            held -= u32::from(size);
            if code == clear {
                table.truncate(end + 1);
                (size, before) = (start + 1, None);
                continue;
            }
            if code == end || all.len() >= most {
                return Some(all);
            }
            let from = match before {
                _ if code < table.len() => code,
                Some(before) if code == table.len() => before,
                _ => return Some(all),
            };
            let at = all.len();
            let length = usize::from(table[from].2);
            all.resize(at + length, 0);
            let mut step = from;
            for place in (at..at + length).rev() {
                all[place] = table[step].1;
                step = table[step].0.into();
            }
            let first = all[at];
            if code == table.len() {
                all.push(first);
            }
            if let Some(before) = before.filter(|_| table.len() < 4096) {
                table.push((before as u16, first, table[before].2.saturating_add(1)));
                if table.len() == 1 << size && size < 12 {
                    size += 1;
                }
            }
            before = Some(code);
        }
    }
    Some(all)
}
pub fn read_up_to(data: &[u8], side: u32) -> Option<Gif> {
    if !is_gif(data) {
        return None;
    }
    let mut reader = Reader(&data[6..]);
    let (width, height, flags) = (reader.short()?, reader.short()?, reader.byte()?);
    reader.take(2)?;
    if width == 0 || height == 0 || width.max(height) > side as usize {
        return None;
    }
    let common = reader.colors(flags)?;
    let mut gif = Gif { width: width as i32, height: height as i32, frames: Vec::new(), delays: Vec::new(), rounds: None };
    let mut canvas = vec![0u32; width * height];
    // Angaben zum nächsten Bild: Dauer, durchsichtige Farbe, was danach mit ihm geschieht
    let (mut delay, mut clear, mut after) = (0, None, 0);
    while let Some(kind) = reader.byte() {
        match kind {
            0x21 => {
                let label = reader.byte();
                let block = reader.blocks();
                match (label, &block[..]) {
                    (Some(0xf9), [flags, low, high, index, ..]) => {
                        (delay, after) = (u16::from_le_bytes([*low, *high]), flags >> 2 & 7);
                        clear = (flags & 1 != 0).then_some(*index);
                    }
                    (Some(0xff), [name @ .., 1, low, high]) if name == b"NETSCAPE2.0" => gif.rounds = Some(u16::from_le_bytes([*low, *high])),
                    _ => {}
                }
            }
            0x2c => {
                let mut frame = || {
                    let (left, top, wide, high) = (reader.short()?, reader.short()?, reader.short()?, reader.short()?);
                    let flags = reader.byte()?;
                    let own = reader.colors(flags)?;
                    let start = reader.byte()?;
                    (wide.checked_mul(high)? <= MOST_PIXELS).then_some(())?;
                    Some((left, top, wide, high, flags, own, unpack(&reader.blocks(), start, wide * high)?))
                };
                let Some((left, top, wide, high, flags, own, values)) = frame() else { break };
                if (gif.frames.len() + 1).saturating_mul(width * height) > MOST_PIXELS {
                    break;
                }
                let colors = if own.is_empty() { &common } else { &own };
                let before = (after == 3).then(|| canvas.clone());
                // Verschränkt kommen erst jede achte Zeile, dann die dazwischen.
                let order: Vec<usize> = if flags & 0x40 != 0 {
                    [(0, 8), (4, 8), (2, 4), (1, 2)].iter().flat_map(|&(from, step)| (from..high).step_by(step)).collect()
                } else {
                    (0..high).collect()
                };
                for (row, &y) in values.chunks(wide.max(1)).zip(&order) {
                    for (x, &value) in row.iter().enumerate() {
                        if Some(value) != clear && left + x < width && top + y < height {
                            canvas[(top + y) * width + left + x] = colors.get(usize::from(value)).copied().unwrap_or(255 << 24);
                        }
                    }
                }
                gif.frames.push(canvas.clone());
                gif.delays.push(delay);
                match (after, before) {
                    (3, Some(before)) => canvas = before,
                    (2, _) => (top.min(height)..(top + high).min(height)).for_each(|y| canvas[y * width + left.min(width)..y * width + (left + wide).min(width)].fill(0)),
                    _ => {}
                }
                (delay, clear, after) = (0, None, 0);
            }
            _ => break,
        }
    }
    (!gif.frames.is_empty()).then_some(gif)
}
