// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder im Speicher und das Umwandeln fremder Bildformate.
use crate::{dib::{Dib, Format, RGB555, RGB888}, *};
use alloc::{alloc::{alloc_zeroed, dealloc, Layout}, boxed::Box};
use core::{mem::size_of, ptr::null_mut, sync::atomic::AtomicBool};
use grafik::{Pixels, Point};

/// Sind irgendwo Zeilen hereingeholt? Gilt nur, solange `GDI` gesperrt ist.
pub static OPEN: AtomicBool = AtomicBool::new(false);

/// 32 Bit je Punkt. Bei `CreateDIBSection` schreibt auch das Programm direkt hinein.
///
/// Bilder für den Bildschirm sind so fein wie er. Davon weiß das Programm nichts, es sieht nur `logical`.
pub struct Bitmap {
    /// In echten Punkten
    pub width: i32,
    pub height: i32,
    pub logical: (i32, i32),
    pub scale: Scale,
    pub bits: *mut u32,
    /// Unterste Zeile zuerst
    flipped: bool,
    /// Bei `CreateDIBSection`: das Bild, wie das Programm es sieht
    pub dib: Option<Box<Dib>>,
    /// Kein `CreateDIBSection`: Die Punkte haben zwar ein anderes Format, aber das Programm sieht sie nicht.
    pub is_plain: bool,
    /// `SetBitmapDimensionEx`
    dimension: (i32, i32),
}
unsafe impl Send for Bitmap {}
impl Bitmap {
    fn layout(width: i32, height: i32) -> Option<Layout> {
        // Mehr als 256 Millionen Punkte braucht niemand, und nichts läuft über.
        let points = i64::from(width.max(1)) * i64::from(height.max(1));
        (points <= 1 << 28).then(|| Layout::from_size_align(points as usize * 4, 16).ok())?
    }
    pub fn new(width: i32, height: i32) -> Option<Self> {
        let (width, height) = (width.max(0), height.max(0));
        let bits = unsafe { alloc_zeroed(Self::layout(width, height)?) }.cast::<u32>();
        (!bits.is_null()).then_some(Bitmap { width, height, logical: (width, height), scale: Scale::ONE, bits, flipped: false, dib: None, is_plain: false, dimension: (0, 0) })
    }
    pub fn scaled(width: i32, height: i32, scale: Scale) -> Option<Self> {
        let logical = (width.max(0), height.max(0));
        let mut bitmap = Self::new(scale.to(logical.0), scale.to(logical.1))?;
        (bitmap.logical, bitmap.scale) = (logical, scale);
        Some(bitmap)
    }
    /// Mit so viel Bit je Punkt
    pub fn plain(width: i32, height: i32, depth: u32) -> Option<Self> {
        let mut bitmap = Self::new(width, height)?;
        let format = match depth {
            32 => return Some(bitmap),
            1 | 4 | 8 => Format::Table(depth, dib::table(depth)),
            16 => Format::Masks(16, [0xf800, 0x7e0, 0x1f]),
            24 => Format::Triple,
            _ => return None,
        };
        let header = Info { size: 40, width, height, planes: 1, depth: depth as u16, compression: 0, image_size: 0, resolution: [0; 2], used: 0, important: 0 };
        (bitmap.dib, bitmap.is_plain) = (Some(unsafe { Dib::new(format, header, 0, 0) }?), true);
        Some(bitmap)
    }
    /// Over memory of somebody else. `whole` points fit into a line there, perhaps more than belong to the picture.
    pub fn lent(dib: Box<Dib>, whole: i32) -> Option<Self> {
        let (width, height) = (dib.header.width, dib.header.height);
        let mut bitmap = if dib.format.is_own() {
            Bitmap { width: whole, height, logical: (width, height), scale: Scale::ONE, bits: dib.bits.cast(), flipped: false, dib: None, is_plain: false, dimension: (0, 0) }
        } else {
            Self::new(width, height)?
        };
        bitmap.dib = Some(dib);
        Some(bitmap)
    }
    pub fn depth(&self) -> u32 {
        self.dib.as_ref().map_or(32, |dib| dib.format.depth())
    }
    /// Schwarz und weiß, die Farben dafür kommen vom Ziel
    pub fn is_mono(&self) -> bool {
        self.is_plain && self.depth() == 1
    }
    /// Länge einer Zeile bei `GetBitmapBits`, sie endet auf einer Grenze von zwei Bytes.
    pub fn stride(&self) -> usize {
        (self.logical.0 as usize * self.depth() as usize).div_ceil(16) * 2
    }
    /// Kopiert Zeile für Zeile von oben Punkte in ihrem eigenen Format, hinein oder heraus. Liefert, wie viele Bytes es waren.
    unsafe fn copy(&mut self, bytes: *mut u8, count: usize, into: bool) -> usize {
        let stride = self.stride();
        let count = count.min(stride * self.logical.1 as usize);
        for (y, at) in (0..self.logical.1).zip((0..count).step_by(stride.max(1))) {
            let (part, there) = (stride.min(count - at), bytes.add(at));
            let row = if self.flipped { self.height - 1 - y } else { y } as usize;
            if let Some(dib) = &self.dib {
                let row = dib.bits.add(row * dib.stride);
                let (from, to) = if into { (there, row) } else { (row, there) };
                core::ptr::copy_nonoverlapping(from, to, part);
                continue;
            }
            let mut line: Vec<u32> = self.read(y).collect();
            let row = line.as_mut_ptr().cast::<u8>();
            let (from, to) = if into { (there, row) } else { (row, there) };
            core::ptr::copy_nonoverlapping(from, to, part);
            if into {
                self.write(y, line.into_iter());
            }
        }
        count
    }
    /// Eine Zeile, wie das Programm sie kennt
    pub fn read(&mut self, y: i32) -> impl Iterator<Item = u32> + '_ {
        let (scale, width) = (self.scale, self.logical.0);
        let line = self.line(scale.to(y));
        (0..width).map(move |x| line[scale.to(x) as usize])
    }
    pub fn write(&mut self, y: i32, pixels: impl Iterator<Item = u32>) {
        let (scale, width) = (self.scale, self.logical.0);
        let line = scale.to(y);
        for (x, pixel) in (0..width).zip(pixels) {
            self.line(line)[scale.to(x) as usize..scale.to(x + 1).min(scale.to(width)) as usize].fill(pixel);
        }
        for more in line + 1..scale.to(y + 1).min(self.height) {
            let row = self.line(line).to_vec();
            self.line(more).copy_from_slice(&row);
        }
    }
    pub fn line(&mut self, y: i32) -> &mut [u32] {
        let y = if self.flipped { self.height - 1 - y } else { y } as usize;
        let line = unsafe { core::slice::from_raw_parts_mut(self.bits.add(y * self.width as usize), self.width as usize) };
        if let Some(dib) = self.dib.as_mut().filter(|dib| dib.open.get(y) == Some(&false)) {
            dib.open[y] = true;
            OPEN.store(true, Relaxed);
            let row = unsafe { dib.bits.add(y * dib.stride) };
            line.iter_mut().enumerate().for_each(|(x, pixel)| *pixel = unsafe { dib.format.read(row, x) });
        }
        line
    }
    /// Schreibt zurück, was sich in den hereingeholten Zeilen geändert hat, alles andere bleibt genau, wie es war.
    pub fn settle(&mut self) {
        let Some(dib) = &mut self.dib else { return };
        let mut last = dib::NO_COLOR;
        for y in 0..dib.open.len() {
            if !core::mem::take(&mut dib.open[y]) {
                continue;
            }
            unsafe {
                let (from, row) = (self.bits.add(y * self.width as usize), dib.bits.add(y * dib.stride));
                for x in 0..self.width as usize {
                    let color = from.add(x).read() & 0xff_ffff;
                    if dib.format.read(row, x) != color {
                        dib.format.write(row, x, color, &mut last);
                    }
                }
            }
        }
    }
    /// Alle Punkte auf einmal
    pub fn all(&mut self) -> *mut u32 {
        (0..self.height).for_each(|y| _ = self.line(y));
        self.bits
    }
}
impl Drop for Bitmap {
    fn drop(&mut self) {
        // Sonst gehören die Punkte zu `dib`.
        if let Some(layout) = Self::layout(self.width, self.height).filter(|_| self.dib.as_ref().is_none_or(|dib| !dib.format.is_own())) {
            unsafe { dealloc(self.bits.cast(), layout) };
        }
    }
}
impl Pixels for Bitmap {
    fn size(&self) -> (i32, i32) {
        (self.width, self.height)
    }
    fn row(&mut self, y: i32) -> &mut [u32] {
        self.line(y)
    }
}

