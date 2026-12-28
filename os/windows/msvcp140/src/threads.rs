// SPDX-License-Identifier: GPL-2.0-or-later
//! Was hinter `std::mutex`, `std::condition_variable` und `std::thread` steckt. Den Platz dafür haben die Programme, und
//! viele legen ihn ohne Aufruf von hier an. Genullt mit Art und „kein Besitzer“ muss deshalb reichen.
use crate::*;
use core::sync::atomic::{AtomicUsize, Ordering::*};

const OK: i32 = 0;
const NO_MEMORY: i32 = 1;
const TIMED_OUT: i32 = 2;
const BUSY: i32 = 3;
const ERROR: i32 = 4;

const PLAIN: i32 = 1;
const RECURSIVE: i32 = 0x100;
const NOBODY: u32 = u32::MAX;

const SECTION: usize = if cfg!(target_arch = "x86") { 9 } else { 8 };
/// `_Mtx_internal_imp_t`
#[repr(C)]
pub struct Lock {
    kind: i32,
    section: [usize; SECTION],
    owner: u32,
    count: i32,
}
/// `_Cnd_internal_imp_t`
#[repr(C)]
pub struct Condition {
    unused: usize,
    waiting: u32,
    rest: [usize; if cfg!(target_arch = "x86") { 8 } else { 7 }],
}
const _: () = assert!(size_of::<Lock>() == if cfg!(target_arch = "x86") { 48 } else { 80 });
const _: () = assert!(size_of::<Condition>() == if cfg!(target_arch = "x86") { 40 } else { 72 });
/// `_Thrd_t`
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Thread {
    handle: nt::Word,
    id: u32,
}
/// `xtime`: Sekunden seit 1970 und Nanosekunden dazu
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Time {
    seconds: i64,
    nanoseconds: i32,
}

/// Seit Visual C++ 2015 liegt beides in den Klassen selbst, davor nur ein Zeiger darauf.
#[cfg(not(old))]
pub type Place<T> = *mut T;
#[cfg(old)]
pub type Place<T> = *mut *mut T;
#[cfg(not(old))]
unsafe fn inside<T>(place: Place<T>) -> *mut T {
    place
}
#[cfg(old)]
unsafe fn inside<T>(place: Place<T>) -> *mut T {
    *place
}
impl Thread {
    #[cfg(old)]
    pub fn number(&self) -> u32 {
        self.id
    }
}

#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlTryAcquireSRWLockExclusive(lock: *mut usize) -> u8;
    fn RtlWakeConditionVariable(condition: *mut u32);
    fn RtlWakeAllConditionVariable(condition: *mut u32);
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetSystemTimePreciseAsFileTime(time: *mut nt::Full);
    #[cfg(not(old))]
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    #[cfg(not(old))]
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
    fn SwitchToThread() -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn GetExitCodeThread(thread: u64, code: *mut u32) -> i32;
    fn GetNativeSystemInfo(info: *mut [u32; 12]);
    fn GetCurrentThread() -> u64;
    fn InitOnceExecuteOnce(once: *mut usize, work: usize, parameter: *mut u8, context: *mut *mut u8) -> i32;
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn _beginthreadex(security: usize, stack: u32, start: usize, argument: *mut u8, flags: u32, id: *mut u32) -> u64;
}
fn me() -> u32 {
    unsafe { client::kernel32::GetCurrentThreadId() }
}

// ---- Zeit ----

