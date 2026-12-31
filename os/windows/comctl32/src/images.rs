// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilderlisten: viele gleich große Bilder unter einer Nummer
use alloc::{collections::BTreeMap, vec::Vec};
use client::Mutex;
use grafik::Rect;
use gui::*;

struct List {
    size: (i32, i32),
    /// Je Bild `size.0 * size.1` Punkte mit Durchsichtigkeit in den oberen acht Bit
    images: Vec<Vec<u32>>,
    back: u32,
    card: Option<Card>,
}
/// Karte zum Ziehen, so fein wie der Bildschirm und mit Durchsichtigkeit
pub struct Card {
    pub bitmap: u64,
}
impl Drop for Card {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.bitmap) };
    }
}
/// Griffe zählen in Schritten von 16 hoch und werden nie wieder benutzt.
static LISTS: Mutex<(u64, BTreeMap<u64, List>)> = Mutex::new((0x2_0000, BTreeMap::new()));
/// So groß darf ein Bild höchstens sein.
const LIMIT: i32 = 1024;
const NONE: u32 = u32::MAX;

fn with<T>(list: u64, work: impl FnOnce(&mut List) -> T) -> Option<T> {
    LISTS.lock().1.get_mut(&list).map(work)
}
#[bridge::export]
pub extern "system" fn ImageList_Create(width: i32, height: i32, _flags: u32, _count: i32, _grow: i32) -> u64 {
    if !(1..=LIMIT).contains(&width) || !(1..=LIMIT).contains(&height) {
        return 0;
    }
    let mut lists = LISTS.lock();
    lists.0 += 16;
    let handle = lists.0;
    lists.1.insert(handle, List { size: (width, height), images: Vec::new(), back: NONE, card: None });
    handle
}
#[bridge::export]
pub extern "system" fn ImageList_Destroy(list: u64) -> i32 {
    LISTS.lock().1.remove(&list).is_some().into()
}
#[bridge::export]
pub extern "system" fn ImageList_GetImageCount(list: u64) -> i32 {
    with(list, |list| list.images.len() as i32).unwrap_or(0)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_GetIconSize(list: u64, width: *mut i32, height: *mut i32) -> i32 {
    let Some(size) = size_of(list) else { return 0 };
    if !width.is_null() {
        width.write(size.0);
    }
    if !height.is_null() {
        height.write(size.1);
    }
    1
}
/// Ändert die Größe und leert die Liste.
#[bridge::export]
pub extern "system" fn ImageList_SetIconSize(list: u64, width: i32, height: i32) -> i32 {
    if !(1..=LIMIT).contains(&width) || !(1..=LIMIT).contains(&height) {
        return 0;
    }
    with(list, |list| (list.size, list.images) = ((width, height), Vec::new())).is_some().into()
}
/// Eine Liste, in der nur diese Karte liegt
pub fn from_card(card: Card, size: (i32, i32), pixels: Vec<u32>) -> u64 {
    let list = ImageList_Create(size.0, size.1, 0, 1, 0);
    with(list, |list| (list.images, list.card) = (alloc::vec![pixels], Some(card)));
    list
}
/// Ihr Bild. Hat das Programm die Liste geändert, ist es keine Karte mehr.
pub fn card_of(list: u64) -> Option<u64> {
    with(list, |list| list.card.as_ref().filter(|_| list.images.len() == 1).map(|card| card.bitmap)).flatten()
}
pub fn size_of(list: u64) -> Option<(i32, i32)> {
    with(list, |list| list.size)
}

struct Pixels {
    width: i32,
    height: i32,
    pixels: Vec<u32>,
}
unsafe fn read(bitmap: u64) -> Option<Pixels> {
    let mut about = [0i32; 8];
    if GetObjectW(bitmap, gui::BITMAP_SIZE, about.as_mut_ptr().cast()) != gui::BITMAP_SIZE {
        return None;
    }
    let (width, height) = (about[1], about[2]);
    if width <= 0 || height <= 0 {
        return None;
    }
    let mut pixels = alloc::vec![0; width as usize * height as usize];
    (NyuCopyBitmap(bitmap, pixels.as_mut_ptr(), width, height) != 0).then_some(Pixels { width, height, pixels })
}
/// Schneidet einen Streifen in einzelne Bilder.
fn add(list: u64, mut strip: Pixels, solid: impl Fn(usize, u32) -> bool) -> i32 {
    // Ohne eigene Durchsichtigkeit entscheiden Maske oder Farbe.
    if strip.pixels.iter().all(|pixel| pixel >> 24 == 0) {
        for (i, pixel) in strip.pixels.iter_mut().enumerate() {
            *pixel |= if solid(i, *pixel) { 0xff00_0000 } else { 0 };
        }
    }
    with(list, |list| {
        let (width, height) = list.size;
        let first = list.images.len() as i32;
        for left in (0..strip.width / width).map(|i| i * width) {
            let pixel = |x: i32, y: i32| if y < strip.height { strip.pixels[(y * strip.width + left + x) as usize] } else { 0 };
            list.images.push((0..height).flat_map(|y| (0..width).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).collect());
        }
        if strip.width < width { -1 } else { first }
    }).unwrap_or(-1)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_AddMasked(list: u64, bitmap: u64, color: u32) -> i32 {
    let Some(strip) = read(bitmap) else { return -1 };
    // CLR_DEFAULT: Die Farbe steht im ersten Punkt.
    let color = if color == 0xff00_0000 { strip.pixels[0] & 0xff_ffff } else { gui::color(color) };
    add(list, strip, |_, pixel| pixel & 0xff_ffff != color)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_Add(list: u64, bitmap: u64, mask: u64) -> i32 {
    let Some(strip) = read(bitmap) else { return -1 };
    let mask = read(mask).filter(|mask| (mask.width, mask.height) == (strip.width, strip.height));
    add(list, strip, |i, _| mask.as_ref().is_none_or(|mask| mask.pixels[i] & 0xff_ffff == 0))
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_Replace(list: u64, index: i32, bitmap: u64, mask: u64) -> i32 {
    // Erst anhängen, dann an die richtige Stelle tauschen. Mehr als das erste Bild im Streifen zählt nicht.
    let before = with(list, |list| list.images.len()).unwrap_or(0);
    let at = usize::try_from(index).ok().filter(|&at| at < before);
    let (Some(at), true) = (at, at.is_some() && ImageList_Add(list, bitmap, mask) >= 0) else { return 0 };
    with(list, |list| {
        list.images.swap(at, before);
        list.images.truncate(before);
        1
    }).unwrap_or(0)
}
/// Verkleinert oder vergrößert auf die Größe der Liste. Verkleinert wird gemittelt, sonst fehlen dünnen Linien Punkte.
fn scaled(from: &Pixels, (width, height): (i32, i32)) -> Vec<u32> {
    if width == height && (from.width > width || from.height > height) {
        return grafik::icon::scaled(from.width, from.height, &from.pixels, width);
    }
    (0..height).flat_map(|y| (0..width).map(move |x| (x, y)))
        .map(|(x, y)| from.pixels[(y * from.height / height * from.width + x * from.width / width) as usize]).collect()
}
/// `index` -1 hängt an.
#[bridge::export]
pub unsafe extern "system" fn ImageList_ReplaceIcon(list: u64, index: i32, icon: u64) -> i32 {
    let mut info = [0u32; 8];
    if GetIconInfo(icon, &mut info) == 0 {
        return -1;
    }
    // ICONINFO: Art, Stelle, dann Maske und Farben als Griffe
    let handles = info.as_ptr().add(if core::mem::size_of::<nt::Word>() == 8 { 4 } else { 3 }).cast::<nt::Word>();
    let [mask, colors] = [0, 1].map(|at| client::sign(handles.add(at).read()));
    let found = read(colors);
    DeleteObject(mask);
    DeleteObject(colors);
    let Some(found) = found else { return -1 };
    with(list, |list| {
        let image = scaled(&found, list.size);
        match usize::try_from(index) {
            Err(_) => {
                list.images.push(image);
                list.images.len() as i32 - 1
            }
            Ok(at) if at < list.images.len() => {
                list.images[at] = image;
                index
            }
            Ok(_) => -1,
        }
    }).unwrap_or(-1)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_AddIcon(list: u64, icon: u64) -> i32 {
    ImageList_ReplaceIcon(list, -1, icon)
}
#[bridge::export]
pub extern "system" fn ImageList_Remove(list: u64, index: i32) -> i32 {
    with(list, |list| match usize::try_from(index) {
        Err(_) => {
            list.images.clear();
            1
        }
        Ok(at) if at < list.images.len() => {
            list.images.remove(at);
            1
        }
        Ok(_) => 0,
    }).unwrap_or(0)
}
#[bridge::export]
pub extern "system" fn ImageList_SetBkColor(list: u64, color: u32) -> u32 {
    with(list, |list| core::mem::replace(&mut list.back, color)).unwrap_or(NONE)
}
#[bridge::export]
pub extern "system" fn ImageList_GetBkColor(list: u64) -> u32 {
    with(list, |list| list.back).unwrap_or(NONE)
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_GetIcon(list: u64, index: i32, _flags: u32) -> u64 {
    let Some((size, image)) = image(list, index) else { return 0 };
    let make = |pixels: &[u32]| CreateBitmap(size.0, size.1, 1, 32, pixels.as_ptr().cast());
    let mask: Vec<u32> = image.iter().map(|pixel| if pixel >> 24 < 128 { 0xff_ffff } else { 0 }).collect();
    let (mask, colors) = (make(&mask), make(&image));
    let icon = CreateIconIndirect(&[1, 0, 0, 0, mask as u32, (mask >> 32) as u32, colors as u32, (colors >> 32) as u32]);
    DeleteObject(mask);
    DeleteObject(colors);
    icon
}
pub fn image(list: u64, index: i32) -> Option<((i32, i32), Vec<u32>)> {
    with(list, |list| Some((list.size, list.images.get(usize::try_from(index).ok()?)?.clone()))).flatten()
}
/// `pale`: für gesperrte Knöpfe
pub unsafe fn draw(dc: u64, list: u64, index: i32, x: i32, y: i32, pale: bool) -> bool {
    let Some((size, mut image)) = image(list, index) else { return false };
    if pale {
        for pixel in &mut image {
            let part = |shift: u32| *pixel >> shift & 255;
            let gray = (part(16) * 3 + part(8) * 6 + part(0)) / 10;
            *pixel = (part(24) * 2 / 5) << 24 | gray * 0x1_0101;
        }
    }
    NyuDrawPixels(dc, &Rect::sized(x, y, size.0, size.1), image.as_ptr(), size.0, size.1);
    true
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_Draw(list: u64, index: i32, dc: u64, x: i32, y: i32, _style: u32) -> i32 {
    draw(dc, list, index, x, y, false).into()
}
/// IMAGEINFO: Bild, Maske, zwei leere Felder, Stelle im Bild
#[repr(C)]
pub struct ImageInfo {
    bitmaps: [nt::Word; 2],
    unused: [i32; 2],
    area: Rect,
}
/// Ein gemeinsames Bild gibt es bei uns nicht, die Griffe bleiben 0. Größe und Stelle stimmen.
#[bridge::export]
pub unsafe extern "system" fn ImageList_GetImageInfo(list: u64, index: i32, info: *mut ImageInfo) -> i32 {
    let found = with(list, |list| (0..list.images.len() as i32).contains(&index).then_some(list.size)).flatten();
    let Some((width, height)) = found else { return 0 };
    info.write(ImageInfo { bitmaps: [0; 2], unused: [0; 2], area: Rect::sized(index * width, 0, width, height) });
    1
}
/// Mit eigener Größe, 0 und -1 meinen die des Bilds. Farben zum Mischen gibt es nicht.
#[bridge::export]
pub unsafe extern "system" fn ImageList_DrawEx(list: u64, index: i32, dc: u64, x: i32, y: i32, width: i32, height: i32, _back: u32, _front: u32, _style: u32) -> i32 {
    let Some((size, image)) = image(list, index) else { return 0 };
    let side = |wanted: i32, own: i32| if (1..own).contains(&wanted) { wanted } else { own };
    let (width, height) = (side(width, size.0), side(height, size.1));
    // Kleiner heißt hier abgeschnitten, nicht verkleinert.
    let part: Vec<u32> = image.chunks_exact(size.0 as usize).take(height as usize).flat_map(|row| &row[..width as usize]).copied().collect();
    NyuDrawPixels(dc, &Rect::sized(x, y, width, height), part.as_ptr(), width, height);
    1
}
#[bridge::export]
pub extern "system" fn ImageList_Duplicate(list: u64) -> u64 {
    let Some((size, images, back)) = with(list, |list| (list.size, list.images.clone(), list.back)) else { return 0 };
    let new = ImageList_Create(size.0, size.1, 0, 1, 0);
    with(new, |list| (list.images, list.back) = (images, back));
    new
}

// ---- als Datei: So stecken Bilder in Fenstern, die ein Entwurfsprogramm für .NET gebaut hat ----
/// Kopf mit Kennung, Fassung, Zahl der Bilder, Platz, Schritt, Breite, Höhe, Hintergrund, Merkmalen und vier Überlagerungen
const HEAD: usize = 28;
const HAS_MASK: u16 = 1;
unsafe fn fetch(stream: u64, length: usize) -> Option<Vec<u8>> {
    const MOST: usize = 64 << 20;
    if length > MOST {
        return None;
    }
    let next: unsafe extern "system" fn(nt::Word, *mut u8, u32, *mut u32) -> u32 = com::method(stream, 3);
    let mut all = alloc::vec![0u8; length];
    let mut have = 0;
    while have < length {
        let mut done = 0;
        if next(stream as nt::Word, all.as_mut_ptr().add(have), (length - have) as u32, &mut done) >> 31 != 0 || done == 0 {
            return None;
        }
        have += (done as usize).min(length - have);
    }
    Some(all)
}
/// Eine Bitmap mit Kopf der Datei, unkomprimiert, von unten nach oben. Farben mit 1 bis 8 Bit kommen aus der Tafel.
unsafe fn fetch_bitmap(stream: u64) -> Option<Pixels> {
    let head = fetch(stream, 54)?;
    let long = |at: usize| i32::from_le_bytes([head[at], head[at + 1], head[at + 2], head[at + 3]]);
    let (width, height, depth) = (long(18), long(22), u16::from_le_bytes([head[28], head[29]]) as usize);
    let sides = 1..=1 << 20;
    if !head.starts_with(b"BM") || long(14) != 40 || !sides.contains(&width) || !sides.contains(&height) || long(30) != 0 || !matches!(depth, 1 | 4 | 8 | 16 | 24 | 32) {
        return None;
    }
    let colors = if depth <= 8 { fetch(stream, 4 << depth)? } else { Vec::new() };
    let stride = (width as usize * depth).div_ceil(32) * 4;
    let rows = fetch(stream, stride.checked_mul(height as usize)?)?;
    let pixel = |x: usize, y: usize| {
        let row = &rows[(height as usize - 1 - y) * stride..];
        let bytes = |at: usize, count: usize| (0..count).fold(0u32, |all, i| all | u32::from(row[at + i]) << (8 * i));
        match depth {
            32 => bytes(4 * x, 4),
            24 => bytes(3 * x, 3),
            16 => {
                let value = bytes(2 * x, 2);
                let part = |shift: u32| (value >> shift & 31) * 255 / 31;
                part(10) << 16 | part(5) << 8 | part(0)
            }
            _ => {
                let index = usize::from(row[x * depth / 8] >> (8 - depth - x * depth % 8)) & ((1 << depth) - 1);
                u32::from_le_bytes([colors[4 * index], colors[4 * index + 1], colors[4 * index + 2], 0])
            }
        }
    };
    let pixels = (0..height as usize).flat_map(|y| (0..width as usize).map(move |x| (x, y))).map(|(x, y)| pixel(x, y)).collect();
    Some(Pixels { width, height, pixels })
}
/// Die Bilder stehen in mehreren Spalten, je nach Fassung in vier oder einer.
#[bridge::export]
pub unsafe extern "system" fn ImageList_Read(stream: u64) -> u64 {
    let Some(head) = (if stream == 0 { None } else { fetch(stream, HEAD) }) else { return 0 };
    let short = |at: usize| u16::from_le_bytes([head[at], head[at + 1]]);
    let (count, width, height) = (usize::from(short(4)), i32::from(short(10)), i32::from(short(12)));
    if !head.starts_with(b"IL") || !matches!(short(2), 0x101 | 0x620) || !(1..=LIMIT).contains(&width) || !(1..=LIMIT).contains(&height) {
        return 0;
    }
    let Some(colors) = fetch_bitmap(stream) else { return 0 };
    let mask = if short(18) & HAS_MASK != 0 { fetch_bitmap(stream) } else { None };
    let columns = (colors.width / width).max(1);
    let place = |i: i32, x: i32, y: i32| ((i / columns * height + y) * colors.width + i % columns * width + x) as usize;
    let mut images = Vec::new();
    for i in 0..count as i32 {
        if (i / columns + 1) * height > colors.height || width > colors.width {
            return 0;
        }
        let all = || (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
        let mut image: Vec<u32> = all().map(|(x, y)| colors.pixels[place(i, x, y)]).collect();
        if image.iter().all(|pixel| pixel >> 24 == 0) {
            let mask = mask.as_ref().filter(|mask| (mask.width, mask.height) == (colors.width, colors.height));
            for (pixel, (x, y)) in image.iter_mut().zip(all()) {
                *pixel = if mask.is_none_or(|mask| mask.pixels[place(i, x, y)] & 0xff_ffff == 0) { *pixel | 255 << 24 } else { 0 };
            }
        }
        images.push(image);
    }
    let list = ImageList_Create(width, height, 0, 1, 0);
    with(list, |list| (list.images, list.back) = (images, u32::from_le_bytes([head[14], head[15], head[16], head[17]])));
    list
}
#[bridge::export]
pub unsafe extern "system" fn ImageList_Write(list: u64, stream: u64) -> i32 {
    let Some((size, images, back)) = with(list, |list| (list.size, list.images.clone(), list.back)).filter(|_| stream != 0) else { return 0 };
    const COLUMNS: usize = 4;
    const DEEP: u16 = 0x20;
    let count = images.len().next_multiple_of(COLUMNS).max(COLUMNS);
    let (wide, high) = (COLUMNS * size.0 as usize, count / COLUMNS * size.1 as usize);
    let mut file = Vec::from(*b"IL");
    for value in [0x101, images.len() as u16, count as u16, 4, size.0 as u16, size.1 as u16, back as u16, (back >> 16) as u16, DEEP | HAS_MASK, 0xffff, 0xffff, 0xffff, 0xffff] {
        file.extend(value.to_le_bytes());
    }
    let pixel = |x: usize, y: usize| {
        let (width, height) = (size.0 as usize, size.1 as usize);
        images.get(y / height * COLUMNS + x / width).map_or(0, |image| image[y % height * width + x % width])
    };
    let mut bitmap = |depth: usize, colors: &[u8], row: &dyn Fn(usize) -> Vec<u8>| {
        let (start, length) = (54 + colors.len(), (wide * depth).div_ceil(32) * 4 * high);
        file.extend(b"BM");
        for value in [start + length, 0, start, 40, wide, high, 1 | depth << 16, 0, length, 0, 0, 0, 0] {
            file.extend((value as u32).to_le_bytes());
        }
        file.extend(colors);
        (0..high).rev().for_each(|y| file.extend(row(y)));
    };
    bitmap(32, &[], &|y| (0..wide).flat_map(|x| pixel(x, y).to_le_bytes()).collect());
    bitmap(1, &[0, 0, 0, 0, 255, 255, 255, 0], &|y| {
        let mut row = alloc::vec![0u8; wide.div_ceil(32) * 4];
        (0..wide).filter(|&x| pixel(x, y) >> 24 == 0).for_each(|x| row[x / 8] |= 0x80 >> (x % 8));
        row
    });
    let write: unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32 = com::method(stream, 4);
    let mut done = 0;
    (write(stream as nt::Word, file.as_ptr(), file.len() as u32, &mut done) >> 31 == 0).into()
}
/// Dasselbe mit genauem Fehler. Die Fassung darf hier das Programm wählen, wir lesen beide.
#[bridge::export]
pub unsafe extern "system" fn ImageList_WriteEx(list: u64, _version: u32, stream: u64) -> u32 {
    if ImageList_Write(list, stream) != 0 { 0 } else { 0x8000_4005 }
}
