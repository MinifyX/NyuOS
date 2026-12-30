// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Vorrat an Threads: eigener Vorrat, Vorrang, Aufräumgruppen, Streichen und was nach einem Aufruf geschieht. `crowd.txt` ist von Windows.
use alloc::{format, string::String, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use nt::Word;

#[bridge::import]
#[allow(clashing_extern_declarations)]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThreadpool(reserved: Word) -> Word;
    fn CloseThreadpool(pool: Word);
    fn SetThreadpoolThreadMaximum(pool: Word, most: u32);
    fn SetThreadpoolThreadMinimum(pool: Word, least: u32) -> i32;
    fn CreateThreadpoolCleanupGroup() -> Word;
    fn CloseThreadpoolCleanupGroup(group: Word);
    fn CloseThreadpoolCleanupGroupMembers(group: Word, cancel: i32, context: Word);
    fn CreateThreadpoolWork(callback: Word, context: Word, environment: *const Environment) -> Word;
    fn SubmitThreadpoolWork(work: Word);
    fn WaitForThreadpoolWorkCallbacks(work: Word, cancel: i32);
    fn CloseThreadpoolWork(work: Word);
    fn TrySubmitThreadpoolCallback(callback: Word, context: Word, environment: *const Environment) -> i32;
    fn CreateThreadpoolTimer(callback: Word, context: Word, environment: *const Environment) -> Word;
    fn SetThreadpoolTimer(timer: Word, due: *const i64, period: u32, window: u32);
    fn WaitForThreadpoolTimerCallbacks(timer: Word, cancel: i32);
    fn CloseThreadpoolTimer(timer: Word);
    fn CreateThreadpoolWait(callback: Word, context: Word, environment: *const Environment) -> Word;
    fn SetThreadpoolWait(wait: Word, handle: Word, timeout: *const i64);
    fn SetThreadpoolWaitEx(wait: Word, handle: Word, timeout: *const i64, reserved: Word) -> i32;
    fn WaitForThreadpoolWaitCallbacks(wait: Word, cancel: i32);
    fn CloseThreadpoolWait(wait: Word);
    fn CreateThreadpoolIo(file: Word, callback: Word, context: Word, environment: *const Environment) -> Word;
    fn StartThreadpoolIo(io: Word);
    fn CancelThreadpoolIo(io: Word);
    fn WaitForThreadpoolIoCallbacks(io: Word, cancel: i32);
    fn CloseThreadpoolIo(io: Word);
    fn CallbackMayRunLong(instance: Word) -> i32;
    fn DisassociateCurrentThreadFromCallback(instance: Word);
    fn SetEventWhenCallbackReturns(instance: Word, event: Word);
    fn ReleaseSemaphoreWhenCallbackReturns(instance: Word, semaphore: Word, count: u32);
    fn ReleaseMutexWhenCallbackReturns(instance: Word, mutex: Word);
    fn LeaveCriticalSectionWhenCallbackReturns(instance: Word, section: *mut [Word; 6]);
    fn InitializeCriticalSection(section: *mut [Word; 6]);
    fn EnterCriticalSection(section: *mut [Word; 6]);
    fn TryEnterCriticalSection(section: *mut [Word; 6]) -> i32;
    fn CreateMutexW(security: Word, own: i32, name: Word) -> Word;
    fn CreateSemaphoreW(security: Word, first: i32, most: i32, name: Word) -> Word;
    fn CreateEventW(security: Word, manual: i32, set: i32, name: Word) -> Word;
    fn SetEvent(event: Word) -> i32;
    fn ResetEvent(event: Word) -> i32;
    fn WaitForSingleObject(handle: Word, time: u32) -> u32;
    fn CloseHandle(handle: Word) -> i32;
    fn GetLastError() -> u32;
    fn SetLastError(error: u32);
    fn GetTempPathW(size: u32, to: *mut u16) -> u32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: Word, action: u32, flags: u32, template: Word) -> Word;
    fn ReadFile(file: Word, to: *mut u8, size: u32, read: *mut u32, overlapped: *mut [Word; 5]) -> i32;
    fn WriteFile(file: Word, from: *const u8, size: u32, written: *mut u32, overlapped: *mut [Word; 5]) -> i32;
    fn Sleep(time: u32);
}
/// TP_CALLBACK_ENVIRON_V3, die Funktionen dazu stehen nur in den Kopfdateien.
#[repr(C)]
struct Environment {
    version: u32,
    pool: Word,
    group: Word,
    cancel: Word,
    library: Word,
    activation: Word,
    finish: Word,
    flags: u32,
    priority: i32,
    size: u32,
}
impl Environment {
    fn new(pool: Word) -> Environment {
        Environment { version: 3, pool, group: 0, cancel: 0, library: 0, activation: 0, finish: 0, flags: 0, priority: 1, size: core::mem::size_of::<Environment>() as u32 }
    }
}