/// Schritte von 100 ns zwischen 1601 und 1970
const EPOCH: u64 = 116_444_736_000_000_000;
#[bridge::export]
pub unsafe extern "C" fn _Xtime_get_ticks() -> nt::FullSigned {
    let mut time = 0;
    GetSystemTimePreciseAsFileTime(&mut time);
    time.wrapping_sub(EPOCH) as i64
}
unsafe fn now() -> Time {
    let ticks = _Xtime_get_ticks();
    Time { seconds: ticks / 10_000_000, nanoseconds: (ticks % 10_000_000 * 100) as i32 }
}
#[bridge::export]
pub unsafe extern "C" fn xtime_get(time: *mut Time, kind: i32) -> i32 {
    if kind != 1 {
        return 0;
    }
    time.write(now());
    1
}
/// Aufgerundet, damit niemand zu früh aufwacht
fn milliseconds(until: Time, from: Time) -> i32 {
    let nanoseconds = (i128::from(until.seconds) - i128::from(from.seconds)) * 1_000_000_000
        + i128::from(until.nanoseconds) - i128::from(from.nanoseconds);
    if nanoseconds <= 0 { 0 } else { (nanoseconds + 999_999).wrapping_div(1_000_000).min(i32::MAX.into()) as i32 }
}
#[bridge::export]
pub unsafe extern "C" fn _Xtime_diff_to_millis2(until: *const Time, from: *const Time) -> i32 {
    milliseconds(*until, *from)
}
#[bridge::export]
pub unsafe extern "C" fn _Xtime_diff_to_millis(until: *const Time) -> i32 {
    milliseconds(*until, now())
}
#[cfg(not(old))]
#[bridge::export]
pub unsafe extern "C" fn _Query_perf_counter() -> nt::FullSigned {
    let mut value = 0;
    QueryPerformanceCounter(&mut value);
    value
}
#[cfg(not(old))]
#[bridge::export]
pub unsafe extern "C" fn _Query_perf_frequency() -> nt::FullSigned {
    let mut value = 0;
    QueryPerformanceFrequency(&mut value);
    value
}

// ---- Sperren ----

