// SPDX-License-Identifier: GPL-2.0-or-later
//! Meldungen, wenn sich in einem Ordner etwas ändert.
//!
//! Der Kernel sammelt die Änderungen, ein einziger Thread im Hintergrund wartet darauf und erledigt damit die offenen
//! Aufträge. Alles geschieht unter einer Sperre: Ist ein Auftrag abgebrochen, fasst niemand mehr seine Puffer an.
use crate::{file::Overlapped, *};
use alloc::collections::VecDeque;
use client::Mutex;
use core::{ptr::null_mut, sync::atomic::{AtomicBool, AtomicU32, Ordering::{Acquire, Relaxed, Release}}};
use nt::{access::*, *};

struct Request {
    buffer: *mut u8,
    length: u32,
    overlapped: *mut Overlapped,
    /// Läuft danach in dem Thread, der den Auftrag gab
    routine: u64,
    thread: u32,
}
struct Folder {
    directory: u64,
    watch: u64,
    requests: VecDeque<Request>,
}
/// Wohin ein Ordner seine Meldungen schickt
#[derive(Clone, Copy)]
struct Outlet {
    directory: u64,
    /// Eigenes Handle, das Programm darf seines schließen.
    port: u64,
    key: u64,
}
struct State {
    folders: Vec<Folder>,
    outlets: Vec<Outlet>,
    /// Schließt nur der Hintergrundthread, denn er könnte gerade darauf warten.
    closing: Vec<u64>,
    /// Weckt ihn, 0 = es gibt ihn noch nicht.
    wake: u64,
}
unsafe impl Send for State {}
static STATE: Mutex<State> = Mutex::new(State { folders: Vec::new(), outlets: Vec::new(), closing: Vec::new(), wake: 0 });
/// Damit `CloseHandle` meist nicht nachsehen muss
static USED: AtomicBool = AtomicBool::new(false);
/// Der Thread wartet auf jeden Ordner und auf `wake`, mehr als 64 Objekte nimmt der Kernel nicht.
const MAX_FOLDERS: usize = 63;

/// Trägt das Ergebnis ein und sagt Bescheid. Danach gehört alles wieder dem Programm.
unsafe fn finish(request: &Request, outlet: Option<Outlet>, status: Status, used: u32) {
    let overlapped = request.overlapped;
    let event = client::sign((*overlapped).event & !1);
    // Das unterste Bit heißt: nur das Ereignis, nichts an den Port.
    let outlet = outlet.filter(|_| (*overlapped).event & 1 == 0);
    (*overlapped).count = used.into();
    let place = overlapped.cast::<u32>();
    (*place.cast::<AtomicU32>()).store(status.0, Release);
    if request.routine != 0 {
        // Das Ereignis darf das Programm dann für sich benutzen.
        let error = if status == Status::SUCCESS { 0 } else { RtlNtStatusToDosError(status) };
        NyuQueueAlert(request.thread, request.routine, error.into(), used.into(), overlapped as u64);
    } else if event != 0 {
        NtSetEvent(event, null_mut());
    }
    RtlWakeAddressAll(place.cast());
    if let Some(Outlet { port, key, .. }) = outlet {
        NtSetIoCompletion(port, key, overlapped as u64, status, used.into());
    }
}
impl Folder {
    /// Erledigt, wofür es schon Änderungen gibt.
    unsafe fn serve(&mut self, outlet: Option<Outlet>) {
        while let Some(request) = self.requests.front() {
            let mut used = 0;
            let status = NyuReadWatch(self.watch, request.buffer, request.length, &mut used);
            if status == Status::PENDING {
                return;
            }
            let request = self.requests.pop_front();
            request.iter().for_each(|request| finish(request, outlet, status, used));
        }
    }
    unsafe fn cancel(&mut self, outlet: Option<Outlet>, status: Status, which: impl Fn(&Request) -> bool) -> bool {
        let before = self.requests.len();
        self.requests.retain(|request| {
            let gone = which(request);
            if gone {
                finish(request, outlet, status, 0);
            }
            !gone
        });
        self.requests.len() != before
    }
}
#[bridge::callback]
unsafe extern "system" fn serve(_: u64) -> u32 {
    loop {
        let (mut handles, mut count) = ([0; MAX_FOLDERS + 1], 1);
        {
            let mut state = STATE.lock();
            state.closing.drain(..).for_each(|watch| { NtClose(watch); });
            NtResetEvent(state.wake, null_mut());
            handles[0] = state.wake;
            let State { folders, outlets, .. } = &mut *state;
            for folder in folders {
                folder.serve(find(outlets, folder.directory));
                if !folder.requests.is_empty() {
                    handles[count] = folder.watch;
                    count += 1;
                }
            }
        }
        NtWaitForMultipleObjects(count as u32, handles.as_ptr(), 1, 0, core::ptr::null());
    }
}
fn find(outlets: &[Outlet], directory: u64) -> Option<Outlet> {
    outlets.iter().find(|outlet| outlet.directory == directory).copied()
}
impl State {
    unsafe fn wake(&mut self) -> Result<(), Status> {
        if self.wake == 0 {
            let mut event = 0;
            let status = NtCreateEvent(&mut event, EVENT_ALL, 0, 0, 0);
            if status != Status::SUCCESS {
                return Err(status);
            }
            self.wake = event;
            let (mut thread, mut ids) = (0, [0; 2]);
            let status = RtlCreateUserThread(CURRENT_PROCESS, 0, 0, 0, 0, 0, serve as *const () as u64, 0, &mut thread, &mut ids);
            if status != Status::SUCCESS {
                NtClose(core::mem::take(&mut self.wake));
                return Err(status);
            }
            NtClose(thread);
        }
        NtSetEvent(self.wake, null_mut());
        Ok(())
    }
    /// Filter und Unterordner legt der erste Auftrag fest, solange das Handle offen ist. So macht es auch Windows.
    unsafe fn add(&mut self, directory: u64, filter: u32, flags: u32, request: Request) -> Result<(), Status> {
        if request.routine != 0 && find(&self.outlets, directory).is_some() {
            return Err(Status::INVALID_PARAMETER); // Rückruf oder Port, nicht beides
        }
        let at = match self.folders.iter().position(|folder| folder.directory == directory) {
            Some(at) => at,
            None if self.folders.len() >= MAX_FOLDERS => return Err(Status::INSUFFICIENT_RESOURCES),
            None => {
                let mut watch = 0;
                let status = NyuWatchDirectory(&mut watch, directory, filter, flags | WATCH_NAMES);
                if status != Status::SUCCESS {
                    return Err(status);
                }
                self.folders.push(Folder { directory, watch, requests: VecDeque::new() });
                self.folders.len() - 1
            }
        };
        USED.store(true, Release);
        self.wake()?;
        self.folders[at].requests.push_back(request);
        Ok(())
    }
}

