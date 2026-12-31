// SPDX-License-Identifier: GPL-2.0-or-later
//! Arbeit, die nebenher laufen soll: gleich, nach einer Zeit, sobald ein Objekt meldet oder eine Datei fertig ist. Die Threads dafür hat `crew`.
use crate::{crew::*, *};
use alloc::{collections::BTreeMap, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering::*};

/// Was das Programm mit TP_CALLBACK_ENVIRON verlangt. Die Funktionen dafür stehen nur in den Kopfdateien von Windows.
#[repr(C)]
pub struct Environment {
    version: u32,
    pool: *const Owned,
    group: *const Group,
    cancelled: usize,
    library: usize,
    activation: usize,
    finished: usize,
    flags: u32,
    /// Ab hier erst mit Fassung 3
    priority: u32,
}
pub struct Settings {
    pub crew: Arc<Owned>,
    group: Option<Arc<Group>>,
    cancelled: usize,
    finished: usize,
    pub library: u64,
    /// 0 geht vor, 1 ist gewöhnlich.
    pub priority: usize,
}
unsafe fn shared<T>(raw: *const T) -> Option<Arc<T>> {
    (!raw.is_null()).then(|| {
        Arc::increment_strong_count(raw);
        Arc::from_raw(raw)
    })
}
impl Settings {
    unsafe fn read(environment: *const Environment) -> Settings {
        let Some(own) = environment.as_ref() else {
            return Settings { crew: common(), group: None, cancelled: 0, finished: 0, library: 0, priority: 1 };
        };
        let priority = if own.version >= 3 { own.priority.min(2) as usize } else { 1 };
        Settings { crew: shared(own.pool).unwrap_or_else(common), group: shared(own.group), cancelled: own.cancelled, finished: own.finished,
            library: own.library as u64, priority }
    }
}

/// Wie das Programm aufgerufen werden will
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Work,
    /// Nur einmal, ohne dass das Programm ein Objekt dafür hat
    Simple,
    /// Wie ein Thread, siehe `QueueUserWorkItem`
    Plain,
    Timer,
    Wait,
    File,
}
/// Hinter `PTP_WORK`, `PTP_TIMER`, `PTP_WAIT` und `PTP_IO`
pub struct Later {
    kind: Kind,
    callback: usize,
    context: u64,
    pub settings: Settings,
    /// Der aktuelle Auftrag, wer wartet, vergleicht ihn mit seinem
    pub plan: Mutex<Option<Arc<Plan>>>,
    /// Laufende Aufrufe und solche, die noch anstehen
    pub open: AtomicU32,
    /// Das Programm hat es geschlossen.
    closed: AtomicBool,
    /// Siehe `end`
    ended: AtomicBool,
    /// Nur bei Dateien, siehe `FILES`
    number: u64,
}
/// Gehört zu einem laufenden Aufruf.
#[derive(Default)]
pub struct Instance {
    item: Option<Arc<Later>>,
    /// Niemand wartet mehr auf ihn.
    apart: bool,
    library: u64,
    event: u64,
    mutex: u64,
    semaphore: (u64, u32),
    section: usize,
}
/// Wird zusammen aufgeräumt.
pub struct Group(Mutex<Vec<Arc<Later>>>);
impl Group {
    fn remove(&self, item: &Later) {
        let gone = {
            let mut members = self.0.lock();
            members.iter().position(|member| core::ptr::eq(&**member, item)).map(|at| members.swap_remove(at))
        };
        drop(gone);
    }
}

