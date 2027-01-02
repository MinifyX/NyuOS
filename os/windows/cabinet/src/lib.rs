// SPDX-License-Identifier: GPL-2.0-or-later
//! Cabinet-Dateien entpacken. Viele Installationsprogramme bringen ihre Dateien so mit. Gelesen und geschrieben wird nur über die Rückrufe des
//! Programms, deren Reihenfolge ist an echtem Windows gemessen. Packen (FCI) und Archive über mehrere Datenträger gibt es noch nicht.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc, clippy::too_many_arguments)]
extern crate alloc;

use alloc::{boxed::Box, vec, vec::Vec};
use client as _;
use core::ffi::{c_char, CStr};
use ordner::cabinet::{checksum, Unpacker};

type Open = unsafe extern "C" fn(*const c_char, i32, i32) -> isize;
type Read = unsafe extern "C" fn(isize, *mut u8, u32) -> u32;
type Write = unsafe extern "C" fn(isize, *const u8, u32) -> u32;
type Close = unsafe extern "C" fn(isize) -> i32;
type Seek = unsafe extern "C" fn(isize, i32, i32) -> i32;
type Notify = unsafe extern "C" fn(u32, *mut Notice) -> isize;

// Fehler, wie sie in `Report::kind` stehen
const NOT_FOUND: i32 = 1;
const NOT_A_CABINET: i32 = 2;
const UNKNOWN_VERSION: i32 = 3;
const CORRUPT: i32 = 4;
const UNKNOWN_METHOD: i32 = 6;
const CANNOT_UNPACK: i32 = 7;
const TARGET: i32 = 8;
const ABORTED: i32 = 11;

#[repr(C)]
pub struct Report {
    kind: i32,
    more: i32,
    failed: i32,
}
pub struct Context {
    open: Open,
    read: Read,
    write: Write,
    close: Close,
    seek: Seek,
    report: *mut Report,
}
/// FDINOTIFICATION
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Notice {
    size: i32,
    names: [*const c_char; 3],
    user: *mut u8,
    file: isize,
    date: u16,
    time: u16,
    flags: u16,
    set: u16,
    cabinet: u16,
    folder: u16,
    error: i32,
}
// Arten von Nachrichten
const CABINET: u32 = 0;
const PARTIAL: u32 = 1;
const FILE: u32 = 2;
const FINISHED: u32 = 3;
const ENUMERATE: u32 = 5;

/// FDICABINETINFO
#[repr(C)]
pub struct About {
    size: i32,
    folders: u16,
    files: u16,
    set: u16,
    number: u16,
    has_reserve: i32,
    has_previous: i32,
    has_next: i32,
}
const HEADER: usize = 36;
const HAS_PREVIOUS: u16 = 1;
const HAS_NEXT: u16 = 2;
const HAS_RESERVE: u16 = 4;
struct Header([u8; HEADER]);
fn short(data: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([data[at], data[at + 1]])
}
fn long(data: &[u8], at: usize) -> u32 {
    u32::from(short(data, at)) | u32::from(short(data, at + 2)) << 16
}

/// Fehler mit der Fassung des Archivs, wenn es an der liegt
type Failure = (i32, i32);
impl Context {
    fn fail(&self, (kind, more): Failure) -> i32 {
        if !self.report.is_null() {
            unsafe { self.report.write(Report { kind, more, failed: 1 }) };
        }
        0
    }
    /// Liest genau so viel, wie in `data` passt.
    unsafe fn read(&self, file: isize, data: &mut [u8]) -> Result<(), Failure> {
        if (self.read)(file, data.as_mut_ptr(), data.len() as u32) as usize == data.len() { Ok(()) } else { Err((CORRUPT, 0)) }
    }
    unsafe fn go(&self, file: isize, to: u32) -> Result<(), Failure> {
        i32::try_from(to).ok().filter(|&to| (self.seek)(file, to, 0) != -1).map(|_| ()).ok_or((CORRUPT, 0))
    }
    /// Ein Text bis zur 0, höchstens 256 Zeichen. Danach steht die Datei direkt dahinter.
    unsafe fn text(&self, file: isize) -> Result<Vec<u8>, Failure> {
        let start = (self.seek)(file, 0, 1);
        let mut text = vec![0u8; 257];
        let count = (self.read)(file, text.as_mut_ptr(), text.len() as u32) as usize;
        let end = text.get(..count).and_then(|text| text.iter().position(|&byte| byte == 0)).ok_or((CORRUPT, 0))?;
        text.truncate(end + 1);
        self.go(file, start.checked_add(end as i32 + 1).ok_or((CORRUPT, 0))? as u32)?;
        Ok(text)
    }
    unsafe fn header(&self, file: isize) -> Result<Header, Failure> {
        let mut data = [0; HEADER];
        if self.read(file, &mut data).is_err() || data[..4] != *b"MSCF" {
            return Err((NOT_A_CABINET, 0));
        }
        match short(&data, 24) {
            0x103 => Ok(Header(data)),
            version => Err((UNKNOWN_VERSION, version.into())),
        }
    }
}

