// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufgezeichnete Bilder: EMF und das alte WMF. Eine Zeichenfläche mit `Record` schreibt jeden Aufruf als Satz mit. Die Nummern
//! sind überall die der EMF, für WMF übersetzt `old`. `player` spielt beide wieder ab.
use crate::{bitmap::Source, space::{round, Change}, *};
use grafik::Point;
use nt::Word;

/// Nur für WMF: Zeichenabstand und Blocksatz. In einer EMF steckt beides schon in den Abständen des Texts.
pub const EXTRA: u32 = 1001;
pub const JUSTIFY: u32 = 1002;
/// Ebenso das Verschieben, dort steht nur die neue Lage.
pub const MOVE_WINDOW: u32 = 1003;
pub const MOVE_VIEW: u32 = 1004;
const STOCK_BIT: u32 = 0x8000_0000;

pub struct Record {
    old: bool,
    /// Kopf und Schluss kommen erst am Ende dazu.
    data: Vec<u8>,
    count: u32,
    /// Mitgeschriebene Objekte, bei einer EMF ist Platz 0 sie selbst.
    objects: Vec<u64>,
    /// So viele waren es höchstens auf einmal.
    most: usize,
    /// Längster Satz in Worten
    longest: usize,
    /// Was alles bemalt wurde, in Punkten
    reach: Rect,
    /// Rahmen in 1/100 mm, wenn das Programm ihn nennt
    frame: Option<[i32; 4]>,
    /// Beschreibung: zwei Texte und ein leerer
    text: Vec<u16>,
    path: Option<Vec<u16>>,
    quiet: bool,
}
impl Record {
    fn new(old: bool, path: Option<Vec<u16>>) -> Self {
        Record { old, data: Vec::new(), count: 0, objects: if old { Vec::new() } else { vec![u64::MAX] }, most: 0, longest: 0, reach: Rect::default(),
            frame: None, text: Vec::new(), path, quiet: false }
    }
    pub fn kind(&self) -> u32 {
        if self.old { 4 } else { 12 }
    }
    pub fn is_old(&self) -> bool {
        self.old
    }
    pub fn reach(&mut self, area: &Rect) {
        self.reach = self.reach.join(area);
    }
    /// Satz einer EMF
    fn put(&mut self, kind: u32, words: &[u32]) {
        if self.old || self.quiet || self.data.len() > 1 << 28 {
            return;
        }
        [kind, words.len() as u32 * 4 + 8].iter().chain(words).for_each(|word| self.data.extend(word.to_le_bytes()));
        self.count += 1;
    }
    /// Satz einer WMF
    fn put_old(&mut self, kind: u16, words: &[u16]) {
        if self.quiet || self.data.len() > 1 << 28 {
            return;
        }
        self.data.extend((words.len() as u32 + 3).to_le_bytes());
        self.data.extend(kind.to_le_bytes());
        words.iter().for_each(|word| self.data.extend(word.to_le_bytes()));
        (self.count, self.longest) = (self.count + 1, self.longest.max(words.len() + 3));
    }
    /// Platz für ein neues Objekt
    fn seat(&mut self, handle: u64) -> u32 {
        let free = self.objects.iter().position(|&object| object == 0).unwrap_or(self.objects.len());
        if free == self.objects.len() {
            self.objects.push(0);
        }
        self.objects[free] = handle;
        self.most = self.most.max(self.objects.len());
        free as u32
    }
    /// Die fertige EMF: Kopf, Sätze, Schluss
    fn finish(mut self, screen: [i32; 4]) -> Vec<u8> {
        for i in 1..self.objects.len() {
            if self.objects[i] != 0 {
                self.put(40, &[i as u32]);
            }
        }
        self.put(14, &[0, 16, 20]);
        let bounds = inclusive(&self.reach);
        let [width, height, across, down] = screen.map(i64::from);
        let hundredths = |value: i32, size: i64, by: i64| (i64::from(value) * size * 100 / by.max(1)) as i32;
        let frame = self.frame.unwrap_or([hundredths(bounds[0], across, width), hundredths(bounds[1], down, height),
            hundredths(bounds[2], across, width), hundredths(bounds[3], down, height)]);
        while self.text.len() % 2 != 0 {
            self.text.push(0);
        }
        let size = 108 + self.text.len() * 2;
        let letters = self.text.len() as u32;
        let head: Vec<u32> = [1, size as u32].into_iter().chain(bounds.map(|v| v as u32)).chain(frame.map(|v| v as u32))
            .chain([0x464d_4520, 0x1_0000, (size + self.data.len()) as u32, self.count + 1, self.objects.len() as u32, letters, if letters == 0 { 0 } else { 108 }, 0])
            .chain(screen.map(|v| v as u32)).chain([0, 0, 0, screen[2] as u32 * 1000, screen[3] as u32 * 1000]).collect();
        let mut all: Vec<u8> = head.iter().flat_map(|word| word.to_le_bytes()).collect();
        all.extend(self.text.iter().flat_map(|unit| unit.to_le_bytes()));
        all.append(&mut self.data);
        all
    }
    fn finish_old(mut self) -> Vec<u8> {
        self.put_old(0, &[]);
        let words = (self.data.len() / 2 + 9) as u32;
        let head = [1, 9, 0x300, words as u16, (words >> 16) as u16, self.most as u16, self.longest as u16, (self.longest >> 16) as u16, 0];
        let mut all: Vec<u8> = head.iter().flat_map(|word: &u16| word.to_le_bytes()).collect();
        all.append(&mut self.data);
        all
    }
}
/// Rechts und unten zählt der letzte Punkt mit, leer ist 0, 0, −1, −1.
fn inclusive(area: &Rect) -> [i32; 4] {
    if area.is_empty() { [0, 0, -1, -1] } else { [area.left, area.top, area.right - 1, area.bottom - 1] }
}
fn low_high(value: i32) -> [u16; 2] {
    [value as u16, (value >> 16) as u16]
}
fn words(values: &[i32]) -> Vec<u32> {
    values.iter().map(|&value| value as u32).collect()
}
fn bytes(data: &[u8]) -> Vec<u32> {
    data.chunks(4).map(|part| part.iter().rev().fold(0, |all, &byte| all << 8 | u32::from(byte)) ).collect()
}
fn pairs(data: &[u8]) -> Vec<u16> {
    data.chunks(2).map(|part| u16::from(part[0]) | u16::from(part.get(1).copied().unwrap_or(0)) << 8).collect()
}
/// Ein Bild als DIB: Kopf mit Farbtafel und die Punkte, die unterste Zeile zuerst
fn packed(size: (i32, i32), depth: u16, masks: bool, pixel: impl Fn(i32, i32) -> u32) -> (Vec<u8>, Vec<u8>) {
    let stride = (size.0 as usize * usize::from(depth)).div_ceil(32) * 4;
    let mut bits = vec![0u8; stride * size.1 as usize];
    for (x, y) in (0..size.1).flat_map(|y| (0..size.0).map(move |x| (x, y))) {
        let (row, x, color) = ((size.1 - 1 - y) as usize * stride, x as usize, pixel(x, y) & 0xff_ffff);
        match depth {
            1 => bits[row + x / 8] |= u8::from(color != 0) << (7 - x % 8),
            24 => bits[row + 3 * x..row + 3 * x + 3].copy_from_slice(&color.to_le_bytes()[..3]),
            _ => bits[row + 4 * x..row + 4 * x + 4].copy_from_slice(&color.to_le_bytes()),
        }
    }
    let kind = if masks { 3 } else { 0 };
    let image_size = if depth == 32 && !masks { 0 } else { bits.len() as u32 };
    let mut head: Vec<u32> = vec![40, size.0 as u32, size.1 as u32, 1 | u32::from(depth) << 16, kind, image_size, 0, 0, 0, 0];
    if masks {
        head.extend([0xff_0000, 0xff00, 0xff]);
    } else if depth == 1 {
        head.extend([0, 0xff_ffff]);
    }
    (head.iter().flat_map(|word| word.to_le_bytes()).collect(), bits)
}