unsafe fn inner(lock: *mut Lock) -> *mut usize {
    (&raw mut (*lock).section).cast::<usize>().add(1)
}
unsafe fn owned(lock: *const Lock) -> bool {
    (*lock).count != 0 && (*lock).owner == me()
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Mtx_init_in_situ(lock: *mut Lock, kind: i32) {
    lock.write(Lock { kind, section: [0; SECTION], owner: NOBODY, count: 0 });
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Mtx_destroy_in_situ(_lock: *mut Lock) {}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_init(result: *mut *mut Lock, kind: i32) -> i32 {
    let lock = malloc(size_of::<Lock>()).cast::<Lock>();
    result.write(lock);
    if lock.is_null() {
        return NO_MEMORY;
    }
    _Mtx_init_in_situ(lock, kind);
    OK
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_destroy(lock: Place<Lock>) {
    free(inside(lock).cast());
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_current_owns(lock: Place<Lock>) -> i32 {
    owned(inside(lock)).into()
}
unsafe fn take(lock: *mut Lock, wait: bool) -> i32 {
    if owned(lock) {
        // Noch einmal darf nur, wer es angekündigt hat. Bei der einfachsten Art prüft es niemand.
        if (*lock).kind & RECURSIVE == 0 && (*lock).kind != PLAIN {
            return BUSY;
        }
    } else {
        if wait {
            client::ntdll::RtlAcquireSRWLockExclusive(inner(lock));
        } else if RtlTryAcquireSRWLockExclusive(inner(lock)) == 0 {
            return BUSY;
        }
        (*lock).owner = me();
    }
    (*lock).count += 1;
    OK
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_lock(lock: Place<Lock>) -> i32 {
    take(inside(lock), true)
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_trylock(lock: Place<Lock>) -> i32 {
    take(inside(lock), false)
}
unsafe fn leave(lock: *mut Lock) {
    (*lock).count -= 1;
    if (*lock).count == 0 {
        (*lock).owner = NOBODY;
        client::ntdll::RtlReleaseSRWLockExclusive(inner(lock));
    }
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_unlock(lock: Place<Lock>) -> i32 {
    leave(inside(lock));
    OK
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_getconcrtcs(lock: Place<Lock>) -> *mut u8 {
    (&raw mut (*inside(lock)).section).cast()
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_clear_owner(lock: Place<Lock>) {
    let lock = inside(lock);
    (*lock).owner = NOBODY;
    (*lock).count -= 1;
}
#[bridge::export]
pub unsafe extern "C" fn _Mtx_reset_owner(lock: Place<Lock>) {
    let lock = inside(lock);
    (*lock).owner = me();
    (*lock).count += 1;
}
// Ältere Fassung ohne Ergebnis
//= ?_Mtx_new@threads@stdext@@YAXAEAPEAX@Z
pub unsafe extern "C" fn old_new(result: *mut *mut Lock) {
    let lock = allocate(size_of::<Lock>()).cast::<Lock>();
    _Mtx_init_in_situ(lock, PLAIN | RECURSIVE);
    result.write(lock);
}
//= ?_Mtx_delete@threads@stdext@@YAXPEAX@Z
pub unsafe extern "C" fn old_delete(lock: *mut Lock) {
    free(lock.cast());
}
//= ?_Mtx_lock@threads@stdext@@YAXPEAX@Z
pub unsafe extern "C" fn old_lock(lock: *mut Lock) {
    take(lock, true);
}
//= ?_Mtx_unlock@threads@stdext@@YAXPEAX@Z
pub unsafe extern "C" fn old_unlock(lock: *mut Lock) {
    leave(lock);
}

/// Sperrt immer nur für wenige Befehle, wenn zwei Threads denselben `shared_ptr` anfassen.
static SPIN: AtomicUsize = AtomicUsize::new(0);
#[bridge::export]
pub unsafe extern "C" fn _Lock_shared_ptr_spin_lock() {
    while SPIN.compare_exchange_weak(0, 1, Acquire, Relaxed).is_err() {
        SwitchToThread();
    }
}
#[bridge::export]
pub unsafe extern "C" fn _Unlock_shared_ptr_spin_lock() {
    SPIN.store(0, Release);
}
//= ?_Execute_once@std@@YAHAEAUonce_flag@1@P6AHPEAX1PEAPEAX@Z1@Z
pub unsafe extern "C" fn execute_once(once: *mut usize, work: usize, parameter: *mut u8) -> i32 {
    InitOnceExecuteOnce(once, work, parameter, null_mut())
}

// ---- Warten auf eine Bedingung ----

#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Cnd_init_in_situ(condition: *mut Condition) {
    condition.write_bytes(0, 1);
}
#[cfg_attr(not(old), bridge::export)]
pub unsafe extern "C" fn _Cnd_destroy_in_situ(_condition: *mut Condition) {}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_init(result: *mut *mut Condition) -> i32 {
    let condition = calloc(1, size_of::<Condition>()).cast::<Condition>();
    result.write(condition);
    if condition.is_null() { NO_MEMORY } else { OK }
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_destroy(condition: Place<Condition>) {
    free(inside(condition).cast());
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_wait(condition: Place<Condition>, lock: Place<Lock>) -> i32 {
    _Mtx_clear_owner(lock);
    client::ntdll::RtlSleepConditionVariableSRW(&raw mut (*inside(condition)).waiting, inner(inside(lock)), null_mut(), 0);
    _Mtx_reset_owner(lock);
    OK
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_timedwait(condition: Place<Condition>, lock: Place<Lock>, until: *const Time) -> i32 {
    let left = _Xtime_diff_to_millis(until);
    let time = i64::from(left) * -10_000;
    _Mtx_clear_owner(lock);
    let status = client::ntdll::RtlSleepConditionVariableSRW(&raw mut (*inside(condition)).waiting, inner(inside(lock)), &time, 0);
    _Mtx_reset_owner(lock);
    // Wer sonst geweckt wurde, prüft seine Bedingung selbst.
    if status == nt::Status::TIMEOUT && _Xtime_diff_to_millis(until) == 0 { TIMED_OUT } else { OK }
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_signal(condition: Place<Condition>) -> i32 {
    RtlWakeConditionVariable(&raw mut (*inside(condition)).waiting);
    OK
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_broadcast(condition: Place<Condition>) -> i32 {
    RtlWakeAllConditionVariable(&raw mut (*inside(condition)).waiting);
    OK
}

/// Erst am Ende eines Threads zu melden, etwa `set_value_at_thread_exit`
pub struct AtExit {
    thread: u32,
    condition: usize,
    lock: usize,
    done: usize,
}
static AT_EXIT: client::Mutex<alloc::vec::Vec<AtExit>> = client::Mutex::new(alloc::vec::Vec::new());
#[bridge::export]
pub unsafe extern "C" fn _Cnd_register_at_thread_exit(condition: Place<Condition>, lock: Place<Lock>, done: *mut i32) {
    AT_EXIT.lock().push(AtExit { thread: me(), condition: condition as usize, lock: lock as usize, done: done as usize });
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_unregister_at_thread_exit(lock: Place<Lock>) {
    AT_EXIT.lock().retain(|entry| entry.lock != lock as usize);
}
#[bridge::export]
pub unsafe extern "C" fn _Cnd_do_broadcast_at_thread_exit() {
    let thread = me();
    loop {
        let mut list = AT_EXIT.lock();
        let Some(at) = list.iter().position(|entry| entry.thread == thread) else { return };
        let entry = list.remove(at);
        core::mem::drop(list);
        if entry.done != 0 {
            (entry.done as *mut i32).write(1);
        }
        _Mtx_unlock(entry.lock as Place<Lock>);
        _Cnd_broadcast(entry.condition as Place<Condition>);
    }
}

// ---- Threads ----

pub type Start = unsafe extern "C" fn(*mut u8) -> i32;
pub struct Launch {
    start: Start,
    argument: *mut u8,
}
pub unsafe extern "system" fn run(launch: *mut Launch) -> u32 {
    let Launch { start, argument } = launch.read();
    free(launch.cast());
    let result = start(argument);
    _Cnd_do_broadcast_at_thread_exit();
    result as u32
}
/// `start` ist hier eine Funktion für `_beginthreadex`.
#[bridge::export]
pub unsafe extern "C" fn _Thrd_start(thread: *mut Thread, start: usize, argument: *mut u8) -> i32 {
    let mut id = 0;
    let handle = _beginthreadex(0, 0, start, argument, 0, &mut id);
    thread.write(Thread { handle: handle as nt::Word, id });
    if handle == 0 { ERROR } else { OK }
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_create(thread: *mut Thread, start: Start, argument: *mut u8) -> i32 {
    let launch = malloc(size_of::<Launch>()).cast::<Launch>();
    if launch.is_null() {
        return NO_MEMORY;
    }
    launch.write(Launch { start, argument });
    let result = _Thrd_start(thread, run as *const () as usize, launch.cast());
    if result != OK {
        free(launch.cast());
    }
    result
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_join(thread: Thread, result: *mut i32) -> i32 {
    let mut code = 0;
    if WaitForSingleObject(thread.handle.into(), u32::MAX) != 0 || GetExitCodeThread(thread.handle.into(), &mut code) == 0 {
        return ERROR;
    }
    if !result.is_null() {
        result.write(code as i32);
    }
    _Thrd_detach(thread)
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_detach(thread: Thread) -> i32 {
    if client::kernel32::CloseHandle(thread.handle.into()) != 0 { OK } else { ERROR }
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_equal(one: Thread, other: Thread) -> i32 {
    (one.id == other.id).into()
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_current() -> Thread {
    Thread { handle: GetCurrentThread() as nt::Word, id: me() }
}
#[bridge::export]
pub extern "C" fn _Thrd_id() -> u32 {
    me()
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_yield() {
    SwitchToThread();
}
/// Schläft bis zu einem Zeitpunkt.
#[bridge::export]
pub unsafe extern "C" fn _Thrd_sleep(until: *const Time) {
    loop {
        let left = _Xtime_diff_to_millis(until);
        if left == 0 {
            return;
        }
        client::kernel32::Sleep(left as u32);
    }
}
#[bridge::export]
pub unsafe extern "C" fn _Thrd_hardware_concurrency() -> u32 {
    let mut info = [0; 12];
    GetNativeSystemInfo(&mut info);
    info[8]
}
