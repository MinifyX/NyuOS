// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Dateiliste (CF_HDROP) als `IDataObject`, für Dateien aus anderen Programmen. Wie beim Datenobjekt von Windows
//! kann das Ziel eigene Angaben dazulegen, aber nur, wenn es den Speicher mit übergibt.
use crate::{Medium, ReleaseStgMedium};
use alloc::{boxed::Box, vec::Vec};
use client::Mutex;
use client::ntdll::{RtlAllocateHeap, RtlSizeHeap};
use com::{drop_count, guid, method, refuse, Guid, Table, INVALID, NO, NO_INTERFACE, NO_MEMORY, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

const DATA: Guid = guid(0x10e, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const FORMATS: Guid = guid(0x103, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
const NO_FORMAT: u32 = 0x8004_0064;
const NO_ADVICE: u32 = 0x8004_0003;
const CF_HDROP: u16 = 15;

/// FORMATETC
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Format {
    pub format: u16,
    pub device: nt::Word,
    pub aspect: u32,
    pub index: i32,
    pub medium: u32,
}
pub const FILES: Format = Format { format: CF_HDROP, device: 0, aspect: 1, index: -1, medium: 1 };

pub type Get = unsafe extern "system" fn(nt::Word, *const Format, *mut Medium) -> u32;
type Has = unsafe extern "system" fn(nt::Word, *const Format) -> u32;

/// Bietet dieses `IDataObject` Dateien an?
pub unsafe fn has(data: u64) -> bool {
    method::<Has>(data, 5)(data as nt::Word, &FILES) == OK
}
/// Holt die Liste aus einem fremden `IDataObject`.
pub unsafe fn with<T>(data: u64, work: impl FnOnce(&[u8]) -> T) -> Option<T> {
    let mut medium = Medium { kind: 0, value: 0, owner: 0 };
    if method::<Get>(data, 3)(data as nt::Word, &FILES, &mut medium) != OK {
        return None;
    }
    let found = (medium.kind == 1 && medium.value != 0).then(|| content(client::sign(medium.value)));
    let result = found.map(|list| work(&list));
    ReleaseStgMedium(&mut medium);
    result
}
pub unsafe fn content(block: u64) -> Vec<u8> {
    match RtlSizeHeap(client::heap(), 0, block as *mut u8) {
        usize::MAX => Vec::new(),
        size => core::slice::from_raw_parts(block as *const u8, size).to_vec(),
    }
}

#[repr(C)]
struct Data {
    table: &'static Table<12>,
    count: AtomicU32,
    /// Format und Inhalt, vorn die Dateien
    all: Mutex<Vec<(u16, Vec<u8>)>>,
}
/// Mehr Angaben und größere legt kein Ziel dazu.
const MOST: usize = 64;
const MOST_BYTES: usize = 1 << 20;
static DATA_TABLE: Table<12> = Table([data_query as *const (), hold as *const (), data_release as *const (), data_get as *const (), refuse::<3> as *const (),
    data_has as *const (), refuse::<3> as *const (), data_set as *const (), data_formats as *const (), no_advice::<5> as *const (), no_advice::<2> as *const (), no_advice::<2> as *const ()]);

/// Eine Kopie der Liste in `block` als Objekt mit einer Bindung
pub unsafe fn object(block: u64) -> u64 {
    object_of(Vec::from([(CF_HDROP, content(block))]))
}
pub fn object_of(all: Vec<(u16, Vec<u8>)>) -> u64 {
    Box::into_raw(Box::new(Data { table: &DATA_TABLE, count: AtomicU32::new(1), all: Mutex::new(all) })) as u64
}
/// Kopie in Speicher, wie ihn `GlobalAlloc` liefert
pub unsafe fn block(bytes: &[u8]) -> Option<u64> {
    let block = RtlAllocateHeap(client::heap(), 0, bytes.len().max(1));
    if block.is_null() {
        return None;
    }
    core::ptr::copy_nonoverlapping(bytes.as_ptr(), block, bytes.len());
    Some(block as u64)
}
/// Vorn stehen bei beiden Objekten Tabelle und Zähler.
#[repr(C)]
struct Head {
    table: nt::Word,
    count: AtomicU32,
}
unsafe extern "system" fn hold(this: *const Head) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe fn single(this: u64, own: &Guid, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    let known = *kind == UNKNOWN || *kind == *own;
    result.write(if known { this } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    com::hold(this);
    OK
}
#[bridge::callback]
unsafe extern "system" fn data_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    single(this, &DATA, kind, result)
}
unsafe extern "system" fn data_release(this: *mut Data) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
unsafe extern "system" fn data_has(this: *mut Data, format: *const Format) -> u32 {
    match format.as_ref() {
        None => INVALID,
        Some(format) if format.medium & 1 != 0 && format.aspect == 1 && (*this).all.lock().iter().any(|one| one.0 == format.format) => OK,
        Some(_) => NO_FORMAT,
    }
}
unsafe extern "system" fn data_get(this: *mut Data, format: *const Format, medium: *mut Medium) -> u32 {
    if medium.is_null() {
        return INVALID;
    }
    medium.write(Medium { kind: 0, value: 0, owner: 0 });
    let answer = data_has(this, format);
    if answer != OK {
        return answer;
    }
    let all = (*this).all.lock();
    let Some((_, bytes)) = all.iter().find(|one| one.0 == (*format).format) else { return NO_FORMAT };
    let Some(block) = block(bytes) else { return NO_MEMORY };
    medium.write(Medium { kind: 1, value: block as nt::Word, owner: 0 });
    OK
}
unsafe extern "system" fn data_set(this: *mut Data, format: *const Format, medium: *mut Medium, yours: i32) -> u32 {
    let (Some(format), Some(new)) = (format.as_ref(), medium.as_ref()) else { return INVALID };
    // Lehnt auch Windows ab. 7-Zip erkennt daran, dass die Quelle kein 7-Zip ist, das selbst kopiert.
    if yours == 0 {
        return com::NOT_IMPLEMENTED;
    }
    // Die Dateien selbst bleiben, wie sie sind.
    if format.format == CF_HDROP || format.medium & 1 == 0 || new.kind != 1 || new.value == 0 {
        return NO_FORMAT;
    }
    let bytes = content(client::sign(new.value));
    {
        let mut all = (*this).all.lock();
        let old = all.iter().position(|one| one.0 == format.format);
        if bytes.len() > MOST_BYTES || old.is_none() && all.len() >= MOST {
            return NO_MEMORY;
        }
        match old {
            Some(at) => all[at].1 = bytes,
            None => all.push((format.format, bytes)),
        }
    }
    ReleaseStgMedium(medium);
    OK
}
unsafe extern "system" fn no_advice<const N: usize>(_: nt::Values<N>) -> u32 {
    NO_ADVICE
}
#[bridge::callback]
unsafe extern "system" fn data_formats(this: *mut Data, direction: u32, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    // Hineinschreiben kann man nichts.
    let list = || (*this).all.lock().iter().map(|one| one.0).collect();
    target.write(if direction == 1 { formats(list(), 0) } else { 0 });
    if direction == 1 { OK } else { com::NOT_IMPLEMENTED }
}

/// `IEnumFORMATETC`
#[repr(C)]
struct Formats {
    table: &'static Table<7>,
    count: AtomicU32,
    list: Vec<u16>,
    /// So viele sind schon geholt.
    at: AtomicU32,
}
static FORMATS_TABLE: Table<7> = Table([formats_query as *const (), hold as *const (), formats_release as *const (), formats_next as *const (),
    formats_skip as *const (), formats_reset as *const (), formats_clone as *const ()]);
fn formats(list: Vec<u16>, at: u32) -> u64 {
    Box::into_raw(Box::new(Formats { table: &FORMATS_TABLE, count: AtomicU32::new(1), list, at: AtomicU32::new(at) })) as u64
}
#[bridge::callback]
unsafe extern "system" fn formats_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    single(this, &FORMATS, kind, result)
}
unsafe extern "system" fn formats_release(this: *mut Formats) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// Geht bis zu `wanted` Einträge weiter, liefert die alte Stelle und wie viele es waren.
unsafe fn advance(this: *mut Formats, wanted: u32) -> (u32, u32) {
    let all = (*this).list.len() as u32;
    let next = |at: u32| at.saturating_add(wanted).min(all);
    let from = (*this).at.try_update(SeqCst, SeqCst, |at| Some(next(at))).unwrap_or(all);
    (from, next(from) - from)
}
unsafe extern "system" fn formats_next(this: *mut Formats, wanted: u32, target: *mut Format, got: *mut u32) -> u32 {
    if target.is_null() || got.is_null() && wanted != 1 {
        return INVALID;
    }
    let (from, count) = advance(this, wanted);
    let list = &(*this).list;
    for i in 0..count as usize {
        target.add(i).write(Format { format: list[from as usize + i], ..FILES });
    }
    if !got.is_null() {
        got.write(count);
    }
    if count == wanted { OK } else { NO }
}
unsafe extern "system" fn formats_skip(this: *mut Formats, count: u32) -> u32 {
    if advance(this, count).1 == count { OK } else { NO }
}
unsafe extern "system" fn formats_reset(this: *mut Formats) -> u32 {
    (*this).at.store(0, SeqCst);
    OK
}
#[bridge::callback]
unsafe extern "system" fn formats_clone(this: *mut Formats, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(formats((*this).list.clone(), (*this).at.load(SeqCst)));
    OK
}