/// Derselbe Satz in einer WMF: Nummer und Worte. `None`, wenn es ihn dort nicht gibt.
fn old(kind: u32, v: &[i32]) -> Option<(u16, Vec<u16>)> {
    let back = |v: &[i32]| v.iter().rev().map(|&value| value as u16).collect::<Vec<u16>>();
    let wide = |v: i32| vec![v as u16, 0];
    Some(match kind {
        9 => (0x20c, back(v)),
        10 => (0x20b, back(v)),
        11 => (0x20e, back(v)),
        12 => (0x20d, back(v)),
        15 => (0x41f, [low_high(v[2]), [v[1] as u16, v[0] as u16]].concat()),
        17 => (0x103, back(v)),
        18 => (0x102, wide(v[0])),
        19 => (0x106, wide(v[0])),
        20 => (0x104, wide(v[0])),
        21 => (0x107, wide(v[0])),
        22 => (0x12e, wide(v[0])),
        24 => (0x209, low_high(v[0]).to_vec()),
        25 => (0x201, low_high(v[0]).to_vec()),
        26 => (0x220, back(v)),
        27 => (0x214, back(v)),
        29 => (0x415, back(v)),
        30 => (0x416, back(v)),
        31 => (0x412, back(v)),
        32 => (0x410, back(v)),
        33 => (0x1e, Vec::new()),
        34 => (0x127, back(v)),
        42 => (0x418, back(v)),
        43 => (0x41b, back(v)),
        44 => (0x61c, back(v)),
        45 => (0x817, back(v)),
        46 => (0x830, back(v)),
        47 => (0x81a, back(v)),
        52 => (0x35, Vec::new()),
        53 => (0x548, [vec![v[3] as u16], low_high(v[2]).to_vec(), back(&v[..2])].concat()),
        54 => (0x213, back(v)),
        115 => (0x149, low_high(v[0]).to_vec()),
        EXTRA => (0x108, back(v)),
        JUSTIFY => (0x20a, back(v)),
        MOVE_WINDOW => (0x20f, back(v)),
        MOVE_VIEW => (0x211, back(v)),
        _ => return None,
    })
}