/// Nach dem Binden an einen Port: Ist es ein Ordner, meldet er sich von jetzt an dort. Bei allem anderen macht es der Kernel.
pub unsafe fn bind(file: u64, port: u64, key: u64) -> Status {
    if !file::is_folder(file) {
        return Status::SUCCESS;
    }
    let mut own = 0;
    let status = NtDuplicateObject(CURRENT_PROCESS, port, CURRENT_PROCESS, &mut own, IO_COMPLETION_ALL, 0, 0);
    if status == Status::SUCCESS {
        STATE.lock().outlets.push(Outlet { directory: file, port: own, key });
        USED.store(true, Release);
    }
    status
}
/// Vor dem Schließen eines Handles: Offene Aufträge dazu enden als abgebrochen.
pub unsafe fn forget(directory: u64) {
    if !USED.load(Acquire) {
        return;
    }
    let mut state = STATE.lock();
    let outlet = state.outlets.iter().position(|outlet| outlet.directory == directory).map(|at| state.outlets.swap_remove(at));
    end(&mut state, directory, outlet);
    if let Some(outlet) = outlet {
        NtClose(outlet.port);
    }
}
unsafe fn end(state: &mut State, directory: u64, outlet: Option<Outlet>) {
    let Some(at) = state.folders.iter().position(|folder| folder.directory == directory) else { return };
    let mut folder = state.folders.swap_remove(at);
    folder.cancel(outlet, if outlet.is_some() { Status::NOTIFY_CLEANUP } else { Status::CANCELLED }, |_| true);
    state.closing.push(folder.watch);
    let _ = state.wake();
}

