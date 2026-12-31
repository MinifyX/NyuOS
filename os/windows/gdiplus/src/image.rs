// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder im Speicher: Punkte in vielen Farbordnungen, dazu Farbtabelle, Auflösung und Angaben aus der Datei
use crate::{brush::premultiplied, draw::{over, section}, *};
use alloc::{vec, vec::Vec};
use nt::Word;

const RGB24: i32 = 0x2_1808;
pub const RGB32: i32 = 0x2_2009;
pub const ARGB: i32 = 0x26_200a;
pub const PARGB: i32 = 0xe_200b;
const RGB555: i32 = 0x2_1005;
const RGB565: i32 = 0x2_1006;
const ARGB1555: i32 = 0x6_1007;
const INDEXED1: i32 = 0x3_0101;
const INDEXED4: i32 = 0x3_0402;
const INDEXED8: i32 = 0x3_0803;
/// Bits je Punkt
fn bits_of_format(format: i32) -> Option<usize> {
    match format {
        INDEXED1 | INDEXED4 | INDEXED8 | RGB555 | RGB565 | ARGB1555 | RGB24 | RGB32 | ARGB | PARGB => Some((format >> 8 & 0xff) as usize),
        _ => None,
    }
}
/// Bytes je Punkt, wenn jeder seine eigene Farbe hat
fn size_of_format(format: i32) -> Option<usize> {
    bits_of_format(format).filter(|&bits| bits > 8).map(|bits| bits / 8)
}
/// Zeilen beginnen auf ganzen vier Bytes.
fn stride_of(width: i32, format: i32) -> Option<usize> {
    Some((width as usize).checked_mul(bits_of_format(format)?)?.div_ceil(8).next_multiple_of(4))
}
pub struct Image {
    pub width: i32,
    pub height: i32,
    format: i32,
    /// Bytes von einer Zeile zur nächsten, auch rückwärts
    stride: isize,
    /// Gehört dem Programm selbst oder zeigt in `_own`.
    bits: *mut u8,
    /// Hält nur den Speicher, gelesen wird über `bits`.
    _own: Vec<u32>,
    lock: Option<Lock>,
    /// Punkte je Zoll, quer und hoch
    pub density: [f32; 2],
    /// Aus welcher Art Datei es kommt, siehe `codec`
    pub raw: u8,
    pub properties: Vec<Property>,
    /// Alle Bilder eines bewegten, sonst leer
    pub frames: Vec<Vec<u32>>,
    palette: Vec<u32>,
    palette_flags: u32,
}
/// Angabe aus der Datei, etwa wie lange ein Bild steht
#[derive(Clone)]
pub struct Property {
    pub id: u32,
    pub kind: u16,
    pub bytes: Vec<u8>,
}
struct Lock {
    area: [i32; 4],
    write: bool,
    /// Eigener Platz für eine andere Farbordnung
    copy: Vec<u32>,
}
/// BitmapData
#[repr(C)]
pub struct Data {
    width: u32,
    height: u32,
    stride: i32,
    format: i32,
    first: Word,
    reserved: Word,
}
/// Die sechzehn alten Farben, danach bei 256 noch 216 gleichmäßig verteilte
fn usual_palette(format: i32) -> (Vec<u32>, u32) {
    let old = (0..16u32).map(|i| match i {
        7 => 0xff80_8080,
        8 => 0xffc0_c0c0,
        _ => {
            let level = if i > 8 { 0xff } else { 0x80 };
            255 << 24 | (i & 1) * level << 16 | (i >> 1 & 1) * level << 8 | (i >> 2 & 1) * level
        }
    });
    match format {
        INDEXED1 => (vec![0xff00_0000, 0xffff_ffff], 2),
        INDEXED4 => (old.collect(), 0),
        INDEXED8 => (old.chain([0; 24]).chain((0..216).map(|i| 255 << 24 | i / 36 * 0x33 << 16 | i / 6 % 6 * 0x33 << 8 | i % 6 * 0x33)).collect(), 4),
        _ => (Vec::new(), 0),
    }
}
/// Fünf oder sechs Bits auf acht gestreckt
fn stretched(value: u32, bits: u32) -> u32 {
    let value = value & (1 << bits) - 1;
    value << (8 - bits) | value >> (2 * bits - 8)
}
unsafe fn load(place: *const u8, format: i32) -> u32 {
    let bytes = |i: usize| u32::from(place.add(i).read());
    match format {
        RGB24 => 255 << 24 | bytes(2) << 16 | bytes(1) << 8 | bytes(0),
        RGB32 => 255 << 24 | place.cast::<u32>().read_unaligned(),
        ARGB => premultiplied(place.cast::<u32>().read_unaligned()),
        RGB565 => {
            let value = bytes(1) << 8 | bytes(0);
            255 << 24 | stretched(value >> 11, 5) << 16 | stretched(value >> 5, 6) << 8 | stretched(value, 5)
        }
        RGB555 | ARGB1555 => {
            let value = bytes(1) << 8 | bytes(0);
            if format == ARGB1555 && value >> 15 == 0 { 0 } else { 255 << 24 | stretched(value >> 10, 5) << 16 | stretched(value >> 5, 5) << 8 | stretched(value, 5) }
        }
        _ => place.cast::<u32>().read_unaligned(),
    }
}
unsafe fn store(place: *mut u8, format: i32, color: u32) {
    match format {
        RGB24 => place.cast::<[u8; 3]>().write([color as u8, (color >> 8) as u8, (color >> 16) as u8]),
        RGB32 => place.cast::<u32>().write_unaligned(color | 255 << 24),
        ARGB => place.cast::<u32>().write_unaligned(plain(color)),
        RGB565 => place.cast::<u16>().write_unaligned((color >> 19 << 11 & 0xf800 | color >> 10 << 5 & 0x7e0 | color >> 3 & 31) as u16),
        RGB555 | ARGB1555 => {
            let solid = if format == ARGB1555 { color >> 31 << 15 } else { 0 };
            place.cast::<u16>().write_unaligned((solid | color >> 19 << 10 & 0x7c00 | color >> 11 << 5 & 0x3e0 | color >> 3 & 31) as u16);
        }
        _ => place.cast::<u32>().write_unaligned(color),
    }
}
/// Rechnet die Durchsicht wieder heraus.
pub fn plain(color: u32) -> u32 {
    let alpha = color >> 24;
    if matches!(alpha, 0 | 255) {
        return color;
    }
    let part = |shift: u32| (((color >> shift & 255) * 255 + alpha / 2) / alpha).min(255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}
impl Image {
    pub fn new(width: i32, height: i32, format: i32) -> Option<Image> {
        let stride = stride_of(width, format)?;
        let words = stride.checked_mul(height as usize).filter(|&bytes| bytes <= i32::MAX as usize)? / 4;
        let mut own = Vec::new();
        own.try_reserve_exact(words).ok()?;
        own.resize(words, 0u32);
        Some(Image::over(width, height, format, stride as isize, own.as_mut_ptr().cast(), own))
    }
    fn over(width: i32, height: i32, format: i32, stride: isize, bits: *mut u8, own: Vec<u32>) -> Image {
        let (palette, palette_flags) = usual_palette(format);
        Image { width, height, format, stride, bits, _own: own, lock: None, density: [96.0; 2], raw: crate::codec::IN_MEMORY, properties: Vec::new(), frames: Vec::new(), palette, palette_flags }
    }
    pub fn from_pixels(width: i32, height: i32, mut pixels: Vec<u32>) -> Image {
        Image::over(width, height, ARGB, 4 * width as isize, pixels.as_mut_ptr().cast(), pixels)
    }
    pub fn has_alpha(&self) -> bool {
        self.format & 0x4_0000 != 0 || self.format == PARGB
    }
    pub fn is_locked(&self) -> bool {
        self.lock.is_some()
    }
    fn place(&self, x: i32, y: i32) -> *mut u8 {
        assert!((0..self.width).contains(&x) && (0..self.height).contains(&y));
        let bits = bits_of_format(self.format).unwrap_or(32) as isize;
        self.bits.wrapping_offset(y as isize * self.stride + x as isize * bits / 8)
    }
    /// Wo die Nummer einer Farbe in ihrem Byte steht: Verschiebung und Maske
    fn spot(&self, x: i32) -> (u32, u8) {
        match self.format {
            INDEXED1 => (7 - x as u32 % 8, 1),
            INDEXED4 => (4 - x as u32 % 2 * 4, 15),
            _ => (0, 255),
        }
    }
    fn is_indexed(&self) -> bool {
        !self.palette.is_empty()
    }
    /// Farbe mit eingerechneter Durchsicht
    pub fn get(&self, x: i32, y: i32) -> u32 {
        let place = self.place(x, y);
        if self.is_indexed() {
            let (shift, mask) = self.spot(x);
            let number = unsafe { place.read() } >> shift & mask;
            return self.palette.get(usize::from(number)).map_or(0xff00_0000, |&color| premultiplied(color));
        }
        unsafe { load(place, self.format) }
    }
    pub fn put(&mut self, x: i32, y: i32, color: u32) {
        let place = self.place(x, y);
        if self.is_indexed() {
            let (shift, mask) = self.spot(x);
            let far = |other: u32| [24, 16, 8, 0].iter().map(|&s| (color >> s & 255).abs_diff(other >> s & 255).pow(2)).sum::<u32>();
            let number = (0..self.palette.len().min(usize::from(mask) + 1)).min_by_key(|&i| far(self.palette[i])).unwrap_or(0) as u8;
            unsafe { place.write(place.read() & !(mask << shift) | number << shift) };
            return;
        }
        unsafe { store(place, self.format, color) }
    }
    pub fn copy(&self) -> Option<Image> {
        let mut copy = Image::new(self.width, self.height, self.format)?;
        (copy.density, copy.raw, copy.properties, copy.frames) = (self.density, self.raw, self.properties.clone(), self.frames.clone());
        (copy.palette, copy.palette_flags) = (self.palette.clone(), self.palette_flags);
        let row = (self.width as usize * bits_of_format(self.format)?).div_ceil(8);
        for y in 0..self.height {
            unsafe { core::ptr::copy_nonoverlapping(self.place(0, y), copy.place(0, y), row) };
        }
        Some(copy)
    }
    /// Ein Stück als eigenes Bild. Es muss ganz im Bild liegen.
    pub fn part(&self, area: &grafik::Rect, mut work: impl FnMut(u32) -> u32) -> Option<Image> {
        if area.is_empty() || area.left < 0 || area.top < 0 || area.right > self.width || area.bottom > self.height {
            return None;
        }
        let mut new = Image::new(area.width(), area.height(), PARGB)?;
        for y in 0..area.height() {
            (0..area.width()).for_each(|x| new.put(x, y, work(self.get(area.left + x, area.top + y))));
        }
        new.density = self.density;
        Some(new)
    }
}

/// Mit `bits` zeichnet alles gleich in den Speicher des Programms.
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromScan0(width: i32, height: i32, stride: i32, format: i32, bits: *mut u8, bitmap: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    if bitmap.is_null() || width <= 0 || height <= 0 {
        return INVALID;
    }
    if bits_of_format(format).is_none() {
        return NOT_IMPLEMENTED;
    }
    if bits.is_null() {
        return Image::new(width, height, format).map_or(NO_MEMORY, |image| give(bitmap, image));
    }
    // Kürzere Zeilen überlappen sich, das erlaubt auch Windows.
    if stride % 4 != 0 || stride_of(width, format).is_none() {
        return INVALID;
    }
    give(bitmap, Image::over(width, height, format, stride as isize, bits, Vec::new()))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneImage(image: u64, clone: *mut u64) -> Status {
    let Some(image) = take::<Image>(image) else { return INVALID };
    if image.is_locked() {
        return BUSY;
    }
    image.copy().map_or(NO_MEMORY, |copy| give(clone, copy))
}
#[bridge::export]
pub unsafe extern "system" fn GdipDisposeImage(image: u64) -> Status {
    drop_of::<Image>(image)
}

const READ: u32 = 1;
const WRITE: u32 = 2;
const THEIR_BUFFER: u32 = 4;
#[bridge::export]
pub unsafe extern "system" fn GdipBitmapLockBits(bitmap: u64, area: *const [i32; 4], flags: u32, format: i32, data: *mut Data) -> Status {
    let (Some(image), false) = (take::<Image>(bitmap), data.is_null()) else { return INVALID };
    if image.is_locked() {
        return WRONG_STATE;
    }
    let [x, y, width, height] = if area.is_null() { [0, 0, image.width, image.height] } else { area.read_unaligned() };
    let inside = |from: i32, length: i32, most: i32| from >= 0 && length > 0 && from.checked_add(length).is_some_and(|end| end <= most);
    if !inside(x, width, image.width) || !inside(y, height, image.height) || flags & !(READ | WRITE | THEIR_BUFFER) != 0 {
        return INVALID;
    }
    let mut copy = Vec::new();
    // Nummern von Farben gibt es nur, wie sie im Bild stehen, und nur ab einem ganzen Byte.
    let is_whole = x as usize * bits_of_format(format).unwrap_or(0) % 8 == 0;
    let size = match size_of_format(format) {
        Some(size) => size,
        None if format == image.format && is_whole && flags & THEIR_BUFFER == 0 => 0,
        None if format == image.format && is_whole && (*data).first != 0 => return lend_numbers(image, [x, y, width, height], flags, &mut *data),
        None => return INVALID,
    };
    if flags & THEIR_BUFFER == 0 {
        if format == image.format {
            data.write(Data { width: width as u32, height: height as u32, stride: image.stride as i32, format, first: image.place(x, y) as Word, reserved: 0 });
            image.lock = Some(Lock { area: [x, y, width, height], write: false, copy });
            return OK;
        }
        let stride = (width as usize * size).next_multiple_of(4);
        copy = vec![0u32; stride / 4 * height as usize];
        data.write(Data { width: width as u32, height: height as u32, stride: stride as i32, format, first: copy.as_mut_ptr() as Word, reserved: 0 });
    } else if (*data).first == 0 {
        return INVALID;
    }
    ((*data).width, (*data).height, (*data).format) = (width as u32, height as u32, format);
    if flags & READ != 0 {
        each(&*data, size, |place, dx, dy| store(place, format, image.get(x + dx, y + dy)));
    }
    image.lock = Some(Lock { area: [x, y, width, height], write: flags & WRITE != 0, copy });
    OK
}
/// Kopiert Nummern von Farben in den Platz des Programms.
unsafe fn lend_numbers(image: &mut Image, [x, y, width, height]: [i32; 4], flags: u32, data: &mut Data) -> Status {
    (data.width, data.height, data.format) = (width as u32, height as u32, image.format);
    if flags & READ != 0 {
        image.numbers([x, y, width, height], data, true);
    }
    image.lock = Some(Lock { area: [x, y, width, height], write: flags & WRITE != 0, copy: Vec::new() });
    OK
}
impl Image {
    unsafe fn numbers(&self, [x, y, width, height]: [i32; 4], data: &Data, out: bool) {
        let row = (width as usize * bits_of_format(self.format).unwrap_or(8)).div_ceil(8);
        for line in 0..height {
            let theirs = (data.first as *mut u8).wrapping_offset(line as isize * data.stride as isize);
            let own = self.place(x, y + line);
            if out { core::ptr::copy(own, theirs, row) } else { core::ptr::copy(theirs, own, row) }
        }
    }
}
unsafe fn each(data: &Data, size: usize, mut work: impl FnMut(*mut u8, i32, i32)) {
    for y in 0..data.height as i32 {
        let row = (data.first as *mut u8).wrapping_offset(y as isize * data.stride as isize);
        (0..data.width as i32).for_each(|x| work(row.wrapping_add(x as usize * size), x, y));
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipBitmapUnlockBits(bitmap: u64, data: *mut Data) -> Status {
    let (Some(image), false) = (take::<Image>(bitmap), data.is_null()) else { return INVALID };
    let Some(lock) = image.lock.take() else { return WIN32_ERROR };
    if lock.write {
        let [x, y, width, height] = lock.area;
        let given = data.read();
        if image.is_indexed() && given.format == image.format {
            image.numbers([x, y, width, height], &given, false);
            return OK;
        }
        let Some(size) = size_of_format(given.format) else { return INVALID };
        // Wie groß das Stück ist, haben wir selbst festgelegt.
        let first = if lock.copy.is_empty() { given.first } else { lock.copy.as_ptr() as Word };
        let safe = Data { width: width as u32, height: height as u32, first, ..given };
        each(&safe, size, |place, dx, dy| image.put(x + dx, y + dy, load(place, given.format)));
    }
    OK
}

/// Für GDI. Wo das Bild durchsichtig ist, scheint der Hintergrund durch.
#[bridge::export]
pub unsafe extern "system" fn GdipCreateHBITMAPFromBitmap(bitmap: u64, handle: *mut u64, background: u32) -> Status {
    let (Some(image), false) = (take::<Image>(bitmap), handle.is_null()) else { return INVALID };
    let Some((new, bits)) = section(image.width, image.height) else { return NO_MEMORY };
    let under = premultiplied(background);
    for y in 0..image.height {
        for x in 0..image.width {
            bits.add((y * image.width + x) as usize).write(over(under, image.get(x, y)));
        }
    }
    handle.write(new);
    OK
}
/// Ein Symbol mit der Durchsicht des Bilds
#[bridge::export]
pub unsafe extern "system" fn GdipCreateHICONFromBitmap(bitmap: u64, icon: *mut u64) -> Status {
    /// ICONINFO
    #[repr(C)]
    struct IconInfo {
        icon: i32,
        x: u32,
        y: u32,
        mask: Word,
        color: Word,
    }
    #[bridge::import]
    #[link(name = "user32", kind = "raw-dylib")]
    extern "system" {
        fn CreateIconIndirect(info: *const IconInfo) -> u64;
    }
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn CreateBitmap(width: i32, height: i32, planes: u32, bits: u32, data: *const u8) -> u64;
        fn DeleteObject(object: u64) -> i32;
    }
    let (Some(image), false) = (take::<Image>(bitmap), icon.is_null()) else { return INVALID };
    if image.is_locked() {
        return BUSY;
    }
    let Some((color, bits)) = section(image.width, image.height) else { return NO_MEMORY };
    for y in 0..image.height {
        (0..image.width).for_each(|x| bits.add((y * image.width + x) as usize).write(plain(image.get(x, y))));
    }
    // Eine leere Maske, es zählt die Durchsicht der Farben. Ihre Zeilen gehen auf ganze 16 Bit.
    let none = vec![0u8; (image.width as usize).div_ceil(16) * 2 * image.height as usize];
    let mask = CreateBitmap(image.width, image.height, 1, 1, none.as_ptr());
    let new = CreateIconIndirect(&IconInfo { icon: 1, x: 0, y: 0, mask: mask as Word, color: color as Word });
    DeleteObject(mask);
    DeleteObject(color);
    if new == 0 {
        return WIN32_ERROR;
    }
    icon.write(new);
    OK
}
/// 0 bis 3 drehen um Viertel nach rechts, 4 bis 7 spiegeln danach noch links und rechts.
#[bridge::export]
pub unsafe extern "system" fn GdipImageRotateFlip(image: u64, kind: i32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| (0..=7).contains(&kind)) else { return INVALID };
    if image.is_locked() {
        return BUSY;
    }
    let (turns, flips) = (kind & 3, kind & 4 != 0);
    let (width, height) = if turns % 2 == 0 { (image.width, image.height) } else { (image.height, image.width) };
    let Some(mut new) = Image::new(width, height, image.format) else { return NO_MEMORY };
    new.density = if turns % 2 == 0 { image.density } else { [image.density[1], image.density[0]] };
    for y in 0..height {
        for x in 0..width {
            let turned = if flips { width - 1 - x } else { x };
            let (from_x, from_y) = match turns {
                0 => (turned, y),
                1 => (y, image.height - 1 - turned),
                2 => (image.width - 1 - turned, image.height - 1 - y),
                _ => (image.width - 1 - y, turned),
            };
            new.put(x, y, image.get(from_x, from_y));
        }
    }
    *image = new;
    OK
}
/// Kennungen für Bilder nacheinander und für Seiten
const TIME: [u8; 16] = [0xf5, 0x9a, 0xdb, 0x6a, 0x66, 0xb0, 0x4c, 0x4a, 0x85, 0x43, 0x1f, 0x83, 0x25, 0x11, 0xf4, 0x5f];
const PAGE: [u8; 16] = [0x86, 0xdc, 0x62, 0x74, 0x80, 0x61, 0x7e, 0x4c, 0x8e, 0x3f, 0xee, 0x73, 0x33, 0xa7, 0xa4, 0x83];
#[bridge::export]
pub unsafe extern "system" fn GdipImageSelectActiveFrame(image: u64, kind: *const [u8; 16], number: u32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !kind.is_null()) else { return INVALID };
    if number == 0 && image.frames.is_empty() {
        return OK;
    }
    let Some(frame) = image.frames.get(number as usize) else { return WIN32_ERROR };
    if image.is_locked() {
        return BUSY;
    }
    let (width, frame) = (image.width, frame.clone());
    (0..).zip(&frame).for_each(|(i, &color)| image.put(i % width, i / width, premultiplied(color)));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipImageGetFrameCount(image: u64, _kind: *const [u8; 16], count: *mut u32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(count, image.frames.len().max(1) as u32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipImageGetFrameDimensionsCount(image: u64, count: *mut u32) -> Status {
    if image == 0 { INVALID } else { put(count, 1) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipImageGetFrameDimensionsList(image: u64, list: *mut [u8; 16], count: u32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| count == 1) else { return INVALID };
    put(list, if image.frames.is_empty() { PAGE } else { TIME })
}

// ---- Eigenschaften ----
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageType(image: u64, kind: *mut i32) -> Status {
    if image == 0 { INVALID } else { put(kind, 1) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImagePixelFormat(image: u64, format: *mut i32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(format, image.format))
}
/// Durchsicht, dazu bei Dateien: Größe und Auflösung stehen darin, gelesen wird nur.
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageFlags(image: u64, flags: *mut u32) -> Status {
    let Some(image) = take::<Image>(image) else { return INVALID };
    let alpha = if image.has_alpha() || image.is_indexed() { 2 } else { 0 };
    put(flags, alpha | if image.raw == crate::codec::IN_MEMORY { 0 } else { 0x1_3010 })
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageDimension(image: u64, width: *mut f32, height: *mut f32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !height.is_null()) else { return INVALID };
    height.write(image.height as f32);
    put(width, image.width as f32)
}
/// Immer in Punkten
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageBounds(image: u64, area: *mut [f32; 4], unit: *mut i32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !area.is_null()) else { return INVALID };
    area.write_unaligned([0.0, 0.0, image.width as f32, image.height as f32]);
    put(unit, 2)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageHorizontalResolution(image: u64, result: *mut f32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(result, image.density[0]))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageVerticalResolution(image: u64, result: *mut f32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(result, image.density[1]))
}
#[bridge::export]
pub unsafe extern "system" fn GdipBitmapSetResolution(image: u64, x: f32, y: f32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| x > 0.0 && y > 0.0 && x.is_finite() && y.is_finite()) else { return INVALID };
    image.density = [x, y];
    OK
}
unsafe fn pixel<'a>(image: u64, x: i32, y: i32) -> Result<&'a mut Image, Status> {
    let image = take::<Image>(image).filter(|image| (0..image.width).contains(&x) && (0..image.height).contains(&y)).ok_or(INVALID)?;
    if image.is_locked() { Err(BUSY) } else { Ok(image) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipBitmapGetPixel(image: u64, x: i32, y: i32, color: *mut u32) -> Status {
    match pixel(image, x, y) {
        Ok(image) if image.format == ARGB => put(color, image.place(x, y).cast::<u32>().read_unaligned()),
        Ok(image) => put(color, plain(image.get(x, y))),
        Err(status) => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipBitmapSetPixel(image: u64, x: i32, y: i32, color: u32) -> Status {
    match pixel(image, x, y) {
        Ok(image) if image.format == ARGB => image.place(x, y).cast::<u32>().write_unaligned(color),
        // Wo es keine Durchsicht gibt, zählt sie nicht.
        Ok(image) if !image.has_alpha() && !image.is_indexed() => image.put(x, y, color | 255 << 24),
        Ok(image) => image.put(x, y, premultiplied(color)),
        Err(status) => return status,
    }
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneBitmapAreaI(x: i32, y: i32, width: i32, height: i32, format: i32, image: u64, clone: *mut u64) -> Status {
    let Some(image) = take::<Image>(image) else { return INVALID };
    if image.is_locked() {
        return BUSY;
    }
    let format = if format == 0 { image.format } else { format };
    let fits = |from: i32, length: i32, most: i32| from >= 0 && length > 0 && from.checked_add(length).is_some_and(|end| end <= most);
    if !fits(x, width, image.width) || !fits(y, height, image.height) {
        return NO_MEMORY;
    }
    let Some(mut new) = Image::new(width, height, format) else { return NO_MEMORY };
    (new.density, new.raw) = (image.density, image.raw);
    if format == image.format {
        (new.palette, new.palette_flags) = (image.palette.clone(), image.palette_flags);
    }
    for at in 0..height {
        (0..width).for_each(|across| new.put(across, at, image.get(x + across, y + at)));
    }
    give(clone, new)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCloneBitmapArea(x: f32, y: f32, width: f32, height: f32, format: i32, image: u64, clone: *mut u64) -> Status {
    let [x, y, width, height] = [x, y, width, height].map(|value| crate::matrix::round(value.into()));
    GdipCloneBitmapAreaI(x, y, width, height, format, image, clone)
}
/// Ohne Größe wird es 120 Punkte groß.
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageThumbnail(image: u64, width: u32, height: u32, small: *mut u64, _callback: usize, _data: u64) -> Status {
    if image == 0 || small.is_null() || width > 8192 || height > 8192 {
        return INVALID;
    }
    let (width, height) = if width == 0 || height == 0 { (120, 120) } else { (width as i32, height as i32) };
    let mut new = 0;
    let status = GdipCreateBitmapFromScan0(width, height, 0, PARGB, core::ptr::null_mut(), &mut new);
    if status != OK {
        return status;
    }
    let mut graphics = 0;
    let mut status = crate::draw::GdipGetImageGraphicsContext(new, &mut graphics);
    if status == OK {
        status = crate::draw::GdipDrawImageRectI(graphics, image, 0, 0, width, height);
        crate::draw::GdipDeleteGraphics(graphics);
    }
    if status == OK { put(small, new) } else { (GdipDisposeImage(new), status).1 }
}
/// ColorPalette: Merkmale, Anzahl, Farben. Auch ohne Tabelle ist Platz für eine Farbe.
#[bridge::export]
pub unsafe extern "system" fn GdipGetImagePaletteSize(image: u64, size: *mut i32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(size, 8 + 4 * image.palette.len().max(1) as i32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetImagePalette(image: u64, target: *mut u32, size: i32) -> Status {
    let Some(image) = take::<Image>(image).filter(|image| !target.is_null() && size as i64 >= 8 + 4 * image.palette.len() as i64) else { return INVALID };
    target.write(image.palette_flags);
    target.add(1).write(image.palette.len() as u32);
    target.add(2).copy_from_nonoverlapping(image.palette.as_ptr(), image.palette.len());
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetImagePalette(image: u64, palette: *const u32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !palette.is_null()) else { return INVALID };
    let count = palette.add(1).read();
    if !(1..=256).contains(&count) {
        return INVALID;
    }
    if image.is_indexed() {
        image.palette = (0..count as usize).map(|i| palette.add(2 + i).read()).collect();
        image.palette_flags = palette.read();
    }
    OK
}

// ---- Angaben aus der Datei ----
/// PropertyItem
#[repr(C)]
pub struct Item {
    id: u32,
    length: u32,
    kind: u16,
    value: Word,
}
const NO_PROPERTY: Status = 19;
#[bridge::export]
pub unsafe extern "system" fn GdipGetPropertyCount(image: u64, count: *mut u32) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(count, image.properties.len() as u32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPropertyIdList(image: u64, count: u32, list: *mut u32) -> Status {
    let Some(image) = take::<Image>(image).filter(|image| !list.is_null() && count as usize == image.properties.len()) else { return INVALID };
    image.properties.iter().enumerate().for_each(|(i, property)| list.add(i).write(property.id));
    OK
}
fn size_of_properties(all: &[Property]) -> usize {
    all.iter().map(|property| size_of::<Item>() + property.bytes.len()).sum()
}
/// Erst alle Einträge, dahinter ihre Werte
unsafe fn write_properties(all: &[Property], target: *mut Item) {
    let mut next = target.add(all.len()).cast::<u8>();
    for (i, property) in all.iter().enumerate() {
        next.copy_from_nonoverlapping(property.bytes.as_ptr(), property.bytes.len());
        target.add(i).write_unaligned(Item { id: property.id, length: property.bytes.len() as u32, kind: property.kind, value: next as Word });
        next = next.add(property.bytes.len());
    }
}
unsafe fn property<'a>(image: u64, id: u32) -> Result<&'a [Property], Status> {
    let image = take::<Image>(image).ok_or(INVALID)?;
    let at = image.properties.iter().position(|property| property.id == id).ok_or(NO_PROPERTY)?;
    Ok(&image.properties[at..=at])
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPropertyItemSize(image: u64, id: u32, size: *mut u32) -> Status {
    property(image, id).map_or_else(|status| status, |one| put(size, size_of_properties(one) as u32))
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPropertyItem(image: u64, id: u32, size: u32, target: *mut Item) -> Status {
    match property(image, id) {
        Ok(one) if !target.is_null() && size as usize >= size_of_properties(one) => (write_properties(one, target), OK).1,
        Ok(_) => INVALID,
        Err(status) => status,
    }
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetPropertySize(image: u64, size: *mut u32, count: *mut u32) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !count.is_null()) else { return INVALID };
    count.write(image.properties.len() as u32);
    put(size, size_of_properties(&image.properties) as u32)
}
#[bridge::export]
pub unsafe extern "system" fn GdipGetAllPropertyItems(image: u64, size: u32, count: u32, target: *mut Item) -> Status {
    let Some(image) = take::<Image>(image).filter(|_| !target.is_null()) else { return INVALID };
    if count as usize != image.properties.len() || (size as usize) < size_of_properties(&image.properties) {
        return INVALID;
    }
    write_properties(&image.properties, target);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipSetPropertyItem(image: u64, item: *const Item) -> Status {
    let (Some(image), Some(item)) = (take::<Image>(image), item.as_ref()) else { return INVALID };
    if item.value == 0 && item.length > 0 {
        return INVALID;
    }
    let bytes = if item.length == 0 { Vec::new() } else { core::slice::from_raw_parts(item.value as *const u8, item.length as usize).to_vec() };
    image.properties.retain(|property| property.id != item.id);
    image.properties.push(Property { id: item.id, kind: item.kind, bytes });
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GdipRemovePropertyItem(image: u64, id: u32) -> Status {
    let Some(image) = take::<Image>(image) else { return INVALID };
    let count = image.properties.len();
    image.properties.retain(|property| property.id != id);
    if image.properties.len() < count { OK } else { 1 }
}
macro_rules! sizes {
    ($($name:ident $field:ident)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $name(image: u64, size: *mut u32) -> Status {
            let Some(image) = take::<Image>(image).filter(|_| !size.is_null()) else { return INVALID };
            size.write(image.$field as u32);
            OK
        }
    )* };
}
sizes! { GdipGetImageWidth width GdipGetImageHeight height }
