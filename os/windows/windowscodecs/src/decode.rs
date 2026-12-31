// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder aus Dateien (`IWICBitmapDecoder`). Gelesen wird mit `grafik` und `bilder`, 16 Bit je Kanal werden dabei zu acht.
use crate::{format::{BGR, BGR32, BGRA, GRAY, INDEXED}, info::{self, Codec}, palette, query::{self, Branch, Value}, source::*, *};
use alloc::sync::Arc;

const DECODER: Guid = guid(0x9edd_e9e7, 0x8dee, 0x47ea, [0x99, 0xdf, 0xe6, 0xfa, 0xf2, 0xed, 0x44, 0xbf]);
const FRAME: Guid = guid(0x3b16_811b, 0x6a43, 0x4ec9, [0xa8, 0x13, 0x3d, 0x93, 0x0c, 0x13, 0xb9, 0x40]);
const MOST_SIDE: u32 = 16384;
const NO_FRAME: u32 = 0x8898_2f62;
const NO_THUMBNAIL: u32 = 0x8898_2f44;
const BAD_IMAGE: u32 = 0x8898_2f60;
const LOGICAL_SCREEN: Guid = guid(0xe256_031e, 0x6299, 0x4929, [0xb9, 0x8d, 0x5a, 0xc8, 0x84, 0xaf, 0xba, 0x92]);
const DESCRIPTION: Guid = guid(0xbd2b_b086, 0x4d52, 0x48dd, [0x96, 0x77, 0xdb, 0x48, 0x3e, 0x85, 0xae, 0x8f]);
const CONTROL: Guid = guid(0x2a25_cad8, 0xdeeb, 0x4c69, [0xa7, 0x88, 0x0e, 0xc2, 0x26, 0x6d, 0xca, 0xfd]);
const EXTENSION: Guid = guid(0x2e04_3dc2, 0xc967, 0x4e05, [0x87, 0x5e, 0x61, 0x8b, 0xf6, 0x7e, 0x85, 0xc3]);
const COMMENT: Guid = guid(0xc4b6_e0e0, 0xcfb4, 0x4ad3, [0xab, 0x33, 0x9a, 0xad, 0x23, 0x55, 0xa3, 0x4a]);
/// Name und Kennung aller Arten von Angaben, die es hier gibt
pub const PARTS: [(&str, Guid); 5] = [("logscrdesc", LOGICAL_SCREEN), ("imgdesc", DESCRIPTION), ("grctlext", CONTROL), ("appext", EXTENSION), ("commentext", COMMENT)];

