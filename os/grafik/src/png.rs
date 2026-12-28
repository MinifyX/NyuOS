// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest PNG-Bilder. Aufbau nach RFC 2083, der Inhalt ist nach RFC 1950 und 1951 gepackt.
//!
//! Der Inhalt gilt als feindlich. Wie groß das Ergebnis wird, steht vor dem Entpacken fest.
use alloc::vec::Vec;

const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
/// Größere Bilder braucht hier niemand.
const MAX_SIDE: u32 = 1024;

pub struct Picture {
    pub width: i32,
    pub height: i32,
    /// 0xAARRGGBB
    pub pixels: Vec<u32>,
}

/// Bits ab dem niedrigsten jedes Bytes
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    store: u64,
    count: u32,
}
impl Bits<'_> {
    /// Hinter dem Ende stehen Nullen. Wer sie wirklich braucht, scheitert in `skip`.
    fn fill(&mut self) {
        while self.count <= 56 {
            let Some(&byte) = self.data.get(self.at) else { return };
            self.store |= u64::from(byte) << self.count;
            self.count += 8;
            self.at += 1;
        }
    }
    fn skip(&mut self, count: u32) -> Option<()> {
        self.count = self.count.checked_sub(count)?;
        self.store >>= count;
        Some(())
    }
    fn take(&mut self, count: u32) -> Option<usize> {
        self.fill();
        let value = self.store & ((1 << count) - 1);
        self.skip(count)?;
        Some(value as usize)
    }
}

/// Code mit unterschiedlich langen Zeichen: wie viele es je Länge gibt und die Zeichen in dieser Reihenfolge
struct Code {
    counts: [u16; 16],
    symbols: Vec<u16>,
}
impl Code {
    fn new(lengths: &[u8]) -> Option<Self> {
        let mut counts = [0u16; 16];
        for &length in lengths {
            counts[usize::from(length)] += 1;
        }
        counts[0] = 0;
        // Mehr Zeichen, als in die Länge passen, wären nicht eindeutig.
        let mut free = 1i32;
        for &count in &counts[1..] {
            free = 2 * free - i32::from(count);
            if free < 0 {
                return None;
            }
        }
        let mut symbols: Vec<u16> = (0..lengths.len() as u16).filter(|&i| lengths[usize::from(i)] != 0).collect();
        symbols.sort_by_key(|&i| lengths[usize::from(i)]); // behält die Reihenfolge bei gleicher Länge
        Some(Code { counts, symbols })
    }
    fn read(&self, bits: &mut Bits) -> Option<usize> {
        bits.fill();
        let (mut code, mut first, mut index) = (0u32, 0u32, 0u32);
        for length in 1..16 {
            code |= (bits.store >> (length - 1)) as u32 & 1;
            let count = u32::from(self.counts[length]);
            if code < first + count {
                bits.skip(length as u32)?;
                return self.symbols.get((index + code - first) as usize).map(|&symbol| symbol.into());
            }
            index += count;
            first = (first + count) << 1;
            code <<= 1;
        }
        None
    }
}

const LENGTHS: [u16; 29] = [3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131, 163, 195,
    227, 258];
const LENGTH_BITS: [u8; 29] = [0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0];
const DISTANCES: [u16; 30] = [1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537, 2049, 3073,
    4097, 6145, 8193, 12289, 16385, 24577];
/// Reihenfolge, in der die Längen des Codes für die Längen stehen
const ORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

