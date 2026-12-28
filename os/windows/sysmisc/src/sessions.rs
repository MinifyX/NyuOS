// SPDX-License-Identifier: GPL-2.0-or-later
//! `wtsapi32`: die Sitzungen an diesem Rechner. Es gibt nur die eine am Bildschirm, aus der Ferne meldet sich noch niemand an.
use base::text::utf16;
use client::{kernel32::*, ntdll::*};
use core::ptr::copy_nonoverlapping;
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ProcessIdToSessionId(id: u32, session: *mut u32) -> i32;
}

const INVALID_PARAMETER: u32 = 87;
const NOT_SUPPORTED: u32 = 50;
const FILE_NOT_FOUND: u32 = 2;
const THIS_SESSION: u32 = u32::MAX;

unsafe fn session() -> u32 {
    let mut session = 0;
    ProcessIdToSessionId(GetCurrentProcessId(), &mut session);
    session
}
unsafe fn give(data: &[u8]) -> *mut u8 {
    let place = RtlAllocateHeap(client::heap(), 0, data.len().max(1));
    if !place.is_null() {
        copy_nonoverlapping(data.as_ptr(), place, data.len());
    }
    place
}
fn fail(error: u32) -> i32 {
    client::set_last_error(error);
    0
}
/// WTS_SESSION_INFOW: Nummer, Zeiger auf den Namen, Zustand. Die Namen stehen im selben Block.
#[bridge::export]
pub unsafe extern "system" fn WTSEnumerateSessionsW(server: u64, reserved: u32, version: u32, list: *mut *mut u8, count: *mut u32) -> i32 {
    const HEAD: usize = 3 * size_of::<Word>();
    if list.is_null() || count.is_null() || reserved != 0 || version != 1 {
        return fail(INVALID_PARAMETER);
    }
    if server != 0 {
        return fail(NOT_SUPPORTED);
    }
    let mut data = alloc::vec![0u8; HEAD];
    data.extend(utf16("Console\0".chars()).flat_map(u16::to_le_bytes));
    let place = give(&data);
    if place.is_null() {
        return fail(8);
    }
    place.cast::<u32>().write(session());
    place.cast::<Word>().add(1).write(place.add(HEAD) as Word);
    list.write(place);
    count.write(1);
    1
}
#[bridge::export]
pub unsafe extern "system" fn WTSQuerySessionInformationW(server: u64, wanted: u32, class: u32, result: *mut *mut u8, size: *mut u32) -> i32 {
    if result.is_null() || size.is_null() {
        return fail(INVALID_PARAMETER);
    }
    if server != 0 {
        return fail(NOT_SUPPORTED);
    }
    let now = session();
    if wanted != THIS_SESSION && wanted != now {
        return fail(FILE_NOT_FOUND);
    }
    let data: alloc::vec::Vec<u8> = match class {
        4 => now.to_le_bytes().into(),
        6 => utf16("Console\0".chars()).flat_map(u16::to_le_bytes).collect(),
        8 => 0u32.to_le_bytes().into(),  // Zustand: angemeldet
        16 => 0u16.to_le_bytes().into(), // Protokoll: direkt am Bildschirm
        // Wer dort angemeldet ist, weiß nur der Kernel, und der sagt es Programmen nicht.
        _ => return fail(NOT_SUPPORTED),
    };
    let place = give(&data);
    if place.is_null() {
        return fail(8);
    }
    result.write(place);
    size.write(data.len() as u32);
    1
}
#[bridge::export]
pub unsafe extern "system" fn WTSFreeMemory(block: *mut u8) {
    if !block.is_null() {
        RtlFreeHeap(client::heap(), 0, block);
    }
}
