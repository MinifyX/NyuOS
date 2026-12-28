// SPDX-License-Identifier: GPL-2.0-or-later
//! Eine Schranke öffnet sich, wenn genug Threads vor ihr stehen.
use crate::*;
use core::{hint::spin_loop, sync::atomic::{AtomicU32, Ordering::*}};

/// SYNCHRONIZATION_BARRIER, für Programme undurchsichtig
#[repr(C)]
pub struct Barrier {
    /// So viele fehlen noch in dieser Runde.
    missing: AtomicU32,
    total: u32,
    /// Zählt die Runden, darauf warten alle.
    round: AtomicU32,
    /// So viele sind noch auf dem Weg hinaus. Vorher darf die Schranke nicht verschwinden.
    leaving: AtomicU32,
    spin: u32,
}
const SPIN_ONLY: u32 = 1;
const BLOCK_ONLY: u32 = 2;

#[bridge::export]
pub unsafe extern "system" fn InitializeSynchronizationBarrier(barrier: *mut Barrier, count: i32, spin: i32) -> i32 {
    const USUAL_SPIN: u32 = 2000;
    if barrier.is_null() || count <= 0 || spin < -1 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    barrier.write(Barrier { missing: AtomicU32::new(count as u32), total: count as u32, round: AtomicU32::new(0), leaving: AtomicU32::new(0),
        spin: if spin < 0 { USUAL_SPIN } else { spin as u32 } });
    1
}
/// Liefert genau einem der Threads 1.
#[bridge::export]
pub unsafe extern "system" fn EnterSynchronizationBarrier(barrier: *mut Barrier, flags: u32) -> i32 {
    let barrier = &*barrier;
    let round = barrier.round.load(Acquire);
    barrier.leaving.fetch_add(1, AcqRel);
    let is_last = barrier.missing.fetch_sub(1, AcqRel) == 1;
    if is_last {
        barrier.missing.store(barrier.total, Release);
        barrier.round.fetch_add(1, Release);
        RtlWakeAddressAll((&raw const barrier.round).cast());
    } else {
        let mut tries = if flags & BLOCK_ONLY != 0 { 0 } else { barrier.spin };
        while barrier.round.load(Acquire) == round {
            if flags & SPIN_ONLY != 0 && tries == 0 {
                sync::SwitchToThread();
            } else if tries > 0 {
                tries -= 1;
                spin_loop();
            } else {
                RtlWaitOnAddress((&raw const barrier.round).cast(), (&raw const round).cast(), 4, core::ptr::null());
            }
        }
    }
    if barrier.leaving.fetch_sub(1, AcqRel) == 1 {
        RtlWakeAddressAll((&raw const barrier.leaving).cast());
    }
    is_last.into()
}
/// Wartet, bis alle hinaus sind.
#[bridge::export]
pub unsafe extern "system" fn DeleteSynchronizationBarrier(barrier: *mut Barrier) -> i32 {
    let barrier = &*barrier;
    loop {
        let left = barrier.leaving.load(Acquire);
        if left == 0 {
            return 1;
        }
        RtlWaitOnAddress((&raw const barrier.leaving).cast(), (&raw const left).cast(), 4, core::ptr::null());
    }
}
