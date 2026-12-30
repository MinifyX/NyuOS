// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Uhren von `winmm`, die eine Funktion rufen oder ein Ereignis setzen. Darunter liegen die von `kernel32`.
use alloc::{sync::Arc, vec::Vec};
use client::{ntdll::*, Mutex};
use core::{ptr::null_mut, sync::atomic::{AtomicU32, Ordering::Relaxed}};
use nt::Word;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateTimerQueueTimer(result: *mut Word, queue: u64, callback: unsafe extern "system" fn(Word, u8), context: u64, first: u32, period: u32, flags: u32) -> i32;
    fn DeleteTimerQueueTimer(queue: u64, timer: u64, event: u64) -> i32;
}
const PERIODIC: u32 = 1;
const SET_EVENT: u32 = 0x10;
const PULSE_EVENT: u32 = 0x20;
const KILL_SYNCHRONOUS: u32 = 0x100;
/// TIMERR_NOCANDO
const REFUSED: u32 = 97;
/// MMSYSERR_INVALPARAM
const NO_SUCH: u32 = 11;
const LONGEST: u32 = 1_000_000;

struct Tick {
    id: u32,
    timer: Word,
    /// Funktion oder Ereignis
    target: Word,
    user: Word,
    flags: u32,
}
static TICKS: Mutex<Vec<Arc<Tick>>> = Mutex::new(Vec::new());
static NEXT: AtomicU32 = AtomicU32::new(16);

unsafe extern "system" fn ticked(id: Word, _timed_out: u8) {
    // Beim allerersten Mal steht er vielleicht noch nicht in der Liste, die Sperre wartet das ab.
    let Some(tick) = TICKS.lock().iter().find(|tick| tick.id == id as u32).cloned() else { return };
    if tick.flags & (SET_EVENT | PULSE_EVENT) != 0 {
        NtSetEvent(tick.target as u64, null_mut());
        if tick.flags & PULSE_EVENT != 0 {
            NtResetEvent(tick.target as u64, null_mut());
        }
    } else {
        core::mem::transmute::<Word, unsafe extern "system" fn(u32, u32, Word, Word, Word)>(tick.target)(tick.id, 0, tick.user, 0, 0);
    }
    if tick.flags & PERIODIC == 0 {
        end(tick.id, 0);
    }
}
unsafe fn end(id: u32, event: u64) -> bool {
    let found = {
        let mut ticks = TICKS.lock();
        ticks.iter().position(|tick| tick.id == id).map(|at| ticks.remove(at))
    };
    let Some(tick) = found else { return false };
    DeleteTimerQueueTimer(0, tick.timer as u64, event);
    true
}
#[bridge::export]
pub unsafe extern "system" fn timeSetEvent(delay: u32, _resolution: u32, target: Word, user: Word, flags: u32) -> u32 {
    if delay == 0 || delay > LONGEST || target == 0 {
        return 0;
    }
    let id = NEXT.fetch_add(1, Relaxed).max(1);
    let mut ticks = TICKS.lock();
    let mut timer = 0;
    if CreateTimerQueueTimer(&mut timer, 0, ticked, id.into(), delay, if flags & PERIODIC != 0 { delay } else { 0 }, 0) == 0 {
        return 0;
    }
    ticks.push(Arc::new(Tick { id, timer, target, user, flags }));
    id
}
#[bridge::export]
pub unsafe extern "system" fn timeKillEvent(id: u32) -> u32 {
    let is_patient = TICKS.lock().iter().any(|tick| tick.id == id && tick.flags & KILL_SYNCHRONOUS != 0);
    if end(id, if is_patient { u64::MAX } else { 0 }) { 0 } else if id == 0 { REFUSED } else { NO_SUCH }
}