/// Was der Reihe nach geschah, je ein Zeichen
static ORDER: [AtomicU32; 64] = [const { AtomicU32::new(0) }; 64];
static LENGTH: AtomicUsize = AtomicUsize::new(0);
static BUSY: AtomicU32 = AtomicU32::new(0);
static MOST: AtomicU32 = AtomicU32::new(0);
static GATE: AtomicUsize = AtomicUsize::new(0);
static BEGUN: AtomicUsize = AtomicUsize::new(0);
static THINGS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
static mut SECTION: [Word; 6] = [0; 6];

fn note(letter: char) {
    ORDER[LENGTH.fetch_add(1, SeqCst) % 64].store(letter as u32, SeqCst);
}
fn told() -> String {
    let count = LENGTH.swap(0, SeqCst).min(64);
    ORDER[..count].iter().filter_map(|letter| char::from_u32(letter.load(SeqCst))).collect()
}
#[bridge::callback]
unsafe extern "system" fn letter(_instance: Word, context: Word, _work: Word) {
    let busy = BUSY.fetch_add(1, SeqCst) + 1;
    MOST.fetch_max(busy, SeqCst);
    note(context as u8 as char);
    Sleep(1);
    BUSY.fetch_sub(1, SeqCst);
}
/// Meldet sich und hält dann den Thread fest.
#[bridge::callback]
unsafe extern "system" fn blocks(_instance: Word, context: Word, _work: Word) {
    note(context as u8 as char);
    SetEvent(BEGUN.load(SeqCst) as Word);
    WaitForSingleObject(GATE.load(SeqCst) as Word, 10_000);
}
#[bridge::callback]
unsafe extern "system" fn simple(_instance: Word, context: Word) {
    note(context as u8 as char);
}
#[bridge::callback]
unsafe extern "system" fn cancelled(object: Word, group: Word) {
    note((object as u8).to_ascii_uppercase() as char);
    note(group as u8 as char);
}
#[bridge::callback]
unsafe extern "system" fn finished(_instance: Word, _context: Word) {
    note('.');
}
#[bridge::callback]
unsafe extern "system" fn returns(instance: Word, _context: Word, _work: Word) {
    let [event, semaphore, mutex, ..] = THINGS.each_ref().map(|thing| thing.load(SeqCst) as Word);
    WaitForSingleObject(mutex, 1000);
    EnterCriticalSection(&raw mut SECTION);
    SetEventWhenCallbackReturns(instance, event);
    ReleaseSemaphoreWhenCallbackReturns(instance, semaphore, 2);
    ReleaseMutexWhenCallbackReturns(instance, mutex);
    LeaveCriticalSectionWhenCallbackReturns(instance, &raw mut SECTION);
    note(if WaitForSingleObject(event, 20) == 258 { 'w' } else { '!' });
}
#[bridge::callback]
unsafe extern "system" fn apart(instance: Word, _context: Word, _work: Word) {
    note('a');
    DisassociateCurrentThreadFromCallback(instance);
    WaitForSingleObject(GATE.load(SeqCst) as Word, 10_000);
    note('z');
    SetEvent(BEGUN.load(SeqCst) as Word);
}
#[bridge::callback]
unsafe extern "system" fn long(instance: Word, _context: Word, _work: Word) {
    note(if CallbackMayRunLong(instance) != 0 { 'j' } else { 'n' });
}
#[bridge::callback]
unsafe extern "system" fn slow(_instance: Word, _context: Word, _timer: Word) {
    MOST.fetch_max(BUSY.fetch_add(1, SeqCst) + 1, SeqCst);
    Sleep(60);
    BUSY.fetch_sub(1, SeqCst);
}
#[bridge::callback]
unsafe extern "system" fn waited(_instance: Word, context: Word, _wait: Word, result: u32) {
    note(context as u8 as char);
    note(if result == 0 { '0' } else { 't' });
}
#[bridge::callback]
unsafe extern "system" fn read(_instance: Word, context: Word, overlapped: Word, error: u32, bytes: Word, _io: Word) {
    THINGS[3].store((error as usize) << 16 | bytes as usize, SeqCst);
    THINGS[4].store(overlapped as usize, SeqCst);
    note(context as u8 as char);
}

