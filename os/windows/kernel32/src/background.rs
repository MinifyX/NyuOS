// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufträge im Hintergrund an Dateien, Pipes und Anschlüssen: Der Kernel meldet das Ergebnis im OVERLAPPED, am Ereignis,
//! am Port oder mit einem Rückruf.
//!
//! Dateien sind dabei immer sofort fertig, gemeldet wird trotzdem auf jedem dieser Wege. Auf das Handle selbst zu warten
//! geht nur bei Pipes.
use crate::{file::Overlapped, *};
use client::Mutex;
use core::{ptr::null, sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed}};
use nt::{access::*, net::*, CURRENT_PROCESS, CURRENT_THREAD};

/// ERROR_IO_PENDING
pub const RUNNING: u32 = 997;
/// Als Stelle: da, wo die Datei gerade steht. Im Hintergrund weiß das niemand, dann lehnt der Kernel ab.
const HERE: u64 = -2i64 as u64;
/// Im Ereignis: nichts an den Port
const QUIET: u64 = 1;

/// `None`: So geöffnet, dass jeder Auftrag gleich erledigt wird. Das ist dann ein gewöhnlicher Aufruf.
unsafe fn order(file: u64, request: SocketRequest) -> Option<(Status, u32)> {
    let mut count = 0;
    match NyuStartRequest(file, &request, &mut count) {
        Status::OBJECT_TYPE_MISMATCH => None,
        status => Some((status, count)),
    }
}
fn request(kind: u32, buffer: &SocketBuffer, overlapped: *mut Overlapped) -> SocketRequest {
    let count = (kind != REQUEST_ACCEPT).into();
    SocketRequest { kind, overlapped: overlapped as u64, buffers: &raw const *buffer as u64, count, ..SocketRequest::default() }
}

/// Stellt einen Auftrag und wartet nicht. `None` wie bei `order`
pub unsafe fn start(kind: u32, file: u64, data: u64, length: u32, count: *mut u32, overlapped: *mut Overlapped) -> Option<i32> {
    let buffer = SocketBuffer { length, data, ..SocketBuffer::default() };
    (*overlapped).status = Status::PENDING.0 as Word;
    let (status, bytes) = order(file, request(kind, &buffer, overlapped))?;
    if !count.is_null() {
        // Kam nur der Anfang einer Nachricht, steht die Länge allein im OVERLAPPED.
        count.write(if status == Status::BUFFER_OVERFLOW { 0 } else { bytes });
    }
    // Was gar nicht erst beginnt, lässt bei Windows PENDING stehen.
    if status.0 >= 0xc000_0000 {
        (*overlapped).status = Status::PENDING.0 as Word;
    }
    Some(if status == Status::PENDING { fail(RUNNING) } else { done(status) })
}
/// Für Aufrufe ohne OVERLAPPED an etwas, das für den Hintergrund geöffnet ist: ein eigenes, und darauf warten
pub unsafe fn complete(kind: u32, file: u64, data: u64, length: u32) -> Option<(Status, [u64; 2])> {
    let buffer = SocketBuffer { length, data, ..SocketBuffer::default() };
    let mut own = Overlapped { offset: [HERE as u32, (HERE >> 32) as u32], event: QUIET as Word, ..Overlapped::default() };
    let own = &raw mut own;
    let (status, bytes) = order(file, request(kind, &buffer, own))?;
    if status != Status::PENDING {
        return Some((status, [0, bytes.into()]));
    }
    // Solange noch PENDING drinsteht, schreibt der Kernel in dieses OVERLAPPED. Vorher darf es nicht verschwinden.
    while own.cast::<u32>().read_volatile() == Status::PENDING.0 {
        NyuWaitRequest(own.cast(), null());
    }
    Some((Status(own.cast::<u32>().read_volatile()), [0, (*own).count.into()]))
}
/// Was `send` noch unterwegs hat. Bis zum Ergebnis liest und schreibt der Kernel darin.
struct Sent(*mut (Overlapped, Vec<u8>));
unsafe impl Send for Sent {}
static SENT: Mutex<Vec<Sent>> = Mutex::new(Vec::new());
/// Schreibt eine Kopie und wartet nicht. Vom Ergebnis erfährt nur, wer gleich scheitert. `None` wie bei `order`
pub unsafe fn send(file: u64, data: &[u8]) -> Option<i32> {
    let own = Overlapped { offset: [HERE as u32, (HERE >> 32) as u32], event: QUIET as Word, ..Overlapped::default() };
    let new = alloc::boxed::Box::into_raw(alloc::boxed::Box::new((own, data.to_vec())));
    let status = |sent: *mut (Overlapped, Vec<u8>)| (&raw const (*sent).0).cast::<u32>().read_volatile();
    let result = start(REQUEST_SEND, file, (*new).1.as_ptr() as u64, data.len() as u32, core::ptr::null_mut(), &raw mut (*new).0);
    let is_running = result == Some(0) && client::last_error() == RUNNING;
    let mut sent = SENT.lock();
    sent.retain(|one| {
        let is_done = status(one.0) != Status::PENDING.0;
        if is_done {
            drop(alloc::boxed::Box::from_raw(one.0));
        }
        !is_done
    });
    if is_running {
        sent.push(Sent(new));
        return Some(1);
    }
    drop(alloc::boxed::Box::from_raw(new));
    result
}

