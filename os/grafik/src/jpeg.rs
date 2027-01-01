// SPDX-License-Identifier: GPL-2.0-or-later
//! Liest JPEG-Bilder: gewöhnliche und stufenweise (progressive), grau und farbig. Aufbau nach ITU T.81.
//!
//! Der Inhalt gilt als feindlich: Größe, Zahl der Durchgänge und jeder Zugriff sind begrenzt. Es rechnet ohne Gleitkomma.
//! Für Vorschaubilder geht es auch gleich verkleinert, siehe `read_at_least`.
//! Arithmetische Kodierung und 12 Bits je Farbe gibt es nicht. Vier Druckfarben liefert nur [`read_plain`].
use crate::png::Picture;
use alloc::{vec, vec::Vec};

/// Mehr Durchgänge macht kein übliches Programm. Mit sehr vielen ließe sich lange rechnen.
const MOST_SCANS: usize = 64;
/// Stelle im Block zu jeder Stelle in der Datei
const ORDER: [u8; 64] = [0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20, 13, 6, 7, 14, 21, 28, 35,
    42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59, 52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63];

/// So viele Bits schlägt eine Huffman-Tabelle auf einmal nach.
const LOOK: usize = 9;

/// Huffman-Tabelle: je Länge der erste Code, wie viele es gibt und wo ihre Zeichen anfangen
#[derive(Clone, Default)]
struct Code {
    lines: [(u32, u32, u32); 17],
    symbols: Vec<u8>,
    /// Zu den nächsten `LOOK` Bits Länge und Zeichen, Länge 0 = länger
    fast: Vec<(u8, u8)>,
}
impl Code {
    fn new(counts: &[u8], symbols: &[u8]) -> Option<Self> {
        let mut code = Code { symbols: symbols.to_vec(), fast: vec![(0, 0); 1 << LOOK], ..Code::default() };
        let (mut next, mut index) = (0u32, 0u32);
        for length in 1..=16 {
            let count = u32::from(counts[length - 1]);
            if next + count > 1 << length {
                return None;
            }
            code.lines[length] = (next, count, index);
            if length <= LOOK {
                for i in 0..count {
                    let first = ((next + i) << (LOOK - length)) as usize;
                    code.fast[first..first + (1 << (LOOK - length))].fill((length as u8, symbols[(index + i) as usize]));
                }
            }
            (next, index) = ((next + count) << 1, index + count);
        }
        Some(code)
    }
}

/// Bits ab dem höchsten jedes Bytes, bis zur nächsten Marke
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    store: u64,
    count: u32,
    /// So viele Bits hinter dem Ende wurden erfunden.
    beyond: u32,
}
impl<'a> Bits<'a> {
    fn new(data: &'a [u8], at: usize) -> Self {
        Bits { data, at, store: 0, count: 0, beyond: 0 }
    }
    #[inline]
    fn fill(&mut self) {
        if self.count >= 32 {
            return;
        }
        // Meist steht in den nächsten acht Bytes kein 0xff, dann geht es am Stück.
        if let Some(next) = self.data.get(self.at..).and_then(|rest| rest.first_chunk()) {
            let next = u64::from_be_bytes(*next);
            if (!next).wrapping_sub(0x0101_0101_0101_0101) & next & 0x8080_8080_8080_8080 == 0 {
                let bytes = (56 - self.count) / 8;
                self.store = self.store << (8 * bytes) | next >> (64 - 8 * bytes);
                self.count += 8 * bytes;
                self.at += bytes as usize;
                return;
            }
        }
        self.fill_slowly();
    }
    fn fill_slowly(&mut self) {
        while self.count <= 48 {
            let byte = match (self.data.get(self.at), self.data.get(self.at + 1)) {
                (Some(0xff), Some(0)) => {
                    self.at += 2;
                    0xff
                }
                (Some(0xff), _) | (None, _) => {
                    self.beyond += 8;
                    0
                }
                (Some(&byte), _) => {
                    self.at += 1;
                    byte
                }
            };
            self.store = self.store << 8 | u64::from(byte);
            self.count += 8;
        }
    }
    /// Wurden mehr Bits gelesen, als da waren?
    fn is_over(&self) -> bool {
        self.beyond > self.count
    }
    /// Höchstens 16
    #[inline]
    fn take(&mut self, count: u32) -> i32 {
        self.fill();
        self.count -= count;
        (self.store >> self.count & ((1 << count) - 1)) as i32
    }
    #[inline]
    fn symbol(&mut self, code: &Code) -> Option<u8> {
        self.fill();
        let next = (self.store >> (self.count - 16) & 0xffff) as u32;
        let &(length, symbol) = code.fast.get((next >> (16 - LOOK)) as usize)?;
        if length > 0 {
            self.count -= u32::from(length);
            return Some(symbol);
        }
        self.long_symbol(code, next)
    }
    fn long_symbol(&mut self, code: &Code, next: u32) -> Option<u8> {
        for length in LOOK + 1..=16 {
            let (first, count, index) = code.lines[length];
            let value = next >> (16 - length);
            if value.checked_sub(first).is_some_and(|i| i < count) {
                self.count -= length as u32;
                return code.symbols.get((index + value - first) as usize).copied();
            }
        }
        None
    }
    /// Zahl mit so vielen Bits. Steht vorn eine 0, ist sie negativ.
    #[inline]
    fn number(&mut self, size: u32) -> i32 {
        if size == 0 {
            return 0;
        }
        let value = self.take(size);
        if value < 1 << (size - 1) { value - (1 << size) + 1 } else { value }
    }
    /// Zur nächsten Marke für einen Neubeginn
    fn restart(&mut self) -> Option<()> {
        // Alles bis zur Marke ist gelesen oder Füllung.
        let mut at = self.at;
        while !(self.data.get(at)? == &0xff && matches!(self.data.get(at + 1)?, 0xd0..=0xd7)) {
            at += 1;
        }
        *self = Bits::new(self.data, at + 2);
        Some(())
    }
}