/// Entpackt genau `size` Bytes. Was danach noch käme, bleibt liegen.
fn inflate(data: &[u8], size: usize) -> Option<Vec<u8>> {
    let head = data.get(..2)?;
    if head[0] & 15 != 8 || head[1] & 0x20 != 0 || (usize::from(head[0]) << 8 | usize::from(head[1])) % 31 != 0 {
        return None;
    }
    let mut bits = Bits { data: &data[2..], at: 0, store: 0, count: 0 };
    let mut out = Vec::new();
    out.try_reserve_exact(size).ok()?;
    while out.len() < size {
        let last = bits.take(1)? == 1;
        let (symbols, distances) = match bits.take(2)? {
            0 => {
                bits.skip(bits.count % 8)?;
                let (length, check) = (bits.take(16)?, bits.take(16)?);
                if length != !check & 0xffff {
                    return None;
                }
                for _ in 0..length.min(size - out.len()) {
                    out.push(bits.take(8)? as u8);
                }
                if last {
                    break;
                }
                continue;
            }
            1 => {
                let lengths: Vec<u8> = (0..288).map(|i| match i { 0..=143 => 8, 144..=255 => 9, 256..=279 => 7, _ => 8 }).collect();
                (Code::new(&lengths)?, Code::new(&[5; 30])?)
            }
            2 => {
                let (literals, distances, count) = (bits.take(5)? + 257, bits.take(5)? + 1, bits.take(4)? + 4);
                let mut lengths = [0u8; 19];
                for &place in &ORDER[..count] {
                    lengths[place] = bits.take(3)? as u8;
                }
                let code = Code::new(&lengths)?;
                let mut lengths: Vec<u8> = Vec::with_capacity(320);
                while lengths.len() < literals + distances {
                    let (value, count) = match code.read(&mut bits)? {
                        16 => (*lengths.last()?, 3 + bits.take(2)?),
                        17 => (0, 3 + bits.take(3)?),
                        18 => (0, 11 + bits.take(7)?),
                        length => (length as u8, 1),
                    };
                    lengths.extend(core::iter::repeat_n(value, count));
                }
                if lengths.len() > literals + distances {
                    return None;
                }
                (Code::new(&lengths[..literals])?, Code::new(&lengths[literals..])?)
            }
            _ => return None,
        };
        while out.len() < size {
            match symbols.read(&mut bits)? {
                symbol @ 0..=255 => out.push(symbol as u8),
                256 => break,
                symbol => {
                    let length = usize::from(*LENGTHS.get(symbol - 257)?) + bits.take(LENGTH_BITS[symbol - 257].into())?;
                    let symbol = distances.read(&mut bits)?;
                    let distance = usize::from(*DISTANCES.get(symbol)?) + bits.take((symbol as u32 / 2).saturating_sub(1))?;
                    let start = out.len().checked_sub(distance)?;
                    // Beide Stellen dürfen sich überlappen, dann wiederholt sich das Stück.
                    for i in 0..length.min(size - out.len()) {
                        out.push(out[start + i]);
                    }
                }
            }
        }
        if last {
            break;
        }
    }
    (out.len() == size).then_some(out)
}

/// Schätzt aus links, oben und links oben, was am besten passt.
fn paeth(left: u8, up: u8, corner: u8) -> u8 {
    let guess = i32::from(left) + i32::from(up) - i32::from(corner);
    let far = |value: u8| (guess - i32::from(value)).abs();
    if far(left) <= far(up) && far(left) <= far(corner) { left } else if far(up) <= far(corner) { up } else { corner }
}
/// Rechnet die Filter der Zeilen zurück. `back` ist der Abstand zum gleichen Kanal links davon.
fn restore(rows: &mut [u8], stride: usize, back: usize) -> Option<()> {
    for start in (0..rows.len()).step_by(stride + 1) {
        let filter = rows[start];
        for at in start + 1..start + 1 + stride {
            let left = if at > start + back { rows[at - back] } else { 0 };
            let up = if start > 0 { rows[at - stride - 1] } else { 0 };
            let corner = if start > 0 && at > start + back { rows[at - stride - 1 - back] } else { 0 };
            rows[at] = rows[at].wrapping_add(match filter {
                0 => 0,
                1 => left,
                2 => up,
                3 => ((u16::from(left) + u16::from(up)) / 2) as u8,
                4 => paeth(left, up, corner),
                _ => return None,
            });
        }
    }
    Some(())
}