struct Picture {
    bitmap: Ref<Bitmap>,
    about: Option<Arc<Branch>>,
}
pub struct File {
    codec: &'static Codec,
    pictures: Vec<Picture>,
    colors: Vec<u32>,
    about: Option<Arc<Branch>>,
}
unsafe fn picture(size: [u32; 2], format: &Guid, data: Vec<u8>, colors: Vec<u32>, density: [f64; 2]) -> Result<Picture, u32> {
    let format = format::find(format)?;
    let stride = format.row(size[0]);
    let bitmap = Bitmap::new(size, format, stride, data);
    bitmap.dress(density, colors);
    Ok(Picture { bitmap, about: None })
}
/// Alle Punkte in einem einfacheren Format, wenn die Datei selbst nicht mehr kennt
unsafe fn plain(found: grafik::png::Picture, format: &Guid, density: [f64; 2]) -> Result<Picture, u32> {
    let bytes = match *format { GRAY => 1, BGR => 3, _ => 4 };
    let data = found.pixels.iter().flat_map(|pixel| pixel.to_le_bytes().into_iter().take(bytes)).collect();
    picture([found.width as u32, found.height as u32], format, data, Vec::new(), density)
}
unsafe fn png(file: &[u8], density: [f64; 2]) -> Option<Result<Picture, u32>> {
    let found = grafik::png::read_up_to(file, MOST_SIDE)?;
    let (depth, kind) = (*file.get(24)?, *file.get(25)?);
    let chunk = |name: &[u8; 4]| {
        let mut at = 8;
        loop {
            let length = u32::from_be_bytes(*file.get(at..)?.first_chunk()?) as usize;
            let end = at.checked_add(12)?.checked_add(length)?;
            match file.get(at + 4..at + 8)? {
                found if found == name => return file.get(at + 8..end - 4),
                b"IDAT" => return None,
                _ => at = end,
            }
        }
    };
    let clear = chunk(b"tRNS");
    Some(match (kind, clear) {
        (0, None) if depth == 8 => plain(found, &GRAY, density),
        (0 | 2, None) => plain(found, &BGR, density),
        (3, _) if depth == 8 => {
            let alpha = |i: usize| clear.and_then(|clear| clear.get(i)).copied().unwrap_or(255);
            let colors: Vec<u32> = chunk(b"PLTE")?.chunks_exact(3).enumerate()
                .map(|(i, c)| u32::from(alpha(i)) << 24 | u32::from(c[0]) << 16 | u32::from(c[1]) << 8 | u32::from(c[2])).collect();
            let mut known: Vec<(u32, u8)> = colors.iter().enumerate().map(|(i, &color)| (color, i as u8)).collect();
            known.sort_unstable();
            known.dedup_by_key(|(color, _)| *color);
            let numbers: Option<Vec<u8>> = found.pixels.iter().map(|pixel| known.binary_search_by_key(pixel, |(color, _)| *color).ok().map(|at| known[at].1)).collect();
            match numbers {
                Some(numbers) => picture([found.width as u32, found.height as u32], &INDEXED, numbers, colors, density),
                None => plain(found, &BGRA, density),
            }
        }
        _ => plain(found, &BGRA, density),
    })
}
/// Hat ein JPEG nur Helligkeit?
fn is_gray(file: &[u8]) -> Option<bool> {
    let mut at = 2;
    loop {
        let (marker, length) = (*file.get(at + 1)?, u16::from_be_bytes(*file.get(at + 2..)?.first_chunk()?) as usize);
        if matches!(marker, 0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf) {
            return Some(*file.get(at + 9)? == 1);
        }
        at += 2 + length;
    }
}
unsafe fn bmp(file: &[u8], density: [f64; 2]) -> Option<Result<Picture, u32>> {
    let word = |at: usize| Some(u32::from_le_bytes(*file.get(at..)?.first_chunk()?));
    let (start, width, height, bits) = (word(10)? as usize, word(18)?, word(22)? as i32, word(28)? & 0xffff);
    let sides = 1..=MOST_SIDE;
    if word(14)? < 40 || !sides.contains(&width) || !sides.contains(&height.unsigned_abs()) {
        return None;
    }
    if !matches!(bits, 24 | 32) || word(30)? != 0 {
        return grafik::icon::read(&file[14..], false).map(|found| plain(found, &BGRA, density));
    }
    let row = width as usize * bits as usize / 8;
    let (stride, lines) = (row.next_multiple_of(4), height.unsigned_abs() as usize);
    let rows = file.get(start..)?.get(..stride * (lines - 1) + row)?;
    let data = (0..lines).flat_map(|y| &rows[if height > 0 { lines - 1 - y } else { y } * stride..][..row]).copied().collect();
    Some(picture([width, lines as u32], if bits == 24 { &BGR } else { &BGR32 }, data, Vec::new(), density))
}
/// Jedes Bild einer Symboldatei ist eines.
unsafe fn icons(file: &[u8]) -> Option<Vec<Picture>> {
    let count = u16::from_le_bytes(*file.get(4..)?.first_chunk()?).min(256).into();
    (0..count).map(|i| {
        let entry = file.get(6 + 16 * i..22 + 16 * i)?;
        let long = |at: usize| u32::from_le_bytes([entry[at], entry[at + 1], entry[at + 2], entry[at + 3]]) as usize;
        plain(grafik::icon::read(file.get(long(12)..)?.get(..long(8))?, true)?, &BGRA, [96.0; 2]).ok()
    }).collect()
}
unsafe fn gif(data: &[u8], codec: &'static Codec) -> Option<File> {
    let file = bilder::gif::open(data, MOST_SIDE)?;
    let flag = |flags: u8, bit: u8| Value::Bool(flags & bit != 0);
    let mut about: Branch = vec![("logscrdesc", Value::Branch(LOGICAL_SCREEN, Arc::new(vec![
        ("Signature", Value::Bytes(data[..6].to_vec())), ("Width", Value::Short(file.width as u16)), ("Height", Value::Short(file.height as u16)),
        ("GlobalColorTableFlag", flag(file.flags, 0x80)), ("ColorResolution", Value::Byte(file.flags >> 4 & 7)), ("SortFlag", flag(file.flags, 8)),
        ("GlobalColorTableSize", Value::Byte(file.flags & 7)), ("BackgroundColorIndex", Value::Byte(file.background)), ("PixelAspectRatio", Value::Byte(file.aspect)),
    ])))];
    about.extend(file.extras.iter().map(|(name, content)| ("appext", Value::Branch(EXTENSION, Arc::new(vec![
        ("Application", Value::Bytes(name.clone())), ("Data", Value::Bytes(content[..content.len().saturating_sub(1)].to_vec()))])))));
    about.extend(file.comments.iter().map(|words| ("commentext", Value::Branch(COMMENT, Arc::new(vec![("TextEntry", Value::Text(words.clone()))])))));
    // Die durchsichtige Farbe hat Deckung null.
    let cleared = |colors: &[u32], clear: Option<u8>| {
        let mut colors = colors.to_vec();
        if let Some(color) = clear.and_then(|clear| colors.get_mut(usize::from(clear))) {
            *color &= 0xff_ffff;
        }
        colors
    };
    let colors = cleared(&file.colors, file.parts.iter().find_map(|part| part.clear()));
    let mut pictures = Vec::new();
    for part in file.parts {
        let mut items: Branch = vec![("imgdesc", Value::Branch(DESCRIPTION, Arc::new(vec![
            ("Left", Value::Short(part.left as u16)), ("Top", Value::Short(part.top as u16)), ("Width", Value::Short(part.width as u16)), ("Height", Value::Short(part.height as u16)),
            ("LocalColorTableFlag", flag(part.flags, 0x80)), ("InterlaceFlag", flag(part.flags, 0x40)), ("SortFlag", flag(part.flags, 0x20)),
            ("LocalColorTableSize", Value::Byte(part.flags & 7)),
        ])))];
        if let Some((flags, delay, clear)) = part.control {
            items.push(("grctlext", Value::Branch(CONTROL, Arc::new(vec![("Disposal", Value::Byte(flags >> 2 & 7)), ("UserInputFlag", flag(flags, 2)),
                ("TransparencyFlag", flag(flags, 1)), ("Delay", Value::Short(delay)), ("TransparentColorIndex", Value::Byte(clear))]))));
        }
        let own = cleared(if part.colors.is_empty() { &file.colors } else { &part.colors }, part.clear());
        if part.width == 0 || part.height == 0 {
            return None;
        }
        let mut picture = picture([part.width as u32, part.height as u32], &INDEXED, part.values, own, [96.0; 2]).ok()?;
        picture.about = Some(Arc::new(items));
        pictures.push(picture);
    }
    Some(File { codec, pictures, colors, about: Some(Arc::new(about)) })
}
unsafe fn open(file: &[u8], only: Option<&'static Codec>) -> Result<File, u32> {
    let codec = info::recognize(file).filter(|codec| only.is_none_or(|only| only.container == codec.container)).ok_or(if only.is_some() { UNKNOWN_FORMAT } else { NO_COMPONENT })?;
    let density = bilder::density(file).unwrap_or([96.0; 2]);
    let one = |picture: Option<Result<Picture, u32>>| picture.unwrap_or(Err(BAD_IMAGE)).map(|picture| vec![picture]);
    let pictures = match codec.short {
        "gif" => return gif(file, codec).ok_or(BAD_IMAGE),
        "png" => one(png(file, density)),
        "bmp" => one(bmp(file, density)),
        "jpg" => one(grafik::jpeg::read_up_to(file, MOST_SIDE).map(|found| plain(found, if is_gray(file) == Some(true) { &GRAY } else { &BGR }, density))),
        "ico" => icons(file).filter(|all| !all.is_empty()).ok_or(BAD_IMAGE),
        _ => {
            let found = if codec.short == "webp" { bilder::webp::read_up_to(file, MOST_SIDE) } else { bilder::tiff::read_up_to(file, MOST_SIDE) };
            one(found.map(|found| {
                let is_solid = codec.short == "tiff" && found.pixels.iter().all(|pixel| pixel >> 24 == 255);
                plain(found, if is_solid { &BGR } else { &BGRA }, density)
            }))
        }
    }?;
    Ok(File { codec, pictures, colors: Vec::new(), about: None })
}

