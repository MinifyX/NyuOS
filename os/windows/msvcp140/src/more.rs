// SPDX-License-Identifier: GPL-2.0-or-later
//! Was Microsoft auf `msvcp140_1`, `_2`, `_atomic_wait` und `_codecvt_ids` verteilt, damit alte Fassungen von `msvcp140`
//! weiter passen. Bei uns liegt es zusammen, der Lader kennt die anderen Namen.
use crate::*;
use client::Mutex;
use core::sync::atomic::{AtomicUsize, Ordering::*};

// ---- msvcp140_1: woher `std::pmr` Speicher nimmt ----

/// `std::pmr::memory_resource`, nur die Tabelle
#[repr(transparent)]
pub struct Resource(AtomicUsize);
static ALIGNED: Resource = Resource(AtomicUsize::new(0));
static PLAIN: Resource = Resource(AtomicUsize::new(0));
static NOTHING: Resource = Resource(AtomicUsize::new(0));
static ALIGNED_USUAL: AtomicUsize = AtomicUsize::new(0);
static PLAIN_USUAL: AtomicUsize = AtomicUsize::new(0);
/// So weit richtet `malloc` immer aus.
const USUAL_ALIGNMENT: usize = 16;

#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn _aligned_malloc(size: usize, alignment: usize) -> *mut u8;
    fn _aligned_free(pointer: *mut u8);
    fn sqrt(x: f64) -> f64;
}
fn with_table(resource: &'static Resource, table: usize) -> &'static Resource {
    resource.0.store(table, Relaxed);
    resource
}
#[bridge::export]
pub extern "C" fn _Aligned_new_delete_resource() -> &'static Resource {
    with_table(&ALIGNED, place::vt_aligned_resource())
}
#[bridge::export]
pub extern "C" fn _Unaligned_new_delete_resource() -> &'static Resource {
    with_table(&PLAIN, place::vt_plain_resource())
}
#[bridge::export]
pub extern "C" fn null_memory_resource() -> &'static Resource {
    with_table(&NOTHING, place::vt_null_resource())
}
/// 0 heißt: die normale
fn or_usual(chosen: usize, usual: extern "C" fn() -> &'static Resource) -> usize {
    if chosen == 0 { usual() as *const _ as usize } else { chosen }
}
#[bridge::export]
pub extern "C" fn _Aligned_get_default_resource() -> usize {
    or_usual(ALIGNED_USUAL.load(Acquire), _Aligned_new_delete_resource)
}
#[bridge::export]
pub extern "C" fn _Unaligned_get_default_resource() -> usize {
    or_usual(PLAIN_USUAL.load(Acquire), _Unaligned_new_delete_resource)
}
#[bridge::export]
pub extern "C" fn _Aligned_set_default_resource(resource: usize) -> usize {
    or_usual(ALIGNED_USUAL.swap(resource, AcqRel), _Aligned_new_delete_resource)
}
#[bridge::export]
pub extern "C" fn _Unaligned_set_default_resource(resource: usize) -> usize {
    or_usual(PLAIN_USUAL.swap(resource, AcqRel), _Unaligned_new_delete_resource)
}
/// Alle drei gibt es, solange das Programm läuft.
pub extern "system" fn keep(this: *mut u8, _flags: u32) -> *mut u8 {
    this
}
pub unsafe extern "system" fn aligned_allocate(_this: *mut u8, size: usize, alignment: usize) -> *mut u8 {
    if alignment <= USUAL_ALIGNMENT {
        return allocate(size);
    }
    let place = _aligned_malloc(size.max(1), alignment);
    if place.is_null() {
        throw::bad_alloc();
    }
    place
}
pub unsafe extern "system" fn aligned_free(_this: *mut u8, place: *mut u8, _size: usize, alignment: usize) {
    if alignment <= USUAL_ALIGNMENT { free(place) } else { _aligned_free(place) }
}
pub unsafe extern "system" fn plain_allocate(_this: *mut u8, size: usize, alignment: usize) -> *mut u8 {
    if alignment > USUAL_ALIGNMENT {
        throw::bad_alloc();
    }
    allocate(size)
}
pub unsafe extern "system" fn plain_free(_this: *mut u8, place: *mut u8, _size: usize, _alignment: usize) {
    free(place);
}
pub unsafe extern "system" fn null_allocate(_this: *mut u8, _size: usize, _alignment: usize) -> *mut u8 {
    throw::bad_alloc()
}
pub extern "system" fn null_free(_this: *mut u8, _place: *mut u8, _size: usize, _alignment: usize) {}
pub extern "system" fn same(this: *const u8, other: *const u8) -> bool {
    this == other
}

// ---- msvcp140_2: `std::hypot` mit drei Werten. Die übrigen besonderen Funktionen gibt es noch nicht. ----

