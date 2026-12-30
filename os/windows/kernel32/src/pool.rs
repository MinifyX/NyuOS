// SPDX-License-Identifier: GPL-2.0-or-later
//! Arbeit, die nebenher laufen soll. Jeder Auftrag bekommt einen eigenen Thread, einen Vorrat gibt es noch nicht.
use crate::*;
use alloc::{boxed::Box, sync::Arc};
use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::*};

type Callback = unsafe extern "system" fn(instance: *mut Instance, context: nt::Word, work: *mut Work);
pub struct Work {
    callback: Callback,
    context: u64,
    /// Laufende Aufträge
    open: AtomicU32,
    /// Dazu eins, solange das Programm ihn nicht geschlossen hat
    owners: AtomicU32,
}
/// Gehört zu einem laufenden Auftrag.
pub struct Instance {
    library: u64,
}

#[bridge::export]
pub extern "system" fn CreateThreadpoolWork(callback: Option<Callback>, context: u64, _environment: u64) -> *mut Work {
    let Some(callback) = callback else { return fail(ERROR_INVALID_PARAMETER) as usize as *mut Work };
    Box::into_raw(Box::new(Work { callback, context, open: AtomicU32::new(0), owners: AtomicU32::new(1) }))
}
unsafe fn leave(work: *mut Work) {
    if (*work).owners.fetch_sub(1, AcqRel) == 1 {
        drop(Box::from_raw(work));
    }
}
unsafe extern "system" fn run(work: *mut Work) -> u32 {
    let mut instance = Instance { library: 0 };
    ((*work).callback)(&mut instance, ((*work).context) as nt::Word, work);
    if (*work).open.fetch_sub(1, AcqRel) == 1 {
        RtlWakeAddressAll((*work).open.as_ptr().cast());
    }
    leave(work);
    if instance.library != 0 {
        FreeLibraryAndExitThread(instance.library, 0);
    }
    0
}
#[bridge::export]
pub unsafe extern "system" fn SubmitThreadpoolWork(work: *mut Work) {
    (*work).open.fetch_add(1, AcqRel);
    (*work).owners.fetch_add(1, AcqRel);
    match process::CreateThread(0, 0, run as *const () as u64, work as u64, 0, core::ptr::null_mut()) {
        // Kein Platz für noch einen Thread. Dann erledigen wir es gleich hier, statt es zu vergessen.
        0 => {
            run(work);
        }
        thread => {
            NtClose(thread);
        }
    }
}
/// Ruft einmal auf, ohne dass es ein Objekt dafür gibt.
#[bridge::export]
pub unsafe extern "system" fn TrySubmitThreadpoolCallback(callback: Option<Callback>, context: u64, environment: u64) -> i32 {
    // `run` gibt noch einen dritten Wert mit. Das stört bei 64 Bit nicht, bei 32 Bit räumt aber die Funktion selbst auf.
    let Some(callback) = callback else { return fail(ERROR_INVALID_PARAMETER) };
    let simple = Box::into_raw(Box::new(Simple { callback: core::mem::transmute::<Callback, SimpleCallback>(callback), context }));
    let work = CreateThreadpoolWork(Some(once), simple as u64, environment);
    SubmitThreadpoolWork(work);
    CloseThreadpoolWork(work);
    1
}
type SimpleCallback = unsafe extern "system" fn(instance: *mut Instance, context: nt::Word);
struct Simple {
    callback: SimpleCallback,
    context: u64,
}
unsafe extern "system" fn once(instance: *mut Instance, context: nt::Word, _work: *mut Work) {
    let simple = Box::from_raw(context as usize as *mut Simple);
    (simple.callback)(instance, simple.context as nt::Word);
}
/// Wartet auf alle Aufträge. Begonnen sind sie immer schon, zu streichen gibt es nichts.
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolWorkCallbacks(work: *mut Work, _cancel: i32) {
    loop {
        let open = (*work).open.load(Acquire);
        if open == 0 {
            return;
        }
        RtlWaitOnAddress((*work).open.as_ptr().cast(), (&raw const open).cast(), 4, core::ptr::null());
    }
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolWork(work: *mut Work) {
    leave(work);
}
/// Die Bibliothek mit dem laufenden Auftrag soll erst danach gehen.
#[bridge::export]
pub unsafe extern "system" fn FreeLibraryWhenCallbackReturns(instance: *mut Instance, module: u64) {
    (*instance).library = module;
}
#[bridge::export]
pub unsafe extern "system" fn FreeLibraryAndExitThread(module: u64, code: u32) {
    LdrUnloadDll(module);
    RtlExitUserThread(Status(code));
}

// ---- Etwas tun, sobald eine Zeit um ist oder ein Objekt meldet. Gewartet wird in einem eigenen Thread. ----

/// Hinter `PTP_TIMER` und `PTP_WAIT`
pub struct Later {
    callback: usize,
    context: u64,
    /// Der aktuelle Auftrag, wer wartet, vergleicht ihn mit seinem
    plan: Mutex<Option<Arc<Plan>>>,
    /// Laufende Aufrufe
    open: AtomicU32,
}
struct Plan {
    /// Meldet, wenn der Auftrag nicht mehr gilt
    stop: u64,
    /// Worauf gewartet wird, bei einer Uhr 0
    handle: u64,
    /// Millisekunden bis zum ersten und zwischen allen weiteren Malen
    first: u32,
    period: u32,
}
impl Drop for Plan {
    fn drop(&mut self) {
        unsafe { sync::CloseHandle(self.stop) };
    }
}
/// Negativ: ab jetzt, sonst ein Zeitpunkt, immer in Schritten von 100 ns
unsafe fn until(time: *const i64) -> u32 {
    let left = match *time {
        time @ ..=0 => time.unsigned_abs(),
        time => {
            let mut now = 0_i64;
            time::GetSystemTimeAsFileTime((&raw mut now).cast());
            time.saturating_sub(now).max(0) as u64
        }
    };
    left.div_ceil(10_000).min(u64::from(u32::MAX - 1)) as u32
}
pub unsafe fn create_later(callback: usize, context: u64) -> *const Later {
    if callback == 0 {
        fail(ERROR_INVALID_PARAMETER);
        return core::ptr::null();
    }
    Arc::into_raw(Arc::new(Later { callback, context, plan: Mutex::new(None), open: AtomicU32::new(0) }))
}
pub unsafe fn is_running(this: *const Later) -> bool {
    (*this).open.load(Acquire) != 0
}
/// Der alte Auftrag endet, der neue beginnt: Objekt oder 0, Millisekunden bis zum ersten und zwischen allen weiteren Malen.
/// Ein Aufruf, der schon läuft, darf fertig werden. `false`: Für den neuen reicht der Platz nicht.
pub unsafe fn plan(this: *const Later, new: Option<(u64, u32, u32)>) -> bool {
    let wanted = new.is_some();
    let new = new.and_then(|(handle, first, period)| {
        let stop = sync::CreateEventW(0, 1, 0, core::ptr::null());
        (stop != 0).then(|| Arc::new(Plan { stop, handle, first, period }))
    });
    let old = core::mem::replace(&mut *(*this).plan.lock(), new.clone());
    if let Some(old) = old {
        sync::SetEvent(old.stop);
    }
    let Some(plan) = new else { return !wanted };
    Arc::increment_strong_count(this);
    let both = Box::into_raw(Box::new((Arc::from_raw(this), plan)));
    match process::CreateThread(0, 0, wait_and_call as *const () as u64, both as u64, 0, core::ptr::null_mut()) {
        0 => {
            drop(Box::from_raw(both));
            false
        }
        thread => {
            NtClose(thread);
            true
        }
    }
}
unsafe extern "system" fn wait_and_call(both: *mut (Arc<Later>, Arc<Plan>)) -> u32 {
    const STOPPED: u32 = 0;
    const TIMED_OUT: u32 = 0x102;
    let mut instance = Instance { library: 0 };
    {
        let (this, plan) = *Box::from_raw(both);
        let mut time = plan.first;
        loop {
            let handles = [plan.stop, plan.handle];
            let result = sync::wait_for(&handles[..if plan.handle == 0 { 1 } else { 2 }], false, time);
            if result == STOPPED || result == u32::MAX {
                break;
            }
            {
                let mut current = this.plan.lock();
                if !current.as_ref().is_some_and(|current| Arc::ptr_eq(current, &plan)) {
                    break;
                }
                this.open.fetch_add(1, AcqRel);
                if plan.period == 0 {
                    *current = None;
                }
            }
            let own = Arc::as_ptr(&this);
            match plan.handle {
                0 => core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word, *const Later)>(this.callback)(
                    &mut instance, this.context as Word, own),
                _ => core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word, *const Later, u32)>(this.callback)(
                    &mut instance, this.context as Word, own, if result == TIMED_OUT { TIMED_OUT } else { 0 }),
            }
            if this.open.fetch_sub(1, AcqRel) == 1 {
                RtlWakeAddressAll(this.open.as_ptr().cast());
            }
            if plan.period == 0 {
                break;
            }
            time = plan.period;
        }
    }
    if instance.library != 0 {
        FreeLibraryAndExitThread(instance.library, 0);
    }
    0
}
/// `cancel` streicht, was noch nicht begonnen hat. Ohne das warten wir nur auf laufende Aufrufe.
pub unsafe fn wait_later(this: *const Later, cancel: i32) {
    if cancel != 0 {
        plan(this, None);
    }
    loop {
        let open = (*this).open.load(Acquire);
        if open == 0 {
            return;
        }
        RtlWaitOnAddress((*this).open.as_ptr().cast(), (&raw const open).cast(), 4, core::ptr::null());
    }
}
pub unsafe fn close_later(this: *const Later) {
    plan(this, None);
    drop(Arc::from_raw(this));
}
#[bridge::export]
pub unsafe extern "system" fn CreateThreadpoolTimer(callback: usize, context: u64, _environment: u64) -> *const Later {
    create_later(callback, context)
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolTimer(timer: *const Later, due: *const i64, period: u32, _window: u32) {
    plan(timer, if due.is_null() { None } else { Some((0, until(due), period)) });
}
/// Sagt auch, ob bis eben noch etwas geplant war, das jetzt nicht mehr kommt.
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolTimerEx(timer: *const Later, due: *const i64, period: u32, window: u32) -> i32 {
    let before = IsThreadpoolTimerSet(timer);
    SetThreadpoolTimer(timer, due, period, window);
    before
}
#[bridge::export]
pub unsafe extern "system" fn IsThreadpoolTimerSet(timer: *const Later) -> i32 {
    (*timer).plan.lock().is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolTimerCallbacks(timer: *const Later, cancel: i32) {
    wait_later(timer, cancel);
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolTimer(timer: *const Later) {
    close_later(timer);
}
#[bridge::export]
pub unsafe extern "system" fn CreateThreadpoolWait(callback: usize, context: u64, _environment: u64) -> *const Later {
    create_later(callback, context)
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolWait(wait: *const Later, handle: u64, timeout: *const i64) {
    plan(wait, if handle == 0 { None } else { Some((handle, if timeout.is_null() { u32::MAX } else { until(timeout) }, 0)) });
}
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolWaitCallbacks(wait: *const Later, cancel: i32) {
    wait_later(wait, cancel);
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolWait(wait: *const Later) {
    close_later(wait);
}

// ---- Einmalige Arbeit in zwei Schritten. Zustand wie in der `ntdll`: 0 = offen, 1 = läuft, 3 = bei mehreren, sonst Wert | 2

const CHECK_ONLY: u32 = 1;
const ASYNC: u32 = 2;
const FAILED: u32 = 4;
#[bridge::export]
pub unsafe extern "system" fn InitOnceBeginInitialize(once: *mut usize, flags: u32, pending: *mut i32, context: *mut u64) -> i32 {
    let state = &*once.cast::<core::sync::atomic::AtomicUsize>();
    let (check, several) = (flags & CHECK_ONLY != 0, flags & ASYNC != 0);
    if check && several {
        return fail(ERROR_INVALID_PARAMETER);
    }
    loop {
        match state.load(Acquire) {
            0 | 1 | 3 if check => return fail(31),
            0 => if state.compare_exchange(0, if several { 3 } else { 1 }, Acquire, Acquire).is_ok() {
                pending.write(1);
                return 1;
            },
            // Mehrere zugleich: Jeder rechnet, und wer zuerst fertig ist, gewinnt. Beide Arten mischen geht nicht.
            3 if several => {
                pending.write(1);
                return 1;
            }
            1 if !several => {
                RtlWaitOnAddress(once.cast(), (&raw const *&1usize).cast(), size_of::<usize>(), core::ptr::null());
            }
            1 | 3 => return fail(ERROR_INVALID_PARAMETER),
            done => {
                pending.write(0);
                if !context.is_null() {
                    context.write(done as u64 & !3);
                }
                return 1;
            }
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn InitOnceComplete(once: *mut usize, flags: u32, context: u64) -> i32 {
    let state = &*once.cast::<core::sync::atomic::AtomicUsize>();
    let several = flags & ASYNC != 0;
    if context & 3 != 0 || flags & FAILED != 0 && (context != 0 || several) {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let new = if flags & FAILED != 0 { 0 } else { context as usize | 2 };
    if let Err(found) = state.compare_exchange(if several { 3 } else { 1 }, new, Release, Relaxed) {
        return fail(if matches!(found, 1 | 3) { ERROR_INVALID_PARAMETER } else { 31 });
    }
    RtlWakeAddressAll(once.cast());
    1
}