/// Wer nach dem Ergebnis aufgerufen werden will, und in welchem Thread. `id` steht im Port, gezählt wird ab 1.
struct Callback {
    id: u64,
    routine: u64,
    thread: u64,
    owner: u32,
    overlapped: *mut Overlapped,
}
unsafe impl Send for Callback {}
impl Callback {
    unsafe fn deliver(self, status: Status, count: u64) {
        // Gibt es den Thread nicht mehr, will es auch niemand mehr wissen.
        NtQueueApcThread(self.thread, self.routine, error_of(status).into(), count, self.overlapped as u64);
        NtClose(self.thread);
    }
}
static WAITING: Mutex<Vec<Callback>> = Mutex::new(Vec::new());
static LAST: AtomicU64 = AtomicU64::new(0);
/// So viele stehen in `WAITING`.
static COUNT: AtomicUsize = AtomicUsize::new(0);

unsafe fn take(which: impl Fn(&Callback) -> bool) -> Option<Callback> {
    let mut waiting = WAITING.lock();
    let at = waiting.iter().position(which)?;
    COUNT.fetch_sub(1, Relaxed);
    Some(waiting.remove(at))
}
/// Vor jedem unterbrechbaren Warten: Was für diesen Thread schon fertig ist, darf nicht erst mit `deliver` ankommen.
pub unsafe fn collect() {
    if COUNT.load(Relaxed) == 0 {
        return;
    }
    let own = process::GetCurrentThreadId();
    let is_done = |callback: &Callback| callback.owner == own && callback.overlapped.cast::<u32>().read_volatile() != Status::PENDING.0;
    while let Some(callback) = take(is_done) {
        let result = callback.overlapped.read();
        callback.deliver(Status(result.status as u32), result.count.into());
    }
}
/// Hier kommen die Ergebnisse an, die einen Rückruf brauchen. 0 = noch keiner
static PORT: Mutex<u64> = Mutex::new(0);

unsafe fn callbacks() -> Result<u64, Status> {
    let check = |status: Status| if status == Status::SUCCESS { Ok(()) } else { Err(status) };
    let mut port = PORT.lock();
    if *port == 0 {
        let (mut new, mut thread) = (0, 0);
        check(NtCreateIoCompletion(&mut new, IO_COMPLETION_ALL, 0, 0))?;
        if let Err(status) = check(NtCreateThreadEx(&mut thread, THREAD_ALL, 0, CURRENT_PROCESS, deliver, new, 0, 0, 0, 0, 0)) {
            NtClose(new);
            return Err(status);
        }
        NtClose(thread);
        *port = new;
    }
    Ok(*port)
}
extern "system" fn deliver(port: Word) -> ! {
    let port = client::sign(port);
    loop {
        let (mut key, mut overlapped, mut result) = (0, 0, [0; 2]);
        unsafe {
            if NtRemoveIoCompletion(port, &mut key, &mut overlapped, &mut result, null()) != Status::SUCCESS || key == 0 {
                continue;
            }
            if let Some(callback) = take(|callback| callback.id == key) {
                callback.deliver(Status(result[0] as u32), result[1]);
            }
        }
    }
}
fn error_of(status: Status) -> u32 {
    if status == Status::SUCCESS { 0 } else { unsafe { RtlNtStatusToDosError(status) } }
}

