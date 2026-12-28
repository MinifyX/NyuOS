// SPDX-License-Identifier: GPL-2.0-or-later
//! Die älteren Aufrufe für Arbeit nebenher: auf ein Objekt warten, Uhren und einzelne Aufträge. Darunter liegt `pool`.
use crate::{pool::*, *};
use alloc::{boxed::Box, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

type Callback = unsafe extern "system" fn(context: nt::Word, timed_out: u8);
/// Hinter dem Handle von `RegisterWaitForSingleObject` und `CreateTimerQueueTimer`
pub struct Old {
    callback: Callback,
    context: u64,
    later: *const Later,
    /// Jemand löscht ihn schon.
    ended: AtomicBool,
    /// Eine Uhr, die nur einmal ruft, und das ist geschehen. Danach lässt sie sich nicht mehr stellen.
    once: AtomicBool,
    over: AtomicBool,
    queue: Option<Arc<Queue>>,
}
/// Uhren, die zusammen gelöscht werden. Jede steht darin, bis ihr letzter Aufruf vorbei ist.
pub struct Queue(Mutex<Vec<usize>>);

const ONLY_ONCE: u32 = 8;
const WAIT_HERE: u64 = u64::MAX;
const PENDING: u32 = 997;
const ERROR_INVALID_HANDLE: u32 = 6;

unsafe extern "system" fn waited(_instance: *mut Instance, old: *const Old, _wait: *const Later, result: u32) {
    ((*old).callback)(((*old).context) as nt::Word, (result != 0).into());
}
unsafe extern "system" fn ticked(_instance: *mut Instance, old: *const Old, _timer: *const Later) {
    (*old).over.store((*old).once.load(Relaxed), Relaxed);
    ((*old).callback)(((*old).context) as nt::Word, 1);
}
unsafe fn create(function: usize, callback: Callback, context: u64, job: (u64, u32, u32), queue: Option<Arc<Queue>>) -> *mut Old {
    let old = Box::into_raw(Box::new(Old { callback, context, later: core::ptr::null(), ended: AtomicBool::new(false), once: AtomicBool::new(job.2 == 0),
        over: AtomicBool::new(false), queue }));
    (*old).later = create_later(function, old as u64);
    if let Some(queue) = &(*old).queue {
        queue.0.lock().push(old as usize);
    }
    if plan((*old).later, Some(job)) {
        return old;
    }
    remove(old);
    core::ptr::null_mut()
}
unsafe fn remove(old: *mut Old) {
    if let Some(queue) = &(*old).queue {
        queue.0.lock().retain(|&other| other != old as usize);
    }
    close_later((*old).later);
    drop(Box::from_raw(old));
}
/// Wartet, bis der letzte Aufruf fertig ist, und räumt dann auf.
unsafe extern "system" fn finish(job: *mut (*mut Old, u64)) -> u32 {
    let (old, event) = *Box::from_raw(job);
    wait_later((*old).later, 1);
    remove(old);
    if event != 0 {
        sync::SetEvent(event);
    }
    0
}
/// `event`: 0 = nicht warten, `WAIT_HERE` = hier warten, sonst wird es danach gesetzt.
unsafe fn end(old: *mut Old, event: u64) -> i32 {
    if old.is_null() || (*old).ended.swap(true, Relaxed) {
        return fail(ERROR_INVALID_HANDLE);
    }
    plan((*old).later, None);
    let busy = is_running((*old).later);
    if !busy || event == WAIT_HERE {
        return finish(Box::into_raw(Box::new((old, if event == WAIT_HERE { 0 } else { event })))) as i32 + 1;
    }
    let job = Box::into_raw(Box::new((old, event)));
    match process::CreateThread(0, 0, finish as *const () as u64, job as u64, 0, core::ptr::null_mut()) {
        // Lieber bleibt etwas liegen, als dass es unter einem laufenden Aufruf verschwindet.
        0 => return 0,
        thread => NtClose(thread),
    };
    if event == 0 { fail(PENDING) } else { 1 }
}

#[bridge::export]
pub unsafe extern "system" fn RegisterWaitForSingleObject(result: *mut *mut Old, handle: u64, callback: Option<Callback>, context: u64,
    time: u32, flags: u32) -> i32 {
    let Some(callback) = callback.filter(|_| !result.is_null() && handle != 0) else { return fail(ERROR_INVALID_PARAMETER) };
    // Ohne ONLY_ONCE beginnt das Warten nach jedem Aufruf von vorn.
    let again = if flags & ONLY_ONCE != 0 { 0 } else { time.max(1) };
    // Das Programm kennt das Handle vielleicht erst, wenn der erste Aufruf schon läuft. Das ist bei Windows auch so.
    let old = create(waited as *const () as usize, callback, context, (handle, time, again), None);
    result.write(old);
    (!old.is_null()).into()
}
#[bridge::export]
pub unsafe extern "system" fn UnregisterWaitEx(wait: *mut Old, event: u64) -> i32 {
    end(wait, event)
}
#[bridge::export]
pub unsafe extern "system" fn UnregisterWait(wait: *mut Old) -> i32 {
    end(wait, 0)
}
#[bridge::export]
pub unsafe extern "system" fn QueueUserWorkItem(work: u64, context: u64, _flags: u32) -> i32 {
    if work == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    match process::CreateThread(0, 0, work, context, 0, core::ptr::null_mut()) {
        0 => 0,
        thread => {
            NtClose(thread);
            1
        }
    }
}

#[bridge::export]
pub extern "system" fn CreateTimerQueue() -> *const Queue {
    Arc::into_raw(Arc::new(Queue(Mutex::new(Vec::new()))))
}
unsafe fn own(queue: *const Queue) -> Option<Arc<Queue>> {
    (!queue.is_null()).then(|| {
        Arc::increment_strong_count(queue);
        Arc::from_raw(queue)
    })
}
/// `queue` 0 ist die gemeinsame, die nie endet.
#[bridge::export]
pub unsafe extern "system" fn CreateTimerQueueTimer(result: *mut *mut Old, queue: *const Queue, callback: Option<Callback>, context: u64,
    first: u32, period: u32, flags: u32) -> i32 {
    let Some(callback) = callback.filter(|_| !result.is_null()) else { return fail(ERROR_INVALID_PARAMETER) };
    let period = if flags & ONLY_ONCE != 0 { 0 } else { period };
    let old = create(ticked as *const () as usize, callback, context, (0, first, period), own(queue));
    result.write(old);
    (!old.is_null()).into()
}
#[bridge::export]
pub unsafe extern "system" fn ChangeTimerQueueTimer(_queue: *const Queue, timer: *mut Old, first: u32, period: u32) -> i32 {
    match timer.as_ref() {
        Some(timer) if timer.over.load(Relaxed) => 1,
        Some(timer) => {
            timer.once.store(period == 0, Relaxed);
            plan(timer.later, Some((0, first, period))).into()
        }
        None => fail(ERROR_INVALID_HANDLE),
    }
}
#[bridge::export]
pub unsafe extern "system" fn DeleteTimerQueueTimer(_queue: *const Queue, timer: *mut Old, event: u64) -> i32 {
    end(timer, event)
}
#[bridge::export]
pub unsafe extern "system" fn DeleteTimerQueueEx(queue: *const Queue, event: u64) -> i32 {
    if queue.is_null() {
        return fail(ERROR_INVALID_HANDLE);
    }
    let queue = Arc::from_raw(queue);
    let mut pending = false;
    let timers = queue.0.lock().clone();
    for timer in timers {
        // Unter der Sperre verschwindet er nicht, und wer ihn schon löscht, macht das zu Ende.
        let first = {
            let known = queue.0.lock();
            known.contains(&timer) && !(*(timer as *const Old)).ended.load(Relaxed)
        };
        pending |= first && end(timer as *mut Old, if event == 0 { 0 } else { WAIT_HERE }) == 0;
    }
    // Mit einem Ereignis warten wir gleich hier, danach ist wirklich alles vorbei.
    while event != 0 && !queue.0.lock().is_empty() {
        sync::Sleep(1);
    }
    if event != 0 && event != WAIT_HERE {
        sync::SetEvent(event);
    }
    if pending { fail(PENDING) } else { 1 }
}
#[bridge::export]
pub unsafe extern "system" fn DeleteTimerQueue(queue: *const Queue) -> i32 {
    DeleteTimerQueueEx(queue, 0)
}
