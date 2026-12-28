// SPDX-License-Identifier: GPL-2.0-or-later
//! Sperren, die ohne Kernel auskommen, solange niemand warten muss.
//!
//! Alles baut auf `RtlWaitOnAddress` auf: schlafen, solange an einer Adresse ein
//! bestimmter Wert steht. Wer schläft, steht in einer Liste und wird über seine
//! Thread-Nummer geweckt.
use crate::*;
use core::{cell::UnsafeCell, ptr::{null, null_mut}, sync::atomic::{AtomicI32, AtomicU32, AtomicU64,
    AtomicUsize, Ordering::*}};

struct Waiter {
    address: usize,
    thread: u64,
    woken: AtomicU32,
    next: *mut Waiter,
}
struct Bucket {
    locked: AtomicU32,
    first: UnsafeCell<*mut Waiter>,
}
unsafe impl Sync for Bucket {}
static BUCKETS: [Bucket; 64] =
    [const { Bucket { locked: AtomicU32::new(0), first: UnsafeCell::new(null_mut()) } }; 64];

/// Nur noch ein Thread läuft: Ein beendeter könnte eine Liste halten, und in ihr stünde Speicher, den es nicht mehr gibt.
pub fn forget_waiters() {
    for bucket in &BUCKETS {
        unsafe { bucket.first.get().write(null_mut()) };
        bucket.locked.store(0, Release);
    }
}

struct BucketGuard(&'static Bucket);
impl Bucket {
    fn of(address: usize) -> &'static Bucket {
        &BUCKETS[(address >> 4 ^ address >> 12) % 64]
    }
    fn lock(&'static self) -> BucketGuard {
        let mut tries = 0;
        while self.locked.swap(1, Acquire) != 0 {
            tries += 1;
            // Nur abgeben reicht nicht: Der Besitzer könnte unwichtiger sein als wir.
            unsafe { NtDelayExecution(0, &if tries < 5 { 0 } else { -10_000 }) };
        }
        BucketGuard(self)
    }
}
impl Drop for BucketGuard {
    fn drop(&mut self) {
        self.0.locked.store(0, Release);
    }
}

unsafe fn equal(address: *const u8, other: *const u8, size: usize) -> bool {
    match size {
        1 => (*address.cast::<core::sync::atomic::AtomicU8>()).load(SeqCst) == other.read(),
        2 => (*address.cast::<core::sync::atomic::AtomicU16>()).load(SeqCst) == other.cast::<u16>().read_unaligned(),
        4 => (*address.cast::<AtomicU32>()).load(SeqCst) == other.cast::<u32>().read_unaligned(),
        _ => (*address.cast::<AtomicU64>()).load(SeqCst) == other.cast::<u64>().read_unaligned(),
    }
}

/// Schläft, solange an `address` noch der Wert aus `compare` steht. Kann grundlos
/// aufwachen, der Aufrufer prüft immer noch einmal.
#[bridge::export]
pub unsafe extern "system" fn RtlWaitOnAddress(address: *const u8, compare: *const u8, size: usize,
    timeout: *const i64) -> Status {
    if !matches!(size, 1 | 2 | 4 | 8) {
        return Status::INVALID_PARAMETER;
    }
    let bucket = Bucket::of(address as usize);
    let mut waiter = Waiter {
        address: address as usize,
        thread: base::thread_block(TEB_THREAD_ID),
        woken: AtomicU32::new(0),
        next: null_mut(),
    };
    let me = &raw mut waiter;
    {
        let guard = bucket.lock();
        // Erst eintragen, dann vergleichen: Wer den Wert danach ändert, findet uns.
        let mut last = guard.0.first.get();
        while !(*last).is_null() {
            last = &raw mut (**last).next;
        }
        *last = me;
        if !equal(address, compare, size) {
            *last = null_mut();
            return Status::SUCCESS;
        }
    }
    // Einmal umrechnen, sonst würde jedes grundlose Aufwachen die Frist verlängern.
    let mut limit = 0i64;
    if !timeout.is_null() {
        limit = timeout.read();
        if limit < 0 {
            let mut now = 0u64;
            NtQuerySystemTime(&mut now);
            limit = now as i64 - limit;
        }
    }
    let timeout = if timeout.is_null() { null() } else { &raw const limit };
    loop {
        if (*me).woken.load(Acquire) != 0 {
            return Status::SUCCESS;
        }
        if NtWaitForAlertByThreadId(address as u64, timeout) == Status::TIMEOUT {
            let guard = bucket.lock();
            if (*me).woken.load(Acquire) != 0 {
                return Status::SUCCESS;
            }
            let mut link = guard.0.first.get();
            while *link != me {
                link = &raw mut (**link).next;
            }
            *link = (*me).next;
            return Status::TIMEOUT;
        }
    }
}

