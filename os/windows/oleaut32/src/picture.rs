// SPDX-License-Identifier: GPL-2.0-or-later
//! Bilder als COM-Objekt (`IPicture`). Aus Dateien liest es BMP und JPEG.
use alloc::{boxed::Box, vec::Vec};
use base::text::slice;
use client::{kernel32::*, ntdll::NtClose};
use com::{drop_count, guid, query, refuse, release, Guid, Table, FAILED, INVALID, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

const PICTURE: Guid = guid(0x7bf8_0980, 0xbf32, 0x101a, [0x8b, 0xbb, 0, 0xaa, 0, 0x30, 0x0c, 0xab]);
/// CTL_E_INVALIDPICTURE
const UNREADABLE: u32 = 0x800a_01e1;
/// INET_E_RESOURCE_NOT_FOUND
const NOT_THERE: u32 = 0x800c_0005;
/// INET_E_UNKNOWN_PROTOCOL
const NO_PATH: u32 = 0x800c_000d;
/// PICTYPE_BITMAP
const BITMAP: u32 = 1;

#[bridge::import]
#[link(name = "gdi32", kind = "raw-dylib")]
extern "system" {
    fn CreateBitmap(width: i32, height: i32, planes: u32, depth: u32, bits: *const u8) -> u64;
    fn DeleteObject(object: u64) -> i32;
    fn GetObjectW(object: u64, size: i32, buffer: *mut u8) -> i32;
    fn CreateCompatibleDC(dc: u64) -> u64;
    fn DeleteDC(dc: u64) -> i32;
    fn SelectObject(dc: u64, object: u64) -> u64;
    fn StretchBlt(to: u64, x: i32, y: i32, width: i32, height: i32, from: u64, left: i32, top: i32, wide: i32, high: i32, code: u32) -> i32;
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn LoadImageW(module: u64, name: *const u16, kind: u32, width: i32, height: i32, flags: u32) -> u64;
}

#[repr(C)]
struct Picture {
    table: &'static Table<17>,
    count: AtomicU32,
    bitmap: u64,
    /// Gehört das Bild ihm, geht es mit ihm weg.
    own: bool,
    size: [i32; 2],
}
static TABLE: Table<17> = Table([ask as *const (), hold as *const (), leave as *const (), handle as *const (), palette as *const (), kind as *const (),
    width as *const (), height as *const (), render as *const (), refuse::<2> as *const (), refuse::<2> as *const (), refuse::<4> as *const (),
    refuse::<2> as *const (), refuse::<2> as *const (), changed as *const (), refuse::<4> as *const (), attributes as *const ()]);

unsafe fn new(bitmap: u64, own: bool) -> u64 {
    // BITMAP: Art, Breite, Höhe …
    let mut info = [0u32; 8];
    if GetObjectW(bitmap, if size_of::<usize>() == 8 { 32 } else { 24 }, info.as_mut_ptr().cast()) == 0 {
        return 0;
    }
    let size = [info[1] as i32, info[2] as i32];
    Box::into_raw(Box::new(Picture { table: &TABLE, count: AtomicU32::new(1), bitmap, own, size })) as u64
}
#[bridge::callback]
unsafe extern "system" fn ask(this: *mut Picture, wanted: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, PICTURE].contains(&*wanted);
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    hold(this);
    OK
}
unsafe extern "system" fn hold(this: *mut Picture) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn leave(this: *mut Picture) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let picture = Box::from_raw(this);
        if picture.own {
            DeleteObject(picture.bitmap);
        }
    }
    left
}
/// OLE_HANDLE hat auch mit 64 Bit nur 32.
unsafe extern "system" fn handle(this: *mut Picture, result: *mut u32) -> u32 {
    result.write((*this).bitmap as u32);
    OK
}
unsafe extern "system" fn palette(_this: *mut Picture, result: *mut u32) -> u32 {
    result.write(0);
    OK
}
unsafe extern "system" fn kind(_this: *mut Picture, result: *mut i16) -> u32 {
    result.write(BITMAP as i16);
    OK
}
/// In Hundertstelmillimetern, bei 96 Punkten je Zoll
fn metric(pixels: i32) -> i32 {
    (i64::from(pixels) * 2540 / 96) as i32
}
unsafe extern "system" fn width(this: *mut Picture, result: *mut i32) -> u32 {
    result.write(metric((*this).size[0]));
    OK
}
unsafe extern "system" fn height(this: *mut Picture, result: *mut i32) -> u32 {
    result.write(metric((*this).size[1]));
    OK
}
/// Zeichnet einen Ausschnitt. Der zählt in Hundertstelmillimetern von unten, die Höhe ist deshalb meist negativ.
unsafe extern "system" fn render(this: *mut Picture, dc: nt::Word, x: i32, y: i32, wide: i32, high: i32, left: i32, top: i32, across: i32, down: i32,
    _bounds: nt::Word) -> u32 {
    let [width, height] = (*this).size;
    if across == 0 || down == 0 || wide == 0 || high == 0 || width == 0 || height == 0 {
        return INVALID;
    }
    let scale = |value: i32, all: i32| (i64::from(value) * i64::from(all) / i64::from(metric(all))) as i32;
    let own = CreateCompatibleDC(0);
    let old = SelectObject(own, (*this).bitmap);
    const COPY: u32 = 0xcc_0020;
    let done = StretchBlt(client::sign(dc), x, y, wide, high, own, scale(left, width), height - scale(top, height), scale(across, width), -scale(down, height), COPY);
    SelectObject(own, old);
    DeleteDC(own);
    if done != 0 { OK } else { FAILED }
}
unsafe extern "system" fn changed(_this: *mut Picture) -> u32 {
    OK
}
unsafe extern "system" fn attributes(_this: *mut Picture, result: *mut u32) -> u32 {
    result.write(0);
    OK
}

