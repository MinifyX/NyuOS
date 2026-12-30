// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder: PNG, JPEG, BMP und selbst angelegte
use crate::{brush::premultiplied, draw::{over, section}, *};
use alloc::{vec, vec::Vec};
use client::kernel32::*;
use nt::Word;

const RGB24: i32 = 0x2_1808;
const RGB32: i32 = 0x2_2009;
const ARGB: i32 = 0x26_200a;
const PARGB: i32 = 0xe_200b;
/// Bytes je Punkt
fn size_of_format(format: i32) -> Option<usize> {
    match format {
        RGB24 => Some(3),
        RGB32 | ARGB | PARGB => Some(4),
        _ => None,
    }
}
/// Größer wird kein Bild aus einer Datei.
const LARGEST: usize = 64 << 20;
const MOST_SIDE: u32 = 8192;

pub struct Image {
    pub width: i32,
    pub height: i32,
    format: i32,
    /// Bytes von einer Zeile zur nächsten, auch rückwärts
    stride: isize,
    /// Gehört dem Programm selbst oder zeigt in `own`.
    bits: *mut u8,
    own: Vec<u32>,
    lock: Option<Lock>,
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
unsafe fn load(place: *const u8, format: i32) -> u32 {
    let bytes = |i: usize| u32::from(place.add(i).read());
    match format {
        RGB24 => 255 << 24 | bytes(2) << 16 | bytes(1) << 8 | bytes(0),
        RGB32 => 255 << 24 | place.cast::<u32>().read_unaligned(),
        ARGB => premultiplied(place.cast::<u32>().read_unaligned()),
        _ => place.cast::<u32>().read_unaligned(),
    }
}
unsafe fn store(place: *mut u8, format: i32, color: u32) {
    match format {
        RGB24 => place.cast::<[u8; 3]>().write([color as u8, (color >> 8) as u8, (color >> 16) as u8]),
        RGB32 => place.cast::<u32>().write_unaligned(color | 255 << 24),
        ARGB => place.cast::<u32>().write_unaligned(plain(color)),
        _ => place.cast::<u32>().write_unaligned(color),
    }
}
/// Rechnet die Durchsicht wieder heraus.
fn plain(color: u32) -> u32 {
    let alpha = color >> 24;
    if matches!(alpha, 0 | 255) {
        return color;
    }
    let part = |shift: u32| (((color >> shift & 255) * 255 + alpha / 2) / alpha).min(255) << shift;
    alpha << 24 | part(16) | part(8) | part(0)
}
impl Image {
    fn new(width: i32, height: i32, format: i32) -> Option<Image> {
        let size = size_of_format(format)?;
        let stride = (width as usize).checked_mul(size)?.next_multiple_of(4);
        let words = stride.checked_mul(height as usize).filter(|&bytes| bytes <= i32::MAX as usize)? / 4;
        let mut own = Vec::new();
        own.try_reserve_exact(words).ok()?;
        own.resize(words, 0u32);
        Some(Image { width, height, format, stride: stride as isize, bits: own.as_mut_ptr().cast(), own, lock: None })
    }
    fn from_pixels(width: i32, height: i32, pixels: Vec<u32>) -> Image {
        let mut image = Image { width, height, format: ARGB, stride: 4 * width as isize, bits: core::ptr::null_mut(), own: pixels, lock: None };
        image.bits = image.own.as_mut_ptr().cast();
        image
    }
    pub fn is_locked(&self) -> bool {
        self.lock.is_some()
    }
    fn place(&self, x: i32, y: i32) -> *mut u8 {
        assert!((0..self.width).contains(&x) && (0..self.height).contains(&y));
        let size = if self.format == RGB24 { 3 } else { 4 };
        self.bits.wrapping_offset(y as isize * self.stride + x as isize * size)
    }
    /// Farbe mit eingerechneter Durchsicht
    pub fn get(&self, x: i32, y: i32) -> u32 {
        unsafe { load(self.place(x, y), self.format) }
    }
    pub fn put(&mut self, x: i32, y: i32, color: u32) {
        unsafe { store(self.place(x, y), self.format, color) }
    }
    fn copy(&self) -> Option<Image> {
        let copy = Image::new(self.width, self.height, self.format)?;
        let row = self.width as usize * size_of_format(self.format)?;
        for y in 0..self.height {
            unsafe { core::ptr::copy_nonoverlapping(self.place(0, y), copy.place(0, y), row) };
        }
        Some(copy)
    }
}

/// 24 oder 32 Bit, unkomprimiert
fn bmp(file: &[u8]) -> Option<Image> {
    let word = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let short = |at: usize| Some(u16::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let (start, width, height, bits) = (word(10)? as usize, word(18)? as i32, word(22)? as i32, short(28)?);
    let sides = 1..=MOST_SIDE;
    if !file.starts_with(b"BM") || word(14)? < 40 || !matches!(word(30)?, 0 | 3) || !sides.contains(&width.try_into().ok()?) || !sides.contains(&height.unsigned_abs()) {
        return None;
    }
    let size = match bits { 24 => 3, 32 => 4, _ => return None };
    let stride = (width as usize * size).next_multiple_of(4);
    let rows = file.get(start..)?.get(..stride * height.unsigned_abs() as usize)?;
    let mut pixels = Vec::with_capacity(width as usize * height.unsigned_abs() as usize);
    for y in 0..height.unsigned_abs() as usize {
        let y = if height > 0 { height as usize - 1 - y } else { y };
        pixels.extend(rows[y * stride..][..width as usize * size].chunks_exact(size).map(|p| 255 << 24 | u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])));
    }
    Some(Image::from_pixels(width, height.abs(), pixels))
}
fn read(file: &[u8]) -> Option<Image> {
    let picture = if grafik::png::is_png(file) {
        grafik::png::read_up_to(file, MOST_SIDE)
    } else if grafik::jpeg::is_jpeg(file) {
        grafik::jpeg::read_up_to(file, MOST_SIDE)
    } else {
        return bmp(file);
    }?;
    Some(Image::from_pixels(picture.width, picture.height, picture.pixels))
}
unsafe fn give_read(file: &[u8], place: *mut u64) -> Status {
    read(file).map_or(UNKNOWN_FORMAT, |image| give(place, image))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromFile(name: *const u16, bitmap: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    if name.is_null() || bitmap.is_null() {
        return INVALID;
    }
    const READ: u32 = 0x8000_0000;
    let file = CreateFileW(name, READ, 1, 0, 3, 0x80, 0);
    if file == client::NO_HANDLE {
        return INVALID;
    }
    let mut bytes = Vec::new();
    let mut part = vec![0u8; 64 << 10];
    loop {
        let mut done = 0;
        if ReadFile(file, part.as_mut_ptr(), part.len() as u32, &mut done, 0) == 0 || done == 0 || bytes.len() > LARGEST {
            break;
        }
        bytes.extend_from_slice(&part[..done as usize]);
    }
    CloseHandle(file);
    give_read(&bytes, bitmap)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromStream(stream: u64, bitmap: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    if stream == 0 || bitmap.is_null() {
        return INVALID;
    }
    let next: unsafe extern "system" fn(Word, *mut u8, u32, *mut u32) -> u32 = com::method(stream, 3);
    let mut bytes = Vec::new();
    let mut part = vec![0u8; 64 << 10];
    loop {
        let mut done = 0;
        let status = next(stream as Word, part.as_mut_ptr(), part.len() as u32, &mut done);
        if status >> 31 != 0 || done == 0 || bytes.len() > LARGEST {
            break;
        }
        bytes.extend_from_slice(&part[..(done as usize).min(part.len())]);
    }
    give_read(&bytes, bitmap)
}
/// Für uns gibt es nur Bilder aus Punkten.
#[bridge::export]
pub unsafe extern "system" fn GdipLoadImageFromStream(stream: u64, image: *mut u64) -> Status {
    GdipCreateBitmapFromStream(stream, image)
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
    let Some(size) = size_of_format(format) else { return NOT_IMPLEMENTED };
    if bits.is_null() {
        return Image::new(width, height, format).map_or(NO_MEMORY, |image| give(bitmap, image));
    }
    // Kürzere Zeilen überlappen sich, das erlaubt auch Windows.
    if stride % 4 != 0 || (width as usize).checked_mul(size).is_none() {
        return INVALID;
    }
    give(bitmap, Image { width, height, format, stride: stride as isize, bits, own: Vec::new(), lock: None })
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
    let Some(size) = size_of_format(format) else { return INVALID };
    let mut copy = Vec::new();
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
/// Bewegte Bilder kennen wir nicht, jedes hat genau eins.
#[bridge::export]
pub unsafe extern "system" fn GdipImageSelectActiveFrame(image: u64, kind: *const [u8; 16], number: u32) -> Status {
    match (image, kind.is_null(), number) {
        (0, ..) | (_, true, _) => INVALID,
        (_, _, 0) => OK,
        _ => WIN32_ERROR,
    }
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
