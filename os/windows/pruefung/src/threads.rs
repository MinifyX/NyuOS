// SPDX-License-Identifier: GPL-2.0-or-later
//! Threads, Sperren, Warten und threadeigener Speicher.
use crate::{api::*, say};
use alloc::vec::Vec;
use core::{arch::asm, cell::UnsafeCell, ptr::{null, null_mut}, sync::atomic::{AtomicU32, AtomicU64, Ordering::*}};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn RegisterWaitForSingleObject(result: *mut u64, handle: u64, work: Work, context: u64, time: u32, flags: u32) -> i32;
    fn UnregisterWait(wait: u64) -> i32;
    fn UnregisterWaitEx(wait: u64, event: u64) -> i32;
    fn QueueUserWorkItem(work: Entry, context: u64, flags: u32) -> i32;
    fn CreateTimerQueue() -> u64;
    fn CreateTimerQueueTimer(result: *mut u64, queue: u64, work: Work, context: u64, first: u32, period: u32, flags: u32) -> i32;
    fn ChangeTimerQueueTimer(queue: u64, timer: u64, first: u32, period: u32) -> i32;
    fn DeleteTimerQueueTimer(queue: u64, timer: u64, event: u64) -> i32;
    fn DeleteTimerQueueEx(queue: u64, event: u64) -> i32;
    fn SetThreadExecutionState(flags: u32) -> u32;
}
type Work = unsafe extern "system" fn(context: nt::Word, timed_out: u8);
const FOREVER: u32 = u32::MAX;
const TIMEOUT: u32 = 258;

#[bridge::callback]
pub unsafe extern "system" fn forever(_: u64) -> u32 {
    loop {
        Sleep(1);
    }
}
unsafe fn start(entry: Entry, count: u64) -> Vec<u64> {
    let threads: Vec<u64> = (0..count).map(|i| CreateThread(0, 0, entry, i, 0, null_mut())).collect();
    assert!(threads.iter().all(|&t| t != 0));
    threads
}
unsafe fn join(threads: Vec<u64>, wanted: u32) {
    assert!(WaitForMultipleObjects(threads.len() as u32, narrow_all(&threads).as_ptr(), 1, 20_000) == 0, "Threads hängen");
    for thread in threads {
        let mut code = 0;
        assert!(GetExitCodeThread(thread, &mut code) == 1 && code == wanted, "Thread endet mit {code:x}");
        CloseHandle(thread);
    }
}

struct Shared<T>(UnsafeCell<T>);
unsafe impl<T> Sync for Shared<T> {}
impl<T: Copy> Shared<T> {
    const fn new(value: T) -> Self {
        Shared(UnsafeCell::new(value))
    }
    fn at(&self) -> *mut T {
        self.0.get()
    }
    /// Liest, gibt manchmal die CPU ab und schreibt. Ohne Sperre gingen Schritte verloren.
    unsafe fn change(&self, change: impl Fn(T) -> T, round: u32) {
        let value = self.at().read_volatile();
        if round % 37 == 0 {
            Sleep(0);
        }
        self.at().write_volatile(change(value));
    }
}
static SECTION: Shared<[u64; 5]> = Shared::new([0; 5]);
static SRW: Shared<nt::Word> = Shared::new(0);
static CONDITION: Shared<nt::Word> = Shared::new(0);
static COUNT: Shared<u64> = Shared::new(0);
static EVENT: AtomicU64 = AtomicU64::new(0);
static TOTAL: AtomicU64 = AtomicU64::new(0);

