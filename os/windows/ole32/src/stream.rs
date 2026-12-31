// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenstrom im Arbeitsspeicher (`CreateStreamOnHGlobal`). Kopien teilen sich den Inhalt, jede hat ihre eigene Stelle.
use crate::{passing::{CoCreateFreeThreadedMarshaler, AGILE, MARSHAL}, *};
use alloc::{boxed::Box, sync::Arc};
use client::Mutex;
use com::{drop_count, Table, NO_INTERFACE, OK, SEQUENTIAL, STREAM, UNKNOWN};
use core::{ptr::{copy, copy_nonoverlapping, write_bytes}, sync::atomic::{AtomicU32, Ordering::SeqCst}};

const BAD_FUNCTION: u32 = 0x8003_0001;
const BAD_POINTER: u32 = 0x8003_0009;
const BAD_SEEK: u32 = 0x8003_0019;
pub const FULL: u32 = 0x8003_0070;

pub struct Content {
    pub memory: u64,
    pub size: usize,
    /// Mit dem letzten Strom auch den Speicher freigeben
    delete: bool,
}
impl Content {
    /// Der Speicher vom Aufrufer oder, bei 0, ein neuer leerer
    pub unsafe fn new(memory: u64, delete: bool) -> Option<Content> {
        let own = if memory == 0 { RtlAllocateHeap(client::heap(), 0, 0) as u64 } else { memory };
        let size = if memory == 0 { 0 } else { RtlSizeHeap(client::heap(), 0, memory as *mut u8) };
        (own != 0).then_some(Content { memory: own, size, delete })
    }
    pub unsafe fn resize(&mut self, size: usize) -> bool {
        if size > RtlSizeHeap(client::heap(), 0, self.memory as *mut u8) {
            // Etwas mehr, sonst wird bei vielen kleinen Stücken jedes Mal alles kopiert.
            let room = size.saturating_add(size / 2).max(64);
            let new = RtlReAllocateHeap(client::heap(), 0, self.memory as *mut u8, room);
            if new.is_null() {
                return false;
            }
            self.memory = new as u64;
        }
        if size > self.size {
            write_bytes((self.memory as *mut u8).add(self.size), 0, size - self.size);
        }
        self.size = size;
        true
    }
}
impl Drop for Content {
    fn drop(&mut self) {
        if self.delete {
            unsafe { GlobalFree(self.memory) };
        }
    }
}
#[repr(C)]
struct Stream {
    table: &'static Table<14>,
    count: AtomicU32,
    place: Mutex<u64>,
    content: Arc<Mutex<Content>>,
    /// Damit darf ihn jeder Thread benutzen. 0 bei einem, der zu seinem Apartment gehört
    helper: u64,
}
static TABLE: Table<14> = Table([stream_query as *const (), stream_hold as *const (), stream_release as *const (), stream_read as *const (),
    stream_write as *const (), stream_seek as *const (), stream_resize as *const (), stream_copy as *const (), stream_done as *const (),
    stream_undo as *const (), stream_lock as *const (), stream_lock as *const (), stream_state as *const (), stream_clone as *const ()]);

fn new(content: Arc<Mutex<Content>>, place: u64, roams: bool) -> u64 {
    let stream = Box::into_raw(Box::new(Stream { table: &TABLE, count: AtomicU32::new(1), place: Mutex::new(place), content, helper: 0 }));
    if roams {
        unsafe { CoCreateFreeThreadedMarshaler(stream as u64, &mut (*stream).helper) };
    }
    stream as u64
}
/// Zurück an den Anfang. Nur für Ströme von hier.
pub unsafe fn rewind(stream: u64) {
    *(*(stream as *const Stream)).place.lock() = 0;
}
#[bridge::export]
pub unsafe extern "system" fn CreateStreamOnHGlobal(memory: u64, delete: i32, result: *mut u64) -> u32 {
    create(memory, delete, result, false)
}
/// Für `SHCreateMemStream`: Diesen darf jeder Thread benutzen. Unter Windows unterscheiden sich die beiden genau darin.
#[bridge::export]
pub unsafe extern "system" fn NyuCreateRoamingStream(memory: u64, delete: i32, result: *mut u64) -> u32 {
    create(memory, delete, result, true)
}
unsafe fn create(memory: u64, delete: i32, result: *mut u64, roams: bool) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    let Some(content) = Content::new(memory, delete != 0) else { return com::NO_MEMORY };
    result.write(new(Arc::new(Mutex::new(content)), 0, roams));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn GetHGlobalFromStream(stream: u64, result: *mut u64) -> u32 {
    if stream == 0 || result.is_null() || (stream as *const *const Table<14>).read() != &raw const TABLE {
        return INVALID_ARGUMENT;
    }
    result.write((*(stream as *const Stream)).content.lock().memory);
    OK
}