/// `alloc` und `free` nutzen wir nicht, der eigene Speicher genügt. Alle übrigen Rückrufe sind Pflicht.
#[bridge::export]
pub unsafe extern "C" fn FDICreate(_alloc: usize, _free: usize, open: Option<Open>, read: Option<Read>, write: Option<Write>, close: Option<Close>,
    seek: Option<Seek>, _cpu: i32, report: *mut Report) -> *mut Context {
    let (Some(open), Some(read), Some(write), Some(close), Some(seek)) = (open, read, write, close, seek) else { return core::ptr::null_mut() };
    if !report.is_null() {
        report.write(Report { kind: 0, more: 0, failed: 0 });
    }
    Box::into_raw(Box::new(Context { open, read, write, close, seek, report }))
}
#[bridge::export]
pub unsafe extern "C" fn FDIDestroy(context: *mut Context) -> i32 {
    if context.is_null() {
        return 0;
    }
    drop(Box::from_raw(context));
    1
}
#[bridge::export]
pub unsafe extern "C" fn FDIIsCabinet(context: *mut Context, file: isize, about: *mut About) -> i32 {
    let Some(context) = context.as_ref() else { return 0 };
    let Header(data) = match context.header(file) {
        Ok(header) => header,
        // Eine fremde Datei ist kein Fehler, nur eine unbekannte Fassung.
        Err((NOT_A_CABINET, _)) => return 0,
        Err(failure) => return context.fail(failure),
    };
    if !about.is_null() {
        let has = |flag: u16| i32::from(short(&data, 30) & flag != 0);
        about.write(About { size: long(&data, 8) as i32, folders: short(&data, 26), files: short(&data, 28), set: short(&data, 32), number: short(&data, 34),
            has_reserve: has(HAS_RESERVE), has_previous: has(HAS_PREVIOUS), has_next: has(HAS_NEXT) });
    }
    1
}