struct Part {
    number: u8,
    /// Anteil waagerecht und senkrecht
    across: u32,
    down: u32,
    table: usize,
    /// Echte Größe in Punkten und Blöcken und gespeicherte Blöcke je Zeile, aufgerundet auf ganze Gruppen
    size: (u32, u32),
    blocks: (usize, usize),
    stride: usize,
    lines: usize,
    /// So viele Punkte breit und hoch wird ein Block: 8, 4, 2 oder 1
    side: usize,
    /// Alle Werte, wenn sie erst am Ende feststehen. Sonst gleich die Punkte
    values: Vec<i16>,
    plane: Vec<u8>,
}
/// Leerer Platz, `None`, wenn der Speicher nicht reicht
fn space<T: Clone + Default>(count: usize) -> Option<Vec<T>> {
    let mut all = Vec::new();
    all.try_reserve_exact(count).ok()?;
    all.resize(count, T::default());
    Some(all)
}
/// Ein Durchgang: welche Werte und wie viele ihrer Bits
struct Scan {
    from: usize,
    to: usize,
    before: u32,
    shift: u32,
}

fn short(value: i32) -> i16 {
    value.clamp(i16::MIN.into(), i16::MAX.into()) as i16
}
/// Ein Block eines gewöhnlichen Bilds. Liefert, ob er mehr als eine einzige Farbe enthält.
#[inline]
fn plain_block(bits: &mut Bits, values: &mut [i16; 64], first: &Code, rest: &Code, last: &mut i32) -> Option<bool> {
    let size = bits.symbol(first)?;
    if size > 15 {
        return None;
    }
    *last = last.wrapping_add(bits.number(size.into())).clamp(-65536, 65535);
    values[0] = short(*last);
    let (mut at, mut some) = (1, false);
    while at < 64 {
        let symbol = bits.symbol(rest)?;
        let (zeros, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
        if size == 0 {
            if zeros < 15 {
                break;
            }
            at += 16;
            continue;
        }
        at += zeros;
        values[usize::from(*ORDER.get(at)?)] = bits.number(size) as i16;
        (at, some) = (at + 1, true);
    }
    Some(some)
}
/// Ein Block eines stufenweisen Bilds. `ending` zählt Blöcke, in denen nichts mehr kommt.
fn block(bits: &mut Bits, values: &mut [i16], scan: &Scan, codes: (Option<&Code>, Option<&Code>), last: &mut i32, ending: &mut u32) -> Option<()> {
    let mut at = scan.from;
    if at == 0 {
        if scan.before == 0 {
            let size = bits.symbol(codes.0?)?;
            if size > 15 {
                return None;
            }
            *last = last.wrapping_add(bits.number(size.into())).clamp(-65536, 65535);
            values[0] = short(*last << scan.shift);
        } else if bits.take(1) != 0 {
            values[0] |= 1 << scan.shift;
        }
        at = 1;
    }
    if at > scan.to {
        return Some(());
    }
    let code = codes.1?;
    if scan.before == 0 {
        if *ending > 0 {
            *ending -= 1;
            return Some(());
        }
        while at <= scan.to {
            let symbol = bits.symbol(code)?;
            let (zeros, size) = (usize::from(symbol >> 4), u32::from(symbol & 15));
            if size == 0 {
                if zeros == 15 {
                    at += 16;
                    continue;
                }
                *ending = (1 << zeros) - 1 + bits.take(zeros as u32) as u32;
                break;
            }
            at += zeros;
            if at > scan.to {
                return None;
            }
            values[usize::from(ORDER[at])] = short(bits.number(size) << scan.shift);
            at += 1;
        }
        return Some(());
    }
    // Ein weiteres Bit für alles, was schon da ist, dazwischen neue Werte
    let bit = 1i16 << scan.shift;
    let refine = |bits: &mut Bits, value: &mut i16| {
        if bits.take(1) != 0 && *value & bit == 0 {
            *value = value.saturating_add(if *value > 0 { bit } else { -bit });
        }
    };
    if *ending == 0 {
        while at <= scan.to {
            let symbol = bits.symbol(code)?;
            let (mut zeros, size) = (u32::from(symbol >> 4), symbol & 15);
            let mut new = 0;
            match size {
                0 if zeros < 15 => {
                    *ending = (1 << zeros) + bits.take(zeros) as u32;
                    break;
                }
                0 => {}
                1 => new = if bits.take(1) != 0 { bit } else { -bit },
                _ => return None,
            }
            while at <= scan.to {
                let value = &mut values[usize::from(ORDER[at])];
                at += 1;
                if *value != 0 {
                    refine(bits, value);
                } else if zeros == 0 {
                    *value = new;
                    break;
                } else {
                    zeros -= 1;
                }
            }
        }
    }
    if *ending > 0 {
        for &place in ORDER.iter().take(scan.to + 1).skip(at) {
            let value = &mut values[usize::from(place)];
            if *value != 0 {
                refine(bits, value);
            }
        }
        *ending -= 1;
    }
    Some(())
}

/// Umkehrung der Kosinustransformation für acht Werte, nach Loeffler, Ligtenberg und Moschytz, mit 13 Bits hinter dem Komma
fn eight(v: [i64; 8], shift: u32) -> [i64; 8] {
    let z = (v[2] + v[6]) * 4433;
    let (t2, t3) = (z - v[6] * 15137, z + v[2] * 6270);
    let (t0, t1) = ((v[0] + v[4]) << 13, (v[0] - v[4]) << 13);
    let even = [t0 + t3, t1 + t2, t1 - t2, t0 - t3];
    let [a, b, c, d] = [v[7], v[5], v[3], v[1]];
    let (z1, z2, z3, z4) = (a + d, b + c, a + c, b + d);
    let z5 = (z3 + z4) * 9633;
    let (z1, z2, z3, z4) = (-z1 * 7373, -z2 * 20995, z5 - z3 * 16069, z5 - z4 * 3196);
    let odd = [d * 12299 + z1 + z4, c * 25172 + z2 + z3, b * 16819 + z2 + z4, a * 2446 + z1 + z3];
    let half = 1 << (shift - 1);
    core::array::from_fn(|i| (if i < 4 { even[i] + odd[i] } else { even[7 - i] - odd[7 - i] } + half) >> shift)
}
fn pixels(values: &[i16], table: &[u16; 64], target: &mut [u8], stride: usize) {
    if values[1..].iter().all(|&value| value == 0) {
        let level = ((i64::from(values[0]) * i64::from(table[0]) + 4 >> 3) + 128).clamp(0, 255) as u8;
        (0..8).for_each(|y| target[y * stride..][..8].fill(level));
        return;
    }
    let mut half = [[0i64; 8]; 8];
    for (x, column) in half.iter_mut().enumerate() {
        *column = eight(core::array::from_fn(|y| i64::from(values[8 * y + x]) * i64::from(table[8 * y + x])), 11);
    }
    for y in 0..8 {
        let row = eight(core::array::from_fn(|x| half[x][y]), 18);
        target[y * stride..][..8].iter_mut().zip(row).for_each(|(to, value)| *to = (value + 128).clamp(0, 255) as u8);
    }
}

/// Dasselbe für nur vier oder zwei Werte. Sie sind klein genug für 32 Bits.
fn four(v: [i32; 4], shift: u32) -> [i32; 4] {
    let (t0, t1) = ((v[0] + v[2]) << 13, (v[0] - v[2]) << 13);
    let (o0, o1) = (v[1] * 10703 + v[3] * 4433, v[1] * 4433 - v[3] * 10703);
    [t0 + o0, t1 + o1, t1 - o1, t0 - o0].map(|value| value + (1 << (shift - 1)) >> shift)
}
/// Ein Block, `side` Punkte breit und hoch. Aus den niedrigen Frequenzen allein entsteht dasselbe Bild kleiner.
fn small_pixels(values: &[i16; 64], table: &[u16; 64], target: &mut [u8], stride: usize, side: usize) {
    // In einem heilen Bild ist kein Wert auch nur annähernd so groß.
    let value = |at: usize| (i32::from(values[at]) * i32::from(table[at])).clamp(-16384, 16383);
    let level = |value: i32| (value + 128).clamp(0, 255) as u8;
    match side {
        1 => target[0] = level(value(0) + 4 >> 3),
        2 => {
            let (a, b, c, d) = (value(0) + 4, value(1), value(8), value(9));
            target[..2].copy_from_slice(&[a + b + c + d, a - b + c - d].map(|value| level(value >> 3)));
            target[stride..][..2].copy_from_slice(&[a + b - c - d, a - b - c + d].map(|value| level(value >> 3)));
        }
        _ => {
            // Begrenzt, damit auch der zweite Schritt in 32 Bits passt.
            let half: [[i32; 4]; 4] = core::array::from_fn(|x| four(core::array::from_fn(|y| value(8 * y + x)), 11).map(|value| value.clamp(-32768, 32767)));
            for y in 0..4 {
                let row = four(core::array::from_fn(|x| half[x][y]), 18);
                target[y * stride..][..4].copy_from_slice(&row.map(level));
            }
        }
    }
}

/// Lage des Bilds aus den Angaben der Kamera (Exif), 1 bis 8
pub fn orientation(data: &[u8]) -> Option<u16> {
    let data = data.strip_prefix(b"Exif\0\0")?;
    let little = data.starts_with(b"II");
    let short = |at: usize| data.get(at..at + 2).map(|b| if little { u16::from_le_bytes([b[0], b[1]]) } else { u16::from_be_bytes([b[0], b[1]]) });
    let start = data.get(4..8)?.try_into().map(|b| if little { u32::from_le_bytes(b) } else { u32::from_be_bytes(b) }).ok()? as usize;
    if start > data.len() {
        return None;
    }
    (0..usize::from(short(start)?)).map(|i| start + 2 + 12 * i).find(|&at| short(at) == Some(0x112)).and_then(|at| short(at + 8))
        .filter(|value| (1..=8).contains(value))
}
/// Richtet ein Bild nach der Angabe der Kamera auf, 1 bis 8 wie in EXIF.
pub fn turned(picture: Picture, how: u16) -> Option<Picture> {
    let (width, height) = (picture.width as usize, picture.height as usize);
    if how == 1 {
        return Some(picture);
    }
    // Ab 5 liegt es auf der Seite.
    let (new_width, new_height) = if how >= 5 { (height, width) } else { (width, height) };
    let mut pixels = Vec::new();
    pixels.try_reserve_exact(width * height).ok()?;
    for y in 0..new_height {
        pixels.extend((0..new_width).map(|x| {
            let (right, below) = (width - 1, height - 1);
            let (x, y) = match how {
                2 => (right - x, y),
                3 => (right - x, below - y),
                4 => (x, below - y),
                5 => (y, x),
                6 => (y, below - x),
                7 => (right - y, below - x),
                _ => (right - y, x),
            };
            picture.pixels[y * width + x]
        }));
    }
    Some(Picture { width: new_width as i32, height: new_height as i32, pixels })
}

pub fn is_jpeg(data: &[u8]) -> bool {
    data.starts_with(&[0xff, 0xd8, 0xff])
}
/// Höchstens so breit und so hoch
pub fn read_up_to(data: &[u8], most: u32) -> Option<Picture> {
    read(data, most, None).map(|found| found.0)
}
/// Dasselbe, aber gleich auf die Hälfte, ein Viertel oder ein Achtel verkleinert, solange die längere Seite mindestens `least` behält.
/// Das geht viel schneller als erst ganz entpacken. Ist das Bild kleiner als `least`, bleibt es, wie es ist. Dazu kommt die wahre Größe.
pub fn read_at_least(data: &[u8], most: u32, least: u32) -> Option<(Picture, (u32, u32))> {
    read(data, most, Some(least))
}
/// Für Bilder in Dokumenten: liegt so, wie es gespeichert ist. Mit vier Farben (`true`) steht in jedem Punkt 0xCCMMYYKK, so wie die Datei
/// sie nennt. Oft ist dort 0 die volle Farbe.
pub fn read_plain(data: &[u8], most: u32) -> Option<(Picture, bool)> {
    let mut four = false;
    let picture = read_as(data, most, None, Some(&mut four))?.0;
    Some((picture, four))
}
/// `least`: Es darf kleiner werden, aber nicht kleiner als das.
fn read(data: &[u8], most: u32, least: Option<u32>) -> Option<(Picture, (u32, u32))> {
    read_as(data, most, least, None)
}
fn read_as(data: &[u8], most: u32, least: Option<u32>, mut four: Option<&mut bool>) -> Option<(Picture, (u32, u32))> {
    if !is_jpeg(data) {
        return None;
    }
    let mut tables = [[1u16; 64]; 4];
    let mut codes: [[Option<Code>; 4]; 2] = Default::default();
    let (mut parts, mut size, mut progressive): (Vec<Part>, _, _) = (Vec::new(), (0u32, 0u32), false);
    let mut side = 8;
    let (mut every, mut turn, mut plain_colors, mut mixed, mut scans, mut at) = (0u32, 1, false, false, 0, 2);
    loop {
        // Vor einer Marke darf Füllung stehen.
        while data.get(at)? != &0xff || matches!(data.get(at + 1)?, 0 | 0xff) {
            at += 1;
        }
        let kind = data[at + 1];
        at += 2;
        match kind {
            0xd9 => break,
            0x01 | 0xd0..=0xd8 => continue,
            _ => {}
        }
        let length = usize::from(u16::from_be_bytes(data.get(at..at + 2)?.try_into().ok()?));
        let mut body = data.get(at + 2..at + length)?;
        at += length;
        match kind {
            0xdb => while let Some((&head, rest)) = body.split_first() {
                let table = tables.get_mut(usize::from(head & 15))?;
                let wide = usize::from(head >> 4 != 0);
                let bytes = rest.get(..64 << wide)?;
                for (i, &place) in ORDER.iter().enumerate() {
                    table[usize::from(place)] = if wide == 1 { u16::from_be_bytes([bytes[2 * i], bytes[2 * i + 1]]) } else { bytes[i].into() };
                }
                body = &rest[64 << wide..];
            },
            0xc4 => while let Some((&head, rest)) = body.split_first() {
                let counts = rest.get(..16)?;
                let count = counts.iter().map(|&count| usize::from(count)).sum::<usize>();
                *codes.get_mut(usize::from(head >> 4))?.get_mut(usize::from(head & 15))? = Some(Code::new(counts, rest.get(16..16 + count)?)?);
                body = &rest[16 + count..];
            },
            0xdd => every = u16::from_be_bytes(body.get(..2)?.try_into().ok()?).into(),
            0xe1 => turn = orientation(body).unwrap_or(turn),
            // Adobe: Die Farben sind schon rot, grün und blau.
            0xee if body.starts_with(b"Adobe") => (plain_colors, mixed) = (body.get(11) == Some(&0), body.get(11) == Some(&2)),
            0xc0..=0xc2 => {
                let &[8, h1, h2, w1, w2, count] = body.get(..6)? else { return None };
                size = (u16::from_be_bytes([w1, w2]).into(), u16::from_be_bytes([h1, h2]).into());
                if !parts.is_empty() || size.0 == 0 || size.1 == 0 || size.0.max(size.1) > most || !(matches!(count, 1 | 3) || count == 4 && four.is_some()) {
                    return None;
                }
                progressive = kind == 0xc2;
                for part in body.get(6..6 + 3 * usize::from(count))?.chunks(3) {
                    // Ist nur eine Farbe da, zählt ihr Anteil nicht.
                    let (across, down) = if count == 1 { (1, 1) } else { (u32::from(part[1] >> 4), u32::from(part[1] & 15)) };
                    if !(1..=4).contains(&across) || !(1..=4).contains(&down) || part[2] > 3 {
                        return None;
                    }
                    parts.push(Part { number: part[0], across, down, table: part[2].into(), size: (0, 0), blocks: (0, 0), stride: 0, lines: 0, side: 8, values: Vec::new(), plane: Vec::new() });
                }
                if let Some(least) = least {
                    side = [1, 2, 4].into_iter().find(|&side| smaller(size.0.max(size.1), side) >= least).unwrap_or(8);
                }
                let most = parts.iter().fold((1, 1), |most, part| (part.across.max(most.0), part.down.max(most.1)));
                for part in &mut parts {
                    // Farben sind oft nur halb so fein gespeichert. Dann verkleinert man sie weniger und muss sie nicht wieder strecken.
                    part.side = side;
                    while part.side < 8 && 2 * part.side as u32 * part.across <= side as u32 * most.0 && 2 * part.side as u32 * part.down <= side as u32 * most.1 {
                        part.side *= 2;
                    }
                    part.size = ((size.0 * part.across).div_ceil(most.0), (size.1 * part.down).div_ceil(most.1));
                    part.blocks = (part.size.0.div_ceil(8) as usize, part.size.1.div_ceil(8) as usize);
                    part.stride = (size.0.div_ceil(8 * most.0) * part.across) as usize;
                    part.lines = (size.1.div_ceil(8 * most.1) * part.down) as usize;
                    // Steht jeder Block gleich fest, werden sofort Punkte daraus. Das spart Zeit und viel Speicher.
                    if least.is_some() && !progressive {
                        part.plane = space(part.side * part.side * part.stride * part.lines)?;
                        // Fehlt in einer kaputten Datei eine Farbe, bleibt sie neutral.
                        part.plane.fill(128);
                    } else {
                        part.values = space(64 * part.stride * part.lines)?;
                    }
                }
            }
            0xc3 | 0xc5..=0xcf => return None,
            0xda => {
                scans += 1;
                if parts.is_empty() || scans > MOST_SCANS {
                    return None;
                }
                let count = usize::from(*body.first()?);
                let (list, rest) = (body.get(1..1 + 2 * count)?, body.get(1 + 2 * count..4 + 2 * count)?);
                let scan = match progressive {
                    true => Scan { from: rest[0].into(), to: rest[1].into(), before: (rest[2] >> 4).into(), shift: (rest[2] & 15).into() },
                    false => Scan { from: 0, to: 63, before: 0, shift: 0 },
                };
                if scan.from > scan.to || scan.to > 63 || scan.shift > 13 || progressive && scan.from == 0 && scan.to != 0 || scan.from > 0 && count != 1 {
                    return None;
                }
                let mut chosen: Vec<Chosen> = Vec::new();
                for pair in list.chunks(2) {
                    let place = parts.iter().position(|part| part.number == pair[0])?;
                    if chosen.iter().any(|&(other, ..)| other == place) {
                        return None;
                    }
                    chosen.push((place, codes[0].get(usize::from(pair[1] >> 4))?.as_ref(), codes[1].get(usize::from(pair[1] & 15))?.as_ref(), 0i32));
                }
                // Wird aus einem Block ein Punkt, zählt nur sein Mittelwert. Sonst sind auch die hohen Frequenzen zu lesen: Spätere Durchgänge
                // verfeinern, was da ist, und kämen ohne sie aus dem Takt.
                if scan.from > 0 && chosen.iter().all(|one| parts[one.0].side == 1) {
                    continue;
                }
                at = read_scan(data, at, &mut parts, (!progressive).then_some(&tables), &scan, &mut chosen, every)?;
            }
            _ => {}
        }
    }
    if scans == 0 {
        return None;
    }
    if let Some(four) = &mut four {
        (**four, turn) = (parts.len() == 4, 1);
        plain_colors |= parts.len() == 4 && !mixed;
    }
    let picture = turned(colors(&mut parts, &tables, size, side, plain_colors)?, turn)?;
    Some((picture, if turn >= 5 { (size.1, size.0) } else { size }))
}
/// Eine Länge, wenn aus acht Punkten `side` werden
fn smaller(length: u32, side: usize) -> u32 {
    (length * side as u32).div_ceil(8)
}
type Chosen<'a> = (usize, Option<&'a Code>, Option<&'a Code>, i32);
/// Liefert die Stelle dahinter.
/// `tables` gibt es bei gewöhnlichen Bildern, dort steht jeder Block gleich fest.
fn read_scan(data: &[u8], at: usize, parts: &mut [Part], tables: Option<&[[u16; 64]; 4]>, scan: &Scan, chosen: &mut [Chosen], every: u32) -> Option<usize> {
    let mut bits = Bits::new(data, at);
    let mut ending = 0;
    let single = chosen.len() == 1;
    let first = &parts[chosen.first()?.0];
    // Allein stehen die Blöcke der Reihe nach, sonst in Gruppen aus allen Farben.
    let (across, down) = if single { first.blocks } else { (first.stride / first.across as usize, first.lines / first.down as usize) };
    for group in 0..across * down {
        if every != 0 && group != 0 && group % every as usize == 0 {
            bits.restart()?;
            chosen.iter_mut().for_each(|one| one.3 = 0);
            ending = 0;
        }
        let (x, y) = (group % across, group / across);
        for (place, dc, ac, last) in chosen.iter_mut() {
            let part = &mut parts[*place];
            let (wide, high) = if single { (1, 1) } else { (part.across as usize, part.down as usize) };
            for i in 0..wide * high {
                let (column, line) = (x * wide + i % wide, y * high + i / wide);
                let start = 64 * (line * part.stride + column);
                match tables {
                    None => block(&mut bits, &mut part.values[start..start + 64], scan, (*dc, *ac), last, &mut ending)?,
                    Some(_) if part.plane.is_empty() => {
                        plain_block(&mut bits, part.values[start..].first_chunk_mut()?, (*dc)?, (*ac)?, last)?;
                    }
                    Some(tables) => {
                        let mut values = [0; 64];
                        let some = plain_block(&mut bits, &mut values, (*dc)?, (*ac)?, last)?;
                        let stride = part.side * part.stride;
                        put(&values, some, &tables[part.table], &mut part.plane[part.side * (line * stride + column)..], stride, part.side);
                    }
                }
            }
        }
        // Abgeschnitten
        if bits.is_over() {
            return None;
        }
    }
    Some(bits.at)
}
/// `some`: Der Block enthält mehr als eine einzige Farbe.
fn put(values: &[i16; 64], some: bool, table: &[u16; 64], target: &mut [u8], stride: usize, side: usize) {
    if side == 8 {
        pixels(values, table, target, stride);
    } else if some {
        small_pixels(values, table, target, stride, side);
    } else {
        let mut level = [0];
        small_pixels(values, table, &mut level, 0, 1);
        (0..side).for_each(|y| target[y * stride..][..side].fill(level[0]));
    }
}
/// Alle Farben zusammen. `side`: So viele Punkte werden aus acht.
fn colors(parts: &mut [Part], tables: &[[u16; 64]; 4], size: (u32, u32), side: usize, plain: bool) -> Option<Picture> {
    let (width, height) = (smaller(size.0, side), smaller(size.1, side));
    let most = parts.iter().fold((1, 1), |most, part| (part.across.max(most.0), part.down.max(most.1)));
    let mut planes = Vec::new();
    for part in parts.iter_mut() {
        let (values, mut plane) = (core::mem::take(&mut part.values), core::mem::take(&mut part.plane));
        let stride = part.side * part.stride;
        if plane.is_empty() {
            plane = space(part.side * part.side * part.stride * part.lines)?;
            for (i, block) in values.as_chunks().0.iter().enumerate() {
                put(block, true, &tables[part.table], &mut plane[part.side * (i / part.stride * stride + i % part.stride)..], stride, part.side);
            }
        }
        // Zu jedem Punkt zwei Nachbarn und wie weit er vom ersten weg ist, in 1/256
        let places = |count: u32, share: u32, most: u32, size: u32| -> Vec<(usize, usize, u32)> {
            let size = smaller(size, part.side);
            (0..count).map(|i| {
                let at = ((2 * i + 1) * share * part.side as u32 * 128 / (most * side as u32)).saturating_sub(128);
                let first = (at / 256).min(size - 1);
                (first as usize, (first + 1).min(size - 1) as usize, at % 256)
            }).collect()
        };
        let across = places(width, part.across, most.0, part.size.0);
        // Gehört zu jedem Punkt genau einer, gibt es waagerecht nichts zu mischen.
        let straight = across.iter().enumerate().all(|(x, &(left, _, aside))| left == x && aside == 0);
        planes.push((plane, stride, across, straight, places(height, part.down, most.1, part.size.1)));
    }
    let mut result = Vec::new();
    result.try_reserve_exact(width as usize * height as usize).ok()?;
    let mut lines = vec![vec![0u8; width as usize]; planes.len()];
    for y in 0..height as usize {
        for (line, (plane, stride, across, straight, down)) in lines.iter_mut().zip(&planes) {
            let (upper, lower, far) = down[y];
            let (upper, lower) = (&plane[upper * stride..][..*stride], &plane[lower * stride..][..*stride]);
            if *straight && far == 0 {
                line.copy_from_slice(&upper[..width as usize]);
                continue;
            }
            for (to, &(left, right, aside)) in line.iter_mut().zip(across) {
                *to = if far | aside == 0 { upper[left] } else {
                    let mix = |line: &[u8]| u32::from(line[left]) * (256 - aside) + u32::from(line[right]) * aside;
                    (mix(upper) * (256 - far) + mix(lower) * far + (1 << 15) >> 16) as u8
                };
            }
        }
        let color = |[red, green, blue]: [i32; 3]| {
            let [red, green, blue] = [red, green, blue].map(|value| value.clamp(0, 255) as u32);
            0xff00_0000 | red << 16 | green << 8 | blue
        };
        match &lines[..] {
            [first, second, third] => result.extend(first.iter().zip(second).zip(third).map(|((&first, &second), &third)| {
                let [first, second, third] = [first, second, third].map(i32::from);
                if plain {
                    return color([first, second, third]);
                }
                let (blue, red, half) = (second - 128, third - 128, 1 << 15);
                color([first + (red * 91881 + half >> 16), first - (blue * 22554 + red * 46802 + half >> 16), first + (blue * 116130 + half >> 16)])
            })),
            [first, second, third, fourth] => result.extend((0..first.len()).map(|x| {
                let [a, b, c] = [first[x], second[x], third[x]].map(i32::from);
                let mixed = if plain { color([a, b, c]) } else {
                    let (blue, red) = (b - 128, c - 128);
                    !color([a + (red * 91881 + (1 << 15) >> 16), a - (blue * 22554 + red * 46802 + (1 << 15) >> 16), a + (blue * 116130 + (1 << 15) >> 16)])
                };
                mixed << 8 | u32::from(fourth[x])
            })),
            _ => result.extend(lines[0].iter().map(|&grey| color([grey.into(); 3]))),
        }
    }
    Some(Picture { width: width as i32, height: height as i32, pixels: result })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Alle zeigen dasselbe: 40 x 24, rot nach rechts, grün nach unten, blau fest. `gedreht` liegt auf der Seite und sagt es.
    const FILES: [(&str, &[u8]); 5] = [("einfach", include_bytes!("../pruefbilder/einfach.jpg")), ("fein", include_bytes!("../pruefbilder/fein.jpg")),
        ("stufen", include_bytes!("../pruefbilder/stufen.jpg")), ("neubeginn", include_bytes!("../pruefbilder/neubeginn.jpg")),
        ("gedreht", include_bytes!("../pruefbilder/gedreht.jpg"))];

    #[test]
    fn kinds() {
        for (name, file) in FILES {
            let picture = read_up_to(file, 100).unwrap();
            assert_eq!((picture.width, picture.height), (40, 24), "{name}");
            for (i, pixel) in picture.pixels.iter().enumerate() {
                let wanted = [6 * (i as i32 % 40), 10 * (i as i32 / 40), 120];
                let found = [pixel >> 16 & 255, pixel >> 8 & 255, pixel & 255].map(|c| c as i32);
                assert!(wanted.iter().zip(found).all(|(a, b)| (a - b).abs() <= 14), "{name} {i}: {wanted:?} {found:?}");
            }
            assert!(read_up_to(file, 39).is_none() && read_at_least(file, 39, 5).is_none());
        }
        let grey = read_up_to(include_bytes!("../pruefbilder/grau.jpg"), 100).unwrap();
        assert!(grey.pixels.iter().enumerate().all(|(i, pixel)| (6 * (i as i32 % 40) - (pixel & 255) as i32).abs() < 6 && pixel >> 16 & 255 == pixel & 255));
    }
    /// Fotoähnlich mit Kanten und Rauschen, 203 x 149: Farben halb so fein, nur waagerecht halb so fein, stufenweise und auf der Seite liegend
    const DETAILED: [(&str, &[u8]); 4] = [("bunt", include_bytes!("../pruefbilder/bunt.jpg")), ("bunt-breit", include_bytes!("../pruefbilder/bunt-breit.jpg")),
        ("bunt-stufen", include_bytes!("../pruefbilder/bunt-stufen.jpg")), ("bunt-gedreht", include_bytes!("../pruefbilder/bunt-gedreht.jpg"))];

    #[test]
    fn smaller_sizes() {
        for (name, file) in FILES.into_iter().chain(DETAILED) {
            let full = read_up_to(file, 300).unwrap();
            let long = full.width.max(full.height) as u32;
            for least in 0..=long + 1 {
                let (picture, real) = read_at_least(file, 300, least).unwrap();
                assert_eq!(real, (full.width as u32, full.height as u32), "{name}");
                let side = [1, 2, 4].into_iter().find(|&side| smaller(long, side) >= least).unwrap_or(8);
                assert_eq!((picture.width as u32, picture.height as u32), (smaller(real.0, side), smaller(real.1, side)), "{name} {least}");
                assert!(picture.pixels.len() as i32 == picture.width * picture.height);
            }
        }
        // Ist nichts zu verkleinern, kommt Punkt für Punkt dasselbe heraus.
        for (name, file) in FILES.into_iter().chain(DETAILED) {
            assert!(read_at_least(file, 300, 300).unwrap().0.pixels == read_up_to(file, 300).unwrap().pixels, "{name}");
        }
    }
    /// Gleich verkleinert sieht es aus wie erst entpackt und dann verkleinert: Jeder Punkt ist das Mittel der Punkte, für die er steht.
    /// Ein glatter Verlauf zeigt falsches Runden und Farben, die nicht zur Helligkeit passen, eine harte Kante jedes Verrutschen.
    #[test]
    fn smaller_looks_the_same() {
        // Bei Einzelheiten bleibt ein Unterschied: Hier fallen die feinen Muster weg, statt gemittelt zu werden. Und satte Farben werden in
        // voller Größe Punkt für Punkt bei 0 und 255 abgeschnitten, das verschiebt ihr Mittel um etwa einen halben Wert.
        // libjpeg weicht bei denselben Dateien genauso weit ab, am meisten bei den halb so breiten Farben auf ein Achtel: 6,2 Werte.
        let smooth = [("Verlauf", &include_bytes!("../pruefbilder/verlauf.jpg")[..], 100, 25), ("Kante", include_bytes!("../pruefbilder/kante.jpg"), 100, 25)];
        for (name, file, most, most_drift) in smooth.into_iter().chain(DETAILED.map(|(name, file)| (name, file, 700, 100))) {
            // Liegt es auf der Seite, wird es zum Vergleichen hingelegt: Aufgerichtet begännen die Blöcke an der anderen Kante.
            let (turned_file, mut file) = (file, file.to_vec());
            const SIDEWAYS: [u8; 10] = [1, 0x12, 0, 3, 0, 0, 0, 1, 0, 6];
            let lies = file.windows(10).position(|part| part == SIDEWAYS);
            if let Some(at) = lies {
                file[at + 9] = 1;
            }
            assert!(lies.is_some() == (name == "bunt-gedreht"));
            let file = &file[..];
            let full = read_up_to(file, 300).unwrap();
            for side in [4, 2, 1] {
                let least = smaller(full.width.max(full.height) as u32, side);
                let small = read_at_least(file, 300, least).unwrap().0;
                if lies.is_some() {
                    let small = Picture { width: small.width, height: small.height, pixels: small.pixels.clone() };
                    assert!(turned(small, 6).unwrap().pixels == read_at_least(turned_file, 300, least).unwrap().0.pixels, "{name} {side}/8");
                }
                let step = 8 / side as i32;
                let (mut away, mut drift) = ([0; 3], [0; 3]);
                for (i, &pixel) in small.pixels.iter().enumerate() {
                    let (x, y) = (i as i32 % small.width * step, i as i32 / small.width * step);
                    let (right, below) = ((x + step).min(full.width), (y + step).min(full.height));
                    for (part, shift) in [16, 8, 0].into_iter().enumerate() {
                        let sum: i32 = (y..below).flat_map(|y| (x..right).map(move |x| (x, y))).map(|(x, y)| (full.pixels[(y * full.width + x) as usize] >> shift & 255) as i32).sum();
                        let one = (pixel >> shift & 255) as i32 * 100 - sum * 100 / ((right - x) * (below - y));
                        away[part] += one.abs();
                        drift[part] += one;
                    }
                }
                let count = small.pixels.len() as i32;
                let (away, drift) = (away.map(|sum| sum / count), drift.map(|sum| sum / count));
                assert!(away.iter().all(|&away| away < most), "{name} {side}/8: im Mittel {away:?} Hundertstel daneben");
                assert!(drift.iter().all(|drift| drift.abs() < most_drift), "{name} {side}/8: im Ganzen {drift:?} Hundertstel heller");
            }
        }
    }
    #[test]
    fn broken() {
        let mut random = 1u32;
        let mut next = |most: usize| {
            random = random.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (random >> 8) as usize % most
        };
        for (_, file) in FILES {
            for end in 0..file.len() - 40 {
                assert!(read_up_to(&file[..end], 100).is_none() && read_at_least(&file[..end], 100, 10).is_none(), "{end}");
            }
            for _ in 0..3000 {
                let mut file = file.to_vec();
                for _ in 0..1 + next(6) {
                    let at = next(file.len());
                    file[at] = next(256) as u8;
                }
                read_up_to(&file, 512);
                [1, 60, 120, 300].into_iter().for_each(|least| {
                    read_at_least(&file, 512, least);
                });
            }
        }
    }
}