unsafe fn wake(address: usize, mut count: usize) {
    let bucket = Bucket::of(address);
    let guard = bucket.lock();
    let mut link = guard.0.first.get();
    while !(*link).is_null() && count > 0 {
        let waiter = *link;
        if (*waiter).address != address {
            link = &raw mut (*waiter).next;
            continue;
        }
        *link = (*waiter).next;
        count -= 1;
        // Sobald `woken` steht, kann der Stapel des Wartenden verschwinden.
        let thread = (*waiter).thread;
        (*waiter).woken.store(1, Release);
        NtAlertThreadByThreadId(thread);
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlWakeAddressSingle(address: *const u8) {
    wake(address as usize, 1);
}
#[bridge::export]
pub unsafe extern "system" fn RtlWakeAddressAll(address: *const u8) {
    wake(address as usize, usize::MAX);
}
unsafe fn wait<T>(address: *const T, value: T) {
    RtlWaitOnAddress(address.cast(), (&raw const value).cast(), size_of::<T>(), null());
}

/// Einfache Sperre für die Bibliothek selbst. 0 = frei, 1 = belegt, 2 = jemand wartet.
pub struct Lock(pub AtomicU32);
pub struct LockGuard<'a>(pub &'a Lock);
impl Lock {
    pub const fn new() -> Self {
        Lock(AtomicU32::new(0))
    }
    pub fn lock(&self) -> LockGuard<'_> {
        if self.0.compare_exchange(0, 1, Acquire, Relaxed).is_err() {
            while self.0.swap(2, Acquire) != 0 {
                unsafe { wait(self.0.as_ptr(), 2) };
            }
        }
        LockGuard(self)
    }
}
impl Drop for LockGuard<'_> {
    fn drop(&mut self) {
        if self.0 .0.swap(0, Release) == 2 {
            unsafe { wake(self.0 .0.as_ptr() as usize, 1) };
        }
    }
}

#[cfg(target_arch = "x86_64")]
type AtomicWord = AtomicU64;
#[cfg(target_arch = "x86")]
type AtomicWord = AtomicU32;

/// RTL_CRITICAL_SECTION: darf derselbe Thread mehrfach betreten.
#[repr(C)]
pub struct CriticalSection {
    debug: Word,
    /// -1 = frei, sonst Anzahl der Interessenten minus 1
    count: AtomicI32,
    depth: i32,
    owner: AtomicWord,
    /// So oft wurde die Sperre an Wartende weitergegeben.
    given: AtomicU32,
    #[cfg(target_arch = "x86_64")]
    _rest: u32,
    spin: Word,
}
pub fn own_id() -> Word {
    base::thread_block(TEB_THREAD_ID) as Word
}