/// Der Ordner, aus dem gerade entpackt wird. Seine Dateien liegen lückenlos hintereinander in einem Strom.
struct Folder {
    index: u16,
    unpacker: Unpacker,
    left: u16,
    /// Der letzte Block und die Stelle im Strom, an der er endet
    block: Vec<u8>,
    end: u64,
}
struct Copy<'a> {
    context: &'a Context,
    /// Zwei Zugänge zum selben Archiv: einer für die Liste, einer für die Daten
    list: isize,
    data: isize,
    notify: Notify,
    notice: Notice,
    /// So viele fremde Bytes stehen vor den Daten jedes Blocks.
    reserve: usize,
    folders: Vec<[u8; 8]>,
    folder: Option<Folder>,
}
impl Copy<'_> {
    unsafe fn tell(&self, kind: u32, mut notice: Notice) -> Result<isize, Failure> {
        match (self.notify)(kind, &mut notice) {
            -1 => Err((ABORTED, 0)),
            answer => Ok(answer),
        }
    }
    unsafe fn all(&mut self) -> Result<(), Failure> {
        let context = self.context;
        let Header(header) = context.header(self.list)?;
        let flags = short(&header, 30);
        let mut folder_reserve = 0;
        if flags & HAS_RESERVE != 0 {
            let mut sizes = [0; 4];
            context.read(self.list, &mut sizes)?;
            (folder_reserve, self.reserve) = (usize::from(sizes[2]), sizes[3].into());
            context.read(self.list, &mut vec![0; short(&sizes, 0).into()])?;
        }
        // Name des Archivs und des Datenträgers, davor und danach
        let mut names = [const { Vec::new() }; 4];
        for (i, name) in names.iter_mut().enumerate() {
            *name = if flags & if i < 2 { HAS_PREVIOUS } else { HAS_NEXT } != 0 { context.text(self.list)? } else { vec![0] };
        }
        (self.notice.set, self.notice.cabinet) = (short(&header, 32), short(&header, 34));
        self.tell(CABINET, Notice { names: [names[2].as_ptr().cast(), names[3].as_ptr().cast(), self.notice.names[2]], ..self.notice })?;
        for _ in 0..short(&header, 26) {
            let mut folder = [0; 8];
            context.read(self.list, &mut folder)?;
            context.read(self.list, &mut vec![0; folder_reserve])?;
            self.folders.push(folder);
        }
        let (mut place, count) = (long(&header, 16), short(&header, 28));
        self.tell(ENUMERATE, Notice { size: place as i32, folder: count, names: [core::ptr::null(); 3], ..self.notice })?;
        context.go(self.list, place)?;
        for _ in 0..count {
            let mut entry = [0; 16];
            context.read(self.list, &mut entry)?;
            let name = context.text(self.list)?;
            place = place.saturating_add((entry.len() + name.len()) as u32);
            self.file(&entry, &name, &names)?;
        }
        self.tell(ENUMERATE, Notice { size: place as i32, folder: 0, names: [core::ptr::null(); 3], ..self.notice })?;
        Ok(())
    }
    unsafe fn file(&mut self, entry: &[u8; 16], name: &[u8], around: &[Vec<u8>; 4]) -> Result<(), Failure> {
        // Statt eines Ordners: Die Datei beginnt im Archiv davor, geht im nächsten weiter, oder beides.
        const FROM_BEFORE: u16 = 0xfffd;
        const TO_NEXT: u16 = 0xfffe;
        const RUN: u16 = 0x40; // nach dem Entpacken starten
        let (size, start, folder, flags) = (long(entry, 0), long(entry, 4), short(entry, 8), short(entry, 14));
        let notice = Notice { size: size as i32, names: [name.as_ptr().cast(), core::ptr::null(), core::ptr::null()], date: short(entry, 10), time: short(entry, 12), flags,
            folder, ..self.notice };
        if folder == FROM_BEFORE || folder == u16::MAX {
            return self.tell(PARTIAL, Notice { names: [name.as_ptr().cast(), around[0].as_ptr().cast(), around[1].as_ptr().cast()], ..notice }).map(|_| ());
        }
        let target = self.tell(FILE, notice)?;
        if target == 0 {
            return Ok(());
        }
        // Das nächste Archiv öffnen wir noch nicht.
        let result = if folder == TO_NEXT { Err((NOT_FOUND, 0)) } else { self.unpack(folder, start.into(), size.into(), target) };
        if let Err(failure) = result {
            (self.context.close)(target);
            return Err(failure);
        }
        // Schließen muss das Programm die Datei dabei selbst.
        match self.tell(FINISHED, Notice { size: i32::from(flags & RUN != 0), flags: flags & !RUN, file: target, ..notice })? {
            0 => Err((TARGET, 0)),
            _ => Ok(()),
        }
    }
    unsafe fn unpack(&mut self, index: u16, start: u64, size: u64, target: isize) -> Result<(), Failure> {
        let write = self.context.write;
        let (mut at, end) = (start, start + size);
        while at < end {
            // Was schon vorbei ist, gibt es nur noch einmal von vorn.
            let block_start = |folder: &Folder| folder.end - folder.block.len() as u64;
            if self.folder.as_ref().is_none_or(|folder| folder.index != index || block_start(folder) > at) {
                let about = *self.folders.get(usize::from(index)).ok_or((CORRUPT, 0))?;
                let kind = short(&about, 6);
                const QUANTUM: u16 = 2;
                let unpacker = Unpacker::new(kind).ok_or((if kind & 0xf == QUANTUM { CANNOT_UNPACK } else { UNKNOWN_METHOD }, 0))?;
                self.context.go(self.data, long(&about, 0))?;
                self.folder = Some(Folder { index, unpacker, left: short(&about, 4), block: Vec::new(), end: 0 });
            }
            let Some(folder) = &mut self.folder else { return Err((CORRUPT, 0)) };
            if folder.end <= at {
                next(self.context, self.data, self.reserve, folder)?;
                continue;
            }
            let from = (at - block_start(folder)) as usize;
            let part = &folder.block[from..folder.block.len().min(from + (end - at) as usize)];
            if write(target, part.as_ptr(), part.len() as u32) as usize != part.len() {
                return Err((TARGET, 0));
            }
            at += part.len() as u64;
        }
        Ok(())
    }
}
/// Holt den nächsten Block eines Ordners.
unsafe fn next(context: &Context, file: isize, reserve: usize, folder: &mut Folder) -> Result<(), Failure> {
    folder.left = folder.left.checked_sub(1).ok_or((CORRUPT, 0))?;
    let mut head = vec![0; 8 + reserve];
    context.read(file, &mut head)?;
    let mut data = vec![0; short(&head, 4).into()];
    context.read(file, &mut data)?;
    // 0 heißt, dass niemand eine ausgerechnet hat.
    let sum = long(&head, 0);
    if sum != 0 && sum != checksum(&head[4..], checksum(&data, 0)) {
        return Err((CORRUPT, 0));
    }
    // Leer wäre ein Block, der im nächsten Archiv weitergeht.
    let size = usize::from(short(&head, 6));
    let block = folder.unpacker.block(&data, size).filter(|block| !block.is_empty()).ok_or((CANNOT_UNPACK, 0))?;
    folder.block.clear();
    folder.block.extend(block);
    folder.end += size as u64;
    Ok(())
}