/// Woraus ein Objekt entsteht
enum Making {
    Pen(u32, i32, u32),
    /// Fertige Worte ab EXTLOGPEN
    Extended(Vec<u32>, u32, i32, u32),
    Brush([u32; 3]),
    /// Zwei Farben? Dann Größe und Punkte
    Pattern(bool, (i32, i32), Vec<u32>),
    Font(Font),
    Palette(Vec<u32>),
}
impl Gdi {
    fn record(&mut self, dc: u64) -> Option<&mut Record> {
        self.dc(dc)?.record.as_deref_mut()
    }
    pub fn is_recording(&mut self, dc: u64) -> bool {
        self.record(dc).is_some()
    }
    /// Beim Abspielen in eine WMF rechnen wir alles selbst um, denn sie kennt weniger.
    pub fn is_flat(&mut self, dc: u64) -> bool {
        self.dc(dc).is_some_and(|dc| dc.record.as_ref().is_some_and(|record| record.old) && dc.state.space.base.is_some())
    }
    /// Schreibt einen Aufruf mit. `Some`: Mehr ist nicht zu tun, das ist das Ergebnis.
    pub fn note(&mut self, dc: u64, kind: u32, v: &[i32]) -> Option<i32> {
        let flat = self.is_flat(dc);
        let record = self.record(dc)?;
        if !record.old {
            if kind < EXTRA {
                record.put(kind, &words(v));
            }
            return None;
        }
        // Formen und Stellen kommen dann über `flat`.
        if flat && !matches!(kind, 15 | 18..=25 | 33 | 34 | 53) {
            return None;
        }
        let Some((kind, words)) = old(kind, v) else { return if flat { None } else { Some(0) } };
        record.put_old(kind, &words);
        if flat { None } else { Some(1) }
    }
    /// Änderung an der Abbildung. Beim Abspielen zählt nur, was am Ende dabei herauskommt.
    pub fn note_space(&mut self, dc: u64, kind: u32, new: &[i32], given: (u32, &[i32])) {
        let Some(space) = self.dc(dc).map(|dc| &dc.state.space) else { return };
        let (played, change) = (space.base.is_some(), space.change().0.map(|value| (value as f32).to_bits()));
        match self.record(dc) {
            Some(record) if played => record.put(35, &change),
            Some(record) if !record.old => record.put(kind, &words(new)),
            Some(_) => _ = self.note(dc, given.0, given.1),
            None => {}
        }
    }
    /// Rechteck mit anderem dahinter. In einer EMF gehören rechts und unten nicht mehr dazu.
    pub fn note_box(&mut self, dc: u64, kind: u32, area: &Rect, more: &[i32]) -> Option<i32> {
        let given = [area.left, area.top, area.right, area.bottom];
        let less = i32::from(self.dc(dc).is_some_and(|dc| !dc.state.space.is_advanced()));
        let sorted = [area.left.min(area.right), area.top.min(area.bottom), area.left.max(area.right) - less, area.top.max(area.bottom) - less];
        let area = if self.record(dc)?.old { given } else { sorted };
        self.note(dc, kind, &[&area, more].concat())
    }
    /// Punkte, wenn es geht mit 16 Bit. `kind` ist die Nummer dafür, `counts` steht bei mehreren Figuren davor, `kinds` dahinter.
    pub fn note_points(&mut self, dc: u64, kind: u32, counts: &[i32], points: &[Point], kinds: &[u8], from: Option<(i32, i32)>) -> Option<i32> {
        let flat = self.is_flat(dc);
        let record = self.record(dc)?;
        let short = points.iter().all(|p| i16::try_from(p.x).is_ok() && i16::try_from(p.y).is_ok());
        if record.old {
            let (kind, head) = match kind {
                _ if flat => return None,
                86 => (0x324, vec![points.len() as u16]),
                87 => (0x325, vec![points.len() as u16]),
                91 => (0x538, core::iter::once(counts.len() as u16).chain(counts.iter().map(|&count| count as u16)).collect()),
                _ => return Some(0),
            };
            record.put_old(kind, &head.into_iter().chain(points.iter().flat_map(|p| [p.x as u16, p.y as u16])).collect::<Vec<_>>());
            return Some(1);
        }
        let start = points.first().map_or(Rect::default(), |p| Rect::sized(p.x, p.y, 1, 1));
        // Der Umriss reicht bis zur Stelle, an der es weitergeht.
        let start = from.map_or(start, |(x, y)| start.join(&Rect::sized(x, y, 1, 1)));
        let bounds = points.iter().fold(start, |all, p| all.join(&Rect::sized(p.x, p.y, 1, 1)));
        let mut all = words(&inclusive(&bounds));
        if !counts.is_empty() {
            all.push(counts.len() as u32);
        }
        all.push(points.len() as u32);
        all.extend(words(counts));
        if short {
            all.extend(points.iter().map(|p| p.x as u32 & 0xffff | (p.y as u32) << 16));
        } else {
            all.extend(points.iter().flat_map(|p| [p.x as u32, p.y as u32]));
        }
        all.extend(bytes(kinds));
        // Mit 32 Bit haben sie andere Nummern.
        record.put(if short { kind } else if kind == 92 { 56 } else { kind - 83 }, &all);
        None
    }
    /// Zeichnet einen Pfad und schreibt ihn erst danach mit, denn der Satz nennt, was bemalt wurde.
    pub fn note_painted(&mut self, dc: u64, kind: u32, work: impl FnOnce(&mut Gdi)) {
        let before = self.record(dc).map(|record| core::mem::take(&mut record.reach));
        work(self);
        let Some((record, before)) = self.record(dc).zip(before) else { return };
        let bounds = words(&inclusive(&record.reach));
        record.put(kind, &bounds);
        record.reach(&before);
    }

    fn making(&self, handle: u64) -> Option<Making> {
        let log = |brush: &Brush| match brush {
            Brush::Solid(color) => [0, turned(*color), 0],
            Brush::Empty => [1, 0, 0],
            Brush::Pattern(Pattern { log: (style, color, hatch), .. }) => [*style, *color, *hatch as u32],
        };
        Some(match self.get(handle)? {
            Object::Pen(pen) if pen.extended.is_some() => {
                let [style, color, hatch] = log(&pen.brush);
                let all = [&[pen.style, pen.width as u32, style, color, hatch, pen.user.len() as u32], &pen.user[..]].concat();
                Making::Extended(all, pen.style & 15, pen.width, turned(pen.color))
            }
            Object::Pen(pen) => Making::Pen(pen.style, pen.width, turned(pen.color)),
            Object::Brush(Brush::Pattern(Pattern { ink: ink @ (Ink::Own | Ink::Text), pixels, size, log: (3, ..) })) => Making::Pattern(*ink == Ink::Text, *size, pixels.clone()),
            Object::Brush(brush) => Making::Brush(log(brush)),
            Object::Font(font) => Making::Font(*font),
            Object::Palette(colors) => Making::Palette(colors.clone()),
            _ => return None,
        })
    }
    /// Nummer eines Objekts, beim ersten Mal kommt es vorher selbst in einen Satz.
    fn seat(&mut self, dc: u64, handle: u64) -> Option<u32> {
        let (is_old, flat) = (self.record(dc)?.old, self.is_flat(dc));
        if !is_old && self.slot(handle)? < STOCK {
            return Some(STOCK_BIT | self.slot(handle)? as u32);
        }
        if let Some(seat) = self.record(dc)?.objects.iter().position(|&object| object == handle) {
            return Some(seat as u32);
        }
        let by = if flat { self.dc(dc)?.stretch() } else { (1.0, 1.0) };
        let (making, record) = (self.making(handle)?, self.record(dc)?);
        let seat = record.seat(handle);
        let size = |value: i32, by: f64| round(f64::from(value) * by);
        if is_old {
            match making {
                Making::Pen(style, width, color) | Making::Extended(_, style, width, color) =>
                    record.put_old(0x2fa, &[&[style as u16, size(width, by.0) as u16, 0], &low_high(color as i32)[..]].concat()),
                Making::Brush([style, color, hatch]) => record.put_old(0x2fc, &[&[style as u16], &low_high(color as i32)[..], &[hatch as u16]].concat()),
                Making::Pattern(mono, area, pixels) => {
                    let (head, bits) = packed(area, if mono { 1 } else { 24 }, false, |x, y| pixels[(y * area.0 + x) as usize]);
                    record.put_old(0x142, &[vec![if mono { 3 } else { 5 }, 0], pairs(&head), pairs(&bits)].concat());
                }
                Making::Font(font) => {
                    let mut log = font.describe();
                    log.sizes[..2].iter_mut().zip([by.1, by.0]).for_each(|(value, by)| *value = size(*value, by));
                    let sizes = log.sizes.map(|value| value as u16);
                    record.put_old(0x2fb, &[&sizes[..], &pairs(&log.flags), &pairs(&log.name)].concat());
                }
                Making::Palette(colors) => record.put_old(0xf7, &[vec![0x300, colors.len() as u16], colors.iter().flat_map(|&color| low_high(color as i32)).collect()].concat()),
            }
            return Some(seat);
        }
        match making {
            Making::Pen(style, width, color) => record.put(38, &[seat, style, width as u32, 0, color]),
            Making::Extended(all, ..) => record.put(95, &[&[seat, 0, 0, 0, 0], &all[..]].concat()),
            Making::Brush(log) => record.put(39, &[&[seat], &log[..]].concat()),
            Making::Pattern(mono, area, pixels) => {
                let (head, bits) = packed(area, if mono { 1 } else { 32 }, false, |x, y| pixels[(y * area.0 + x) as usize]);
                let start = 32 + head.len() as u32;
                record.put(if mono { 93 } else { 94 }, &[vec![seat, 0, 32, head.len() as u32, start, bits.len() as u32], bytes(&head), bytes(&bits)].concat());
            }
            Making::Font(font) => {
                let log = font.describe_wide();
                let units: Vec<u16> = pairs(&log.flags).into_iter().chain(log.name).collect();
                let mut all = vec![seat];
                all.extend(words(&log.sizes));
                all.extend(units.chunks(2).map(|part| u32::from(part[0]) | u32::from(part[1]) << 16));
                // EXTLOGFONT: voller Name, Stil und Angaben zum Hersteller bleiben leer.
                all.resize(81, 0);
                record.put(82, &all);
            }
            Making::Palette(colors) => record.put(49, &[vec![seat, 0x300 | (colors.len() as u32) << 16], colors].concat()),
        }
        Some(seat)
    }
    pub fn note_object(&mut self, dc: u64, handle: u64) {
        let Some(seat) = self.seat(dc, handle) else { return };
        let palette = matches!(self.get(handle), Some(Object::Palette(_)));
        let Some(record) = self.record(dc) else { return };
        if record.old {
            record.put_old(if palette { 0x234 } else { 0x12d }, &[seat as u16]);
        } else {
            record.put(if palette { 48 } else { 37 }, &[seat]);
        }
    }
    /// Das Objekt gibt es gleich nicht mehr.
    pub fn forget(&mut self, handle: u64) {
        if self.slot(handle).is_none_or(|slot| slot <= STOCK) {
            return;
        }
        for slot in &mut self.slots {
            let Some(Object::Dc(Dc { record: Some(record), .. })) = &mut slot.object else { continue };
            if let Some(seat) = record.objects.iter().position(|&object| object == handle) {
                record.objects[seat] = 0;
                if record.old { record.put_old(0x1f0, &[seat as u16]) } else { record.put(40, &[seat as u32]) }
            }
        }
    }

