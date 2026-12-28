// SPDX-License-Identifier: GPL-2.0-or-later
//! Datenströme über Dateien. Die Stelle merkt sich die Datei selbst, geschrieben wird sofort.
use crate::*;
use alloc::boxed::Box;
use client::{kernel32::*, last_error};
use com::{drop_count, refuse, Guid, Table, INVALID, NOT_IMPLEMENTED, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetFilePointerEx(file: u64, distance: nt::FullSigned, new: *mut i64, from: u32) -> i32;
    fn SetEndOfFile(file: u64) -> i32;
    fn FlushFileBuffers(file: u64) -> i32;
    fn GetFileInformationByHandle(file: u64, data: *mut [u32; 13]) -> i32;
}
const WRITE: u32 = 1;
const CREATE: u32 = 0x1000;
const TRANSACTED: u32 = 0x1_0000;
const NO_NAME: u32 = 1; // STATFLAG_NONAME
const BAD_POINTER: u32 = 0x8003_0009;
const ACCESS_DENIED: u32 = 5;

#[repr(C)]
struct Stream {
    table: &'static Table<14>,
    count: AtomicU32,
    file: u64,
    mode: u32,
    /// Letzter Teil des Pfads
    name: Vec<u16>,
}
static TABLE: Table<14> = Table([stream_query as *const (), stream_hold as *const (), stream_release as *const (), stream_read as *const (),
    stream_write as *const (), stream_seek as *const (), stream_resize as *const (), stream_copy as *const (), stream_commit as *const (),
    refuse::<1> as *const (), stream_lock as *const (), stream_lock as *const (), stream_state as *const (), stream_clone as *const ()]);

/// Fehler von Dateien melden Ströme mit eigener Kennung (FACILITY_STORAGE).
fn storage_error() -> u32 {
    0x8003_0000 | last_error()
}
fn system_error() -> u32 {
    0x8007_0000 | last_error()
}