#[bridge::export]
pub unsafe extern "C" fn FDICopy(context: *mut Context, name: *const c_char, path: *const c_char, _flags: i32, notify: Option<Notify>, _decrypt: usize,
    user: *mut u8) -> i32 {
    let (Some(context), Some(notify)) = (context.as_ref(), notify) else { return 0 };
    if name.is_null() {
        return context.fail((NOT_FOUND, 0));
    }
    let path = if path.is_null() { c"" } else { CStr::from_ptr(path) };
    let full = [path.to_bytes(), CStr::from_ptr(name).to_bytes_with_nul()].concat();
    let open = || (context.open)(full.as_ptr().cast(), 0x8000, 0x180); // nur lesen, binär
    let list = open();
    if list == -1 {
        return context.fail((NOT_FOUND, 0));
    }
    let data = open();
    if data == -1 {
        (context.close)(list);
        return context.fail((NOT_FOUND, 0));
    }
    let notice = Notice { size: 0, names: [core::ptr::null(), core::ptr::null(), path.as_ptr()], user, file: 0, date: 0, time: 0, flags: 0, set: 0, cabinet: 0, folder: 0, error: 0 };
    let result = Copy { context, list, data, notify, notice, reserve: 0, folders: Vec::new(), folder: None }.all();
    (context.close)(list);
    (context.close)(data);
    result.map_or_else(|failure| context.fail(failure), |()| 1)
}

// ---- Compression API: single blocks in XPRESS, LZMS and MSZIP. Nobody gets a decompressor, so the other two never see a valid one. ----
macro_rules! refuse {
    ($($error:expr => $($name:ident($words:literal))*;)*) => { $($(
        #[bridge::export]
        pub extern "system" fn $name(_: nt::Values<$words>) -> i32 {
            client::set_last_error($error);
            0
        }
    )*)* };
}
refuse! {
    50 => CreateDecompressor(3); // ERROR_NOT_SUPPORTED
    6 => Decompress(6) CloseDecompressor(1); // ERROR_INVALID_HANDLE
}