impl Later {
    unsafe fn new(kind: Kind, callback: usize, context: u64, environment: *const Environment) -> Option<Arc<Later>> {
        static LAST: Mutex<u64> = Mutex::new(0);
        if callback == 0 {
            fail(ERROR_INVALID_PARAMETER);
            return None;
        }
        let number = if kind == Kind::File {
            let mut last = LAST.lock();
            *last += 1;
            *last
        } else { 0 };
        let item = Arc::new(Later { kind, callback, context, settings: Settings::read(environment), plan: Mutex::new(None), open: AtomicU32::new(0),
            closed: AtomicBool::new(matches!(kind, Kind::Simple | Kind::Plain)), ended: AtomicBool::new(false), number });
        if let Some(group) = &item.settings.group {
            group.0.lock().push(item.clone());
        }
        Some(item)
    }
    unsafe fn submit(self: &Arc<Self>) {
        self.open.fetch_add(1, AcqRel);
        self.settings.crew.0.push(self.clone(), Extra::None);
    }
    /// So viele Aufrufe sind vorbei oder kommen nicht mehr.
    unsafe fn finish(&self, count: u32) {
        if count != 0 && self.open.fetch_sub(count, AcqRel) == count {
            RtlWakeAddressAll(self.open.as_ptr().cast());
            self.tidy();
        }
    }
    /// Ist es geschlossen und steht nichts mehr an, kennt es auch sonst niemand mehr.
    unsafe fn tidy(&self) {
        if self.closed.load(Acquire) && self.open.load(Acquire) == 0 {
            if let Some(group) = &self.settings.group {
                group.remove(self);
            }
            if self.kind == Kind::File {
                let gone = FILES.lock().remove(&self.number);
                drop(gone);
            }
            self.end(&mut Instance::default());
        }
    }
    /// Sagt dem Programm, dass es das Objekt nicht mehr gibt: einmal und nicht nach jedem Aufruf. Auch, wenn es nie lief.
    unsafe fn end(&self, instance: *mut Instance) {
        if self.settings.finished != 0 && !self.ended.swap(true, AcqRel) {
            core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word)>(self.settings.finished)(instance, self.context as Word);
        }
    }
    /// `cancel` streicht, was noch nicht begonnen hat.
    unsafe fn wait(self: &Arc<Self>, cancel: bool) {
        if cancel {
            plan(Arc::as_ptr(self), None);
            self.finish(self.settings.crew.0.remove(self));
        }
        loop {
            let open = self.open.load(Acquire);
            if open == 0 {
                return;
            }
            RtlWaitOnAddress(self.open.as_ptr().cast(), (&raw const open).cast(), 4, core::ptr::null());
        }
    }
    /// Gibt zurück, was `CreateThreadpool…` dem Programm gab. Was schon ansteht, kommt noch.
    unsafe fn close(this: *const Later) {
        plan(this, None);
        if !(*this).closed.swap(true, AcqRel) {
            (*this).tidy();
            drop(Arc::from_raw(this));
        }
    }
}
/// Führt einen Auftrag aus, in einem Thread aus dem Vorrat.
pub unsafe fn run(job: Job) {
    let item = job.item.clone();
    let (context, own) = (item.context as Word, Arc::as_ptr(&item));
    let mut instance = Instance { item: Some(item.clone()), ..Instance::default() };
    let to = &raw mut instance;
    match (item.kind, &job.extra) {
        (Kind::Plain, _) => {
            core::mem::transmute::<usize, unsafe extern "system" fn(Word) -> u32>(item.callback)(context);
        }
        (Kind::Simple, _) => core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word)>(item.callback)(to, context),
        (Kind::Wait, Extra::Waited(_, result)) => {
            core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word, *const Later, u32)>(item.callback)(to, context, own, *result)
        }
        (Kind::File, &Extra::Done(overlapped, error, bytes)) => {
            core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word, Word, u32, Word, *const Later)>(item.callback)(
                to, context, overlapped as Word, error, bytes as Word, own)
        }
        _ => core::mem::transmute::<usize, unsafe extern "system" fn(*mut Instance, Word, *const Later)>(item.callback)(to, context, own),
    }
    // Wer nur einmal läuft, ist damit weg. Darauf wartet auch, wer seine Gruppe schließt.
    if item.kind == Kind::Simple {
        item.end(to);
    }
    // In dieser Reihenfolge räumt auch Windows auf.
    if instance.section != 0 {
        RtlLeaveCriticalSection(instance.section as *mut _);
    }
    if instance.mutex != 0 {
        sync::ReleaseMutex(instance.mutex);
    }
    if instance.semaphore.0 != 0 {
        sync::ReleaseSemaphore(instance.semaphore.0, instance.semaphore.1 as i32, core::ptr::null_mut());
    }
    if instance.event != 0 {
        sync::SetEvent(instance.event);
    }
    // Wer wiederholt auf ein Objekt wartet, fängt nach jedem Aufruf von vorn an.
    if let Extra::Waited(plan, _) = &job.extra {
        let current = item.plan.lock();
        if plan.handle != 0 && plan.period != 0 && current.as_ref().is_some_and(|current| Arc::ptr_eq(current, plan)) {
            watch(&item, plan, plan.period);
        }
    }
    drop(job);
    if !instance.apart {
        item.finish(1);
    }
    if instance.library != 0 {
        LdrUnloadDll(instance.library);
    }
}
/// Bis dahin gilt es als laufend, danach wartet niemand mehr darauf.
#[bridge::export]
pub unsafe extern "system" fn DisassociateCurrentThreadFromCallback(instance: *mut Instance) {
    if let Some(item) = (*instance).item.clone().filter(|_| !(*instance).apart) {
        (*instance).apart = true;
        item.finish(1);
    }
}
/// Bleibt daneben noch ein Thread für andere?
#[bridge::export]
pub unsafe extern "system" fn CallbackMayRunLong(instance: *mut Instance) -> i32 {
    (*instance).item.as_ref().is_some_and(|item| item.settings.crew.0.has_room()).into()
}
/// Die Bibliothek mit dem laufenden Auftrag soll erst danach gehen.
#[bridge::export]
pub unsafe extern "system" fn FreeLibraryWhenCallbackReturns(instance: *mut Instance, module: u64) {
    (*instance).library = module;
}
#[bridge::export]
pub unsafe extern "system" fn SetEventWhenCallbackReturns(instance: *mut Instance, event: u64) {
    (*instance).event = event;
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseMutexWhenCallbackReturns(instance: *mut Instance, mutex: u64) {
    (*instance).mutex = mutex;
}
#[bridge::export]
pub unsafe extern "system" fn ReleaseSemaphoreWhenCallbackReturns(instance: *mut Instance, semaphore: u64, count: u32) {
    (*instance).semaphore = (semaphore, count);
}
#[bridge::export]
pub unsafe extern "system" fn LeaveCriticalSectionWhenCallbackReturns(instance: *mut Instance, section: usize) {
    (*instance).section = section;
}
#[bridge::export]
pub unsafe extern "system" fn FreeLibraryAndExitThread(module: u64, code: u32) {
    LdrUnloadDll(module);
    RtlExitUserThread(Status(code));
}

// ---- Eigener Vorrat ----

#[bridge::export]
pub extern "system" fn CreateThreadpool(_reserved: u64) -> *const Owned {
    Arc::into_raw(Arc::new(Crew::new()))
}
/// Arbeitet noch etwas darin, endet er danach.
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpool(pool: *const Owned) {
    drop(Arc::from_raw(pool));
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolThreadMaximum(pool: *const Owned, most: u32) {
    (*pool).0.set_most(most);
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolThreadMinimum(pool: *const Owned, least: u32) -> i32 {
    (*pool).0.set_least(least).into()
}
/// Vorgemerkt und belegt, gilt für neue Threads.
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolStackInformation(pool: *const Owned, stack: *const [Word; 2]) -> i32 {
    (*pool).0.set_stack((*stack).map(|size| size as u64));
    1
}
#[bridge::export]
pub unsafe extern "system" fn QueryThreadpoolStackInformation(pool: *const Owned, stack: *mut [Word; 2]) -> i32 {
    stack.write((*pool).0.stack().map(|size| size as Word));
    1
}

// ---- Aufräumgruppen ----

#[bridge::export]
pub extern "system" fn CreateThreadpoolCleanupGroup() -> *const Group {
    Arc::into_raw(Arc::new(Group(Mutex::new(Vec::new()))))
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolCleanupGroup(group: *const Group) {
    drop(Arc::from_raw(group));
}
/// Wartet auf alle Aufrufe und schließt dann, was in der Gruppe ist. `cancel` streicht, was noch nicht begonnen hat.
/// Für jedes, das das Programm nicht selbst geschlossen hat, ruft es danach zurück, egal ob etwas zu streichen war.
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolCleanupGroupMembers(group: *const Group, cancel: i32, context: u64) {
    let members = core::mem::take(&mut *(*group).0.lock());
    for member in &members {
        plan(Arc::as_ptr(member), None);
        if cancel != 0 {
            member.finish(member.settings.crew.0.remove(member));
        }
    }
    for member in members {
        member.wait(false);
        if member.closed.load(Acquire) {
            continue;
        }
        if member.settings.cancelled != 0 {
            core::mem::transmute::<usize, unsafe extern "system" fn(Word, Word)>(member.settings.cancelled)(member.context as Word, context as Word);
        }
        Later::close(Arc::as_ptr(&member));
    }
}

// ---- Gleich ----

unsafe fn give(item: Option<Arc<Later>>) -> *const Later {
    item.map_or(core::ptr::null(), Arc::into_raw)
}
/// Leiht sich, was dem Programm gehört.
unsafe fn borrowed(this: *const Later) -> core::mem::ManuallyDrop<Arc<Later>> {
    core::mem::ManuallyDrop::new(Arc::from_raw(this))
}
#[bridge::export]
pub unsafe extern "system" fn CreateThreadpoolWork(callback: usize, context: u64, environment: *const Environment) -> *const Later {
    give(Later::new(Kind::Work, callback, context, environment))
}
#[bridge::export]
pub unsafe extern "system" fn SubmitThreadpoolWork(work: *const Later) {
    borrowed(work).submit();
}
/// Ruft einmal auf, ohne dass es ein Objekt dafür gibt.
#[bridge::export]
pub unsafe extern "system" fn TrySubmitThreadpoolCallback(callback: usize, context: u64, environment: *const Environment) -> i32 {
    let Some(item) = Later::new(Kind::Simple, callback, context, environment) else { return 0 };
    item.submit();
    1
}
pub unsafe fn submit_plain(entry: usize, context: u64) -> bool {
    let item = Later::new(Kind::Plain, entry, context, core::ptr::null());
    item.is_some_and(|item| {
        item.submit();
        true
    })
}
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolWorkCallbacks(work: *const Later, cancel: i32) {
    wait_later(work, cancel);
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolWork(work: *const Later) {
    close_later(work);
}

// ---- Etwas tun, sobald eine Zeit um ist oder ein Objekt meldet ----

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
/// Für die älteren Aufrufe in `oldpool`. `waits`: auf ein Objekt, sonst eine Uhr
pub unsafe fn create_later(callback: usize, context: u64, waits: bool) -> *const Later {
    give(Later::new(if waits { Kind::Wait } else { Kind::Timer }, callback, context, core::ptr::null()))
}
pub unsafe fn is_running(this: *const Later) -> bool {
    (*this).open.load(Acquire) != 0
}
/// Der alte Auftrag endet, der neue beginnt: Objekt oder 0, Millisekunden bis zum ersten und zwischen allen weiteren Malen.
/// Ein Aufruf, der schon läuft, darf fertig werden. `false`: Für den neuen reicht der Platz nicht.
pub unsafe fn plan(this: *const Later, new: Option<(u64, u32, u32)>) -> bool {
    let new = new.map(|(handle, first, period)| Arc::new(Plan { handle, first, period }));
    // Bis der Wächter Bescheid weiß, darf niemand umplanen. Sonst wartete er weiter auf etwas, das nicht mehr gilt.
    let mut current = (*this).plan.lock();
    if let Some(old) = core::mem::replace(&mut *current, new.clone()) {
        unwatch(&old);
    }
    new.is_none_or(|new| watch(&borrowed(this), &new, new.first))
}
pub unsafe fn wait_later(this: *const Later, cancel: i32) {
    borrowed(this).wait(cancel != 0);
}
pub unsafe fn close_later(this: *const Later) {
    Later::close(this);
}
#[bridge::export]
pub unsafe extern "system" fn CreateThreadpoolTimer(callback: usize, context: u64, environment: *const Environment) -> *const Later {
    give(Later::new(Kind::Timer, callback, context, environment))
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
pub unsafe extern "system" fn CreateThreadpoolWait(callback: usize, context: u64, environment: *const Environment) -> *const Later {
    give(Later::new(Kind::Wait, callback, context, environment))
}
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolWait(wait: *const Later, handle: u64, timeout: *const i64) {
    plan(wait, if handle == 0 { None } else { Some((handle, if timeout.is_null() { u32::MAX } else { until(timeout) }, 0)) });
}
/// Sagt auch, ob bis eben noch auf etwas gewartet wurde.
#[bridge::export]
pub unsafe extern "system" fn SetThreadpoolWaitEx(wait: *const Later, handle: u64, timeout: *const i64, _reserved: u64) -> i32 {
    let before = IsThreadpoolTimerSet(wait);
    SetThreadpoolWait(wait, handle, timeout);
    before
}
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolWaitCallbacks(wait: *const Later, cancel: i32) {
    wait_later(wait, cancel);
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolWait(wait: *const Later) {
    close_later(wait);
}

// ---- Etwas tun, sobald Lesen oder Schreiben fertig ist ----

/// Wer an welcher Datei wartet. Ihre Nummer ist der Schlüssel am gemeinsamen Port, deshalb kann ein spätes Ergebnis nichts Falsches treffen.
static FILES: Mutex<BTreeMap<u64, Arc<Later>>> = Mutex::new(BTreeMap::new());
static PORT: Mutex<u64> = Mutex::new(0);

unsafe fn port() -> u64 {
    let mut port = PORT.lock();
    if *port == 0 {
        let new = sync::CreateIoCompletionPort(INVALID_HANDLE, 0, 0, 0);
        if new == 0 {
            return 0;
        }
        match process::CreateThread(0, 0, deliver as *const () as u64, new, 0, core::ptr::null_mut()) {
            0 => {
                NtClose(new);
                return 0;
            }
            thread => NtClose(thread),
        };
        *port = new;
    }
    *port
}
/// Holt fertige Ergebnisse ab und gibt sie an den Vorrat des Programms.
unsafe extern "system" fn deliver(port: Word) -> u32 {
    let port = client::sign(port);
    loop {
        let (mut number, mut overlapped, mut result) = (0, 0, [0; 2]);
        if NtRemoveIoCompletion(port, &mut number, &mut overlapped, &mut result, core::ptr::null()) != Status::SUCCESS {
            continue;
        }
        let item = FILES.lock().get(&number).cloned();
        if let Some(item) = item {
            let status = Status(result[0] as u32);
            let error = if status == Status::SUCCESS { 0 } else { RtlNtStatusToDosError(status) };
            item.settings.crew.0.push(item.clone(), Extra::Done(overlapped, error, result[1]));
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn CreateThreadpoolIo(file: u64, callback: usize, context: u64, environment: *const Environment) -> *const Later {
    let port = port();
    let Some(item) = (if port == 0 { None } else { Later::new(Kind::File, callback, context, environment) }) else { return core::ptr::null() };
    FILES.lock().insert(item.number, item.clone());
    if sync::CreateIoCompletionPort(file, port, item.number, 0) == 0 {
        FILES.lock().remove(&item.number);
        if let Some(group) = &item.settings.group {
            group.remove(&item);
        }
        if file == INVALID_HANDLE {
            set_last_error(6); // ERROR_INVALID_HANDLE
        }
        return core::ptr::null();
    }
    Arc::into_raw(item)
}
/// Das Programm beginnt gleich etwas, und danach kommt genau ein Aufruf.
#[bridge::export]
pub unsafe extern "system" fn StartThreadpoolIo(io: *const Later) {
    (*io).open.fetch_add(1, AcqRel);
}
/// Es hat doch nicht begonnen.
#[bridge::export]
pub unsafe extern "system" fn CancelThreadpoolIo(io: *const Later) {
    borrowed(io).finish(1);
}
#[bridge::export]
pub unsafe extern "system" fn WaitForThreadpoolIoCallbacks(io: *const Later, cancel: i32) {
    wait_later(io, cancel);
}
#[bridge::export]
pub unsafe extern "system" fn CloseThreadpoolIo(io: *const Later) {
    close_later(io);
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
