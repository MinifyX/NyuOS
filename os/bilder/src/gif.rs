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
/// Ein Bild, wie es in der Datei steht
pub struct Part {
    pub left: usize,
    pub top: usize,
    pub width: usize,
    pub height: usize,
    /// Eigene Farben 0x80, verschränkt 0x40, sortiert 0x20 und wie viele Farben
    pub flags: u8,
    /// Leer, wenn die gemeinsamen gelten
    pub colors: Vec<u32>,
    /// Zeile für Zeile von oben. Bricht die Datei ab, ist der Rest durchsichtig, wenn es das hier gibt.
    pub values: Vec<u8>,
    /// Die Angaben davor: Merkmale, Dauer und durchsichtige Farbe. Auch ohne das Merkmal 1 steht dort eine Nummer.
    pub control: Option<(u8, u16, u8)>,
}
impl Part {
    pub fn clear(&self) -> Option<u8> {
        self.control.filter(|control| control.0 & 1 != 0).map(|control| control.2)
    }
}
pub struct File {
    pub width: usize,
    pub height: usize,
    pub flags: u8,
    pub background: u8,
    pub aspect: u8,
    pub colors: Vec<u32>,
    pub parts: Vec<Part>,
    /// Zusätze von Programmen: Name und Inhalt, jedes Stück darin mit seiner Länge davor
    pub extras: Vec<(Vec<u8>, Vec<u8>)>,
    pub comments: Vec<Vec<u8>>,
}
/// Bricht die Datei ab, zählt, was da ist.
pub fn open(data: &[u8], side: u32) -> Option<File> {
    if !is_gif(data) {
        return None;
    }
    let mut reader = Reader(&data[6..]);
    let (width, height, flags, background, aspect) = (reader.short()?, reader.short()?, reader.byte()?, reader.byte()?, reader.byte()?);
    if width == 0 || height == 0 || width.max(height) > side as usize {
        return None;
    }
    let colors = reader.colors(flags)?;
    let mut file = File { width, height, flags, background, aspect, colors, parts: Vec::new(), extras: Vec::new(), comments: Vec::new() };
    let (mut control, mut points) = (None, 0usize);
    while let Some(kind) = reader.byte() {
        match kind {
            0x21 => match reader.byte() {
                Some(0xf9) => {
                    if let [flags, low, high, index, ..] = reader.blocks()[..] {
                        control = Some((flags, u16::from_le_bytes([low, high]), index));
                    }
                }
                Some(0xfe) => file.comments.push(reader.blocks()),
                Some(0xff) => {
                    let Some(name) = reader.byte().and_then(|length| reader.take(length.into())) else { break };
                    let start = reader.0;
                    reader.blocks();
                    file.extras.push((name.to_vec(), start[..start.len() - reader.0.len()].to_vec()));
                }
                _ => {
                    reader.blocks();
                }
            },
            0x2c => {
                let mut part = || {
                    let (left, top, width, height) = (reader.short()?, reader.short()?, reader.short()?, reader.short()?);
                    let flags = reader.byte()?;
                    let colors = reader.colors(flags)?;
                    let start = reader.byte()?;
                    points = points.saturating_add(width.checked_mul(height)?);
                    (points <= MOST_PIXELS).then_some(())?;
                    let read = unpack(&reader.blocks(), start, width * height)?;
                    let control = control.take();
                    let clear = control.filter(|control| control.0 & 1 != 0).map_or(0, |control| control.2);
                    let mut values = vec![clear; width * height];
                    // Verschränkt kommen erst jede achte Zeile, dann die dazwischen.
                    let order: Vec<usize> = if flags & 0x40 != 0 {
                        [(0, 8), (4, 8), (2, 4), (1, 2)].iter().flat_map(|&(from, step)| (from..height).step_by(step)).collect()
                    } else {
                        (0..height).collect()
                    };
                    for (row, &y) in read.chunks(width.max(1)).zip(&order) {
                        values[y * width..][..row.len()].copy_from_slice(row);
                    }
                    Some(Part { left, top, width, height, flags, colors, values, control })
                };
                let Some(part) = part() else { break };
                file.parts.push(part);
            }
            _ => break,
        }
    }
    (!file.parts.is_empty()).then_some(file)
}
/// Alle Bilder zusammengesetzt, so wie man sie sieht
pub fn read_up_to(data: &[u8], side: u32) -> Option<Gif> {
    let file = open(data, side)?;
    let (width, height) = (file.width, file.height);
    let rounds = file.extras.iter().find_map(|(name, content)| match content[..] {
        [_, 1, low, high, ..] if name == b"NETSCAPE2.0" => Some(u16::from_le_bytes([low, high])),
        _ => None,
    });
    let mut gif = Gif { width: width as i32, height: height as i32, frames: Vec::new(), delays: Vec::new(), rounds };
    let mut canvas = vec![0u32; width * height];
    for part in &file.parts {
        if (gif.frames.len() + 1).saturating_mul(width * height) > MOST_PIXELS {
            break;
        }
        let after = part.control.map_or(0, |control| control.0 >> 2 & 7);
        let colors = if part.colors.is_empty() { &file.colors } else { &part.colors };
        let before = (after == 3).then(|| canvas.clone());
        for (y, row) in part.values.chunks(part.width.max(1)).enumerate() {
            for (x, &value) in row.iter().enumerate() {
                if Some(value) != part.clear() && part.left + x < width && part.top + y < height {
                    canvas[(part.top + y) * width + part.left + x] = colors.get(usize::from(value)).copied().unwrap_or(255 << 24);
                }
            }
        }
        gif.frames.push(canvas.clone());
        gif.delays.push(part.control.map_or(0, |control| control.1));
        let (left, right) = (part.left.min(width), (part.left + part.width).min(width));
        match (after, before) {
            (3, Some(before)) => canvas = before,
            (2, _) => (part.top.min(height)..(part.top + part.height).min(height)).for_each(|y| canvas[y * width + left..y * width + right].fill(0)),
            _ => {}
        }
    }
    (!gif.frames.is_empty()).then_some(gif)
}