#[bridge::export]
pub unsafe extern "system" fn ReadDirectoryChangesW(directory: u64, buffer: *mut u8, length: u32, tree: i32, filter: u32,
    used: *mut u32, overlapped: *mut Overlapped, routine: u64) -> i32 {
    // Alles, was es zu beobachten gibt: Namen, Merkmale, Größe, Zeiten, Rechte und Datenströme
    if filter == 0 || filter & !0xfff != 0 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    let mut own = Overlapped::default();
    let waits = overlapped.is_null();
    let overlapped = if waits { &raw mut own } else { overlapped };
    let event = client::sign((*overlapped).event & !1);
    if event != 0 && routine == 0 {
        NtResetEvent(event, null_mut());
    }
    (*overlapped).status = Status::PENDING.0 as Word;
    let request = Request { buffer, length, overlapped, routine: if waits { 0 } else { routine }, thread: process::GetCurrentThreadId() };
    if let Err(status) = STATE.lock().add(directory, filter, if tree != 0 { WATCH_TREE } else { 0 }, request) {
        (*overlapped).status = status.0 as Word;
        return done(status);
    }
    if !waits {
        return 1;
    }
    result(directory, overlapped, used, true)
}
/// Ergebnis eines Auftrags. `wait` wartet, bis er fertig ist.
pub unsafe fn result(file: u64, overlapped: *const Overlapped, used: *mut u32, wait: bool) -> i32 {
    let status = &*overlapped.cast::<AtomicU32>();
    while status.load(Acquire) == Status::PENDING.0 {
        if !wait {
            return fail(996); // ERROR_IO_INCOMPLETE
        }
        // Wie Windows: Gibt es ein Ereignis, zählt nur das, einmal, und danach gilt, was dasteht.
        let (given, event) = ((*overlapped).event != 0, client::sign((*overlapped).event & !1));
        // Aufträge an Anschlüsse und Pipes erledigt der Kernel, der weckt niemanden an einer Adresse.
        if !given && NyuBindSocket(file, 0, 0, 0) == Status::SUCCESS {
            NyuWaitRequest(overlapped.cast(), core::ptr::null());
            continue;
        }
        match NtWaitForSingleObject(if given { event } else { file }, 0, core::ptr::null()) {
            // Auf einen Ordner wartet man bei uns nicht.
            Status::OBJECT_TYPE_MISMATCH if !given => {
                RtlWaitOnAddress(overlapped.cast(), (&raw const *&Status::PENDING.0).cast(), 4, core::ptr::null());
            }
            status if failed(status) => return 0,
            _ => break,
        }
    }
    report(overlapped, used)
}
/// Was gerade dasteht, auch `PENDING`
pub unsafe fn report(overlapped: *const Overlapped, used: *mut u32) -> i32 {
    let status = (*overlapped.cast::<AtomicU32>()).load(Acquire);
    if !used.is_null() {
        used.write((*overlapped).count as u32);
    }
    if status == Status::PENDING.0 {
        set_last_error(997); // ERROR_IO_PENDING
        return 1;
    }
    done(Status(status))
}

unsafe fn cancel(file: u64, which: impl Fn(&Request) -> bool) -> bool {
    if !USED.load(Relaxed) {
        return false;
    }
    let mut state = STATE.lock();
    let outlet = find(&state.outlets, file);
    state.folders.iter_mut().find(|folder| folder.directory == file).is_some_and(|folder| folder.cancel(outlet, Status::CANCELLED, which))
}
/// Bricht ab, was dieser Thread mit der Datei vorhat. Aufträge an Pipes und Anschlüsse kennt nur der Kernel.
#[bridge::export]
pub unsafe extern "system" fn CancelIo(file: u64) -> i32 {
    let own = process::GetCurrentThreadId();
    if !cancel(file, |request| request.thread == own) {
        NyuCancelRequest(file, 0, 1);
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn CancelIoEx(file: u64, overlapped: *const Overlapped) -> i32 {
    let found = cancel(file, |request| overlapped.is_null() || core::ptr::eq(request.overlapped, overlapped));
    if found || NyuCancelRequest(file, overlapped as u64, 0) == Status::SUCCESS { 1 } else { fail(1168) } // ERROR_NOT_FOUND
}
/// Ends what another thread is waiting for without `OVERLAPPED`. Only pipes can be called off: Files are always done right away, and a line from
/// the console stays with whoever asked for it.
#[bridge::export]
pub unsafe extern "system" fn CancelSynchronousIo(thread: u64) -> i32 {
    match NyuCancelRequest(thread, 0, nt::net::CANCEL_THREAD) {
        Status::NOT_FOUND => fail(1168), // ERROR_NOT_FOUND
        status => done(status),
    }
}

// ---- Der einfache Weg: ein Handle, das sich meldet, wenn irgendetwas anders ist ----

unsafe fn first(name: &[u16], tree: i32, filter: u32) -> u64 {
    let directory = match file::open(name, FILE_READ_DATA, 7, FILE_OPEN, FILE_DIRECTORY_FILE) {
        Ok(directory) => directory,
        Err(status) => {
            done(status);
            return INVALID_HANDLE;
        }
    };
    let mut watch = 0;
    let status = NyuWatchDirectory(&mut watch, directory, filter, if tree != 0 { WATCH_TREE } else { 0 });
    NtClose(directory);
    if failed(status) { INVALID_HANDLE } else { watch }
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstChangeNotificationW(name: *const u16, tree: i32, filter: u32) -> u64 {
    first(text::slice(name), tree, filter)
}
#[bridge::export]
pub unsafe extern "system" fn FindFirstChangeNotificationA(name: *const u8, tree: i32, filter: u32) -> u64 {
    first(&wide(name), tree, filter)
}
#[bridge::export]
pub unsafe extern "system" fn FindNextChangeNotification(watch: u64) -> i32 {
    done(NyuReadWatch(watch, null_mut(), 0, &mut 0))
}
#[bridge::export]
pub unsafe extern "system" fn FindCloseChangeNotification(watch: u64) -> i32 {
    done(NtClose(watch))
}