const ROUNDS: u32 = 2000;
#[bridge::callback]
unsafe extern "system" fn with_section(_: u64) -> u32 {
    for round in 0..ROUNDS {
        EnterCriticalSection(SECTION.at());
        EnterCriticalSection(SECTION.at());
        COUNT.change(|n| n + 1, round);
        LeaveCriticalSection(SECTION.at());
        if TryEnterCriticalSection(SECTION.at()) == 0 {
            return 1;
        }
        LeaveCriticalSection(SECTION.at());
        LeaveCriticalSection(SECTION.at());
    }
    7
}
#[bridge::callback]
unsafe extern "system" fn with_srw(number: u64) -> u32 {
    for round in 0..ROUNDS {
        if number % 2 == 0 {
            AcquireSRWLockExclusive(SRW.at());
            COUNT.change(|n| n + 1, round);
            ReleaseSRWLockExclusive(SRW.at());
        } else {
            AcquireSRWLockShared(SRW.at());
            let before = COUNT.at().read_volatile();
            if round % 41 == 0 {
                Sleep(0);
            }
            let same = COUNT.at().read_volatile() == before;
            ReleaseSRWLockShared(SRW.at());
            if !same {
                return 1;
            }
        }
    }
    7
}
/// Erzeuger und Verbraucher: `COUNT` ist der Vorrat.
#[bridge::callback]
unsafe extern "system" fn consume(number: u64) -> u32 {
    for _ in 0..500 {
        if number % 2 == 0 {
            EnterCriticalSection(SECTION.at());
            while COUNT.at().read_volatile() == 0 {
                SleepConditionVariableCS(CONDITION.at(), SECTION.at(), FOREVER);
            }
            COUNT.change(|n| n - 1, 1);
            LeaveCriticalSection(SECTION.at());
        } else {
            EnterCriticalSection(SECTION.at());
            COUNT.change(|n| n + 1, 1);
            LeaveCriticalSection(SECTION.at());
            WakeConditionVariable(CONDITION.at());
        }
    }
    7
}
#[bridge::callback]
unsafe extern "system" fn from_queue(port: u64) -> u32 {
    let port = if port < 100 { EVENT.load(Relaxed) } else { port };
    loop {
        let (mut bytes, mut key, mut overlapped) = (0, 0, 0);
        if GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut overlapped, FOREVER) == 0 {
            return 1;
        }
        if key == 0 {
            return 7;
        }
        TOTAL.fetch_add(u64::from(bytes) * key + overlapped, Relaxed);
    }
}
#[bridge::callback]
unsafe extern "system" fn wait_event(_: u64) -> u32 {
    if WaitForSingleObject(EVENT.load(Relaxed), 10_000) != 0 {
        return 1;
    }
    TOTAL.fetch_add(1, Relaxed);
    ExitThread(7)
}

#[bridge::callback]
unsafe extern "system" fn once_work(_once: u64, parameter: u64, context: *mut u64) -> i32 {
    TOTAL.fetch_add(1, Relaxed);
    Sleep(5);
    context.write(parameter * 16);
    1
}
static ONCE: Shared<nt::Word> = Shared::new(0);
#[bridge::callback]
unsafe extern "system" fn once(_: u64) -> u32 {
    let mut context = 0;
    let worked = InitOnceExecuteOnce(ONCE.at(), once_work as *const () as usize, 5, &mut context);
    if worked == 1 && context == 80 { 7 } else { 1 }
}

// Threadeigener Speicher, den der Übersetzer in der Programmdatei anlegt (`__declspec(thread)`)
#[repr(C)]
struct Directory {
    start: *const u8,
    end: *const u8,
    index: *const AtomicU32,
    callbacks: *const Option<unsafe extern "system" fn(nt::Word, u32, nt::Word)>,
    zeros: u32,
    flags: u32,
}
unsafe impl Sync for Directory {}
static TEMPLATE: [u8; 16] = *b"Vorlage fuer TLS";
static INDEX: AtomicU32 = AtomicU32::new(99);
#[repr(transparent)]
struct Callbacks([Option<unsafe extern "system" fn(nt::Word, u32, nt::Word)>; 2]);
static CALLBACKS: Callbacks = Callbacks([Some(callback), None]);
/// Diesen Namen sucht der Linker.
#[no_mangle]
#[used]
static _tls_used: Directory = Directory {
    start: (&raw const TEMPLATE).cast(),
    end: unsafe { (&raw const TEMPLATE).cast::<u8>().add(16) },
    index: &raw const INDEX,
    callbacks: (&raw const CALLBACKS).cast(),
    zeros: 8,
    flags: 0,
};
static CALLS: [AtomicU32; 4] = [const { AtomicU32::new(0) }; 4];
#[bridge::callback]
unsafe extern "system" fn callback(_module: u64, reason: u32, _: u64) {
    CALLS[reason as usize].fetch_add(1, Relaxed);
    if reason == 0 {
        Sleep(20);
        FlsFree(SLOTS[1].load(Relaxed));
    }
}
unsafe fn local_block() -> *mut [u8; 24] {
    let blocks: *const *mut [u8; 24];
    #[cfg(target_arch = "x86_64")]
    asm!("mov {}, gs:[0x58]", out(reg) blocks);
    #[cfg(target_arch = "x86")]
    asm!("mov {}, fs:[0x2c]", out(reg) blocks);
    blocks.add(INDEX.load(Relaxed) as usize).read()
}

