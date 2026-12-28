// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterbrechbar warten: Dabei führt ein Thread aus, was andere für ihn hinterlegt haben (User APC). Die Liste führt die `ntdll`.
//!
//! Beim Warten auf alle von mehreren Objekten oder auf 64 davon laufen nur die, die schon vorher da waren.
use crate::{sync::timeout, *};

/// WAIT_IO_COMPLETION
pub const CALLED: u32 = 0xc0;

/// Das Ereignis dieses Threads
pub unsafe fn own_event() -> Option<u64> {
    background::collect();
    Some(NyuAlertEvent()).filter(|&event| event != 0)
}
pub unsafe fn run() -> bool {
    background::collect();
    NyuRunAlerts() != 0
}

/// Wartet auf eines der Objekte oder auf einen Aufruf.
pub unsafe fn wait_any(handles: &[u64], milliseconds: u32) -> u32 {
    let Some(event) = own_event().filter(|_| handles.len() < 64) else {
        if run() {
            return CALLED;
        }
        return sync::wait_for(handles, false, milliseconds);
    };
    // Das eigene Ereignis zuerst: Steht ein Aufruf an, geht er vor, auch wenn ein Objekt schon gemeldet ist.
    let mut both = [event; 64];
    both[1..=handles.len()].copy_from_slice(handles);
    let status = NtWaitForMultipleObjects(handles.len() as u32 + 1, both.as_ptr(), 1, 0, timeout(milliseconds, &mut 0));
    match status {
        Status(0) => {
            run();
            CALLED
        }
        Status::TIMEOUT => status.0,
        _ if failed(status) => u32::MAX,
        _ => status.0 - 1, // auch bei verwaisten Mutexen, ab 0x80
    }
}
pub unsafe fn wait_all(handles: &[u64], milliseconds: u32) -> u32 {
    if run() {
        return CALLED;
    }
    sync::wait_for(handles, true, milliseconds)
}
pub unsafe fn sleep(milliseconds: u32) -> u32 {
    if wait_any(&[], milliseconds) == CALLED { CALLED } else { 0 }
}

/// Mit 32 Bit räumt der Aufgerufene seine Werte vom Stapel, deshalb geht der Aufruf mit nur einem Wert über diese Funktion.
#[bridge::callback]
unsafe extern "system" fn call_one(routine: u64, value: u64, _: u64) {
    core::mem::transmute::<Word, unsafe extern "system" fn(Word)>(routine as Word)(value as Word);
}
/// Nur für Threads des eigenen Programms.
#[bridge::export]
pub unsafe extern "system" fn QueueUserAPC(routine: u64, thread: u64, value: u64) -> u32 {
    done(NtQueueApcThread(thread, call_one as *const () as u64, routine, value, 0)) as u32
}
/// Einen Thread auch mitten in der Arbeit zu unterbrechen, das geht bei uns nicht.
#[bridge::export]
pub unsafe extern "system" fn QueueUserAPC2(routine: u64, thread: u64, value: u64, flags: u32) -> i32 {
    match flags {
        0 => QueueUserAPC(routine, thread, value) as i32,
        1 => fail(ERROR_NOT_SUPPORTED),
        _ => fail(ERROR_INVALID_PARAMETER),
    }
}
