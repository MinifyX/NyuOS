// SPDX-License-Identifier: GPL-2.0-or-later
//! Schriftdateien. Woher die Daten kommen, sagt ein Lader: unserer liest Dateien, eigene Lader der Programme zum Beispiel Schriften aus dem Netz.
use crate::{kind, object::{Held, Ref, This}};
use alloc::{sync::{Arc, Weak}, vec::Vec};
use base::text::slice;
use client::{kernel32::*, Mutex, NO_HANDLE};
use com::{guid, Guid, INVALID, OK};
use core::{ops::Deref, ptr::{null, null_mut}};
use truetype::{Font, Kind};

pub const FILE_FORMAT: u32 = 0x8898_5000;
const NOT_FOUND: u32 = 0x8898_5003;
const NO_ACCESS: u32 = 0x8898_5004;
const TOO_SMALL: u32 = 0x8007_007a;
const LOADER: Guid = guid(0x727c_ad4e, 0xd6af, 0x4c9e, [0x8a, 0x08, 0xd6, 0x95, 0xb1, 0x1c, 0xaa, 0x49]);
const LOCAL_LOADER: Guid = guid(0xb2d9_f3ec, 0xc9fe, 0x4a11, [0xa2, 0xec, 0xd8, 0x62, 0x08, 0xf7, 0xc0, 0xa2]);
const STREAM: Guid = guid(0x6d48_65fe, 0x0ab8, 0x4d91, [0x8f, 0x62, 0x5d, 0xd6, 0xbe, 0x34, 0xa3, 0xe0]);
const FILE: Guid = guid(0x739d_886a, 0xcef5, 0x47dc, [0x87, 0x69, 0x1a, 0x8b, 0x41, 0xbe, 0xbb, 0xb0]);
/// So groß ist keine Schrift.
const BIGGEST: u64 = 256 << 20;

/// Unser Lader. Ein Schlüssel ist die Zeit der letzten Änderung, dahinter der Pfad mit einer 0.
pub struct Local;
kind!(Local, [LOADER, LOCAL_LOADER], 7, [local_stream, local_length, local_path, local_time]);

pub fn local() -> Ref<Local> {
    static LOCAL: Mutex<Option<Ref<Local>>> = Mutex::new(None);
    LOCAL.lock().get_or_insert_with(|| Ref::new(Local)).clone()
}
unsafe fn parts(key: *const u8, size: u32) -> Option<(u64, Vec<u16>)> {
    if key.is_null() || size < 10 || size % 2 != 0 {
        return None;
    }
    let key = core::slice::from_raw_parts(key, size as usize);
    let (time, path) = key.split_first_chunk()?;
    let path: Vec<u16> = path.chunks_exact(2).map(|unit| u16::from_le_bytes([unit[0], unit[1]])).collect();
    (path.last() == Some(&0)).then(|| (u64::from_le_bytes(*time), path))
}
unsafe extern "system" fn local_stream(_this: This<Local>, key: *const u8, size: u32, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(null_mut());
    let Some((time, path)) = parts(key, size) else { return INVALID };
    match read(&path) {
        Ok(data) => Ref::new(Stream { data, time }).give(result),
        Err(status) => status,
    }
}
unsafe extern "system" fn local_length(_this: This<Local>, key: *const u8, size: u32, length: *mut u32) -> u32 {
    let (Some((_, path)), false) = (parts(key, size), length.is_null()) else { return INVALID };
    length.write(path.len() as u32 - 1);
    OK
}
unsafe extern "system" fn local_path(_this: This<Local>, key: *const u8, size: u32, target: *mut u16, room: u32) -> u32 {
    let (Some((_, path)), false) = (parts(key, size), target.is_null()) else { return INVALID };
    if (room as usize) < path.len() {
        return TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(path.as_ptr(), target, path.len());
    OK
}
unsafe extern "system" fn local_time(_this: This<Local>, key: *const u8, size: u32, time: *mut [u32; 2]) -> u32 {
    let (Some((written, _)), false) = (parts(key, size), time.is_null()) else { return INVALID };
    time.write([written as u32, (written >> 32) as u32]);
    OK
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileMappingW(file: u64, security: u64, protect: u32, high: u32, low: u32, name: *const u16) -> u64;
}
/// Eine eingeblendete Datei. So kommt nur in den Speicher, was jemand ansieht, und alle Programme teilen es sich: Bilder für alle Emojis sind groß.
struct View {
    start: u64,
    length: usize,
}
impl Deref for View {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.start as *const u8, self.length) }
    }
}
impl Drop for View {
    fn drop(&mut self) {
        unsafe { UnmapViewOfFile(self.start) };
    }
}
/// Mehrere Schriftobjekte aus derselben Datei teilen sich den Inhalt.
unsafe fn read(path: &[u16]) -> Result<Arc<View>, u32> {
    static OPEN: Mutex<Vec<(Vec<u16>, Weak<View>)>> = Mutex::new(Vec::new());
    if let Some(data) = OPEN.lock().iter().find(|entry| entry.0 == path).and_then(|entry| entry.1.upgrade()) {
        return Ok(data);
    }
    const READ: u32 = 0x8000_0000;
    let file = CreateFileW(path.as_ptr(), READ, 7, 0, 3, 0x80, 0);
    if file == NO_HANDLE {
        return Err(if client::last_error() == 5 { NO_ACCESS } else { NOT_FOUND });
    }
    let mut size = 0;
    let known = GetFileSizeEx(file, &mut size) != 0 && (1..=BIGGEST).contains(&size);
    let mapping = if known { CreateFileMappingW(file, 0, 2, 0, 0, null()) } else { 0 };
    CloseHandle(file);
    let start = if mapping != 0 { MapViewOfFile(mapping, 4, 0, 0, 0) } else { 0 };
    if mapping != 0 {
        CloseHandle(mapping);
    }
    if start == 0 {
        return Err(if known { NO_ACCESS } else { FILE_FORMAT });
    }
    let data = Arc::new(View { start, length: size as usize });
    let mut open = OPEN.lock();
    open.retain(|entry| entry.1.strong_count() > 0);
    open.push((path.to_vec(), Arc::downgrade(&data)));
    Ok(data)
}