    /// Bereich als eigenes Objekt einer WMF, danach `work`, dann wird er wieder gelöscht.
    /// `brush` ist auch beim Mitschreiben erst nach dem Bereich dran.
    fn region_old(&mut self, dc: u64, rects: &[Rect], brush: u64, work: impl FnOnce(&mut Record, u16, u16)) {
        let Some(record) = self.record(dc) else { return };
        let seat = record.seat(u64::MAX) as u16;
        let mut scans: Vec<u16> = Vec::new();
        let (mut count, mut widest) = (0, 0);
        for band in rects.chunk_by(|a, b| a.top == b.top) {
            let length = 2 * band.len() as u16;
            scans.extend([length, band[0].top as u16, band[0].bottom as u16]);
            scans.extend(band.iter().flat_map(|r| [r.left as u16, r.right as u16]));
            scans.push(length);
            (count, widest) = (count + 1, widest.max(length));
        }
        let around = region::bounds(rects);
        let head = [0, 6, 0x2f6, 0, scans.len() as u16 * 2 + 24, count, widest, around.left as u16, around.top as u16, around.right as u16, around.bottom as u16];
        record.put_old(0x6ff, &[&head, &scans[..]].concat());
        let brush = if brush == 0 { 0 } else { self.seat(dc, brush).unwrap_or(0) as u16 };
        let Some(record) = self.record(dc) else { return };
        work(record, seat, brush);
        record.objects[usize::from(seat)] = 0;
        record.put_old(0x1f0, &[seat]);
    }
    /// 71 füllen (mit Pinsel), 72 Rahmen (Pinsel, Breite, Höhe), 73 umkehren, 74 mit dem gewählten Pinsel füllen
    pub fn note_region(&mut self, dc: u64, kind: u32, brush: u64, size: &[u32], rects: &[Rect]) -> bool {
        if !self.is_recording(dc) {
            return false;
        }
        let Some(target) = self.dc(dc) else { return true };
        let around = target.area(&region::bounds(rects));
        let flat: Vec<Rect> = if target.state.space.base.is_some() { rects.iter().map(|r| target.area(r)).collect() } else { rects.to_vec() };
        let Some(record) = self.record(dc) else { return true };
        record.reach(&around);
        if record.old {
            self.region_old(dc, &flat, brush, |record, seat, brush| match kind {
                71 => record.put_old(0x228, &[seat, brush]),
                72 => record.put_old(0x429, &[seat, brush, size[1] as u16, size[0] as u16]),
                73 => record.put_old(0x12a, &[seat]),
                _ => record.put_old(0x12b, &[seat]),
            });
            return true;
        }
        let seat = if brush == 0 { None } else { self.seat(dc, brush) };
        let Some(record) = self.record(dc) else { return true };
        let data = region::data(rects);
        let head = [words(&inclusive(&around)), vec![data.len() as u32 * 4], seat.into_iter().collect(), size.to_vec()].concat();
        record.put(kind, &[head, data].concat());
        true
    }
    /// Neuer Ausschnitt in den Punkten des Bilds, ohne `rects` keiner mehr
    pub fn note_clip(&mut self, dc: u64, mode: i32, rects: Option<&[Rect]>) {
        let Some(record) = self.record(dc) else { return };
        if !record.old {
            let data = rects.map_or(Vec::new(), region::data);
            record.put(75, &[vec![data.len() as u32 * 4, mode as u32], data].concat());
        } else if let (Some(rects), 5) = (rects, mode) {
            self.region_old(dc, rects, 0, |record, seat, _| record.put_old(0x12d, &[seat]));
        }
    }