#[bridge::export]
pub extern "system" fn CreateCompatibleBitmap(dc: u64, width: i32, height: i32) -> u64 {
    let (width, height) = (width.saturating_abs(), height.saturating_abs());
    if width == 0 || height == 0 {
        return stock(STOCK);
    }
    let mut gdi = gdi();
    if gdi.dc(dc).is_none() {
        return 0;
    }
    // Zu einem Speicher-DC passt, was darin steckt: am Anfang ein Bild mit nur zwei Farben.
    let inside = gdi.dc(dc).filter(|dc| dc.visible.is_none() && !dc.display && dc.record.is_none() && dc.paper.is_none()).map(|dc| dc.bitmap);
    if inside.and_then(|bitmap| gdi.bitmap(bitmap)).is_some_and(|bitmap| bitmap.is_mono()) {
        return Bitmap::plain(width, height, 1).map_or(0, |bitmap| gdi.add(Object::Bitmap(bitmap)));
    }
    // Ein Fenster kann auf einem Bildschirm mit eigener Größe liegen.
    let scale = gdi.dc(dc).filter(|dc| dc.visible.is_some() || dc.scale != Scale::ONE || dc.paper.is_some()).map_or_else(screen_scale, |dc| dc.scale);
    Bitmap::scaled(width, height, scale).map_or(0, |bitmap| gdi.add(Object::Bitmap(bitmap)))
}