pub struct Stream {
    data: Arc<View>,
    time: u64,
}
kind!(Stream, [STREAM], 7, [stream_read, stream_free, stream_size, stream_time]);

unsafe extern "system" fn stream_read(this: This<Stream>, start: *mut *const u8, from: u64, size: u64, context: *mut *mut ()) -> u32 {
    if start.is_null() || context.is_null() {
        return INVALID;
    }
    context.write(null_mut());
    start.write(null());
    let data = &(*this).inner.data;
    let end = from.checked_add(size).filter(|&end| end <= data.len() as u64);
    let Some(end) = end else { return FILE_FORMAT };
    start.write(data[from as usize..end as usize].as_ptr());
    OK
}
unsafe extern "system" fn stream_free(_this: This<Stream>, _context: *mut ()) {}
unsafe extern "system" fn stream_size(this: This<Stream>, size: *mut u64) -> u32 {
    let whole: &[u8] = &(*this).inner.data;
    size.write(whole.len() as u64);
    OK
}
unsafe extern "system" fn stream_time(this: This<Stream>, time: *mut u64) -> u32 {
    time.write((*this).inner.time);
    OK
}

/// Der ganze Inhalt einer Datei, so lange sie jemand braucht
pub struct Data {
    stream: Held,
    context: *mut (),
    start: *const u8,
    length: usize,
}
unsafe impl Send for Data {}
unsafe impl Sync for Data {}
impl Deref for Data {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        unsafe { core::slice::from_raw_parts(self.start, self.length) }
    }
}
impl Drop for Data {
    fn drop(&mut self) {
        unsafe { self.stream.method::<unsafe extern "system" fn(*mut (), *mut ())>(4)(self.stream.raw(), self.context) };
    }
}

/// `IDWriteFontFile`: ein Lader und sein Schlüssel
pub struct File {
    pub loader: Held,
    pub key: Vec<u8>,
    data: Mutex<Weak<Data>>,
}
kind!(File, [FILE], 6, [file_key, file_loader, file_look]);