pub struct Decoder {
    /// Vom Programm verlangt, sonst entscheidet der Inhalt
    codec: Option<&'static Codec>,
    file: Mutex<Option<Arc<File>>>,
}
kind!(Decoder, [DECODER], 14, [capability, begin, container, about_codec, colors, about, no_preview, no_contexts, no_thumbnail, count, frame]);
pub fn empty(codec: &'static Codec) -> Ref<Decoder> {
    Ref::new(Decoder { codec: Some(codec), file: Mutex::new(None) })
}
pub unsafe fn read(file: &[u8]) -> Result<Ref<Decoder>, u32> {
    Ok(Ref::new(Decoder { codec: None, file: Mutex::new(Some(Arc::new(open(file, None)?))) }))
}
impl Decoder {
    fn file(&self) -> Result<Arc<File>, u32> {
        self.file.lock().clone().ok_or(NOT_READY)
    }
}
unsafe extern "system" fn capability(this: This<Decoder>, stream: *mut (), result: *mut u32) -> u32 {
    if stream.is_null() || result.is_null() {
        return INVALID;
    }
    answer((|| {
        let held = Held::new(stream);
        let seek = |to: i64, from: u32| {
            let mut place = 0i64;
            check(held.method::<unsafe extern "system" fn(*mut (), i64, u32, *mut i64) -> u32>(5)(stream, to, from, &mut place)).map(|()| place)
        };
        let start = seek(0, 1)?;
        let file = stream::rest(stream);
        seek(start, 0)?;
        // Alle Bilder und ihre Angaben, soweit wir sie lesen
        let found = open(&file?, (*this).inner.codec);
        result.write(found.as_ref().map_or(0, |file| 2 | if file.about.is_some() { 8 } else { 0 }));
        found.map(|_| ())
    })())
}
unsafe extern "system" fn begin(this: This<Decoder>, stream: *mut (), _cache: u32) -> u32 {
    if stream.is_null() {
        return INVALID;
    }
    answer(stream::rest(stream).and_then(|file| open(&file, (*this).inner.codec)).and_then(|file| {
        let mut place = (*this).inner.file.lock();
        if place.is_some() {
            return Err(WRONG_STATE);
        }
        *place = Some(Arc::new(file));
        Ok(())
    }))
}
unsafe fn codec(this: This<Decoder>) -> Result<&'static Codec, u32> {
    (*this).inner.codec.map_or_else(|| (*this).inner.file().map(|file| file.codec), Ok)
}
unsafe extern "system" fn container(this: This<Decoder>, result: *mut Guid) -> u32 {
    codec(this).map_or_else(|error| error, |codec| put(result, codec.container))
}
unsafe extern "system" fn about_codec(this: This<Decoder>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    codec(this).map_or_else(|error| error, |codec| info::decoder(codec).give(result))
}
unsafe extern "system" fn colors(this: This<Decoder>, target: *mut ()) -> u32 {
    answer((*this).inner.file().and_then(|file| if file.colors.is_empty() { Err(NO_PALETTE) } else { palette::fill(target, (0, file.colors.clone())) }))
}
unsafe fn give_about(codec: &Codec, about: &Option<Arc<Branch>>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    about.as_ref().map_or(UNSUPPORTED, |items| query::new(codec.container, items.clone()).give(result))
}
unsafe extern "system" fn about(this: This<Decoder>, result: *mut *mut ()) -> u32 {
    (*this).inner.file().map_or_else(|error| error, |file| give_about(file.codec, &file.about, result))
}
unsafe fn none(result: *mut *mut (), error: u32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    error
}
unsafe extern "system" fn no_preview(_: This<Decoder>, result: *mut *mut ()) -> u32 {
    none(result, UNSUPPORTED)
}
unsafe extern "system" fn no_thumbnail(_: This<Decoder>, result: *mut *mut ()) -> u32 {
    none(result, NO_THUMBNAIL)
}
/// Farbprofile lesen wir hier noch nicht aus. Eine Null wäre eine Auskunft, die nicht stimmen muss.
unsafe extern "system" fn no_contexts(_: *mut (), _count: u32, _contexts: *mut *mut (), _done: *mut u32) -> u32 {
    UNSUPPORTED
}
unsafe extern "system" fn count(this: This<Decoder>, result: *mut u32) -> u32 {
    (*this).inner.file().map_or_else(|error| error, |file| put(result, file.pictures.len() as u32))
}
unsafe extern "system" fn frame(this: This<Decoder>, index: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(core::ptr::null_mut());
    match (*this).inner.file() {
        Ok(file) if (index as usize) < file.pictures.len() => Ref::new(Frame { file, index: index as usize }).give(result),
        Ok(_) => NO_FRAME,
        Err(error) => error,
    }
}

