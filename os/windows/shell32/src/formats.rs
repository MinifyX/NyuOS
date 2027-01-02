// SPDX-License-Identifier: GPL-2.0-or-later
//! `SHCreateStdEnumFmtEtc`: the list of formats (`IEnumFORMATETC`) for programs that offer data themselves
use alloc::{boxed::Box, vec::Vec};
use com::{drop_count, guid, Guid, Table, INVALID, NO, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

const FORMATS: Guid = guid(0x103, 0, 0, [0xc0, 0, 0, 0, 0, 0, 0, 0x46]);
/// FORMATETC
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Format {
    format: u16,
    device: nt::Word,
    aspect: u32,
    index: i32,
    medium: u32,
}
#[repr(C)]
struct Formats {
    table: &'static Table<7>,
    count: AtomicU32,
    list: Vec<Format>,
    /// How many were taken already
    at: AtomicU32,
}
static TABLE: Table<7> = Table([query as *const (), hold as *const (), release as *const (), next as *const (), skip as *const (), reset as *const (), copy as *const ()]);
fn new(list: Vec<Format>, at: u32) -> u64 {
    Box::into_raw(Box::new(Formats { table: &TABLE, count: AtomicU32::new(1), list, at: AtomicU32::new(at) })) as u64
}
#[bridge::callback]
unsafe extern "system" fn query(this: *mut Formats, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let fits = !kind.is_null() && [UNKNOWN, FORMATS].contains(&kind.read_unaligned());
    result.write(if fits { this as u64 } else { 0 });
    if !fits {
        return NO_INTERFACE;
    }
    (*this).count.fetch_add(1, SeqCst);
    OK
}
unsafe extern "system" fn hold(this: *mut Formats) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn release(this: *mut Formats) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
/// Goes on by up to `wanted` and says from where and how far it got.
unsafe fn advance(this: *mut Formats, wanted: u32) -> (usize, u32) {
    let all = (*this).list.len() as u32;
    let to = |at: u32| at.saturating_add(wanted).min(all);
    let from = (*this).at.try_update(SeqCst, SeqCst, |at| Some(to(at))).unwrap_or(all);
    (from as usize, to(from) - from)
}
unsafe extern "system" fn next(this: *mut Formats, wanted: u32, target: *mut Format, got: *mut u32) -> u32 {
    if target.is_null() || got.is_null() && wanted != 1 {
        return INVALID;
    }
    let (from, count) = advance(this, wanted);
    let list = &(*this).list;
    list[from..from + count as usize].iter().enumerate().for_each(|(i, one)| target.add(i).write(*one));
    if !got.is_null() {
        got.write(count);
    }
    if count == wanted { OK } else { NO }
}
unsafe extern "system" fn skip(this: *mut Formats, count: u32) -> u32 {
    if advance(this, count).1 == count { OK } else { NO }
}
unsafe extern "system" fn reset(this: *mut Formats) -> u32 {
    (*this).at.store(0, SeqCst);
    OK
}
#[bridge::callback]
unsafe extern "system" fn copy(this: *mut Formats, target: *mut u64) -> u32 {
    if target.is_null() {
        return INVALID;
    }
    target.write(new((*this).list.clone(), (*this).at.load(SeqCst)));
    OK
}
#[bridge::export]
pub unsafe extern "system" fn SHCreateStdEnumFmtEtc(count: u32, formats: *const Format, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if count > 0 && formats.is_null() {
        return INVALID;
    }
    result.write(new((0..count as usize).map(|i| formats.add(i).read()).collect(), 0));
    OK
}