    fn reached(&mut self, dc: u64, area: &Rect) -> [i32; 4] {
        let region = self.region(dc);
        let Some(target) = self.dc(dc) else { return [0; 4] };
        let area = region::bounds(&region).meet(&target.area(area));
        if let Some(record) = &mut target.record {
            record.reach(&area);
        }
        inclusive(&area)
    }
    /// Stelle und Größe eines Rechtecks, wie sie in die WMF kommen
    fn flat_box(&mut self, dc: u64, [x, y, width, height]: [i32; 4]) -> [i32; 4] {
        if !self.is_flat(dc) {
            return [x, y, width, height];
        }
        let area = self.dc(dc).map_or(Rect::default(), |dc| dc.area(&Rect::new(x, y, x.saturating_add(width), y.saturating_add(height))));
        [area.left, area.top, area.width(), area.height()]
    }
    /// Übertragung: 76 ohne und 77 mit Strecken, 114 durchscheinend, 116 mit durchsichtiger Farbe. `code` ist dann der letzte Wert.
    pub fn note_blit(&mut self, dc: u64, kind: u32, to: &[i32; 4], code: u32, from: Option<(u64, [i32; 4])>) -> bool {
        if !self.is_recording(dc) {
            return false;
        }
        let bounds = words(&self.reached(dc, &Rect::new(to[0], to[1], to[0].saturating_add(to[2]), to[1].saturating_add(to[3]))));
        let flat = self.flat_box(dc, *to);
        // Eine Quelle mit zwei Farben bekommt die der Zeichenfläche.
        let colors = self.inks(dc);
        let source = from.and_then(|(from, area)| {
            let mono = self.dc(from).map(|dc| dc.bitmap).and_then(|bitmap| self.bitmap(bitmap)).is_some_and(|bitmap| bitmap.is_mono());
            let (back, (pixels, size, start)) = (self.inks(from)[1], dc::snapshot(self, from, &area)?);
            let pixels: Vec<u32> = pixels.into_iter().map(|pixel| if mono { colors[usize::from(pixel & 0xff_ffff != 0)] } else { pixel }).collect();
            Some((pixels, size, start, back))
        });
        if from.is_some() && source.is_none() {
            return true;
        }
        let Some(record) = self.record(dc) else { return true };
        if record.old {
            let (rop, place) = (if kind < 100 { low_high(code as i32) } else { [0x20, 0xcc] }, |v: [i32; 4]| [v[3] as u16, v[2] as u16, v[1] as u16, v[0] as u16]);
            match source {
                None => record.put_old(0x61d, &[&rop[..], &place(flat)].concat()),
                Some((pixels, size, start, _)) => {
                    let (head, bits) = packed(size, 24, false, |x, y| pixels[(y * size.0 + x) as usize]);
                    let dib = [pairs(&head), pairs(&bits)].concat();
                    if kind == 76 && start[2..] == to[2..] && flat == *to {
                        record.put_old(0x940, &[&rop[..], &[start[1] as u16, start[0] as u16], &place(flat), &dib].concat());
                    } else {
                        record.put_old(0xb41, &[&rop[..], &place(start), &place(flat), &dib].concat());
                    }
                }
            }
            return true;
        }
        let one = 1f32.to_bits();
        let mut all = [bounds, words(to), vec![code]].concat();
        let start = source.as_ref().map_or([0; 4], |source| source.2);
        all.extend(words(&start[..2]));
        all.extend([one, 0, 0, one, 0, 0]);
        let Some((pixels, size, _, back)) = source else {
            all.extend([0; 6]);
            record.put(76, &all);
            return true;
        };
        // Bei 114 zählt auch die Durchsichtigkeit, die `packed` weglässt.
        let (head, mut bits) = packed(size, 32, kind < 100, |x, y| pixels[(y * size.0 + x) as usize]);
        if kind == 114 {
            for (y, row) in bits.chunks_mut(size.0 as usize * 4).enumerate() {
                row.chunks_mut(4).enumerate().for_each(|(x, pixel)| pixel[3] = (pixels[(size.1 as usize - 1 - y) * size.0 as usize + x] >> 24) as u8);
            }
        }
        let first = if kind == 76 { 100 } else { 108 };
        all.extend([swap(back), 0, first, head.len() as u32, first + head.len() as u32, bits.len() as u32]);
        if kind != 76 {
            all.extend(words(&start[2..]));
        }
        all.extend(bytes(&head));
        all.extend(bytes(&bits));
        record.put(kind, &all);
        true
    }
    /// Bild des Programms. `lines`: Zeilen, wenn es aus `SetDIBitsToDevice` kommt
    pub unsafe fn note_source(&mut self, dc: u64, to: [i32; 4], from: [i32; 4], source: &Source, code: u32, lines: Option<u32>) {
        let bounds = words(&self.reached(dc, &Rect::new(to[0], to[1], to[0].saturating_add(to[2]), to[1].saturating_add(to[3]))));
        let flat = self.flat_box(dc, to);
        let size = (source.width, source.height);
        let Some(record) = self.record(dc) else { return };
        let (head, bits) = packed(size, if record.old { 24 } else { 32 }, false, |x, y| source.at(x, y));
        let place = |v: [i32; 4]| [v[3] as u16, v[2] as u16, v[1] as u16, v[0] as u16];
        if record.old {
            let dib = [pairs(&head), pairs(&bits)].concat();
            match lines {
                Some(lines) if flat == to => record.put_old(0xd33, &[&[0, lines as u16, 0, from[1] as u16, from[0] as u16][..], &place(to), &dib].concat()),
                _ => record.put_old(0xf43, &[&low_high(code as i32)[..], &[0], &place(from), &place(flat), &dib].concat()),
            }
            return;
        }
        let first = if lines.is_some() { 76 } else { 80 };
        let mut all = [bounds, words(&to[..2]), words(&from), vec![first, head.len() as u32, first + head.len() as u32, bits.len() as u32, 0]].concat();
        match lines {
            Some(lines) => all.extend([0, lines]),
            None => all.extend([code, to[2] as u32, to[3] as u32]),
        }
        all.extend(bytes(&head));
        all.extend(bytes(&bits));
        record.put(if lines.is_some() { 80 } else { 81 }, &all);
    }
    pub fn note_gradient(&mut self, dc: u64, bounds: &Rect, corners: &[dc::Corner], mesh: &[u32], figures: u32, mode: u32) {
        let Some(record) = self.record(dc) else { return };
        let mut all = words(&inclusive(bounds));
        all.extend([corners.len() as u32, figures, mode]);
        for corner in corners {
            let [red, green, blue, alpha] = corner.color.map(u32::from);
            all.extend([corner.x as u32, corner.y as u32, red | green << 16, blue | alpha << 16]);
        }
        all.extend(mesh);
        record.put(118, &all);
    }
    /// Text mit einer Breite je Einheit. `given`: Das Programm hat sie selbst genannt.
    pub fn note_text(&mut self, dc: u64, at: (i32, i32), options: u32, area: Option<Rect>, text: &[u16], widths: &[i32], given: bool) -> bool {
        let flat = self.is_flat(dc);
        let Some(target) = self.dc(dc) else { return false };
        let place = if flat { target.place(at.0, at.1) } else { at };
        let across = if flat { target.stretch().0 } else { 1.0 };
        let shown = area.map(|area| if flat { target.area(&area) } else { area });
        let Some(record) = self.record(dc) else { return false };
        if record.old {
            let narrow = pairs(&text::narrow(text));
            let count = text.len() as u16;
            if options & 6 == 0 && !given && !flat {
                record.put_old(0x521, &[&[count], &narrow[..], &[place.1 as u16, place.0 as u16]].concat());
            } else {
                let mut all = vec![place.1 as u16, place.0 as u16, count, options as u16 & 6];
                all.extend(shown.filter(|_| options & 6 != 0).iter().flat_map(|r| [r.left, r.top, r.right, r.bottom].map(|v| v as u16)));
                all.extend(narrow);
                if given || flat {
                    all.extend(widths.iter().map(|&width| round(f64::from(width) * across) as u16));
                }
                record.put_old(0xa32, &all);
            }
            return !flat;
        }
        let area = area.map_or([0, 0, -1, -1], |r| [r.left, r.top, r.right, r.bottom]);
        let letters: Vec<u32> = text.chunks(2).map(|part| u32::from(part[0]) | u32::from(part.get(1).copied().unwrap_or(0)) << 16).collect();
        let one = 1f32.to_bits();
        let head = [vec![0, 0, u32::MAX, u32::MAX, 1, one, one], words(&[at.0, at.1]), vec![text.len() as u32, 76, options], words(&area), vec![76 + letters.len() as u32 * 4]].concat();
        record.put(84, &[head, letters, words(widths)].concat());
        false
    }