/// Ein Bild aus der Datei
struct Frame {
    file: Arc<File>,
    index: usize,
}
kind!(Frame, [FRAME, SOURCE], 11, [size::<Frame>, pixel_format::<Frame>, density::<Frame>, copy_palette::<Frame>, copy_pixels::<Frame>,
    frame_about, no_contexts, frame_thumbnail]);
impl Frame {
    fn picture(&self) -> &Picture {
        &self.file.pictures[self.index]
    }
}
impl Source for Frame {
    fn size(&self) -> Result<[u32; 2], u32> {
        self.picture().bitmap.size()
    }
    fn format(&self) -> Result<Guid, u32> {
        self.picture().bitmap.format()
    }
    fn density(&self) -> Result<[f64; 2], u32> {
        self.picture().bitmap.density()
    }
    fn palette(&self) -> Result<(u32, Vec<u32>), u32> {
        self.picture().bitmap.palette()
    }
    unsafe fn pixels(&self, area: Area, out: Out) -> Result<(), u32> {
        self.picture().bitmap.pixels(area, out)
    }
}
unsafe extern "system" fn frame_about(this: This<Frame>, result: *mut *mut ()) -> u32 {
    let frame = &(*this).inner;
    give_about(frame.file.codec, &frame.picture().about, result)
}
unsafe extern "system" fn frame_thumbnail(_: This<Frame>, result: *mut *mut ()) -> u32 {
    none(result, NO_THUMBNAIL)
}