static SLOTS: [AtomicU32; 2] = [const { AtomicU32::new(0) }; 2];
#[bridge::callback]
unsafe extern "system" fn fiber_cleanup(value: u64) {
    TOTAL.fetch_add(value, Relaxed);
}
#[bridge::callback]
unsafe extern "system" fn locals(number: u64) -> u32 {
    let block = &mut *local_block();
    if &block[..16] != b"Vorlage fuer TLS" || block[16..] != [0; 8] {
        return 1;
    }
    core::ptr::write_volatile(&mut block[0], number as u8);
    let slots = SLOTS.each_ref().map(|s| s.load(Relaxed));
    if TlsGetValue(slots[0]) != 0 || FlsGetValue(slots[1]) != 0 {
        return 2;
    }
    TlsSetValue(slots[0], number + 100);
    FlsSetValue(slots[1], number + 1);
    Sleep(2);
    if TlsGetValue(slots[0]) != number + 100 || FlsGetValue(slots[1]) != number + 1 || core::ptr::read_volatile(&block[0]) != number as u8 {
        return 3;
    }
    7
}
#[bridge::callback]
unsafe extern "system" fn set_and_wait(slot: u64) -> u32 {
    TlsSetValue(slot as u32, 55);
    TOTAL.fetch_add(1, Relaxed);
    WaitForSingleObject(EVENT.load(Relaxed), FOREVER);
    if TlsGetValue(slot as u32) == 0 { 7 } else { 1 }
}

/// Das Aufräumen am Ende (`callback`) darf nicht mehr auf Threads zugreifen, die es nicht mehr gibt.
pub unsafe fn before_end() {
    SLOTS[1].store(FlsAlloc(fiber_cleanup as *const () as usize), Relaxed);
    for _ in 0..4 {
        CreateThread(0, 0, forever, 0, 0, null_mut());
    }
    Sleep(50);
}
/// Zählt in `context`: Meldungen einzeln, abgelaufene Zeit mit 1000
#[bridge::callback]
unsafe extern "system" fn count(context: u64, timed_out: u8) {
    (*(context as *const AtomicU64)).fetch_add(if timed_out != 0 { 1000 } else { 1 }, SeqCst);
}
/// Hängt, bis das Ereignis gesetzt ist.
#[bridge::callback]
unsafe extern "system" fn hang(event: u64, _timed_out: u8) {
    TOTAL.fetch_add(1, SeqCst);
    WaitForSingleObject(event, FOREVER);
    Sleep(20);
    TOTAL.fetch_add(100, SeqCst);
}
#[bridge::callback]
unsafe extern "system" fn item(event: u64) -> u32 {
    SetEvent(event);
    0
}
unsafe fn old_pool() {
    let number = AtomicU64::new(0);
    let place = &raw const number as u64;
    let until = |wanted: u64| {
        for _ in 0..500 {
            if number.load(SeqCst) >= wanted {
                return;
            }
            Sleep(10);
        }
        panic!("{} statt {wanted}", number.load(SeqCst));
    };
    let event = CreateEventW(0, 0, 0, null());
    assert!(QueueUserWorkItem(item, event, 0) == 1 && WaitForSingleObject(event, 5000) == 0);
    // Wiederholt sich, bis Schluss ist.
    let mut wait = 0;
    assert!(RegisterWaitForSingleObject(&mut wait, event, count, place, FOREVER, 0) == 1);
    for i in 1..=5 {
        SetEvent(event);
        until(i);
    }
    assert!(UnregisterWaitEx(wait, u64::MAX) == 1);
    SetEvent(event);
    Sleep(30);
    assert!(number.swap(0, SeqCst) == 5 && WaitForSingleObject(event, 0) == 0, "Nach dem Ende noch ein Aufruf");
    // Einmal, und die Zeit läuft ab.
    assert!(RegisterWaitForSingleObject(&mut wait, event, count, place, 10, 8) == 1);
    until(1000);
    Sleep(40);
    assert!(number.swap(0, SeqCst) == 1000 && UnregisterWait(wait) == 1);
    // Läuft der Aufruf noch, sagt das Abmelden es, und das Ereignis kommt erst danach.
    let (gate, done) = (CreateEventW(0, 1, 0, null()), CreateEventW(0, 1, 0, null()));
    for (completion, wanted) in [(0, 0), (done, 1)] {
        TOTAL.store(0, SeqCst);
        ResetEvent(gate);
        assert!(RegisterWaitForSingleObject(&mut wait, event, hang, gate, 0, 8) == 1);
        while TOTAL.load(SeqCst) == 0 {
            Sleep(1);
        }
        let result = UnregisterWaitEx(wait, completion);
        assert!(result == wanted && (wanted == 1 || GetLastError() == 997) && WaitForSingleObject(done, 0) == TIMEOUT);
        SetEvent(gate);
        while TOTAL.load(SeqCst) != 101 {
            Sleep(1);
        }
    }
    assert!(WaitForSingleObject(done, 5000) == 0 && UnregisterWait(0) == 0 && GetLastError() == 6);
    // Uhren: einmal, wiederholt, umgestellt, alle zusammen gelöscht
    let (queue, mut timers) = (CreateTimerQueue(), [0; 3]);
    assert!(CreateTimerQueueTimer(&mut timers[0], queue, count, place, 5, 0, 0) == 1);
    until(1000);
    assert!(CreateTimerQueueTimer(&mut timers[1], queue, count, place, 0, 5, 0) == 1);
    until(5000);
    assert!(DeleteTimerQueueTimer(queue, timers[1], u64::MAX) == 1);
    number.store(0, SeqCst);
    assert!(CreateTimerQueueTimer(&mut timers[2], 0, count, place, 100_000, 0, 0) == 1);
    Sleep(20);
    assert!(number.load(SeqCst) == 0 && ChangeTimerQueueTimer(0, timers[2], 1, 0) == 1);
    until(1000);
    assert!(DeleteTimerQueueTimer(0, timers[2], u64::MAX) == 1);
    assert!(CreateTimerQueueTimer(&mut timers[2], queue, count, place, 0, 1, 0) == 1);
    assert!(DeleteTimerQueueEx(queue, u64::MAX) == 1);
    let last = number.load(SeqCst);
    Sleep(30);
    assert!(number.load(SeqCst) == last, "Gelöschte Uhr läuft weiter");
    [event, gate, done].iter().for_each(|&event| assert!(CloseHandle(event) == 1));
    TOTAL.store(0, SeqCst);
    say!("Warten und Uhren nebenher: OK");
}