    /// Umriss für eine WMF, die weder Kurven noch Umrechnungen kennt
    pub fn flat(&mut self, dc: u64, outline: &curves::Outline, fill: bool, edge: bool) {
        let figures: Vec<(Vec<[u16; 2]>, bool)> = outline.figures().into_iter()
            .map(|(points, closed)| (points.into_iter().map(|(x, y)| [round(x) as u16, round(y) as u16]).collect(), closed)).collect();
        let pen = self.dc(dc).map_or(0, |dc| dc.state.pen);
        if fill {
            if !edge {
                self.note_object(dc, stock(8));
            }
            if let Some(record) = self.record(dc) {
                let counts = core::iter::once(figures.len() as u16).chain(figures.iter().map(|figure| figure.0.len() as u16));
                record.put_old(0x538, &counts.chain(figures.iter().flat_map(|figure| figure.0.concat())).collect::<Vec<u16>>());
            }
            if !edge {
                self.note_object(dc, pen);
            }
        } else if let Some(record) = self.record(dc).filter(|_| edge) {
            for (mut points, closed) in figures {
                if closed {
                    points.extend(points.first().copied());
                }
                record.put_old(0x325, &core::iter::once(points.len() as u16).chain(points.concat()).collect::<Vec<u16>>());
            }
        }
    }
}
/// Was `work` sonst noch aufruft, kommt nicht mit hinein.
pub fn quietly<T>(dc: u64, work: impl FnOnce() -> T) -> T {
    let quiet = |on: bool| gdi().record(dc).filter(|record| !record.old).map(|record| record.quiet = on);
    quiet(true);
    let done = work();
    quiet(false);
    done
}
pub fn note(dc: u64, kind: u32, v: &[i32]) -> Option<i32> {
    gdi().note(dc, kind, v)
}

