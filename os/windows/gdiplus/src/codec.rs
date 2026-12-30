// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder aus Dateien, Strömen, GDI und Ressourcen und wieder zurück. Geschrieben werden PNG und BMP.
use crate::{draw::section, image::*, *};
use alloc::{vec, vec::Vec};
use base::text::utf16;
use client::kernel32::*;
use nt::Word;

/// Größer wird kein Bild aus einer Datei.
const LARGEST: usize = 64 << 20;
const MOST_SIDE: u32 = 8192;
/// Letztes Byte der Kennung eines Formats, der Rest ist bei allen gleich
pub const IN_MEMORY: u8 = 0xaa;
const BMP: u8 = 0xab;
const JPEG: u8 = 0xae;
const PNG: u8 = 0xaf;
const GIF: u8 = 0xb0;
const TIFF: u8 = 0xb1;
const ICON: u8 = 0xb5;
fn format_id(kind: u8) -> [u8; 16] {
    [kind, 0x3c, 0x6b, 0xb9, 0x28, 7, 0xd3, 0x11, 0x9d, 0x7b, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e]
}
/// Leser und Schreiber: Nummer in der Kennung, Format, Name, Endungen, Art, Merkmale und woran man die Datei erkennt
struct Codec {
    number: u8,
    format: u8,
    name: &'static str,
    ends: &'static str,
    mime: &'static str,
    starts: &'static [&'static [u8]],
    writes: bool,
}
static CODECS: [Codec; 6] = [
    Codec { number: 0, format: BMP, name: "BMP", ends: "*.BMP;*.DIB;*.RLE", mime: "image/bmp", starts: &[b"BM"], writes: true },
    Codec { number: 1, format: JPEG, name: "JPEG", ends: "*.JPG;*.JPEG;*.JPE;*.JFIF", mime: "image/jpeg", starts: &[b"\xff\xd8"], writes: false },
    Codec { number: 2, format: GIF, name: "GIF", ends: "*.GIF", mime: "image/gif", starts: &[b"GIF89a", b"GIF87a"], writes: false },
    Codec { number: 5, format: TIFF, name: "TIFF", ends: "*.TIF;*.TIFF", mime: "image/tiff", starts: &[b"II", b"MM"], writes: false },
    Codec { number: 6, format: PNG, name: "PNG", ends: "*.PNG", mime: "image/png", starts: &[b"\x89PNG\r\n\x1a\n"], writes: true },
    Codec { number: 7, format: ICON, name: "ICO", ends: "*.ICO", mime: "image/x-icon", starts: &[b"\0\0\x01\0"], writes: false },
];
fn codec_id(number: u8) -> [u8; 16] {
    [number, 0xf4, 0x7c, 0x55, 4, 0x1a, 0xd3, 0x11, 0x9a, 0x73, 0, 0, 0xf8, 0x1e, 0xf3, 0x2e]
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
    let size = match bits {
        24 => 3,
        32 => 4,
        _ => return grafik::icon::read(&file[14..], false).map(from_picture),
    };
    let stride = (width as usize * size).next_multiple_of(4);
    let rows = file.get(start..)?.get(..stride * height.unsigned_abs() as usize)?;
    let mut pixels = Vec::with_capacity(width as usize * height.unsigned_abs() as usize);
    for y in 0..height.unsigned_abs() as usize {
        let y = if height > 0 { height as usize - 1 - y } else { y };
        pixels.extend(rows[y * stride..][..width as usize * size].chunks_exact(size).map(|p| 255 << 24 | u32::from(p[2]) << 16 | u32::from(p[1]) << 8 | u32::from(p[0])));
    }
    Some(Image::from_pixels(width, height.abs(), pixels))
}
fn from_picture(picture: grafik::png::Picture) -> Image {
    Image::from_pixels(picture.width, picture.height, picture.pixels)
}
/// Aus einer Symboldatei zählt das größte Bild.
fn icon(file: &[u8]) -> Option<Image> {
    let count = u16::from_le_bytes(*file.get(4..)?.first_chunk()?).min(64);
    let side = |size: u8| if size == 0 { 256 } else { u32::from(size) };
    let entry = (0..usize::from(count)).filter_map(|i| file.get(6 + 16 * i..22 + 16 * i)).max_by_key(|entry| (side(entry[0]), entry[6]))?;
    let long = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
    grafik::icon::read(file.get(long(12)..)?.get(..long(8))?, true).map(from_picture)
}
fn gif(file: &[u8]) -> Option<Image> {
    let bilder::gif::Gif { width, height, mut frames, delays, rounds } = bilder::gif::read_up_to(file, MOST_SIDE)?;
    let mut image = Image::from_pixels(width, height, frames[0].clone());
    if frames.len() > 1 {
        // Dauer jedes Bilds und wie oft alle laufen, so fragen Programme danach.
        let long = delays.iter().flat_map(|&delay| u32::from(delay).to_le_bytes()).collect();
        image.properties.push(Property { id: 0x5100, kind: 4, bytes: long });
        image.properties.push(Property { id: 0x5101, kind: 3, bytes: rounds.unwrap_or(1).to_le_bytes().to_vec() });
        frames.iter_mut().for_each(|frame| frame.shrink_to_fit());
        image.frames = frames;
    }
    Some(image)
}
fn read(file: &[u8]) -> Option<Image> {
    let codec = CODECS.iter().find(|codec| codec.starts.iter().any(|start| file.starts_with(start)))?;
    let mut image = match codec.format {
        BMP => bmp(file),
        JPEG => grafik::jpeg::read_up_to(file, MOST_SIDE).map(from_picture),
        GIF => gif(file),
        TIFF => bilder::tiff::read_up_to(file, MOST_SIDE).map(from_picture),
        PNG => grafik::png::read_up_to(file, MOST_SIDE).map(from_picture),
        _ => icon(file),
    }?;
    image.raw = codec.format;
    image.density = density(file, codec.format).filter(|both| both.iter().all(|value| (1.0..=10000.0).contains(value))).unwrap_or([96.0; 2]);
    Some(image)
}
/// Punkte je Zoll, wenn die Datei sie nennt
fn density(file: &[u8], format: u8) -> Option<[f32; 2]> {
    let metric = |value: u32| (f64::from(value) * 0.0254) as f32;
    match format {
        PNG => {
            let long = |at: usize| Some(u32::from_be_bytes(*file.get(at..)?.first_chunk()?));
            let mut at = 8;
            while file.get(at + 4..at + 8)? != b"pHYs" {
                at = at.checked_add(long(at)? as usize)?.checked_add(12)?;
            }
            (*file.get(at + 16)? == 1).then_some([metric(long(at + 8)?), metric(long(at + 12)?)])
        }
        BMP => {
            let long = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
            Some([metric(long(38)?), metric(long(42)?)])
        }
        JPEG if file.get(6..11)? == b"JFIF\0" => {
            let short = |at: usize| Some(f32::from(u16::from_be_bytes(*file.get(at..)?.first_chunk()?)));
            let per = match file.get(13)? { 1 => 1.0, 2 => 2.54, _ => return None };
            Some([short(14)? * per, short(16)? * per])
        }
        _ => None,
    }
}
unsafe fn give_read(file: &[u8], place: *mut u64) -> Status {
    read(file).map_or(UNKNOWN_FORMAT, |image| give(place, image))
}
pub unsafe fn content(name: *const u16) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    let file = CreateFileW(name, READ, 1, 0, 3, 0x80, 0);
    if file == client::NO_HANDLE {
        return None;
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
    Some(bytes)
}
unsafe fn from_file(name: *const u16, bitmap: *mut u64, missing: Status) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    if name.is_null() || bitmap.is_null() {
        return INVALID;
    }
    content(name).map_or(missing, |bytes| give_read(&bytes, bitmap))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromFile(name: *const u16, bitmap: *mut u64) -> Status {
    from_file(name, bitmap, INVALID)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromFileICM(name: *const u16, bitmap: *mut u64) -> Status {
    from_file(name, bitmap, INVALID)
}
#[bridge::export]
pub unsafe extern "system" fn GdipLoadImageFromFile(name: *const u16, image: *mut u64) -> Status {
    from_file(name, image, NO_MEMORY)
}
#[bridge::export]
pub unsafe extern "system" fn GdipLoadImageFromFileICM(name: *const u16, image: *mut u64) -> Status {
    from_file(name, image, NO_MEMORY)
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
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromStreamICM(stream: u64, bitmap: *mut u64) -> Status {
    GdipCreateBitmapFromStream(stream, bitmap)
}
/// Für uns gibt es nur Bilder aus Punkten.
#[bridge::export]
pub unsafe extern "system" fn GdipLoadImageFromStream(stream: u64, image: *mut u64) -> Status {
    GdipCreateBitmapFromStream(stream, image)
}
#[bridge::export]
pub unsafe extern "system" fn GdipLoadImageFromStreamICM(stream: u64, image: *mut u64) -> Status {
    GdipCreateBitmapFromStream(stream, image)
}

// ---- schreiben ----
fn write(image: &Image, format: u8) -> Vec<u8> {
    let pixels: Vec<u32> = (0..image.height).flat_map(|y| (0..image.width).map(move |x| plain(image.get(x, y)))).collect();
    let density = image.density.map(|value| (f64::from(value) / 0.0254 + 0.5) as u32);
    if format == PNG {
        return bilder::write::png(image.width as u32, image.height as u32, &pixels, density);
    }
    // Ohne Durchsicht reichen drei Bytes je Punkt.
    let size = if image.has_alpha() { 4 } else { 3 };
    let stride = (image.width as usize * size).next_multiple_of(4);
    let length = stride * image.height as usize;
    let mut file = Vec::with_capacity(54 + length);
    file.extend(b"BM");
    for value in [54 + length as u32, 0, 54, 40, image.width as u32, image.height as u32, 1 | 8 * (size as u32) << 16, 0, length as u32, density[0], density[1], 0, 0] {
        file.extend(value.to_le_bytes());
    }
    for row in pixels.chunks_exact(image.width as usize).rev() {
        let start = file.len();
        row.iter().for_each(|pixel| file.extend(&pixel.to_le_bytes()[..size]));
        file.resize(start + stride, 0);
    }
    file
}
unsafe fn wanted(image: u64, codec: *const [u8; 16]) -> Result<Vec<u8>, Status> {
    let (Some(image), Some(id)) = (take::<Image>(image), codec.as_ref()) else { return Err(INVALID) };
    if image.is_locked() {
        return Err(BUSY);
    }
    // Ein GIF oder JPEG können wir nicht schreiben. Dann lieber ein Fehler als eine Datei mit falschem Inhalt.
    const FILE_NOT_FOUND: Status = 10;
    let codec = CODECS.iter().find(|codec| codec_id(codec.number) == *id).ok_or(FILE_NOT_FOUND)?;
    if codec.writes { Ok(write(image, codec.format)) } else { Err(NOT_IMPLEMENTED) }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSaveImageToFile(image: u64, name: *const u16, codec: *const [u8; 16], _parameters: u64) -> Status {
    let bytes = match wanted(image, codec) {
        Ok(bytes) if !name.is_null() => bytes,
        Ok(_) => return INVALID,
        Err(status) => return status,
    };
    let file = CreateFileW(name, 0x4000_0000, 0, 0, 2, 0x80, 0);
    if file == client::NO_HANDLE {
        return WIN32_ERROR;
    }
    let mut done = 0;
    let is_written = WriteFile(file, bytes.as_ptr(), bytes.len() as u32, &mut done, 0) != 0 && done as usize == bytes.len();
    CloseHandle(file);
    if is_written { OK } else { WIN32_ERROR }
}
#[bridge::export]
pub unsafe extern "system" fn GdipSaveImageToStream(image: u64, stream: u64, codec: *const [u8; 16], _parameters: u64) -> Status {
    let bytes = match wanted(image, codec) {
        Ok(bytes) if stream != 0 => bytes,
        Ok(_) => return INVALID,
        Err(status) => return status,
    };
    let next: unsafe extern "system" fn(Word, *const u8, u32, *mut u32) -> u32 = com::method(stream, 4);
    let mut done = 0;
    if next(stream as Word, bytes.as_ptr(), bytes.len() as u32, &mut done) >> 31 != 0 { WIN32_ERROR } else { OK }
}
// Mehrere Bilder in einer Datei
refused! { GdipSaveAdd(2) GdipSaveAddImage(3) GdipGetEncoderParameterList(4) }
#[bridge::export]
pub unsafe extern "system" fn GdipGetEncoderParameterListSize(image: u64, _codec: u64, size: *mut u32) -> Status {
    if image == 0 { INVALID } else { put(size, 0) }
}

// ---- was es gibt ----
/// ImageCodecInfo, die Texte und Muster stehen im selben Block dahinter
#[repr(C)]
struct Info {
    id: [u8; 16],
    format: [u8; 16],
    name: Word,
    library: Word,
    description: Word,
    ends: Word,
    mime: Word,
    flags: u32,
    version: u32,
    count: u32,
    size: u32,
    pattern: Word,
    mask: Word,
}
fn listed(writes: bool) -> impl Iterator<Item = &'static Codec> {
    CODECS.iter().filter(move |codec| codec.writes || !writes)
}
fn texts(codec: &Codec) -> [Vec<u16>; 4] {
    [&alloc::format!("NyuOS {}", codec.name), codec.name, codec.ends, codec.mime].map(|text: &str| utf16(text.chars()).chain([0]).collect())
}
fn length(writes: bool) -> (usize, usize) {
    let more: usize = listed(writes).map(|codec| texts(codec).iter().map(|text| 2 * text.len()).sum::<usize>() + 2 * codec.starts.concat().len()).sum();
    (listed(writes).count(), listed(writes).count() * size_of::<Info>() + more)
}
unsafe fn list(writes: bool, count: u32, size: u32, target: *mut u8) -> Status {
    let (own, needed) = length(writes);
    if target.is_null() || count as usize != own || (size as usize) < needed {
        return INVALID;
    }
    let mut next = target.add(own * size_of::<Info>());
    let mut append = |bytes: &[u8]| {
        let place = next;
        place.copy_from_nonoverlapping(bytes.as_ptr(), bytes.len());
        next = next.add(bytes.len());
        place as Word
    };
    for (i, codec) in listed(writes).enumerate() {
        let [name, description, ends, mime] = texts(codec).map(|text| append(&text.iter().flat_map(|unit| unit.to_le_bytes()).collect::<Vec<u8>>()));
        let pattern = codec.starts.concat();
        // Lesen, dazu Schreiben, Punkte und fest eingebaut
        const BUILT_IN: u32 = 0x1_0000;
        let info = Info { id: codec_id(codec.number), format: format_id(codec.format), name, library: 0, description, ends, mime, flags: BUILT_IN | 4 | 2 | u32::from(codec.writes),
            version: 1, count: codec.starts.len() as u32, size: codec.starts[0].len() as u32, pattern: append(&pattern), mask: append(&vec![255; pattern.len()]) };
        target.cast::<Info>().add(i).write_unaligned(info);
    }
    OK
}
macro_rules! lists {
    ($($size:ident $all:ident $writes:literal;)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $size(count: *mut u32, size: *mut u32) -> Status {
            let (number, bytes) = length($writes);
            if count.is_null() { INVALID } else { (count.write(number as u32), put(size, bytes as u32)).1 }
        }
        #[bridge::export]
        pub unsafe extern "system" fn $all(count: u32, size: u32, target: *mut u8) -> Status {
            list($writes, count, size, target)
        }
    )* };
}
lists! { GdipGetImageDecodersSize GdipGetImageDecoders false; GdipGetImageEncodersSize GdipGetImageEncoders true; }
#[bridge::export]
pub unsafe extern "system" fn GdipGetImageRawFormat(image: u64, format: *mut [u8; 16]) -> Status {
    take::<Image>(image).map_or(INVALID, |image| put(format, format_id(image.raw)))
}

// ---- GDI ----
/// BITMAP
#[repr(C)]
#[derive(Default)]
struct Bitmap {
    kind: i32,
    width: i32,
    height: i32,
    stride: i32,
    planes: u16,
    bits: u16,
    first: Word,
}
#[repr(C)]
#[derive(Default)]
struct IconInfo {
    icon: i32,
    x: u32,
    y: u32,
    mask: Word,
    color: Word,
}
#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn GetObjectW(object: u64, size: i32, target: *mut u8) -> i32;
    fn GetDIBits(dc: u64, bitmap: u64, start: u32, lines: u32, bits: *mut u32, info: *mut [u32; 12], usage: u32) -> i32;
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn DeleteObject(object: u64) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn GetIconInfo(icon: u64, info: *mut IconInfo) -> i32;
    fn LoadImageW(module: u64, name: usize, kind: u32, width: i32, height: i32, flags: u32) -> u64;
}
/// Alle Punkte einer Bitmap von GDI, von oben nach unten, dazu Breite, Höhe und Bits je Punkt
unsafe fn pixels(bitmap: u64) -> Option<(i32, i32, u16, Vec<u32>)> {
    let mut about = Bitmap::default();
    if GetObjectW(bitmap, size_of::<Bitmap>() as i32, (&raw mut about).cast()) == 0 || about.width <= 0 || about.height <= 0 {
        return None;
    }
    let mut all = vec![0u32; (about.width as usize).checked_mul(about.height as usize).filter(|&count| count <= LARGEST)?];
    let mut info = [0u32; 12];
    info[..4].copy_from_slice(&[40, about.width as u32, about.height.wrapping_neg() as u32, 32 << 16 | 1]);
    let dc = CreateCompatibleDC(0);
    let lines = GetDIBits(dc, bitmap, 0, about.height as u32, all.as_mut_ptr(), &mut info, 0);
    DeleteDC(dc);
    (lines > 0).then_some((about.width, about.height, about.bits, all))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromHBITMAP(handle: u64, _palette: u64, bitmap: *mut u64) -> Status {
    if !ready() {
        return NOT_STARTED;
    }
    let Some((width, height, _, all)) = pixels(handle) else { return INVALID };
    let Some(mut image) = Image::new(width, height, RGB32) else { return NO_MEMORY };
    (0..).zip(&all).for_each(|(i, &pixel)| image.put(i % width, i / width, pixel | 255 << 24));
    give(bitmap, image)
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromHICON(handle: u64, bitmap: *mut u64) -> Status {
    let mut info = IconInfo::default();
    if !ready() {
        return NOT_STARTED;
    }
    if GetIconInfo(handle, &mut info) == 0 {
        return INVALID;
    }
    let (color, mask) = (pixels(info.color as u64), pixels(info.mask as u64));
    DeleteObject(info.color as u64);
    DeleteObject(info.mask as u64);
    let Some((width, whole, _, mask)) = mask else { return INVALID };
    // Ohne Farben steht das Bild in der unteren Hälfte der Maske.
    let height = if color.is_some() { whole } else { whole / 2 };
    let count = width as usize * height as usize;
    let mut all = color.map_or_else(|| mask[count..].to_vec(), |color| color.3);
    all.resize(count, 0);
    if all.iter().all(|pixel| pixel >> 24 == 0) {
        all.iter_mut().zip(&mask).for_each(|(pixel, mask)| *pixel = if mask & 0xff_ffff == 0 { *pixel | 255 << 24 } else { 0 });
    }
    give(bitmap, Image::from_pixels(width, height, all))
}
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromResource(module: u64, name: usize, bitmap: *mut u64) -> Status {
    const AS_STORED: u32 = 0x2000;
    let handle = LoadImageW(module, name, 0, 0, 0, AS_STORED);
    if handle == 0 {
        return INVALID;
    }
    let status = GdipCreateBitmapFromHBITMAP(handle, 0, bitmap);
    DeleteObject(handle);
    status
}
/// BITMAPINFO und die Punkte dazu
#[bridge::export]
pub unsafe extern "system" fn GdipCreateBitmapFromGdiDib(info: *const u32, bits: *const u8, bitmap: *mut u64) -> Status {
    if info.is_null() || bits.is_null() {
        return INVALID;
    }
    let [size, width, height, depth] = [0, 1, 2, 3].map(|i| info.add(i).read_unaligned());
    let (width, height, depth) = (width as i32, height as i32, depth >> 16);
    if size < 40 || width <= 0 || height == 0 || height == i32::MIN || width > MOST_SIDE as i32 || height.abs() > MOST_SIDE as i32 || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) {
        return INVALID;
    }
    #[bridge::import]
    #[link(name = "gdi32", kind = "raw-dylib")]
    extern "system" {
        fn SetDIBitsToDevice(dc: u64, x: i32, y: i32, width: u32, height: u32, from_x: i32, from_y: i32, start: u32, lines: u32, bits: *const u8, info: *const u32, usage: u32) -> i32;
        fn SelectObject(dc: u64, object: u64) -> u64;
    }
    let Some((handle, _)) = section(width, height.abs()) else { return NO_MEMORY };
    let dc = CreateCompatibleDC(0);
    let old = SelectObject(dc, handle);
    SetDIBitsToDevice(dc, 0, 0, width as u32, height.unsigned_abs(), 0, 0, 0, height.unsigned_abs(), bits, info, 0);
    SelectObject(dc, old);
    DeleteDC(dc);
    let status = GdipCreateBitmapFromHBITMAP(handle, 0, bitmap);
    DeleteObject(handle);
    status
}