#[bridge::callback]
unsafe extern "system" fn stream_query(this: *mut Stream, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return com::NULL_POINTER;
    }
    let helper = (*this).helper;
    if helper != 0 && *kind == MARSHAL {
        return com::query(helper, kind, result);
    }
    let known = [UNKNOWN, SEQUENTIAL, STREAM].contains(&*kind) || helper != 0 && *kind == AGILE;
    result.write(if known { this as u64 } else { 0 });
    if !known {
        return NO_INTERFACE;
    }
    stream_hold(this);
    OK
}
unsafe extern "system" fn stream_hold(this: *mut Stream) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn stream_release(this: *mut Stream) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        let stream = Box::from_raw(this);
        if stream.helper != 0 {
            com::release(stream.helper);
        }
    }
    left
}
unsafe extern "system" fn stream_read(this: *mut Stream, target: *mut u8, length: u32, count: *mut u32) -> u32 {
    if target.is_null() {
        return BAD_POINTER;
    }
    let (mut place, content) = ((*this).place.lock(), (*this).content.lock());
    let start = (*place).min(content.size as u64) as usize;
    let length = (content.size - start).min(length as usize);
    copy((content.memory as *const u8).add(start), target, length);
    *place += length as u64;
    if !count.is_null() {
        count.write(length as u32);
    }
    OK
}
unsafe extern "system" fn stream_write(this: *mut Stream, source: *const u8, length: u32, count: *mut u32) -> u32 {
    if !count.is_null() {
        count.write(0);
    }
    if source.is_null() {
        return BAD_POINTER;
    }
    if length == 0 {
        return OK;
    }
    let (mut place, mut content) = ((*this).place.lock(), (*this).content.lock());
    let Some(end) = place.checked_add(length.into()).filter(|&end| end <= u32::MAX.into()) else { return FULL };
    if end as usize > content.size && !content.resize(end as usize) {
        return FULL;
    }
    copy_nonoverlapping(source, (content.memory as *mut u8).add(*place as usize), length as usize);
    *place = end;
    if !count.is_null() {
        count.write(length);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn stream_seek(this: *mut Stream, by: nt::FullSigned, from: u32, result: *mut nt::Full) -> u32 {
    let mut place = (*this).place.lock();
    let start = match from {
        0 => Some(0),
        1 => Some(*place),
        2 => Some((*this).content.lock().size as u64),
        _ => None,
    };
    let new = start.and_then(|start| i64::try_from(start).ok()?.checked_add(by)).and_then(|new| u64::try_from(new).ok());
    if let Some(new) = new {
        *place = new;
    }
    if !result.is_null() {
        result.write(*place);
    }
    if new.is_some() { OK } else { BAD_SEEK }
}
#[bridge::callback]
unsafe extern "system" fn stream_resize(this: *mut Stream, size: nt::Full) -> u32 {
    if size <= u32::MAX.into() && (*this).content.lock().resize(size as usize) { OK } else { FULL }
}
#[bridge::callback]
unsafe extern "system" fn stream_copy(this: *mut Stream, target: u64, length: nt::Full, got: *mut nt::Full, put: *mut nt::Full) -> u32 {
    com::pour(this as u64, target, length, got, put)
}
#[bridge::callback]
extern "system" fn stream_done(_this: u64, _flags: u32) -> u32 {
    OK // steht schon alles da
}
#[bridge::callback]
extern "system" fn stream_undo(_this: u64) -> u32 {
    OK // ohne Transaktionen gibt es nichts zurückzunehmen
}
#[bridge::callback]
extern "system" fn stream_lock(_this: u64, _start: nt::Full, _length: nt::Full, _kind: u32) -> u32 {
    BAD_FUNCTION
}
unsafe extern "system" fn stream_state(this: *mut Stream, result: *mut com::StreamState, _flags: u32) -> u32 {
    if result.is_null() {
        return BAD_POINTER;
    }
    result.write(com::StreamState { kind: 2, size: (*this).content.lock().size as u64, ..Default::default() });
    OK
}
#[bridge::callback]
unsafe extern "system" fn stream_clone(this: *mut Stream, result: *mut u64) -> u32 {
    if result.is_null() {
        return BAD_POINTER;
    }
    let place = *(*this).place.lock();
    result.write(new((*this).content.clone(), place, (*this).helper != 0));
    OK
}