unsafe fn work(callback: *const (), letter: char, environment: &Environment) -> Word {
    CreateThreadpoolWork(callback as usize as Word, letter as Word, environment)
}
unsafe fn open_later() {
    #[bridge::callback]
    unsafe extern "system" fn opens(_instance: Word, _context: Word) {
        Sleep(40);
        SetEvent(GATE.load(SeqCst) as Word);
    }
    TrySubmitThreadpoolCallback(opens as *const () as usize as Word, 0, core::ptr::null());
}

pub unsafe fn run() -> String {
    let mut out = String::new();
    let (gate, begun) = (CreateEventW(0, 1, 0, 0), CreateEventW(0, 0, 0, 0));
    GATE.store(gate as usize, SeqCst);
    BEGUN.store(begun as usize, SeqCst);
    let begun = || assert!(WaitForSingleObject(BEGUN.load(SeqCst) as Word, 10_000) == 0, "Es beginnt nicht");

    // Ein eigener Vorrat mit einem Thread arbeitet der Reihe nach.
    let pool = CreateThreadpool(0);
    SetThreadpoolThreadMaximum(pool, 1);
    out += &format!("Mindestens: {}\n", SetThreadpoolThreadMinimum(pool, 1));
    let mut one = Environment::new(pool);
    let all: Vec<Word> = ('a'..='p').map(|name| work(letter as *const (), name, &one)).collect();
    all.iter().for_each(|&work| SubmitThreadpoolWork(work));
    all.iter().for_each(|&work| WaitForThreadpoolWorkCallbacks(work, 0));
    all.iter().for_each(|&work| CloseThreadpoolWork(work));
    out += &format!("Der Reihe nach: {} {}\n", told(), MOST.swap(0, SeqCst));

    // Vorrang, solange der eine beschäftigt ist
    let first = work(blocks as *const (), '*', &one);
    SubmitThreadpoolWork(first);
    begun();
    let mut all = Vec::new();
    for (name, priority) in [('l', 2), ('n', 1), ('h', 0), ('m', 2), ('o', 1), ('i', 0)] {
        one.priority = priority;
        all.push(work(letter as *const (), name, &one));
        SubmitThreadpoolWork(*all.last().unwrap());
    }
    one.priority = 1;
    SetEvent(gate);
    all.iter().for_each(|&work| WaitForThreadpoolWorkCallbacks(work, 0));
    all.iter().for_each(|&work| CloseThreadpoolWork(work));
    out += &format!("Vorrang: {}\n", told());

    // Streichen: Was läuft, wird fertig, der Rest kommt nicht mehr.
    ResetEvent(gate);
    for _ in 0..4 {
        SubmitThreadpoolWork(first);
    }
    begun();
    open_later();
    WaitForThreadpoolWorkCallbacks(first, 1);
    out += &format!("Gestrichen: {}\n", told());
    // Geschlossen, solange noch etwas ansteht
    ResetEvent(gate);
    SubmitThreadpoolWork(first);
    begun();
    let last = work(letter as *const (), 'x', &one);
    SubmitThreadpoolWork(last);
    CloseThreadpoolWork(last);
    CloseThreadpoolWork(first);
    SetEvent(gate);
    let end = work(letter as *const (), 'y', &one);
    SubmitThreadpoolWork(end);
    WaitForThreadpoolWorkCallbacks(end, 0);
    CloseThreadpoolWork(end);
    out += &format!("Geschlossen: {}\n", told());

    // Aufräumgruppen
    for (cancel, submit) in [(1, true), (0, true), (1, false)] {
        let group = CreateThreadpoolCleanupGroup();
        let mut inside = Environment::new(pool);
        (inside.group, inside.cancel) = (group, cancelled as *const () as usize as Word);
        ResetEvent(gate);
        let first = work(blocks as *const (), 'a', &inside);
        SubmitThreadpoolWork(first);
        begun();
        for name in ['b', 'c'] {
            let one = work(letter as *const (), name, &inside);
            if submit { SubmitThreadpoolWork(one) }
        }
        if submit {
            TrySubmitThreadpoolCallback(simple as *const () as usize as Word, 's' as Word, &inside);
        }
        let timer = CreateThreadpoolTimer(letter as *const () as usize as Word, 't' as Word, &inside);
        SetThreadpoolTimer(timer, &-600_000_000, 0, 0);
        open_later();
        CloseThreadpoolCleanupGroupMembers(group, cancel, '1' as Word);
        // Ohne Streichen läuft beides zugleich, dann zählt nur, was dabei war.
        let mut letters: Vec<char> = told().chars().collect();
        if cancel == 0 {
            letters.sort();
        }
        out += &format!("Gruppe {cancel} {submit}: {}", String::from_iter(letters));
        // Danach ist sie leer und lässt sich weiter benutzen.
        SubmitThreadpoolWork(work(letter as *const (), 'd', &inside));
        CloseThreadpoolCleanupGroupMembers(group, 0, '3' as Word);
        CloseThreadpoolCleanupGroupMembers(group, 1, '2' as Word);
        CloseThreadpoolCleanupGroup(group);
        out += &format!(" {}\n", told());
    }

    // Nach jedem Aufruf
    let mut ends = Environment::new(pool);
    ends.finish = finished as *const () as usize as Word;
    let one_more = work(letter as *const (), 'f', &ends);
    SubmitThreadpoolWork(one_more);
    SubmitThreadpoolWork(one_more);
    WaitForThreadpoolWorkCallbacks(one_more, 0);
    CloseThreadpoolWork(one_more);
    TrySubmitThreadpoolCallback(simple as *const () as usize as Word, 'g' as Word, &ends);
    Sleep(50);
    out += &format!("Danach: {}\n", told());
    let things = [CreateEventW(0, 1, 0, 0), CreateSemaphoreW(0, 0, 5, 0), CreateMutexW(0, 0, 0)];
    (0..3).for_each(|i| THINGS[i].store(things[i] as usize, SeqCst));
    InitializeCriticalSection(&raw mut SECTION);
    let back = work(returns as *const (), ' ', &one);
    SubmitThreadpoolWork(back);
    WaitForThreadpoolWorkCallbacks(back, 0);
    CloseThreadpoolWork(back);
    out += &format!("Zurückgegeben: {} {} {:?} {} {}\n", told(), WaitForSingleObject(things[0], 5000), [5000, 5000, 0].map(|time| WaitForSingleObject(things[1], time)),
        WaitForSingleObject(things[2], 5000), TryEnterCriticalSection(&raw mut SECTION));
    ResetEvent(gate);
    let alone = work(apart as *const (), ' ', &one);
    SubmitThreadpoolWork(alone);
    WaitForThreadpoolWorkCallbacks(alone, 0);
    out += &format!("Losgelöst: {}", told());
    SetEvent(gate);
    begun();
    CloseThreadpoolWork(alone);
    out += &format!(" {}\n", told());
    for environment in [&raw const one, core::ptr::null()] {
        let work = CreateThreadpoolWork(long as *const () as usize as Word, 0, environment);
        SubmitThreadpoolWork(work);
        WaitForThreadpoolWorkCallbacks(work, 0);
        CloseThreadpoolWork(work);
    }
    out += &format!("Darf lange dauern: {}\n", told());
    CloseThreadpool(pool);

    // Eine Uhr, deren Aufruf länger dauert als ihr Takt, wartet nicht auf ihn.
    MOST.store(0, SeqCst);
    let timer = CreateThreadpoolTimer(slow as *const () as usize as Word, 0, core::ptr::null());
    SetThreadpoolTimer(timer, &0, 10, 0);
    Sleep(150);
    SetThreadpoolTimer(timer, core::ptr::null(), 0, 0);
    WaitForThreadpoolTimerCallbacks(timer, 1);
    CloseThreadpoolTimer(timer);
    out += &format!("Mehrere zugleich: {} {}\n", MOST.load(SeqCst) > 1, BUSY.load(SeqCst));

    // Auf Objekte warten
    let event = CreateEventW(0, 0, 0, 0);
    let wait = CreateThreadpoolWait(waited as *const () as usize as Word, 'w' as Word, core::ptr::null());
    let set = [SetThreadpoolWaitEx(wait, event, core::ptr::null(), 0), SetThreadpoolWaitEx(wait, 0, core::ptr::null(), 0), SetThreadpoolWaitEx(wait, 0, core::ptr::null(), 0)];
    SetEvent(event);
    WaitForThreadpoolWaitCallbacks(wait, 0);
    let kept = WaitForSingleObject(event, 0);
    let mut again = Vec::new();
    for time in [-600_000_000, -10_000] {
        if time < -10_000 {
            SetEvent(event);
        }
        SetThreadpoolWait(wait, event, &time);
        for _ in 0..500 {
            if LENGTH.load(SeqCst) >= 2 { break }
            Sleep(5);
        }
        WaitForThreadpoolWaitCallbacks(wait, 0);
        again.push(told());
    }
    out += &format!("Objekt: {set:?} {kept} {again:?} {}\n", SetThreadpoolWaitEx(wait, 0, core::ptr::null(), 0));
    CloseThreadpoolWait(wait);
    // Viele zugleich, mehr als in ein einziges Warten passen
    let events: Vec<Word> = (0..150).map(|_| CreateEventW(0, 0, 0, 0)).collect();
    let waits: Vec<Word> = events.iter().map(|&event| {
        let wait = CreateThreadpoolWait(waited as *const () as usize as Word, 'v' as Word, core::ptr::null());
        SetThreadpoolWait(wait, event, core::ptr::null());
        wait
    }).collect();
    events.iter().for_each(|&event| { SetEvent(event); });
    for _ in 0..1000 {
        if LENGTH.load(SeqCst) >= 300 { break }
        Sleep(5);
    }
    for (wait, event) in waits.into_iter().zip(events) {
        WaitForThreadpoolWaitCallbacks(wait, 0);
        CloseThreadpoolWait(wait);
        CloseHandle(event);
    }
    out += &format!("Viele Objekte: {}\n", LENGTH.swap(0, SeqCst));

    // Lesen und Schreiben im Hintergrund
    let mut path = [0; 300];
    let length = GetTempPathW(260, path.as_mut_ptr()) as usize;
    for (to, unit) in path[length..].iter_mut().zip("nyu-vorrat.txt".encode_utf16()) {
        *to = unit;
    }
    // Lesen und Schreiben, neu, verschwindet am Ende, OVERLAPPED
    let file = CreateFileW(path.as_ptr(), 0xc000_0000, 0, 0, 2, 0x4400_0000, 0);
    let io = CreateThreadpoolIo(file, read as *const () as usize as Word, 'i' as Word, core::ptr::null());
    let mut bytes = [0; 16];
    for (at, write) in [(0, true), (2, false), (100, false)] {
        let mut overlapped = [0; 5];
        *overlapped.as_mut_ptr().add(2).cast::<u32>() = at;
        StartThreadpoolIo(io);
        SetLastError(0);
        let done = if write { WriteFile(file, b"Vorrat".as_ptr(), 6, core::ptr::null_mut(), &mut overlapped) } else { ReadFile(file, bytes.as_mut_ptr(), 16, core::ptr::null_mut(), &mut overlapped) };
        let error = GetLastError();
        if done == 0 && error != 997 {
            CancelThreadpoolIo(io);
        }
        WaitForThreadpoolIoCallbacks(io, 0);
        out += &format!("Datei {at}: {} {:x} {}\n", told(), THINGS[3].swap(0, SeqCst), THINGS[4].swap(0, SeqCst) == &raw const overlapped as usize);
    }
    out += &format!("Gelesen: {}\n", String::from_utf8_lossy(&bytes[..4]));
    CloseThreadpoolIo(io);
    SetLastError(0);
    let twice = CreateThreadpoolIo(Word::MAX, read as *const () as usize as Word, 0, core::ptr::null());
    out += &format!("Keine Datei: {twice} {}\n", GetLastError());
    CloseHandle(file);
    out
}