fn begin(old: bool, path: Option<Vec<u16>>, work: impl FnOnce(&mut Record)) -> u64 {
    let mut record = Record::new(old, path);
    work(&mut record);
    gdi().add(Object::Dc(Dc { record: Some(alloc::boxed::Box::new(record)), ..Dc::new(stock(STOCK), (0, 0), None) }))
}
/// Beendet die Aufzeichnung. Mit einem Namen steht sie danach auch in der Datei.
unsafe fn close(dc: u64, old: bool) -> u64 {
    let mut gdi = gdi();
    if gdi.record(dc).is_none_or(|record| record.old != old) {
        return curves::missing() as u64;
    }
    let Some(record) = gdi.dc(dc).and_then(|dc| dc.record.take()) else { return 0 };
    gdi.remove(dc);
    drop(gdi);
    let path = record.path.clone();
    let data = if old { record.finish_old() } else { record.finish(space::resolution()) };
    store(data, old, path.as_deref())
}
/// Neues Handle, auf Wunsch auch als Datei
unsafe fn store(data: Vec<u8>, old: bool, path: Option<&[u16]>) -> u64 {
    if path.is_some_and(|path| !save(path, &data)) {
        return 0;
    }
    gdi().add(if old { Object::OldPicture(data) } else { Object::Picture(data) })
}
const NO_FILE: u64 = u64::MAX;
unsafe fn save(path: &[u16], data: &[u8]) -> bool {
    use client::kernel32::*;
    let (file, mut count) = (CreateFileW(path.as_ptr(), 0x4000_0000, 0, 0, 2, 0x80, 0), 0);
    if file == NO_FILE {
        return false;
    }
    let done = WriteFile(file, data.as_ptr(), data.len() as u32, &mut count, 0) != 0 && count as usize == data.len();
    CloseHandle(file);
    done
}
unsafe fn load(path: *const u16) -> Option<Vec<u8>> {
    use client::kernel32::*;
    let (file, mut size, mut count) = (CreateFileW(path, 0x8000_0000, 1, 0, 3, 0, 0), core::mem::zeroed(), 0);
    if file == NO_FILE {
        return None;
    }
    let mut data = Vec::new();
    let mut done = GetFileSizeEx(file, &mut size) != 0;
    let size = u64::from(size) as usize;
    if done && size < 1 << 28 {
        data.resize(size, 0);
        done = ReadFile(file, data.as_mut_ptr(), size as u32, &mut count, 0) != 0 && count as usize == size;
    }
    CloseHandle(file);
    done.then_some(data)
}
unsafe fn wide(text: *const u8) -> Option<Vec<u16>> {
    (!text.is_null()).then(|| base::text::utf16(base::text::from_ansi(base::text::slice(text))).chain([0]).collect())
}
unsafe fn path(text: *const u16) -> Option<Vec<u16>> {
    (!text.is_null()).then(|| base::text::slice(text).iter().copied().chain([0]).collect())
}
/// Zwei Texte hintereinander, jeder mit einer 0, am Ende noch eine
unsafe fn double<T: Copy + Default + PartialEq>(text: *const T) -> Vec<T> {
    let mut all = Vec::new();
    if !text.is_null() {
        for _ in 0..2 {
            all.extend_from_slice(base::text::slice(text.add(all.len())));
            all.push(T::default());
        }
        all.push(T::default());
    }
    all
}
unsafe fn begin_new(path: Option<Vec<u16>>, frame: *const [i32; 4], text: Vec<u16>) -> u64 {
    begin(false, path, |record| {
        record.frame = (!frame.is_null()).then(|| frame.read());
        record.text = text;
    })
}
#[bridge::export]
pub unsafe extern "system" fn CreateEnhMetaFileW(_dc: u64, name: *const u16, frame: *const [i32; 4], text: *const u16) -> u64 {
    begin_new(path(name), frame, double(text))
}
#[bridge::export]
pub unsafe extern "system" fn CreateEnhMetaFileA(_dc: u64, name: *const u8, frame: *const [i32; 4], text: *const u8) -> u64 {
    begin_new(wide(name), frame, base::text::utf16(base::text::from_ansi(&double(text))).collect())
}
#[bridge::export]
pub unsafe extern "system" fn CloseEnhMetaFile(dc: u64) -> u64 {
    close(dc, false)
}
#[bridge::export]
pub unsafe extern "system" fn CreateMetaFileW(name: *const u16) -> u64 {
    begin(true, path(name), |_| {})
}
#[bridge::export]
pub unsafe extern "system" fn CreateMetaFileA(name: *const u8) -> u64 {
    begin(true, wide(name), |_| {})
}
#[bridge::export]
pub unsafe extern "system" fn CloseMetaFile(dc: u64) -> u64 {
    close(dc, true)
}
/// Bytes eines fertigen Bilds. Gibt es keins, kommt Fehler 6.
pub fn data(picture: u64, old: bool) -> Option<Vec<u8>> {
    let gdi = gdi();
    let found = match gdi.get(picture) {
        Some(Object::Picture(data)) if !old => Some(data.clone()),
        Some(Object::OldPicture(data)) if old => Some(data.clone()),
        _ => None,
    };
    if found.is_none() {
        curves::missing();
    }
    found
}
fn delete(picture: u64, old: bool) -> i32 {
    let mut gdi = gdi();
    match gdi.get(picture) {
        Some(Object::Picture(_)) if !old => gdi.remove(picture).into(),
        Some(Object::OldPicture(_)) if old => gdi.remove(picture).into(),
        _ => curves::missing(),
    }
}
#[bridge::export]
pub extern "system" fn DeleteEnhMetaFile(picture: u64) -> i32 {
    delete(picture, false)
}
#[bridge::export]
pub extern "system" fn DeleteMetaFile(picture: u64) -> i32 {
    delete(picture, true)
}
/// Ohne Platz kommt die nötige Größe, mit zu wenig 0.
unsafe fn give(data: Option<Vec<u8>>, size: u32, target: *mut u8) -> u32 {
    let Some(data) = data else { return 0 };
    if !target.is_null() {
        if (size as usize) < data.len() {
            return 0;
        }
        core::ptr::copy_nonoverlapping(data.as_ptr(), target, data.len());
    }
    data.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileBits(picture: u64, size: u32, target: *mut u8) -> u32 {
    give(data(picture, false), size, target)
}
#[bridge::export]
pub unsafe extern "system" fn GetMetaFileBitsEx(picture: u64, size: u32, target: *mut u8) -> u32 {
    give(data(picture, true), size, target)
}
fn word(data: &[u8], at: usize) -> u32 {
    data.get(4 * at..4 * at + 4).map_or(0, |part| u32::from_le_bytes([part[0], part[1], part[2], part[3]]))
}
/// Ist das eine EMF? Mehr als sie selbst sagt, gehört nicht dazu.
fn valid(mut data: Vec<u8>) -> Option<Vec<u8>> {
    if data.len() < 88 {
        client::set_last_error(13);
        return None;
    }
    let size = word(&data, 12) as usize;
    if word(&data, 0) != 1 || word(&data, 10) != 0x464d_4520 || size > data.len() || size < 88 {
        return None;
    }
    data.truncate(size);
    Some(data)
}
fn valid_old(data: Vec<u8>) -> Option<Vec<u8>> {
    let half = |at: usize| data.get(2 * at..2 * at + 2).map_or(0, |part| u16::from_le_bytes([part[0], part[1]]));
    if data.len() < 18 || !matches!(half(0), 1 | 2) || half(1) != 9 || !matches!(half(2), 0x100 | 0x300) {
        client::set_last_error(13);
        return None;
    }
    Some(data)
}
#[bridge::export]
pub unsafe extern "system" fn SetEnhMetaFileBits(size: u32, from: *const u8) -> u64 {
    valid(curves::list(from, size as usize).to_vec()).map_or(0, |data| gdi().add(Object::Picture(data)))
}
#[bridge::export]
pub unsafe extern "system" fn SetMetaFileBitsEx(size: u32, from: *const u8) -> u64 {
    valid_old(curves::list(from, size as usize).to_vec()).map_or(0, |data| gdi().add(Object::OldPicture(data)))
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileW(name: *const u16) -> u64 {
    load(name).and_then(valid).map_or(0, |data| gdi().add(Object::Picture(data)))
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileA(name: *const u8) -> u64 {
    wide(name).map_or(0, |name| GetEnhMetaFileW(name.as_ptr()))
}
#[bridge::export]
pub unsafe extern "system" fn GetMetaFileW(name: *const u16) -> u64 {
    load(name).and_then(valid_old).map_or(0, |data| gdi().add(Object::OldPicture(data)))
}
#[bridge::export]
pub unsafe extern "system" fn GetMetaFileA(name: *const u8) -> u64 {
    wide(name).map_or(0, |name| GetMetaFileW(name.as_ptr()))
}
#[bridge::export]
pub unsafe extern "system" fn CopyEnhMetaFileW(picture: u64, name: *const u16) -> u64 {
    data(picture, false).map_or(0, |data| store(data, false, path(name).as_deref()))
}
#[bridge::export]
pub unsafe extern "system" fn CopyEnhMetaFileA(picture: u64, name: *const u8) -> u64 {
    data(picture, false).map_or(0, |data| store(data, false, wide(name).as_deref()))
}
#[bridge::export]
pub unsafe extern "system" fn CopyMetaFileW(picture: u64, name: *const u16) -> u64 {
    data(picture, true).map_or(0, |data| store(data, true, path(name).as_deref()))
}
#[bridge::export]
pub unsafe extern "system" fn CopyMetaFileA(picture: u64, name: *const u8) -> u64 {
    data(picture, true).map_or(0, |data| store(data, true, wide(name).as_deref()))
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileHeader(picture: u64, size: u32, target: *mut u8) -> u32 {
    let Some(data) = data(picture, false) else { return 0 };
    let whole = word(&data, 1).min(data.len() as u32);
    if target.is_null() {
        return whole;
    }
    // Der Kopf der ersten Fassung hat 88 Bytes.
    if size < 88 {
        return 0;
    }
    let count = size.min(whole);
    core::ptr::copy_nonoverlapping(data.as_ptr(), target, count as usize);
    // Der Satz endet für den Aufrufer dort, wo sein Platz endet.
    target.cast::<u32>().add(1).write_unaligned(count);
    count
}
fn description(picture: u64) -> Option<Vec<u16>> {
    let data = data(picture, false)?;
    let (count, at) = (word(&data, 15) as usize, word(&data, 16) as usize);
    Some(data.get(at..at.checked_add(count.checked_mul(2)?)?).map_or(Vec::new(), pairs))
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileDescriptionW(picture: u64, size: u32, target: *mut u16) -> u32 {
    let Some(text) = description(picture) else { return u32::MAX };
    if !target.is_null() {
        core::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len().min(size as usize));
    }
    text.len() as u32
}
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFileDescriptionA(picture: u64, size: u32, target: *mut u8) -> u32 {
    let Some(text) = description(picture) else { return u32::MAX };
    let text = text::narrow(&text);
    if !target.is_null() {
        core::ptr::copy_nonoverlapping(text.as_ptr(), target, text.len().min(size as usize));
    }
    text.len() as u32
}
/// Die Farbtafel steht im letzten Satz. Unsere Bilder haben keine, fremde vielleicht schon.
#[bridge::export]
pub unsafe extern "system" fn GetEnhMetaFilePaletteEntries(picture: u64, count: u32, colors: *mut u32) -> u32 {
    let Some(data) = data(picture, false) else { return u32::MAX };
    let all = word(&data, 17) as usize;
    if colors.is_null() || all == 0 {
        return all as u32;
    }
    let last = player::records(&data).last().copied().unwrap_or(&[]);
    let start = word(last, 3) as usize / 4;
    let count = all.min(count as usize);
    (0..count).for_each(|i| colors.add(i).write_unaligned(word(last, start.saturating_add(i))));
    count as u32
}
/// Punktformate gibt es nur mit OpenGL.
#[bridge::export]
pub extern "system" fn GetEnhMetaFilePixelFormat(picture: u64, _size: u32, _format: u64) -> u32 {
    if data(picture, false).is_some() { 0 } else { u32::MAX }
}
#[bridge::export]
pub unsafe extern "system" fn GdiComment(dc: u64, size: u32, from: *const u8) -> i32 {
    let mut gdi = gdi();
    let Some(record) = gdi.record(dc).filter(|record| !record.old) else { return 0 };
    let data = curves::list(from, size as usize);
    record.put(70, &[vec![size], bytes(data)].concat());
    1
}
/// `Escape(MFCOMMENT)`, nur in einer WMF
pub unsafe fn comment(dc: u64, kind: i32, size: i32, from: *const u8) -> bool {
    let mut gdi = gdi();
    let Some(record) = gdi.record(dc).filter(|record| record.old) else { return false };
    let data = pairs(curves::list(from, size.max(0) as usize));
    record.put_old(0x626, &[vec![kind as u16, size.max(0) as u16], data].concat());
    true
}

/// METAFILEPICT: Abbildungsmodus, Größe in 1/100 mm
#[repr(C)]
pub struct Framed {
    mode: i32,
    size: [i32; 2],
    picture: Word,
}
/// Macht aus einer WMF eine EMF.
#[bridge::export]
pub unsafe extern "system" fn SetWinMetaFileBits(size: u32, from: *const u8, _dc: u64, framed: *const Framed) -> u64 {
    let picture = SetMetaFileBitsEx(size, from);
    if picture == 0 {
        return 0;
    }
    let [width, height, across, down] = space::resolution();
    let given = (!framed.is_null()).then(|| framed.read()).filter(|f| matches!(f.mode, 7 | 8) && f.size[0] > 0 && f.size[1] > 0).map(|f| f.size);
    let frame = given.map(|size| [0, 0, size[0], size[1]]);
    let dc = CreateEnhMetaFileW(0, core::ptr::null(), frame.as_ref().map_or(core::ptr::null(), |frame| frame), core::ptr::null());
    // So viele Punkte hat das Bild auf unserem Bildschirm.
    let (x, y) = given.map_or((width, height), |size| (space::share(size[0], width, across * 100), space::share(size[1], height, down * 100)));
    space::SetMapMode(dc, if framed.is_null() { 8 } else { (*framed).mode });
    space::SetViewportExtEx(dc, x, y, core::ptr::null_mut());
    space::SetWindowExtEx(dc, x, y, core::ptr::null_mut());
    player::PlayMetaFile(dc, picture);
    DeleteMetaFile(picture);
    CloseEnhMetaFile(dc)
}
/// Macht aus einer EMF eine WMF im Abbildungsmodus `mode`.
#[bridge::export]
pub unsafe extern "system" fn GetWinMetaFileBits(picture: u64, size: u32, target: *mut u8, mode: i32, _dc: u64) -> u32 {
    let Some(source) = data(picture, false) else { return 0 };
    let [left, top, right, bottom] = [2, 3, 4, 5].map(|at| word(&source, at) as i32);
    let dc = CreateMetaFileW(core::ptr::null());
    space::SetMapMode(dc, mode);
    let mut base = Change::NONE;
    if matches!(mode, 7 | 8 | 1) {
        space::SetWindowOrgEx(dc, left, top, core::ptr::null_mut());
        space::SetWindowExtEx(dc, right.saturating_sub(left), bottom.saturating_sub(top), core::ptr::null_mut());
    } else if let Some(back) = space::unit(mode) {
        base = back;
    }
    player::play(dc, &source, base);
    let old = CloseMetaFile(dc);
    let done = GetMetaFileBitsEx(old, size, target);
    DeleteMetaFile(old);
    done
}