#[bridge::export]
pub unsafe extern "system" fn __std_smf_hypot3(x: f64, y: f64, z: f64) -> f64 {
    let (x, y, z) = (x.abs(), y.abs(), z.abs());
    if x == f64::INFINITY || y == f64::INFINITY || z == f64::INFINITY {
        return f64::INFINITY;
    }
    // Geteilt durch den größten Wert, damit kein Quadrat überläuft
    let most = x.max(y).max(z);
    if most == 0.0 || x.is_nan() || y.is_nan() || z.is_nan() {
        return x + y + z;
    }
    let (x, y, z) = (x / most, y / most, z / most);
    most * sqrt(x * x + y * y + z * z)
}
#[bridge::export]
pub unsafe extern "system" fn __std_smf_hypot3f(x: f32, y: f32, z: f32) -> f32 {
    __std_smf_hypot3(x.into(), y.into(), z.into()) as f32
}

// ---- msvcp140_atomic_wait: `std::atomic::wait` und paralleles Rechnen ----

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitOnAddress(address: *const u8, compare: *const u8, size: usize, milliseconds: u32) -> i32;
    fn CreateThreadpoolWork(callback: usize, context: u64, environment: u64) -> u64;
    fn SubmitThreadpoolWork(work: u64);
    fn CloseThreadpoolWork(work: u64);
    fn WaitForThreadpoolWorkCallbacks(work: u64, cancel: i32);
    fn SleepConditionVariableSRW(condition: *mut u32, lock: *mut usize, milliseconds: u32, flags: u32) -> i32;
    fn GetTickCount64() -> nt::Full;
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    fn RtlWakeAddressSingle(address: *const u8);
    fn RtlWakeAddressAll(address: *const u8);
    fn RtlWakeAllConditionVariable(condition: *mut u32);
}
const FOREVER: u32 = u32::MAX;
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_wait_direct(storage: *const u8, old: *const u8, size: usize, milliseconds: u32) -> i32 {
    WaitOnAddress(storage, old, size, milliseconds)
}
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_notify_one_direct(storage: *const u8) {
    RtlWakeAddressSingle(storage);
}
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_notify_all_direct(storage: *const u8) {
    RtlWakeAddressAll(storage);
}
#[bridge::export]
pub unsafe extern "system" fn __std_execution_wait_on_uchar(storage: *const u8, old: u8) {
    WaitOnAddress(storage, &old, 1, FOREVER);
}
#[bridge::export]
pub unsafe extern "system" fn __std_execution_wake_by_address_all(storage: *const u8) {
    RtlWakeAddressAll(storage);
}
/// Für Werte, die größer sind, als der Prozessor in einem Schritt liest. Mehrere teilen sich eine Sperre.
#[repr(C, align(64))]
struct Shared {
    lock: core::cell::UnsafeCell<usize>,
    changed: core::cell::UnsafeCell<u32>,
}
unsafe impl Sync for Shared {}
static SHARED: [Shared; 64] =
    [const { Shared { lock: core::cell::UnsafeCell::new(0), changed: core::cell::UnsafeCell::new(0) } }; 64];
fn shared(storage: *const u8) -> &'static Shared {
    let at = storage as usize >> 4;
    &SHARED[(at ^ at >> 6) % SHARED.len()]
}
type Equal = unsafe extern "system" fn(*const u8, *mut u8, usize, *mut u8) -> bool;
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_wait_indirect(storage: *const u8, old: *mut u8, size: usize, parameter: *mut u8, equal: Equal,
    milliseconds: u32) -> i32 {
    let Shared { lock, changed } = shared(storage);
    client::ntdll::RtlAcquireSRWLockExclusive(lock.get());
    let mut result = 1;
    // Geweckt werden auch die, die auf etwas anderes unter derselben Sperre warten.
    let end = __std_atomic_wait_get_deadline(if milliseconds == FOREVER { u64::MAX } else { milliseconds.into() });
    while result != 0 && equal(storage, old, size, parameter) {
        result = SleepConditionVariableSRW(changed.get(), lock.get(), __std_atomic_wait_get_remaining_timeout(end), 0);
    }
    client::ntdll::RtlReleaseSRWLockExclusive(lock.get());
    result
}
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_notify_all_indirect(storage: *const u8) {
    let Shared { lock, changed } = shared(storage);
    // Wer gerade vergleicht, soll erst schlafen, sonst verpasst er es.
    client::ntdll::RtlAcquireSRWLockExclusive(lock.get());
    client::ntdll::RtlReleaseSRWLockExclusive(lock.get());
    RtlWakeAllConditionVariable(changed.get());
}
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_notify_one_indirect(storage: *const u8) {
    __std_atomic_notify_all_indirect(storage);
}
/// Aus einer Dauer in Millisekunden wird ein Zeitpunkt und daraus wieder die restliche Dauer.
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_wait_get_deadline(timeout: nt::Full) -> nt::Full {
    if timeout == u64::MAX { u64::MAX } else { GetTickCount64().saturating_add(timeout) }
}
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_wait_get_remaining_timeout(end: nt::Full) -> u32 {
    if end == u64::MAX { FOREVER } else { end.saturating_sub(GetTickCount64()).min(u64::from(FOREVER - 1)) as u32 }
}
/// 3: `WaitOnAddress` ist da. Weniger gibt es nicht.
#[bridge::export]
pub extern "system" fn __std_atomic_set_api_level(_wanted: u32) -> u32 {
    3
}
#[cfg(not(target_arch = "x86"))]
#[bridge::export]
pub extern "system" fn __std_atomic_has_cmpxchg16b() -> i8 {
    1
}
/// Sperre für einen Wert, den der Prozessor nicht in einem Schritt ändert
#[bridge::export]
pub extern "system" fn __std_atomic_get_mutex(storage: *const u8) -> *mut usize {
    shared(storage).lock.get()
}
#[cfg(not(target_arch = "x86"))]
#[bridge::export]
pub unsafe extern "system" fn __std_atomic_compare_exchange_128(to: *mut nt::Full, high: u64, low: u64, old: *mut [nt::Full; 2]) -> u8 {
    let [mut old_low, mut old_high] = *old;
    let equal: u8;
    // rbx gehört dem Compiler.
    core::arch::asm!("xchg {low}, rbx", "lock cmpxchg16b [{to}]", "sete {equal}", "mov rbx, {low}",
        low = inout(reg) low => _, to = in(reg) to, equal = out(reg_byte) equal, in("rcx") high,
        inout("rax") old_low, inout("rdx") old_high);
    *old = [old_low, old_high];
    equal
}
#[bridge::export]
pub unsafe extern "system" fn __std_parallel_algorithms_hw_threads() -> u32 {
    threads::_Thrd_hardware_concurrency()
}
#[bridge::export]
pub unsafe extern "system" fn __std_create_threadpool_work(callback: usize, context: u64, environment: u64) -> u64 {
    CreateThreadpoolWork(callback, context, environment)
}
#[bridge::export]
pub unsafe extern "system" fn __std_submit_threadpool_work(work: u64) {
    SubmitThreadpoolWork(work);
}
#[bridge::export]
pub unsafe extern "system" fn __std_bulk_submit_threadpool_work(work: u64, count: usize) {
    for _ in 0..count {
        SubmitThreadpoolWork(work);
    }
}
#[bridge::export]
pub unsafe extern "system" fn __std_close_threadpool_work(work: u64) {
    CloseThreadpoolWork(work);
}
#[bridge::export]
pub unsafe extern "system" fn __std_wait_for_threadpool_work_callbacks(work: u64, cancel: i32) {
    WaitForThreadpoolWorkCallbacks(work, cancel);
}