/// BITMAPINFOHEADER
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Info {
    pub size: u32,
    pub width: i32,
    pub height: i32,
    pub planes: u16,
    pub depth: u16,
    pub compression: u32,
    pub image_size: u32,
    pub resolution: [i32; 2],
    pub used: u32,
    pub important: u32,
}
/// Größe von BITMAPCOREHEADER
const OLD: u32 = 12;

/// Fremdes Bild. Mit `usage` 1 stehen statt Farben Nummern aus der Farbtabelle des DC da.
pub unsafe fn source(gdi: &mut Gdi, dc: u64, bits: *const u8, info: *const Info, usage: u32) -> Option<Source> {
    let mut source = Source::new(bits, info).filter(|_| usage <= 1)?;
    if let (1, Format::Table(_, table)) = (usage, &mut source.format) {
        look_up(gdi.entries(dc), info, table);
    }
    Some(source)
}
/// Nummern statt Farben hinter dem Kopf. Zu große fangen in der Farbtafel wieder vorn an.
unsafe fn numbers(info: *const Info, table: &mut [u32]) {
    let Some(header) = Info::read(info) else { return };
    let count = if header.used == 0 { table.len() } else { header.used as usize };
    let from = info.cast::<u8>().add(header.size as usize).cast::<u16>();
    table.iter_mut().enumerate().for_each(|(i, number)| *number = if i < count { from.add(i).read_unaligned().into() } else { u32::MAX });
}
unsafe fn look_up(entries: &[u32], info: *const Info, table: &mut [u32]) {
    numbers(info, table);
    table.iter_mut().for_each(|color| *color = entry(entries, *color));
}
/// Farbe zu so einer Nummer
pub fn entry(entries: &[u32], number: u32) -> u32 {
    if number == u32::MAX || entries.is_empty() { 0 } else { swap(entries[number as usize % entries.len()]) }
}
/// Fremdes Bild, aus dem gelesen wird
pub struct Source {
    pub width: i32,
    pub height: i32,
    top_down: bool,
    format: Format,
    stride: usize,
    bits: *const u8,
    /// Gepackte Bilder liegen hier ausgepackt.
    _own: Vec<u8>,
}
impl Source {
    pub unsafe fn new(bits: *const u8, info: *const Info) -> Option<Self> {
        let header = Info::read(info)?.valid().filter(|header| header.planes != 0)?;
        if bits.is_null() {
            return None;
        }
        let Info { width, height, compression, image_size, .. } = header;
        let format = header.format(info)?;
        let stride = format.stride(width);
        // Gepackt geht nur von unten nach oben, und nur mit bekannter Länge.
        let own = match compression {
            1 | 2 if height > 0 && image_size != 0 => dib::unpack(core::slice::from_raw_parts(bits, image_size as usize), width as usize, height as usize, compression == 2, stride)?,
            1 | 2 => return None,
            _ => Vec::new(),
        };
        let bits = if own.is_empty() { bits } else { own.as_ptr() };
        Some(Source { width, height: height.saturating_abs(), top_down: height < 0, format, stride, bits, _own: own })
    }
    /// `y` zählt von oben, die Stelle muss im Bild liegen.
    pub unsafe fn at(&self, x: i32, y: i32) -> u32 {
        let y = if self.top_down { y } else { self.height - 1 - y } as usize;
        self.format.read(self.bits.add(y * self.stride), x as usize)
    }
}
impl Info {
    /// Der alte Kopf (BITMAPCOREHEADER) hat nur 16 Bit je Angabe, die Farben dahinter haben drei Bytes statt vier.
    unsafe fn read(at: *const Info) -> Option<Info> {
        if at.is_null() || at.cast::<u32>().read_unaligned() != OLD {
            return (!at.is_null()).then(|| at.read_unaligned());
        }
        let [width, height, planes, depth] = at.cast::<u32>().add(1).cast::<[u16; 4]>().read_unaligned();
        Some(Info { size: OLD, width: width.into(), height: height.into(), planes, depth, compression: 0, image_size: 0, resolution: [0; 2], used: 0, important: 0 })
    }
    /// Gegenstück zu `read`
    unsafe fn write(self, to: *mut Info) {
        if self.size == OLD {
            to.cast::<u32>().add(1).cast::<[u16; 4]>().write_unaligned([self.width as u16, self.height as u16, self.planes, self.depth]);
        } else {
            to.write_unaligned(self);
        }
    }
    fn valid(self) -> Option<Self> {
        ((self.size == OLD || self.size as usize >= size_of::<Info>()) && self.size < 1024 && self.width > 0 && self.height != 0
            && self.width < 1 << 16 && self.height.saturating_abs() < 1 << 16).then_some(self)
    }
    /// Wie die Punkte aussehen, `at` zeigt auf den Kopf. Masken stehen immer 40 Bytes dahinter, die Farbtafel nach dem ganzen Kopf.
    unsafe fn format(&self, at: *const Info) -> Option<Format> {
        let depth = u32::from(self.depth);
        match (depth, self.compression) {
            (1 | 4 | 8, 0) | (8, 1) | (4, 2) => {
                let count = if self.used == 0 { 1 << depth } else { self.used.min(1 << depth) };
                let (from, step) = (at.cast::<u8>().add(self.size as usize), if self.size == OLD { 3 } else { 4 });
                let color = |i: usize| (0..3).fold(0, |all, part| all | u32::from(from.add(i * step + part).read()) << (8 * part));
                let mut table: Vec<u32> = (0..count as usize).map(color).collect();
                table.resize(1 << depth, 0);
                Some(Format::Table(depth, table))
            }
            (24, 0) => Some(Format::Triple),
            (16, 0) => Some(Format::Masks(16, RGB555)),
            (32, 0) => Some(Format::Masks(32, RGB888)),
            (16 | 32, 3) => Some(Format::Masks(depth, at.cast::<u8>().add(40).cast::<[u32; 3]>().read_unaligned())),
            _ => None,
        }
    }
}