unsafe fn read(path: *const u16) -> Option<Vec<u8>> {
    const READ: u32 = 0x8000_0000;
    const MOST: u64 = 64 << 20;
    let file = CreateFileW(path, READ, 7, 0, 3, 0, 0);
    if file == u64::MAX {
        return None;
    }
    let mut size = 0u64;
    let mut data = Vec::new();
    let mut done = 0;
    if GetFileSizeEx(file, (&raw mut size).cast()) != 0 && size <= MOST {
        data.resize(size as usize, 0);
        if ReadFile(file, data.as_mut_ptr(), size as u32, &mut done, 0) == 0 {
            done = 0;
        }
    }
    data.truncate(done as usize);
    NtClose(file);
    Some(data)
}
/// `path` ist ein Pfad oder `file:///…`. Aus dem Netz lädt es nichts.
#[bridge::export]
pub unsafe extern "system" fn OleLoadPicturePath(path: *const u16, _caller: u64, _reserved: u32, _clear: u32, wanted: *const Guid, result: *mut u64) -> u32 {
    if path.is_null() || result.is_null() || wanted.is_null() {
        return INVALID;
    }
    result.write(0);
    let units = slice(path);
    let prefix: Vec<u16> = "file:///".encode_utf16().collect();
    let path = if units.starts_with(&prefix) { path.add(prefix.len()) } else { path };
    if *path.add(1) != u16::from(b':') && !slice(path).starts_with(&[92, 92]) {
        return NO_PATH;
    }
    let Some(data) = read(path) else { return NOT_THERE };
    let bitmap = if grafik::jpeg::is_jpeg(&data) {
        match grafik::jpeg::read_up_to(&data, 8192) {
            Some(image) => CreateBitmap(image.width as i32, image.height as i32, 1, 32, image.pixels.as_ptr().cast()),
            None => 0,
        }
    } else {
        const FROM_FILE: u32 = 0x10;
        const SECTION: u32 = 0x2000;
        LoadImageW(0, path, 0, 0, 0, FROM_FILE | SECTION)
    };
    if bitmap == 0 {
        return FAILED;
    }
    let picture = new(bitmap, true);
    if picture == 0 {
        DeleteObject(bitmap);
        return FAILED;
    }
    let answer = query(picture, wanted, result);
    release(picture);
    answer
}
/// PICTDESC: Größe, Art, Handle. Nur Bitmaps.
#[bridge::export]
pub unsafe extern "system" fn OleCreatePictureIndirect(from: *const u32, wanted: *const Guid, own: i32, result: *mut u64) -> u32 {
    if from.is_null() || result.is_null() || wanted.is_null() {
        return INVALID;
    }
    result.write(0);
    if from.add(1).read() != BITMAP {
        return UNREADABLE;
    }
    let picture = new(client::sign(from.add(2).cast::<nt::Word>().read()), own != 0);
    if picture == 0 {
        return UNREADABLE;
    }
    let answer = query(picture, wanted, result);
    release(picture);
    answer
}