/// `fresh` heißt: Es darf sie noch nicht geben.
unsafe fn open(name: &[u16], mode: u32, attributes: u32, fresh: bool, result: *mut u64) -> u32 {
    let access = match mode & 3 {
        0 => 0x8000_0000,
        WRITE => 0x4000_0000,
        _ => 0xc000_0000,
    };
    let share = match mode & 0x70 {
        0x10 => 0,     // STGM_SHARE_EXCLUSIVE
        0x20 => 1 | 4, // STGM_SHARE_DENY_WRITE
        0x30 => 2 | 4, // STGM_SHARE_DENY_READ
        _ => 1 | 2 | 4,
    };
    let how = match () {
        _ if mode & CREATE != 0 => 2, // CREATE_ALWAYS
        _ if fresh => 1,              // CREATE_NEW
        _ => 3,                       // OPEN_EXISTING
    };
    let path: Vec<u16> = name.iter().copied().chain([0]).collect();
    let file = CreateFileW(path.as_ptr(), access, share, 0, how, attributes, 0);
    if file == client::NO_HANDLE {
        return system_error();
    }
    let name = name.rsplit(|&c| c == BACKSLASH || c == SLASH).next().unwrap_or(&[]).to_vec();
    result.write(Box::into_raw(Box::new(Stream { table: &TABLE, count: AtomicU32::new(1), file, mode, name })) as u64);
    OK
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateStreamOnFileEx(name: *const u16, mode: u32, attributes: u32, create: i32, _template: u64, result: *mut u64) -> u32 {
    if name.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(0);
    if mode & 3 == 3 || mode & TRANSACTED != 0 {
        return INVALID;
    }
    open(slice(name), mode, attributes, create != 0, result)
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateStreamOnFileW(name: *const u16, mode: u32, result: *mut u64) -> u32 {
    if name.is_null() || result.is_null() {
        return INVALID;
    }
    result.write(0);
    if mode & !(3 | 0x70 | CREATE) != 0 {
        return INVALID;
    }
    open(slice(name), mode, 0, false, result)
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateStreamOnFileA(name: *const u8, mode: u32, result: *mut u64) -> u32 {
    if name.is_null() {
        return INVALID;
    }
    let name: Vec<u16> = client::letters::Letters::A.read(name, None).unwrap_or_default().encode_utf16().chain([0]).collect();
    SHCreateStreamOnFileW(name.as_ptr(), mode, result)
}

#[bridge::callback]
unsafe extern "system" fn stream_query(this: *mut Stream, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let known = [UNKNOWN, com::SEQUENTIAL, com::STREAM].contains(&*kind);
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
        CloseHandle((*this).file);
        drop(Box::from_raw(this));
    }
    left
}
/// Weniger als verlangt ist kein Fehler, wird aber gesagt. Ein Strom nur zum Schreiben liest wie bei Windows nichts.
unsafe extern "system" fn stream_read(this: *mut Stream, target: *mut u8, length: u32, count: *mut u32) -> u32 {
    let mut done = 0;
    let read = ReadFile((*this).file, target, length, &mut done, 0) != 0;
    if !count.is_null() {
        count.write(done);
    }
    match () {
        _ if !read && last_error() != ACCESS_DENIED => storage_error(),
        _ if done == length => OK,
        _ => com::NO,
    }
}
unsafe extern "system" fn stream_write(this: *mut Stream, source: *const u8, length: u32, count: *mut u32) -> u32 {
    if (*this).mode & 3 == 0 {
        return 0x8003_0000 | ACCESS_DENIED; // auch bei null Bytes
    }
    let mut done = 0;
    if WriteFile((*this).file, source, length, &mut done, 0) == 0 {
        return storage_error();
    }
    if !count.is_null() {
        count.write(done);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn stream_seek(this: *mut Stream, by: nt::FullSigned, from: u32, result: *mut nt::Full) -> u32 {
    let mut place = 0;
    if SetFilePointerEx((*this).file, by, &mut place, from) == 0 {
        return system_error();
    }
    if !result.is_null() {
        result.write(place as u64);
    }
    OK
}
/// Die Stelle bleibt. Fehlt das Schreibrecht, meldet Windows Erfolg und tut nichts, hier kommt der Fehler.
#[bridge::callback]
unsafe extern "system" fn stream_resize(this: *mut Stream, size: nt::Full) -> u32 {
    let (file, mut place) = ((*this).file, 0);
    let Ok(size) = i64::try_from(size) else { return INVALID };
    if SetFilePointerEx(file, 0, &mut place, 1) == 0 || SetFilePointerEx(file, size, core::ptr::null_mut(), 0) == 0 {
        return storage_error();
    }
    let answer = if SetEndOfFile(file) == 0 { storage_error() } else { OK };
    SetFilePointerEx(file, place, core::ptr::null_mut(), 0);
    answer
}
#[bridge::callback]
unsafe extern "system" fn stream_copy(this: *mut Stream, target: u64, length: nt::Full, got: *mut nt::Full, put: *mut nt::Full) -> u32 {
    com::pour(this as u64, target, length, got, put)
}
unsafe extern "system" fn stream_commit(this: *mut Stream, _flags: u32) -> u32 {
    if (*this).mode & 3 != 0 && FlushFileBuffers((*this).file) == 0 {
        return storage_error();
    }
    OK
}
/// Windows meldet Erfolg, ohne zu sperren. Darauf verlassen sich Programme, die Ströme nur weiterreichen.
#[bridge::callback]
extern "system" fn stream_lock(_this: u64, _start: nt::Full, _length: nt::Full, _kind: u32) -> u32 {
    OK
}
unsafe extern "system" fn stream_state(this: *mut Stream, result: *mut com::StreamState, flags: u32) -> u32 {
    if result.is_null() {
        return BAD_POINTER;
    }
    let mut facts = [0u32; 13];
    if GetFileInformationByHandle((*this).file, &mut facts) == 0 {
        return storage_error();
    }
    let long = |low: usize, high: usize| u64::from(facts[low]) | u64::from(facts[high]) << 32;
    let mut name = core::ptr::null_mut();
    if flags & NO_NAME == 0 {
        let answer = com::give(&(*this).name, &mut name);
        if answer != OK {
            return answer;
        }
    }
    result.write(com::StreamState { name: name as nt::Word, kind: 2, size: long(9, 8), times: [long(5, 6), long(1, 2), long(3, 4)],
        mode: (*this).mode, reserved: facts[0], ..Default::default() });
    OK
}
#[bridge::callback]
unsafe extern "system" fn stream_clone(_this: u64, result: *mut u64) -> u32 {
    if !result.is_null() {
        result.write(0);
    }
    NOT_IMPLEMENTED
}