unsafe fn extended(kind: u32, file: u64, data: u64, length: u32, overlapped: *mut Overlapped, routine: u64) -> i32 {
    if overlapped.is_null() || routine == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let (port, mut thread) = match callbacks() {
        Ok(port) => (port, 0),
        Err(status) => return done(status),
    };
    if failed(NtDuplicateObject(CURRENT_PROCESS, CURRENT_THREAD, CURRENT_PROCESS, &mut thread, THREAD_ALL, 0, 0)) {
        return 0;
    }
    let buffer = SocketBuffer { length, data, ..SocketBuffer::default() };
    let id = LAST.fetch_add(1, Relaxed) + 1;
    // Nur ein laufender Auftrag darf wie einer aussehen, sonst hielte `collect` ihn für fertig.
    (*overlapped).status = Status::PENDING.0 as Word;
    WAITING.lock().push(Callback { id, routine, thread, owner: process::GetCurrentThreadId(), overlapped });
    COUNT.fetch_add(1, Relaxed);
    // Das Ereignis im OVERLAPPED gehört hier dem Programm, mit eigenem Port sieht der Kernel nicht hinein.
    let order = order(file, SocketRequest { port, key: id, ..request(kind, &buffer, overlapped) });
    let status = match order {
        Some((status, _)) if status.0 < 0xc000_0000 => {
            set_last_error(if status == Status::BUFFER_OVERFLOW { error_of(status) } else { 0 });
            return 1;
        }
        Some((status, _)) => status,
        None => {
            let (mut result, offset) = ([0; 2], &raw const (*overlapped).offset);
            let status = if kind == REQUEST_RECEIVE {
                NtReadFile(file, 0, 0, 0, &mut result, data as *mut u8, length, offset.cast(), 0)
            } else {
                NtWriteFile(file, 0, 0, 0, &mut result, data as *const u8, length, offset as u64, 0)
            };
            (*overlapped).status = status.0 as Word;
            (*overlapped).count = result[1] as Word;
            if status.0 < 0xc000_0000 {
                if let Some(callback) = take(|callback| callback.id == id) {
                    callback.deliver(status, result[1]);
                }
                set_last_error(0);
                return 1;
            }
            status
        }
    };
    if take(|callback| callback.id == id).is_some() {
        NtClose(thread);
    }
    done(status)
}
#[bridge::export]
pub unsafe extern "system" fn ReadFileEx(file: u64, buffer: *mut u8, length: u32, overlapped: *mut Overlapped, routine: u64) -> i32 {
    extended(REQUEST_RECEIVE, file, buffer as u64, length, overlapped, routine)
}
#[bridge::export]
pub unsafe extern "system" fn WriteFileEx(file: u64, buffer: *const u8, length: u32, overlapped: *mut Overlapped, routine: u64) -> i32 {
    extended(REQUEST_SEND, file, buffer as u64, length, overlapped, routine)
}

/// Meldet jedes fertige Ergebnis dieser Datei an `routine`, in einem eigenen Thread. Das geht nur einmal je Datei.
#[bridge::export]
pub unsafe extern "system" fn BindIoCompletionCallback(file: u64, routine: u64, _flags: u32) -> i32 {
    if routine == 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let port = match bound_port() {
        Ok(port) => port,
        Err(status) => return done(status),
    };
    // Das Handle gehört dem Port, solange es die Datei gibt.
    (sync::CreateIoCompletionPort(file, port, routine, 0) != 0).into()
}
static BOUND: Mutex<u64> = Mutex::new(0);
unsafe fn bound_port() -> Result<u64, Status> {
    let mut port = BOUND.lock();
    if *port == 0 {
        let (mut new, mut thread) = (0, 0);
        match NtCreateIoCompletion(&mut new, IO_COMPLETION_ALL, 0, 0) {
            Status::SUCCESS => {}
            status => return Err(status),
        }
        let status = NtCreateThreadEx(&mut thread, THREAD_ALL, 0, CURRENT_PROCESS, answer, new, 0, 0, 0, 0, 0);
        if status != Status::SUCCESS {
            NtClose(new);
            return Err(status);
        }
        NtClose(thread);
        *port = new;
    }
    Ok(*port)
}
extern "system" fn answer(port: Word) -> ! {
    let port = client::sign(port);
    loop {
        let (mut routine, mut overlapped, mut result) = (0, 0, [0; 2]);
        unsafe {
            if NtRemoveIoCompletion(port, &mut routine, &mut overlapped, &mut result, null()) == Status::SUCCESS && routine != 0 {
                core::mem::transmute::<Word, unsafe extern "system" fn(u32, u32, Word)>(routine as Word)(error_of(Status(result[0] as u32)),
                    result[1] as u32, overlapped as Word);
            }
        }
    }
}