impl File {
    pub fn new(loader: Held, key: Vec<u8>) -> Ref<File> {
        Ref::new(File { loader, key, data: Mutex::new(Weak::new()) })
    }
    /// Die Datei muss es noch nicht geben.
    pub unsafe fn at(path: *const u16, time: Option<u64>) -> Ref<File> {
        let time = time.unwrap_or_else(|| {
            let mut found = client::Found::EMPTY;
            match FindFirstFileW(path, &mut found) {
                NO_HANDLE => 0,
                search => {
                    FindClose(search);
                    found.written()
                }
            }
        });
        let key = time.to_le_bytes().into_iter().chain(slice(path).iter().chain(&[0]).flat_map(|unit| unit.to_le_bytes())).collect();
        File::new(Held::new(local().raw()), key)
    }
    /// Kommt sie von unserem Lader?
    pub fn is_local(&self) -> bool {
        self.loader.raw() == local().raw()
    }
    /// Wann die Datei zuletzt geändert wurde. Bei Schriften aus einem eigenen Lader des Programms weiß das niemand.
    pub fn written(&self) -> u64 {
        if self.is_local() { self.key.first_chunk().map_or(0, |time| u64::from_le_bytes(*time)) } else { 0 }
    }
    pub unsafe fn data(&self) -> Result<Arc<Data>, u32> {
        if let Some(data) = self.data.lock().upgrade() {
            return Ok(data);
        }
        let mut stream = null_mut();
        let open = self.loader.method::<unsafe extern "system" fn(*mut (), *const u8, u32, *mut *mut ()) -> u32>(3);
        let status = open(self.loader.raw(), self.key.as_ptr(), self.key.len() as u32, &mut stream);
        if status as i32 != 0 || stream.is_null() {
            return Err(if (status as i32) < 0 { status } else { FILE_FORMAT });
        }
        let stream = Held::taken(stream);
        let (mut size, mut start, mut context) = (0u64, null(), null_mut());
        let status = stream.method::<unsafe extern "system" fn(*mut (), *mut u64) -> u32>(5)(stream.raw(), &mut size);
        if status != 0 {
            return Err(status);
        }
        if size == 0 || size > BIGGEST {
            return Err(FILE_FORMAT);
        }
        let read = stream.method::<unsafe extern "system" fn(*mut (), *mut *const u8, u64, u64, *mut *mut ()) -> u32>(3);
        let status = read(stream.raw(), &mut start, 0, size, &mut context);
        if status != 0 || start.is_null() {
            return Err(if status != 0 { status } else { FILE_FORMAT });
        }
        let data = Arc::new(Data { stream, context, start, length: size as usize });
        *self.data.lock() = Arc::downgrade(&data);
        Ok(data)
    }
}
unsafe extern "system" fn file_key(this: This<File>, key: *mut *const u8, size: *mut u32) -> u32 {
    key.write((*this).inner.key.as_ptr());
    size.write((*this).inner.key.len() as u32);
    OK
}
unsafe extern "system" fn file_loader(this: This<File>, result: *mut *mut ()) -> u32 {
    let loader = (*this).inner.loader.clone();
    result.write(loader.raw());
    core::mem::forget(loader);
    OK
}
/// Art der Datei und ihrer Schriften. Unbekanntes ist kein Fehler.
unsafe extern "system" fn file_look(this: This<File>, supported: *mut i32, file: *mut u32, face: *mut u32, count: *mut u32) -> u32 {
    let data = match (*this).inner.data() {
        Ok(data) => data,
        Err(status) => return status,
    };
    let (kind, faces) = (face_kind(&data), truetype::count(&data).unwrap_or(0));
    supported.write(kind.is_some().into());
    file.write(match kind {
        None => 0,
        Some(0) => 1,
        Some(1) => 2,
        Some(_) => 3,
    });
    if !face.is_null() {
        face.write(kind.unwrap_or(6));
    }
    count.write(if kind.is_some() { faces } else { 0 });
    OK
}
/// DWRITE_FONT_FACE_TYPE: 0 = CFF, 1 = TrueType, 2 = Sammlung
pub fn face_kind(data: &[u8]) -> Option<u32> {
    let font = Font::new(data, 0)?;
    Some(match font.kind() {
        _ if data.starts_with(b"ttcf") => 2,
        Kind::Compact => 0,
        Kind::TrueType => 1,
    })
}