/// Sperren für `std::osyncstream`: eine je Ziel, solange sie jemand benutzt
struct ForInstance {
    instance: usize,
    users: usize,
    lock: *mut usize,
}
unsafe impl Send for ForInstance {}
static LOCKS: Mutex<alloc::vec::Vec<ForInstance>> = Mutex::new(alloc::vec::Vec::new());
#[bridge::export]
pub unsafe extern "system" fn __std_acquire_shared_mutex_for_instance(instance: usize) -> *mut usize {
    let mut locks = LOCKS.lock();
    if let Some(known) = locks.iter_mut().find(|known| known.instance == instance) {
        known.users += 1;
        return known.lock;
    }
    let lock = calloc(1, size_of::<usize>()).cast::<usize>();
    if !lock.is_null() {
        locks.push(ForInstance { instance, users: 1, lock });
    }
    lock
}
#[bridge::export]
pub unsafe extern "system" fn __std_release_shared_mutex_for_instance(instance: usize) {
    let mut locks = LOCKS.lock();
    let Some(at) = locks.iter().position(|known| known.instance == instance) else { return };
    locks[at].users -= 1;
    if locks[at].users == 0 {
        free(locks.swap_remove(at).lock.cast());
    }
}
#[bridge::export]
pub unsafe extern "system" fn __std_calloc_crt(count: usize, size: usize) -> *mut u8 {
    calloc(count, size)
}
#[bridge::export]
pub unsafe extern "system" fn __std_free_crt(place: *mut u8) {
    free(place);
}

// ---- Verzeichnis aller Zeitzonen. Das haben wir nicht, `std::chrono` macht daraus eine Ausnahme. ----

/// Das Verzeichnis lässt sich nicht laden. So fangen alle drei Antworten an, der Rest bleibt genullt.
const NO_ZONES: u32 = 2;
unsafe fn no_zones() -> *mut u32 {
    let answer = calloc(1, 48).cast::<u32>();
    if !answer.is_null() {
        answer.write(NO_ZONES);
    }
    answer
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_get_time_zones() -> *mut u32 {
    no_zones()
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_get_current_zone() -> *mut u32 {
    no_zones()
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_get_sys_info(_name: *const u8, _length: usize, _time: f64) -> *mut u32 {
    no_zones()
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_delete_time_zones(answer: *mut u8) {
    free(answer);
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_delete_current_zone(answer: *mut u8) {
    free(answer);
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_delete_sys_info(answer: *mut u8) {
    free(answer);
}
/// Seit 2018 gab es keine Schaltsekunde.
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_get_leap_seconds(_known: usize, count: *mut usize) -> *mut u8 {
    count.write(0);
    null_mut()
}
#[bridge::export]
pub unsafe extern "system" fn __std_tzdb_delete_leap_seconds(answer: *mut u8) {
    free(answer);
}