/// Punkte, die auch das Programm sieht, eigene oder die in einem Abschnitt (`CreateFileMapping`)
#[bridge::export]
pub unsafe extern "system" fn CreateDIBSection(dc: u64, info: *const Info, usage: u32, bits: *mut *mut u32,
    section: u64, offset: u32) -> u64 {
    if !bits.is_null() {
        bits.write(null_mut());
    }
    let Some(header) = Info::read(info).and_then(Info::valid) else { return 0 };
    if usage > 1 {
        return curves::wrong() as u64;
    }
    let Some(mut format) = header.format(info).filter(|_| matches!(header.compression, 0 | 3) && (header.planes == 1 || (1..=16).contains(&(header.planes.saturating_mul(header.depth))))) else { return 0 };
    if let (1, Format::Table(_, table)) = (usage, &mut format) {
        look_up(gdi().entries(dc), info, table);
    }
    if section != 0 && offset % 4 != 0 {
        return 0;
    }
    let used = if let Format::Table(depth, _) = format { if header.used == 0 || usage == 1 { 1 << depth } else { header.used.min(1 << depth) } } else { 0 };
    let height = header.height.abs();
    let image_size = (format.stride(header.width) * height as usize) as u32;
    let compression = if format.depth() == 16 { 3 } else { header.compression };
    let kept = Info { size: 40, height, used, image_size, compression, planes: 1, ..header };
    let Some(dib) = Dib::new(format, kept, section, offset) else {
        // Das Einblenden meldet sonst „Zugriff verweigert“.
        client::set_last_error(if section == 0 { 8 } else { 87 });
        return 0;
    };
    let own = dib.format.is_own();
    let mut bitmap = if own {
        Bitmap { width: header.width, height, logical: (header.width, height), scale: Scale::ONE, bits: dib.bits.cast(), flipped: false, dib: None, is_plain: false, dimension: (0, 0) }
    } else {
        let Some(bitmap) = Bitmap::new(header.width, height) else { return 0 };
        bitmap
    };
    if !bits.is_null() {
        bits.write(dib.bits.cast());
    }
    bitmap.flipped = header.height > 0;
    bitmap.dib = Some(dib);
    gdi().add(Object::Bitmap(bitmap))
}
unsafe fn colors(dc: u64, start: u32, count: u32, work: impl Fn(&mut u32, usize)) -> u32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.dc(dc).map(|dc| dc.bitmap) else { return 0 };
    let Some(Format::Table(_, table)) = gdi.bitmap(bitmap).and_then(|bitmap| bitmap.dib.as_mut()).map(|dib| &mut dib.format) else { return 0 };
    let (start, count) = (start as usize, count as usize);
    table.iter_mut().skip(start).take(count).enumerate().map(|(at, color)| work(color, at)).count() as u32
}
/// Farbtafel des Bilds in diesem DC. Liefert, wie viele Einträge es waren.
#[bridge::export]
pub unsafe extern "system" fn GetDIBColorTable(dc: u64, start: u32, count: u32, to: *mut u32) -> u32 {
    colors(dc, start, count, |color, at| to.add(at).write_unaligned(*color))
}
#[bridge::export]
pub unsafe extern "system" fn SetDIBColorTable(dc: u64, start: u32, count: u32, from: *const u32) -> u32 {
    colors(dc, start, count, |color, at| *color = from.add(at).read_unaligned() & 0xff_ffff)
}
#[bridge::export]
pub unsafe extern "system" fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u8) -> u64 {
    if width == 0 || height == 0 {
        return stock(STOCK);
    }
    // Übliche Tiefen, andere rundet Windows auf.
    let depth = match planes.saturating_mul(depth) {
        0 => 32,
        value => [1, 4, 8, 16, 24, 32].into_iter().find(|&next| value <= next).unwrap_or(0),
    };
    if width < 0 || height < 0 || depth == 0 {
        return curves::wrong() as u64;
    }
    let Some(mut bitmap) = Bitmap::plain(width, height, depth) else {
        client::set_last_error(8);
        return 0;
    };
    if !bits.is_null() {
        bitmap.copy(bits.cast_mut(), usize::MAX, true);
    }
    gdi().add(Object::Bitmap(bitmap))
}
/// BITMAP: Art, Breite, Höhe, Länge einer Zeile, Ebenen und Tiefe, Punkte
#[repr(C)]
pub struct Described {
    kind: i32,
    size: [i32; 2],
    stride: i32,
    depth: [u16; 2],
    bits: nt::Word,
}
#[bridge::export]
pub unsafe extern "system" fn CreateBitmapIndirect(bitmap: *const Described) -> u64 {
    let Described { kind, size: [width, height], stride, depth: [planes, depth], bits } = bitmap.read();
    let tight = (i64::from(width) * i64::from(depth) + 15) / 16 * 2;
    if kind != 0 || width <= 0 || height <= 0 || planes != 1 || stride % 2 != 0 || i64::from(stride) < tight || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) {
        return curves::wrong() as u64;
    }
    let from = bits as usize as *const u8;
    if from.is_null() || i64::from(stride) == tight {
        return CreateBitmap(width, height, 1, depth.into(), from);
    }
    let rows: Vec<u8> = (0..height as usize).flat_map(|y| core::slice::from_raw_parts(from.add(y * stride as usize), tight as usize)).copied().collect();
    CreateBitmap(width, height, 1, depth.into(), rows.as_ptr())
}
#[bridge::export]
pub extern "system" fn CreateDiscardableBitmap(dc: u64, width: i32, height: i32) -> u64 {
    CreateCompatibleBitmap(dc, width, height)
}
/// Ohne Puffer kommt die nötige Größe.
#[bridge::export]
pub unsafe extern "system" fn GetBitmapBits(bitmap: u64, size: i32, bits: *mut u8) -> i32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.bitmap(bitmap) else { return 0 };
    let whole = bitmap.stride() * bitmap.logical.1 as usize;
    let size = usize::try_from(size).unwrap_or(whole);
    (if bits.is_null() { whole } else { bitmap.copy(bits, size, false) }) as i32
}
#[bridge::export]
pub unsafe extern "system" fn SetBitmapBits(bitmap: u64, size: u32, bits: *const u8) -> i32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.bitmap(bitmap).filter(|_| !bits.is_null()) else { return 0 };
    // Eine negative Größe zählt wie die positive.
    bitmap.copy(bits.cast_mut(), (size as i32).unsigned_abs() as usize, true) as i32
}
/// Merkt sich nur eine Größe, mit der niemand etwas macht.
#[bridge::export]
pub unsafe extern "system" fn SetBitmapDimensionEx(bitmap: u64, width: i32, height: i32, old: *mut Point) -> i32 {
    gdi().bitmap(bitmap).map_or(0, |bitmap| {
        let before = core::mem::replace(&mut bitmap.dimension, (width, height));
        if !old.is_null() {
            old.write(before.into());
        }
        1
    })
}
#[bridge::export]
pub unsafe extern "system" fn GetBitmapDimensionEx(bitmap: u64, size: *mut Point) -> i32 {
    gdi().bitmap(bitmap).filter(|_| !size.is_null()).map_or(0, |bitmap| {
        size.write(bitmap.dimension.into());
        1
    })
}
/// Pinsel aus einem Bild, dessen Punkte direkt hinter Kopf und Farbtafel stehen
pub unsafe fn packed(info: *const Info, usage: u32) -> Option<Brush> {
    let header = Info::read(info)?;
    let table = match (header.depth, header.compression) {
        (1 | 4 | 8, 0) => (match usage { 0 if header.size == OLD => 3, 0 => 4, _ => 2 }) * if header.used == 0 { 1 << header.depth } else { header.used.min(256) },
        (_, 0) => 4 * header.used.min(256),
        (_, 3) if header.size == 40 => 12,
        (_, 3) => 0,
        _ => return None,
    };
    let mut source = Source::new(info.cast::<u8>().add((header.size + table) as usize), info)?;
    let mut ink = Ink::Own;
    if let (1.., Format::Table(_, table)) = (usage, &mut source.format) {
        // Welche Farben es sind, sagt erst die Farbtafel beim Zeichnen.
        numbers(info, table);
        ink = Ink::Number;
    }
    let pixels = (0..source.height).flat_map(|y| (0..source.width).map(move |x| (x, y))).map(|(x, y)| source.at(x, y)).collect();
    Some(Brush::Pattern(Pattern { pixels, size: (source.width, source.height), ink, log: (5, 0, info as usize as u64) }))
}
#[bridge::export]
pub unsafe extern "system" fn CreateDIBPatternBrushPt(info: *const Info, usage: u32) -> u64 {
    if usage > 2 {
        return curves::wrong() as u64;
    }
    packed(info, usage).map_or(0, |brush| gdi().add(Object::Brush(brush)))
}
#[bridge::export]
pub unsafe extern "system" fn CreateDIBPatternBrush(memory: u64, usage: u32) -> u64 {
    // Handle und Zeiger sind bei solchem Speicher dasselbe.
    CreateDIBPatternBrushPt(memory as usize as *const Info, usage)
}
#[bridge::export]
pub unsafe extern "system" fn CreateDIBitmap(dc: u64, header: *const Info, flags: u32, bits: *const u8,
    info: *const Info, usage: u32) -> u64 {
    let Some(size) = Info::read(header).and_then(Info::valid) else { return 0 };
    // Wie `CreateCompatibleBitmap`: Ohne DC oder zu einem mit zwei Farben hat auch das Bild nur zwei.
    let mono = {
        let mut gdi = gdi();
        let inside = gdi.dc(dc).map(|dc| if dc.visible.is_none() && !dc.display && dc.record.is_none() && dc.paper.is_none() { dc.bitmap } else { 0 });
        inside.is_none_or(|bitmap| gdi.bitmap(bitmap).is_some_and(|bitmap| bitmap.is_mono()))
    };
    let Some(mut bitmap) = Bitmap::plain(size.width, size.height.abs(), if mono { 1 } else { 32 }) else { return 0 };
    if flags & 4 != 0 {
        let Some(source) = source(&mut gdi(), dc, bits, info, usage) else { return 0 };
        for y in 0..bitmap.height.min(source.height) {
            bitmap.write(y, (0..source.width).map(|x| source.at(x, y)));
        }
    }
    gdi().add(Object::Bitmap(bitmap))
}
/// Holt Zeilen eines Bilds im gewünschten Format. Ohne `bits` oder ohne Farbtiefe nennt es nur, wie das Bild aussieht.
#[bridge::export]
pub unsafe extern "system" fn GetDIBits(_dc: u64, bitmap: u64, start: u32, lines: u32, bits: *mut u8,
    info: *mut Info, _usage: u32) -> i32 {
    let mut gdi = gdi();
    let Some(bitmap) = gdi.bitmap(bitmap) else { return 0 };
    let Some(mut header) = Info::read(info).filter(|header| header.size == OLD || header.size as usize >= size_of::<Info>()) else { return 0 };
    let (own, used) = bitmap.dib.as_ref().map_or((Format::Masks(32, RGB888), 0), |dib| (dib.format.clone(), dib.header.used));
    if header.depth == 0 && !bits.is_null() && lines != 0 {
        return 0;
    }
    if header.depth == 0 {
        (header.width, header.height, header.planes, header.depth) = (bitmap.logical.0, bitmap.logical.1, 1, own.depth() as u16);
        header.compression = if matches!(own, Format::Masks(..)) { 3 } else { 0 };
        (header.used, header.important, header.resolution) = (used, 0, [0; 2]);
        header.image_size = (own.stride(header.width) * header.height as usize) as u32;
        header.write(info);
        return 1;
    }
    let Some(header) = header.valid().filter(|header| lines == 0 || header.planes != 0) else { return 0 };
    if (bits.is_null() || lines == 0) && matches!((header.depth, header.compression), (4, 2) | (8, 1)) {
        return 1;
    }
    let depth = u32::from(header.depth);
    let same = own.depth() == depth;
    let format = match (depth, header.compression) {
        (1 | 4 | 8 | 16, 0 | 3) if same => own,
        (1 | 4 | 8, 0) => Format::Table(depth, dib::table(depth)),
        (16, 0 | 3) => Format::Masks(16, RGB555),
        (24, 0) => Format::Triple,
        (32, 0 | 3) => Format::Masks(32, RGB888),
        _ => return 0,
    };
    // Wie bei `Info::format`
    match &format {
        Format::Table(_, table) => {
            let (to, step) = (info.cast::<u8>().add(header.size as usize), if header.size == OLD { 3 } else { 4 });
            table.iter().enumerate().for_each(|(at, color)| core::ptr::copy_nonoverlapping(color.to_le_bytes().as_ptr(), to.add(at * step), step));
        }
        Format::Masks(_, masks) if header.compression == 3 => info.cast::<u8>().add(40).cast::<[u32; 3]>().write_unaligned(*masks),
        _ => {}
    }
    let (stride, height) = (format.stride(header.width), header.height.saturating_abs());
    Info { image_size: (stride * height as usize) as u32, used: 0, ..header }.write(info);
    if bits.is_null() || lines == 0 {
        return 1;
    }
    // Die Zeilen zählen immer von unten, auch wenn die oberste zuerst im Speicher steht.
    let count = (height as u32).saturating_sub(start).min(lines) as i32;
    let (mut found, mut last) = (0, dib::NO_COLOR);
    for i in 0..count {
        let y = height - 1 - (start as i32 + i);
        let row = bits.add(if header.height < 0 { count - 1 - i } else { i } as usize * stride);
        core::ptr::write_bytes(row, 0, stride);
        if y < bitmap.logical.1 {
            bitmap.read(y).take(header.width as usize).enumerate().for_each(|(x, pixel)| format.write(row, x, if depth == 32 { pixel } else { pixel & 0xff_ffff }, &mut last));
            found += 1;
        }
    }
    found
}
/// Setzt Zeilen eines Bilds, bei positiver Höhe von unten gezählt.
#[bridge::export]
pub unsafe extern "system" fn SetDIBits(dc: u64, bitmap: u64, start: u32, lines: u32, bits: *const u8, info: *const Info,
    usage: u32) -> i32 {
    let mut gdi = gdi();
    let Some(source) = source(&mut gdi, dc, bits, info, usage) else { return 0 };
    let Some(bitmap) = gdi.bitmap(bitmap) else { return 0 };
    // `bits` enthält nur diese Zeilen, die erste davon ist die Zeile `start`.
    let count = (source.height as u32).saturating_sub(start).min(lines) as i32;
    let whole = source.height;
    let part = Source { height: count, ..source };
    for i in 0..count {
        let y = if part.top_down { start as i32 + i } else { source_row(&part, start as i32, i, whole) };
        if (0..bitmap.logical.1).contains(&y) {
            bitmap.write(y, (0..part.width).map(|x| part.at(x, i)));
        }
    }
    count
}
/// Zeile im Bild zur `i`-ten Zeile von oben in einem Stück, das unten bei `start` anfängt
fn source_row(part: &Source, start: i32, i: i32, height: i32) -> i32 {
    height - start - part.height + i
}