pub unsafe fn run() {
    old_pool();
    let mut id = 0;
    let thread = CreateThread(0, 0, forever, 0, 0, &mut id);
    assert!(thread != 0 && id != 0 && id != GetCurrentThreadId());
    let mut code = 0;
    assert!(GetExitCodeThread(thread, &mut code) == 1 && code == 259);
    assert!(WaitForSingleObject(thread, 10) == TIMEOUT);
    CloseHandle(thread);
    assert!(CloseHandle(thread) == 0 && GetLastError() == 6);

    InitializeCriticalSection(SECTION.at());
    join(start(with_section, 6), 7);
    assert!(COUNT.at().replace(0) == 6 * u64::from(ROUNDS));
    join(start(with_srw, 6), 7);
    assert!(COUNT.at().replace(0) == 3 * u64::from(ROUNDS));
    say!("Sperren: OK");

    join(start(consume, 8), 7);
    assert!(COUNT.at().read() == 0);
    // Bildschirm anlassen: dieselben Antworten wie bei Windows 11. Ohne das oberste Bit ändert sich nichts auf Dauer.
    for (flags, answer) in [(0, 0x8000_0000), (2, 0x8000_0000), (0x8000_0002, 0x8000_0000), (0x8000_0001, 0x8000_0002), (3, 0x8000_0001), (0x8000_0041, 0x8000_0001), (0x41, 0), (4, 0),
        (0x8000_0004, 0), (8, 0), (0x8000_0000, 0x8000_0041), (0x8000_0000, 0x8000_0000)] {
        SetLastError(0);
        let got = SetThreadExecutionState(flags);
        assert!(got == answer && GetLastError() == if answer == 0 { 87 } else { 0 }, "SetThreadExecutionState({flags:#x}) = {got:#x}");
    }
    let before = GetTickCount64();
    AcquireSRWLockExclusive(SRW.at());
    assert!(SleepConditionVariableSRW(CONDITION.at(), SRW.at(), 30, 0) == 0 && GetLastError() == 1460);
    ReleaseSRWLockExclusive(SRW.at());
    WakeAllConditionVariable(CONDITION.at());
    // Steht der Wert schon nicht mehr da, darf niemand einschlafen: Das Wecken wäre vorbei.
    assert!(WaitOnAddress(&5, &6, 4, 10_000) == 1);
    assert!(WaitOnAddress(&5, &5, 4, 5) == 0 && GetLastError() == 1460);
    assert!((25..5000).contains(&(GetTickCount64() - before)));
    say!("Bedingungen: OK");

    // Warteschlange: Jeder Eintrag kommt genau einmal an.
    let port = CreateIoCompletionPort(u64::MAX, 0, 0, 0);
    assert!(port != 0);
    EVENT.store(port, Relaxed);
    let (mut bytes, mut key, mut overlapped) = (0, 0, 9);
    assert!(GetQueuedCompletionStatus(port, &mut bytes, &mut key, &mut overlapped, 5) == 0 && GetLastError() == 258
        && overlapped == 0);
    let workers = start(from_queue, 4);
    for i in 1..=1000u32 {
        assert!(PostQueuedCompletionStatus(port, i, 3, 1) == 1);
    }
    (0..4).for_each(|_| assert!(PostQueuedCompletionStatus(port, 0, 0, 0) == 1));
    join(workers, 7);
    assert!(TOTAL.swap(0, Relaxed) == 500_500 * 3 + 1000);
    CloseHandle(port);

    // Ereignisse und Semaphore
    let event = CreateEventA(0, 1, 0, null());
    EVENT.store(event, Relaxed);
    let waiting = start(wait_event, 5);
    Sleep(10);
    assert!(TOTAL.load(Relaxed) == 0 && SetEvent(event) == 1);
    join(waiting, 7);
    assert!(TOTAL.swap(0, Relaxed) == 5);
    assert!(ResetEvent(event) == 1 && WaitForSingleObject(event, 0) == TIMEOUT);
    let semaphore = CreateSemaphoreA(0, 1, 3, null());
    let mut previous = 9;
    assert!(ReleaseSemaphore(semaphore, 2, &mut previous) == 1 && previous == 1);
    assert!(ReleaseSemaphore(semaphore, 1, null_mut()) == 0 && GetLastError() == 298);
    let both = narrow_all(&[event, semaphore]);
    assert!(WaitForMultipleObjects(2, both.as_ptr(), 0, 100) == 1);
    assert!(WaitForMultipleObjects(2, both.as_ptr(), 1, 10) == TIMEOUT);
    SetEvent(event);
    assert!(WaitForMultipleObjects(2, both.as_ptr(), 1, 100) == 0);
    assert!(WaitForSingleObject(semaphore, 0) == 0 && WaitForSingleObject(semaphore, 0) == TIMEOUT);
    assert!(WaitForSingleObject(0x7777_0000, 0) == u32::MAX && GetLastError() == 6);
    say!("Warten: OK");

    join(start(once, 5), 7);
    assert!(TOTAL.swap(0, Relaxed) == 1, "mehr als einmal ausgeführt");

    let began = [2, 3].map(|i| CALLS[i].load(Relaxed));
    assert!(CALLS[1].load(Relaxed) == 1 && INDEX.load(Relaxed) < 64);
    SLOTS[0].store(TlsAlloc(), Relaxed);
    SLOTS[1].store(FlsAlloc(fiber_cleanup as *const () as usize), Relaxed);
    join(start(locals, 10), 7);
    assert!(TOTAL.swap(0, Relaxed) == 55, "Aufräumer am Ende der Threads");
    assert!([2, 3].map(|i| CALLS[i].load(Relaxed)) == began.map(|n| n + 10));
    let slot = SLOTS[1].load(Relaxed);
    let thread = CreateThread(0, 0, forever, 0, 0, null_mut());
    Sleep(5);
    assert!(TerminateThread(thread, 3) == 1 && WaitForSingleObject(thread, 5000) == 0);
    FlsSetValue(slot, 1000);
    assert!(FlsFree(slot) == 1 && TOTAL.swap(0, Relaxed) == 1000 && FlsFree(slot) == 0);

    // Auch Plätze außerhalb des TEB, und Freigeben löscht den Wert in allen Threads.
    let slots: Vec<u32> = (0..200).map(|_| TlsAlloc()).collect();
    for &slot in &slots {
        assert!(slot != u32::MAX && TlsGetValue(slot) == 0 && TlsSetValue(slot, u64::from(slot) * 3 + 1) == 1);
    }
    SetLastError(5);
    assert!(slots.iter().all(|&s| TlsGetValue(s) == u64::from(s) * 3 + 1) && GetLastError() == 0);
    ResetEvent(event);
    let far = slots[150];
    let threads: Vec<u64> = (0..3).map(|_| CreateThread(0, 0, set_and_wait, far.into(), 0, null_mut())).collect();
    while TOTAL.load(Relaxed) < 3 {
        Sleep(1);
    }
    assert!(TlsFree(far) == 1 && TlsFree(far) == 0);
    SetEvent(event);
    join(threads, 7);
    slots.iter().filter(|&&s| s != far).for_each(|&s| assert!(TlsFree(s) == 1));
    say!("Threadeigenes: OK");

    // Viele kurze Threads: Nichts darf liegen bleiben.
    for _ in 0..30 {
        join(start(wait_event, 20), 7);
    }
}