#[bridge::export]
pub unsafe extern "system" fn RtlInitializeCriticalSectionEx(section: *mut CriticalSection, spin: u32,
    _flags: u32) -> Status {
    section.write(CriticalSection { debug: Word::MAX, count: AtomicI32::new(-1), depth: 0,
        owner: AtomicWord::new(0), given: AtomicU32::new(0), #[cfg(target_arch = "x86_64")] _rest: 0, spin: spin.into() });
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitializeCriticalSection(section: *mut CriticalSection) -> Status {
    RtlInitializeCriticalSectionEx(section, 0, 0)
}
#[bridge::export]
pub unsafe extern "system" fn RtlDeleteCriticalSection(section: *mut CriticalSection) -> Status {
    let status = RtlInitializeCriticalSection(section);
    (*section).debug = 0;
    status
}
#[bridge::export]
pub unsafe extern "system" fn RtlEnterCriticalSection(section: *mut CriticalSection) -> Status {
    let me = own_id();
    if (*section).count.fetch_add(1, Acquire) != -1 {
        if (*section).owner.load(Relaxed) == me {
            (*section).depth += 1;
            return Status::SUCCESS;
        }
        loop {
            let given = (*section).given.load(Relaxed);
            if given == 0 {
                wait((*section).given.as_ptr(), 0);
            } else if (*section).given.compare_exchange(given, given - 1, Acquire, Relaxed).is_ok() {
                break;
            }
        }
    }
    (*section).owner.store(me, Relaxed);
    (*section).depth = 1;
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlTryEnterCriticalSection(section: *mut CriticalSection) -> u32 {
    let me = own_id();
    if (*section).count.compare_exchange(-1, 0, Acquire, Relaxed).is_ok() {
        (*section).owner.store(me, Relaxed);
        (*section).depth = 1;
        return 1;
    }
    if (*section).owner.load(Relaxed) != me {
        return 0;
    }
    (*section).count.fetch_add(1, Relaxed);
    (*section).depth += 1;
    1
}
#[bridge::export]
pub unsafe extern "system" fn RtlLeaveCriticalSection(section: *mut CriticalSection) -> Status {
    (*section).depth -= 1;
    if (*section).depth > 0 {
        (*section).count.fetch_sub(1, Relaxed);
        return Status::SUCCESS;
    }
    (*section).owner.store(0, Relaxed);
    let given = (*section).given.as_ptr();
    if (*section).count.fetch_sub(1, Release) > 0 {
        (*section).given.fetch_add(1, Release);
        wake(given as usize, 1);
    }
    Status::SUCCESS
}

/// SRWLOCK: 1 = zum Schreiben gesperrt, 2 = jemand wartet, darüber die Anzahl der Leser.
const WRITER: usize = 1;
const WAITING: usize = 2;
const READER: usize = 4;

#[bridge::export]
pub unsafe extern "system" fn RtlInitializeSRWLock(lock: *mut AtomicUsize) {
    (*lock).store(0, Relaxed);
}
#[bridge::export]
pub unsafe extern "system" fn RtlTryAcquireSRWLockExclusive(lock: *mut AtomicUsize) -> u8 {
    let old = (*lock).load(Relaxed);
    u8::from(old & !WAITING == 0
        && (*lock).compare_exchange(old, old | WRITER, Acquire, Relaxed).is_ok())
}
#[bridge::export]
pub unsafe extern "system" fn RtlTryAcquireSRWLockShared(lock: *mut AtomicUsize) -> u8 {
    let mut old = (*lock).load(Relaxed);
    while old & WRITER == 0 {
        match (*lock).compare_exchange(old, old + READER, Acquire, Relaxed) {
            Ok(_) => return 1,
            Err(now) => old = now,
        }
    }
    0
}
unsafe fn wait_for_lock(lock: *mut AtomicUsize, busy: usize) {
    let old = (*lock).load(Relaxed);
    if old & busy != 0
        && (old & WAITING != 0 || (*lock).compare_exchange(old, old | WAITING, Relaxed, Relaxed).is_ok()) {
        wait((*lock).as_ptr(), old | WAITING);
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlAcquireSRWLockExclusive(lock: *mut AtomicUsize) {
    while RtlTryAcquireSRWLockExclusive(lock) == 0 {
        wait_for_lock(lock, !WAITING);
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlAcquireSRWLockShared(lock: *mut AtomicUsize) {
    while RtlTryAcquireSRWLockShared(lock) == 0 {
        wait_for_lock(lock, WRITER);
    }
}
unsafe fn release(lock: *mut AtomicUsize, part: usize) {
    let old = (*lock).fetch_sub(part, Release);
    if old & !WAITING == part && old & WAITING != 0 {
        // Alle wecken, sie bewerben sich neu. Einfach, und niemand bleibt liegen.
        (*lock).fetch_and(!WAITING, Relaxed);
        wake((*lock).as_ptr() as usize, usize::MAX);
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlReleaseSRWLockExclusive(lock: *mut AtomicUsize) {
    release(lock, WRITER);
}
#[bridge::export]
pub unsafe extern "system" fn RtlReleaseSRWLockShared(lock: *mut AtomicUsize) {
    release(lock, READER);
}

/// CONDITION_VARIABLE: zählt die Weckrufe. Wer schlafen will, merkt sich den Stand, bevor
/// er die Sperre öffnet. So geht kein Weckruf dazwischen verloren.
#[bridge::export]
pub unsafe extern "system" fn RtlInitializeConditionVariable(condition: *mut AtomicU32) {
    (*condition).store(0, Relaxed);
}
#[bridge::export]
pub unsafe extern "system" fn RtlWakeConditionVariable(condition: *mut AtomicU32) {
    (*condition).fetch_add(1, Release);
    wake(condition as usize, 1);
}
#[bridge::export]
pub unsafe extern "system" fn RtlWakeAllConditionVariable(condition: *mut AtomicU32) {
    (*condition).fetch_add(1, Release);
    wake(condition as usize, usize::MAX);
}
#[bridge::export]
pub unsafe extern "system" fn RtlSleepConditionVariableCS(condition: *mut AtomicU32,
    section: *mut CriticalSection, timeout: *const i64) -> Status {
    let seen = (*condition).load(Relaxed);
    RtlLeaveCriticalSection(section);
    let status = RtlWaitOnAddress(condition.cast(), (&raw const seen).cast(), 4, timeout);
    RtlEnterCriticalSection(section);
    status
}
#[bridge::export]
pub unsafe extern "system" fn RtlSleepConditionVariableSRW(condition: *mut AtomicU32,
    lock: *mut AtomicUsize, timeout: *const i64, flags: u32) -> Status {
    let seen = (*condition).load(Relaxed);
    let shared = flags & 1 != 0;
    if shared { RtlReleaseSRWLockShared(lock) } else { RtlReleaseSRWLockExclusive(lock) }
    let status = RtlWaitOnAddress(condition.cast(), (&raw const seen).cast(), 4, timeout);
    if shared { RtlAcquireSRWLockShared(lock) } else { RtlAcquireSRWLockExclusive(lock) }
    status
}

/// INIT_ONCE: 0 = noch nicht, 1 = läuft gerade, 2 = fertig. Darüber der Wert des Aufrufers,
/// dessen untere zwei Bits laut Doku frei sein müssen.
type OnceWork = unsafe extern "system" fn(*mut AtomicUsize, *mut u8, *mut *mut u8) -> i32;
#[bridge::export]
pub unsafe extern "system" fn RtlRunOnceExecuteOnce(once: *mut AtomicUsize, work: OnceWork,
    parameter: *mut u8, context: *mut *mut u8) -> Status {
    loop {
        match (*once).compare_exchange(0, 1, Acquire, Acquire) {
            Ok(_) => {
                // Die Arbeit sieht den Platz des Aufrufers, samt dem, was schon darin steht.
                let mut own = null_mut();
                let value = if context.is_null() { &raw mut own } else { context };
                let worked = work(once, parameter, value) != 0;
                (*once).store(if worked { *value as usize | 2 } else { 0 }, Release);
                wake(once as usize, usize::MAX);
                if !worked {
                    return Status(0xc000_0001);
                }
            }
            Err(1) => wait((*once).as_ptr(), 1),
            Err(3) => return Status::INVALID_PARAMETER, // mit `InitOnceBeginInitialize` für mehrere begonnen
            Err(done) => {
                if !context.is_null() {
                    *context = (done & !3) as *mut u8;
                }
                return Status::SUCCESS;
            }
        }
    }
}
/// Setzt ein Ereignis und nimmt es gleich zurück. Wer schon wartet, wird dabei geweckt, denn das macht der Kernel sofort.
/// Dazwischen kann noch jemand anderes durchkommen, bei Windows nicht.
#[bridge::export]
pub unsafe extern "system" fn NtPulseEvent(event: u64, previous: *mut u32) -> Status {
    let status = NtSetEvent(event, previous);
    if status == Status::SUCCESS { NtResetEvent(event, core::ptr::null_mut()) } else { status }
}
#[bridge::export]
pub unsafe extern "system" fn RtlInitializeSListHead(head: *mut [Word; 2]) {
    head.write([0; 2]);
}
/// Kette, die mehrere Threads benutzen. Vorn steht die Anzahl, dahinter der erste Eintrag. Einträge liegen auf
/// Vielfachen von 16 oder bei 32 Bit von 4, das niedrigste Bit ist deshalb frei und sperrt die Kette für die paar Befehle.
unsafe fn chain<T>(head: *mut [Word; 2], work: impl FnOnce(&mut Word, &mut Word) -> T) -> T {
    let first = &*head.cast::<AtomicWord>().add(1);
    let mut next = loop {
        let old = first.fetch_or(1, Acquire);
        if old & 1 == 0 {
            break old;
        }
        unsafe { NtDelayExecution(0, &0) };
    };
    let result = work(&mut (*head)[0], &mut next);
    first.store(next, Release);
    result
}
/// Liefert, was vorher vorn war.
#[bridge::export]
pub unsafe extern "system" fn RtlInterlockedPushEntrySList(head: *mut [Word; 2], entry: *mut Word) -> u64 {
    chain(head, |count, first| {
        entry.write(*first);
        *count = Word::from((*count as u16).wrapping_add(1));
        core::mem::replace(first, entry as Word)
    }).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlInterlockedPopEntrySList(head: *mut [Word; 2]) -> u64 {
    chain(head, |count, first| {
        let entry = *first;
        if entry != 0 {
            *first = (entry as *const Word).read();
            *count = Word::from((*count as u16).wrapping_sub(1));
        }
        entry
    }).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlInterlockedFlushSList(head: *mut [Word; 2]) -> u64 {
    chain(head, |count, first| {
        *count = 0;
        core::mem::take(first)
    }).into()
}
#[bridge::export]
pub unsafe extern "system" fn RtlQueryDepthSList(head: *mut [Word; 2]) -> u16 {
    chain(head, |count, _| *count as u16)
}
/// Hängt eine fertige Kette aus `count` Einträgen vorn an.
#[bridge::export]
pub unsafe extern "system" fn RtlInterlockedPushListSListEx(head: *mut [Word; 2], first: *mut Word, last: *mut Word, more: u32) -> u64 {
    chain(head, |count, old| {
        last.write(*old);
        *count = Word::from((*count as u16).wrapping_add(more as u16));
        core::mem::replace(old, first as Word)
    }).into()
}
/// Bei 32 Bit käme es mit Werten in Registern, das kennt hier noch niemand.
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlInterlockedPushListSList(head: *mut [Word; 2], first: *mut Word, last: *mut Word, more: u32) -> u64 {
    RtlInterlockedPushListSListEx(head, first, last, more)
}
