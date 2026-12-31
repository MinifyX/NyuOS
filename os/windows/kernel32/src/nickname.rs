// SPDX-License-Identifier: GPL-2.0-or-later
//! Namen von Threads, wie Debugger und Berichte über Abstürze sie zeigen. Sie gelten im eigenen Programm.
use crate::{memory::LocalAlloc, process::GetCurrentProcessId, *};
use alloc::vec::Vec;
use client::Mutex;
use core::ptr::null_mut;

/// Ein Thread und wann er begann. Die Nummer allein bekäme nach seinem Ende ein anderer.
#[derive(Clone, Copy, PartialEq)]
struct Who {
    number: u32,
    since: u64,
}
static NAMES: Mutex<Vec<(Who, Vec<u16>)>> = Mutex::new(Vec::new());
/// So antwortet Windows: der Status des Kernels als HRESULT.
const NT: u32 = 0x1000_0000;
/// Ab so vielen fliegen die Namen beendeter Threads hinaus.
const MANY: usize = 256;

unsafe fn since(thread: u64) -> Result<u64, Status> {
    let mut times = [0; 6];
    match NtQueryInformationThread(thread, nt::THREAD_TIMES, &mut times, 32, null_mut()) {
        Status::SUCCESS => Ok(times[0]),
        status => Err(status),
    }
}
unsafe fn who(thread: u64) -> Result<Who, u32> {
    let mut basic = [0; 6];
    let status = NtQueryInformationThread(thread, nt::THREAD_BASIC_INFORMATION, &mut basic, 48, null_mut());
    if failed(status) {
        return Err(status.0 | NT);
    }
    if basic[2] as u32 != GetCurrentProcessId() {
        return Err(Status::NOT_SUPPORTED.0 | NT);
    }
    since(thread).map(|since| Who { number: basic[3] as u32, since }).map_err(|status| status.0 | NT)
}
unsafe fn is_there(who: Who) -> bool {
    // THREAD_QUERY_LIMITED_INFORMATION
    let thread = inspect::OpenThread(0x800, 0, who.number);
    thread != 0 && {
        let same = since(thread) == Ok(who.since);
        NtClose(thread);
        same
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadDescription(thread: u64, name: *const u16) -> u32 {
    let who = match who(thread) {
        Ok(who) => who,
        Err(error) => return error,
    };
    let name = if name.is_null() { Vec::new() } else { text::slice(name).to_vec() };
    let mut names = NAMES.lock();
    names.retain(|one| one.0 != who);
    if names.len() >= MANY {
        names.retain(|one| is_there(one.0));
    }
    if !name.is_empty() {
        names.push((who, name));
    }
    NT
}
/// Den Text gibt das Programm mit `LocalFree` frei.
#[bridge::export]
pub unsafe extern "system" fn GetThreadDescription(thread: u64, result: *mut *mut u16) -> u32 {
    result.write(null_mut());
    let who = match who(thread) {
        Ok(who) => who,
        Err(error) => return error,
    };
    let name = NAMES.lock().iter().find(|one| one.0 == who).map(|one| one.1.clone()).unwrap_or_default();
    // LMEM_ZEROINIT
    let place = LocalAlloc(0x40, 2 * name.len() + 2).cast::<u16>();
    if place.is_null() {
        return 0x8007_000e;
    }
    core::ptr::copy_nonoverlapping(name.as_ptr(), place, name.len());
    result.write(place);
    NT
}