pub fn is_png(file: &[u8]) -> bool {
    file.starts_with(SIGNATURE)
}
pub fn read(file: &[u8]) -> Option<Picture> {
    read_up_to(file, MAX_SIDE)
}
/// Für Programme, die mehr Speicher haben als der Kernel
pub fn read_up_to(file: &[u8], side: u32) -> Option<Picture> {
    let mut rest = file.strip_prefix(SIGNATURE)?;
    let (mut header, mut palette, mut clear, mut data) = (None, &[][..], &[][..], Vec::new());
    loop {
        let length = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?) as usize;
        let (kind, content) = (rest.get(4..8)?, rest.get(8..length.checked_add(8)?)?);
        match kind {
            b"IHDR" => header = Some(<[u8; 13]>::try_from(content).ok()?),
            b"PLTE" => palette = content,
            b"tRNS" => clear = content,
            b"IDAT" => data.extend_from_slice(content),
            b"IEND" => break,
            _ => {}
        }
        // Dahinter steht eine Prüfsumme. Falsche Bilder sind harmlos, deshalb zählt sie hier nicht.
        rest = rest.get(length + 12..)?;
    }
    let header = header?;
    let number = |at: usize| u32::from_be_bytes([header[at], header[at + 1], header[at + 2], header[at + 3]]);
    let (width, height, depth, kind) = (number(0), number(4), usize::from(header[8]), header[9]);
    let channels = match (kind, depth) {
        (0, 1 | 2 | 4 | 8 | 16) | (3, 1 | 2 | 4 | 8) => 1,
        (2, 8 | 16) => 3,
        (4, 8 | 16) => 2,
        (6, 8 | 16) => 4,
        _ => return None,
    };
    if !(1..=side).contains(&width) || !(1..=side).contains(&height) || header[10] != 0 || header[11] != 0 || header[12] > 1 {
        return None;
    }
    let (width, height, bits) = (width as usize, height as usize, channels * depth);
    // Durchgänge: Anfang und Abstand der Punkte. Verschränkte Bilder haben sieben.
    let passes: &[[usize; 4]] = if header[12] == 0 { &[[0, 0, 1, 1]] } else {
        &[[0, 0, 8, 8], [4, 0, 8, 8], [0, 4, 4, 8], [2, 0, 4, 4], [0, 2, 2, 4], [1, 0, 2, 2], [0, 1, 1, 2]]
    };
    let extent = |&[x, y, across, down]: &[usize; 4]| {
        (width.saturating_sub(x).div_ceil(across), height.saturating_sub(y).div_ceil(down))
    };
    let bytes = |pass: &[usize; 4]| match extent(pass) {
        (0, _) => 0,
        (columns, rows) => rows * (1 + (columns * bits).div_ceil(8)),
    };
    let mut content = inflate(&data, passes.iter().map(bytes).sum())?;
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(width * height).ok()?;
    pixels.resize(width * height, 0);
    let mut left = &mut content[..];
    for pass in passes {
        let (rows, after) = left.split_at_mut(bytes(pass));
        left = after;
        if rows.is_empty() {
            continue;
        }
        let stride = (extent(pass).0 * bits).div_ceil(8);
        restore(rows, stride, (bits / 8).max(1))?;
        for (row, line) in rows.chunks(stride + 1).enumerate() {
            for column in 0..extent(pass).0 {
                // Roher Wert eines Kanals und derselbe auf 0 bis 255 gebracht
                let raw = |channel: usize| match depth {
                    16 => u32::from(line[1 + 2 * (column * channels + channel)]) << 8 | u32::from(line[2 + 2 * (column * channels + channel)]),
                    8 => line[1 + column * channels + channel].into(),
                    _ => u32::from(line[1 + column * depth / 8]) >> (8 - depth - column * depth % 8) & ((1 << depth) - 1),
                };
                let value = |channel: usize| if depth == 16 { raw(channel) >> 8 } else { raw(channel) * 255 / ((1 << depth) - 1) };
                // Eine Farbe kann als durchsichtig gelten.
                let is_clear = |count: usize| clear.len() == 2 * count
                    && (0..count).all(|i| raw(i) == u32::from(clear[2 * i]) << 8 | u32::from(clear[2 * i + 1]));
                let gray = |value: u32| value << 16 | value << 8 | value;
                let (color, alpha) = match kind {
                    0 => (gray(value(0)), if is_clear(1) { 0 } else { 255 }),
                    2 => (value(0) << 16 | value(1) << 8 | value(2), if is_clear(3) { 0 } else { 255 }),
                    3 => {
                        let index = raw(0) as usize;
                        let color = palette.get(3 * index..3 * index + 3)?;
                        (u32::from(color[0]) << 16 | u32::from(color[1]) << 8 | u32::from(color[2]), clear.get(index).map_or(255, |&a| a.into()))
                    }
                    4 => (gray(value(0)), value(1)),
                    _ => (value(0) << 16 | value(1) << 8 | value(2), value(3)),
                };
                let [x, y, across, down] = pass;
                pixels[(y + row * down) * width + x + column * across] = alpha << 24 | color;
            }
        }
    }
    Some(Picture { width: width as i32, height: height as i32, pixels })
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    /// Baut ein Bild ohne Verdichtung.
    fn png(header: [u32; 5], more: &[(&[u8], &[u8])], content: &[u8]) -> Vec<u8> {
        let mut data = vec![0x78, 1, 1];
        data.extend((content.len() as u16).to_le_bytes());
        data.extend((!(content.len() as u16)).to_le_bytes());
        data.extend(content);
        let [width, height, depth, kind, interlace] = header;
        let head = [&width.to_be_bytes()[..], &height.to_be_bytes(), &[depth as u8, kind as u8, 0, 0, interlace as u8]].concat();
        let mut file = SIGNATURE.to_vec();
        for (kind, content) in [(&b"IHDR"[..], &head[..])].iter().chain(more).chain(&[(&b"IDAT"[..], &data[..]), (b"IEND", b"")]) {
            file.extend((content.len() as u32).to_be_bytes());
            file.extend(*kind);
            file.extend(*content);
            file.extend([0; 4]);
        }
        file
    }

    #[test]
    fn colors_and_filters() {
        // Vier Farben mit Alpha, zweite Zeile gegen die erste gefiltert
        let file = png([2, 2, 8, 6, 0], &[], &[0, 1, 2, 3, 4, 5, 6, 7, 8, 2, 1, 1, 1, 1, 255, 255, 255, 255]);
        assert_eq!(read(&file).unwrap().pixels, [0x04010203, 0x08050607, 0x05020304, 0x07040506]);
        // Links, Mittelwert und Schätzung
        let file = png([3, 3, 8, 0, 0], &[], &[1, 10, 1, 1, 3, 5, 5, 5, 4, 1, 1, 1]);
        let gray: Vec<u32> = read(&file).unwrap().pixels.iter().map(|pixel| pixel & 0xff).collect();
        assert_eq!(gray, [10, 11, 12, 10, 15, 18, 11, 16, 19]);
        // Farbtabelle mit 2 Bit und durchsichtigem erstem Eintrag
        let file = png([3, 1, 2, 3, 0], &[(b"PLTE", &[1, 2, 3, 4, 5, 6, 7, 8, 9]), (b"tRNS", &[0])], &[0, 0b00_01_10_00]);
        assert_eq!(read(&file).unwrap().pixels, [0x00010203, 0xff040506, 0xff070809]);
        // Ohne passenden Eintrag in der Tabelle
        assert!(read(&png([1, 1, 2, 3, 0], &[(b"PLTE", &[1, 2, 3])], &[0, 0xc0])).is_none());
    }

    #[test]
    fn interlaced() {
        // Bei 3 mal 3 kommen nur die Durchgänge 1, 4, 5, 6 und 7 vor.
        let file = png([3, 3, 8, 0, 1], &[], &[0, 1, 0, 2, 0, 3, 4, 0, 5, 0, 6, 0, 7, 8, 9]);
        let gray: Vec<u32> = read(&file).unwrap().pixels.iter().map(|pixel| pixel & 0xff).collect();
        assert_eq!(gray, [1, 5, 2, 7, 8, 9, 3, 6, 4]);
    }

    /// Von einem fremden Programm gepackt (zlib), mit eigenen Codes und Wiederholungen
    #[test]
    fn packed() {
        for (packed, wanted) in PACKED {
            assert_eq!(inflate(packed, wanted.0).unwrap().iter().fold(1u32, |sum, &byte| sum.wrapping_mul(31).wrapping_add(byte.into())), wanted.1);
            // Mehr, als darin steckt, gibt es nicht.
            assert!(inflate(packed, wanted.0 + 1).is_none());
        }
    }

    /// Zufällige Schäden: Das Ergebnis ist egal, es darf nur nicht abstürzen.
    #[test]
    fn broken() {
        let mut seed = 1u32;
        let mut next = |limit: usize| {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as usize % limit
        };
        let file = png([3, 3, 8, 0, 1], &[], &[0, 1, 0, 2, 0, 3, 4, 0, 5, 0, 6, 0, 7, 8, 9]);
        for _ in 0..20_000 {
            let mut file = file.clone();
            for _ in 0..1 + next(4) {
                let at = 8 + next(file.len() - 8);
                file[at] = next(256) as u8;
            }
            file.truncate(if next(4) == 0 { next(file.len()) } else { file.len() });
            read(&file);
            let mut packed = PACKED[next(PACKED.len())].0.to_vec();
            let at = 2 + next(packed.len() - 2);
            packed[at] ^= 1 << next(8);
            inflate(&packed, 5000);
        }
    }
    const PACKED: &[(&[u8], (usize, u32))] = &[
        (&[120, 218, 237, 210, 173, 13, 195, 80, 20, 67, 97, 222, 41, 222, 8, 181, 111, 211, 159, 61, 138, 194, 31, 136, 148,
            176, 128, 142, 95, 169, 240, 30, 210, 1, 76, 141, 62, 89, 103, 157, 219, 62, 199, 117, 28, 219, 57, 222, 243, 115,
            94, 214, 223, 160, 62, 184, 15, 213, 135, 91, 31, 150, 62, 220, 251, 240, 232, 195, 179, 15, 47, 192, 72, 133, 85,
            192, 10, 90, 129, 43, 120, 5, 176, 32, 22, 200, 130, 217, 48, 155, 255, 194, 108, 152, 13, 179, 97, 54, 204, 134,
            217, 48, 27, 230, 130, 185, 96, 46, 70, 1, 115, 193, 92, 48, 23, 204, 233, 49, 61, 166, 199, 244, 152, 30, 211, 99,
            122, 76, 143, 233, 49, 61, 166, 199, 127, 123, 252, 2, 154, 58, 108, 84], (3540, 1369091512)),
        (&[120, 218, 29, 146, 129, 17, 196, 64, 8, 2, 91, 177, 53, 245, 80, 251, 175, 32, 75, 50, 249, 249, 156, 138, 2, 94,
            78, 68, 86, 190, 120, 111, 59, 50, 95, 118, 59, 116, 175, 46, 114, 72, 101, 174, 178, 55, 251, 82, 73, 153, 136,
            45, 31, 149, 173, 37, 121, 149, 87, 119, 242, 169, 106, 158, 122, 232, 114, 209, 96, 74, 23, 46, 120, 180, 136, 84,
            215, 59, 114, 117, 51, 67, 150, 126, 142, 210, 93, 53, 245, 106, 53, 151, 29, 39, 130, 65, 52, 95, 141, 64, 189,
            234, 162, 108, 130, 162, 1, 177, 169, 1, 169, 48, 17, 83, 14, 190, 42, 3, 182, 166, 91, 202, 45, 166, 62, 222, 199,
            177, 171, 45, 177, 78, 57, 77, 158, 31, 44, 78, 219, 20, 50, 237, 37, 204, 123, 39, 106, 183, 209, 226, 22, 188, 5,
            151, 41, 147, 156, 28, 102, 220, 152, 18, 129, 217, 95, 225, 118, 1, 173, 233, 31, 16, 195, 12, 210, 107, 49, 171,
            7, 127, 166, 248, 193, 175, 64, 71, 241, 128, 158, 184, 151, 35, 19, 234, 180, 225, 132, 38, 154, 144, 205, 46, 11,
            198, 89, 167, 103, 77, 149, 10, 132, 181, 85, 174, 59, 118, 135, 74, 197, 122, 176, 222, 147, 3, 55, 235, 161, 145,
            86, 208, 180, 13, 161, 123, 203, 52, 253, 58, 28, 2, 60, 84, 183, 15, 80, 245, 159, 24, 59, 230, 23, 86, 37, 147,
            101, 95, 56, 105, 207, 100, 71, 189, 93, 19, 100, 191, 178, 17, 169, 99, 218, 196, 234, 206, 182, 90, 161, 33, 185,
            47, 16, 173, 135, 29, 158, 128, 87, 118, 8, 39, 49, 206, 248, 134, 255, 88, 65, 82, 181, 111, 215, 240, 183, 92,
            18, 44, 156, 99, 89, 166, 33, 8, 202, 151, 177, 14, 129, 121, 119, 44, 27, 95, 44, 30, 117, 115, 228, 184, 163,
            148, 51, 89, 190, 140, 31, 3, 236, 255, 159], (700, 2041769245)),
        (&[120, 1, 203, 46, 45, 170, 82, 200, 134, 17, 0, 42, 29, 5, 165], (14, 2179366963)),
    ];
}
