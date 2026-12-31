// SPDX-License-Identifier: GPL-2.0-or-later
//! Threads, die sich Arbeit teilen, und Wächter, die auf Zeiten und Objekte warten. Was davon Programme sehen, steht in `pool`.
use crate::{pool::*, *};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};
use client::Mutex;
use core::sync::atomic::{AtomicU32, Ordering::*};

/// So viele Threads hat der gemeinsame Vorrat höchstens, wie bei Windows.
const MOST: u32 = 500;
/// So lange wartet ein Thread auf neue Arbeit, in Schritten von 100 ns.
const PATIENCE: i64 = 10 * 10_000_000;

pub struct Crew {
    state: Mutex<State>,
    /// Ändert sich mit jedem Auftrag. Wer nichts zu tun hat, schläft daran.
    bell: AtomicU32,
}
struct State {
    /// Nach Vorrang
    jobs: [VecDeque<Job>; 3],
    idle: u32,
    threads: u32,
    least: u32,
    most: u32,
    /// Vorgemerkt und belegt je Stapel, 0 = wie das Programm
    stack: [u64; 2],
    closed: bool,
}
impl State {
    fn take(&mut self) -> Option<Job> {
        self.jobs.iter_mut().find_map(VecDeque::pop_front)
    }
    fn waiting(&self) -> usize {
        self.jobs.iter().map(VecDeque::len).sum()
    }
}
/// Was der Aufruf noch erfährt
pub enum Extra {
    None,
    /// Der Auftrag eines Wächters und sein Ergebnis
    Waited(Arc<Plan>, u32),
    /// OVERLAPPED, Fehler und Anzahl
    Done(u64, u32, u64),
}
pub struct Job {
    pub item: Arc<Later>,
    pub extra: Extra,
    /// Bleibt geladen, bis der Aufruf vorbei ist.
    _library: Kept,
}
struct Kept(u64);
impl Kept {
    unsafe fn new(library: u64) -> Kept {
        Kept(if library != 0 && LdrAddRefDll(0, library) == Status::SUCCESS { library } else { 0 })
    }
}
impl Drop for Kept {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { LdrUnloadDll(self.0) };
        }
    }
}

/// Wem der Vorrat gehört: dem Programm und jedem, was darin arbeiten soll. Ist der Letzte weg, hören die Threads auf.
pub struct Owned(pub Arc<Crew>);
impl Drop for Owned {
    fn drop(&mut self) {
        self.0.state.lock().closed = true;
        self.0.ring(true);
    }
}
static COMMON: Mutex<Option<Arc<Owned>>> = Mutex::new(None);
pub fn common() -> Arc<Owned> {
    COMMON.lock().get_or_insert_with(|| Arc::new(Crew::new())).clone()
}

impl Crew {
    pub fn new() -> Owned {
        let state = State { jobs: Default::default(), idle: 0, threads: 0, least: 0, most: MOST, stack: [0; 2], closed: false };
        Owned(Arc::new(Crew { state: Mutex::new(state), bell: AtomicU32::new(0) }))
    }
    fn ring(&self, all: bool) {
        self.bell.fetch_add(1, AcqRel);
        let address = self.bell.as_ptr().cast();
        unsafe { if all { RtlWakeAddressAll(address) } else { RtlWakeAddressSingle(address) } };
    }
    /// Der Aufrufer hat ihn schon in `open` gezählt.
    pub unsafe fn push(self: &Arc<Self>, item: Arc<Later>, extra: Extra) {
        let (library, priority) = (Kept::new(item.settings.library), item.settings.priority);
        let more = {
            let mut state = self.state.lock();
            state.jobs[priority].push_back(Job { item, extra, _library: library });
            // Wer schon geweckt ist, zählt noch als frei. Seine Arbeit liegt aber auch noch da.
            let more = state.waiting() > state.idle as usize && state.threads < state.most;
            state.threads += u32::from(more);
            more
        };
        self.ring(false);
        if more && !self.start() {
            // Kein Platz für noch einen Thread. Ist gar keiner da, erledigen wir es gleich hier, statt es zu vergessen.
            let job = {
                let mut state = self.state.lock();
                if state.threads == 0 { state.take() } else { None }
            };
            if let Some(job) = job {
                run(job);
            }
        }
    }
    /// Er ist schon gezählt. Klappt es nicht, wird er wieder abgezogen.
    unsafe fn start(self: &Arc<Self>) -> bool {
        const RESERVE: u32 = 0x1_0000;
        let [reserve, commit] = self.state.lock().stack;
        let own = Arc::into_raw(self.clone());
        let (stack, flags) = if reserve > commit { (reserve, RESERVE) } else { (commit, 0) };
        match process::CreateThread(0, stack, serve as *const () as u64, own as u64, flags, core::ptr::null_mut()) {
            0 => {
                drop(Arc::from_raw(own));
                self.state.lock().threads -= 1;
                false
            }
            thread => {
                NtClose(thread);
                true
            }
        }
    }
    /// Streicht, was von diesem noch nicht begonnen hat. Liefert, wie viel das war.
    pub fn remove(&self, item: &Later) -> u32 {
        // Eine Bibliothek darf erst gehen, wenn die Sperre wieder frei ist.
        let mut gone = Vec::new();
        {
            let mut state = self.state.lock();
            for jobs in &mut state.jobs {
                let (own, others) = core::mem::take(jobs).into_iter().partition::<VecDeque<Job>, _>(|job| core::ptr::eq(&*job.item, item));
                *jobs = others;
                gone.extend(own);
            }
        }
        gone.len() as u32
    }
    pub fn set_most(&self, most: u32) {
        {
            let mut state = self.state.lock();
            state.most = most.max(1);
            state.least = state.least.min(state.most);
        }
        self.ring(true);
    }
    pub unsafe fn set_least(self: &Arc<Self>, least: u32) -> bool {
        let missing = {
            let mut state = self.state.lock();
            state.least = least;
            state.most = state.most.max(least);
            let missing = least.saturating_sub(state.threads);
            state.threads += missing;
            missing
        };
        let started = (0..missing).filter(|_| self.start()).count() as u32;
        started == missing
    }
    pub fn stack(&self) -> [u64; 2] {
        self.state.lock().stack
    }
    pub fn set_stack(&self, stack: [u64; 2]) {
        self.state.lock().stack = stack;
    }
    /// Ist noch jemand frei, oder darf einer dazukommen?
    pub fn has_room(&self) -> bool {
        let state = self.state.lock();
        state.idle > 0 || state.threads < state.most
    }
}
/// Ein Thread des Vorrats
unsafe extern "system" fn serve(crew: *const Crew) -> u32 {
    let crew = Arc::from_raw(crew);
    let mut tired = false;
    let mut state = crew.state.lock();
    while state.threads <= state.most {
        if let Some(job) = state.take() {
            drop(state);
            run(job);
            (state, tired) = (crew.state.lock(), false);
            continue;
        }
        if state.closed || tired && state.threads > state.least {
            break;
        }
        state.idle += 1;
        let bell = crew.bell.load(Acquire);
        drop(state);
        let status = RtlWaitOnAddress(crew.bell.as_ptr().cast(), (&raw const bell).cast(), 4, &-PATIENCE);
        state = crew.state.lock();
        state.idle -= 1;
        tired = status == Status::TIMEOUT;
    }
    state.threads -= 1;
    0
}

// ---- Wächter ----

/// Worauf eine Uhr oder ein `PTP_WAIT` gerade wartet
pub struct Plan {
    /// Bei einer Uhr 0
    pub handle: u64,
    /// Millisekunden bis zum ersten und zwischen allen weiteren Malen
    pub first: u32,
    pub period: u32,
}
struct Entry {
    item: Arc<Later>,
    plan: Arc<Plan>,
    /// Bis dahin, in Millisekunden seit dem Start
    due: u64,
}
/// Ein Thread, der für viele zugleich wartet
struct Watcher {
    entries: Mutex<Vec<Entry>>,
    /// Weckt ihn, wenn sich daran etwas ändert.
    wake: u64,
}
static WATCHERS: Mutex<Vec<Arc<Watcher>>> = Mutex::new(Vec::new());
/// Auf mehr zugleich wartet der Kernel nicht, und das erste Objekt ist `wake`.
const HANDLES: usize = 63;
const NEVER: u64 = u64::MAX;

fn after(milliseconds: u32) -> u64 {
    if milliseconds == u32::MAX { NEVER } else { time::GetTickCount64() + u64::from(milliseconds) }
}
/// `false`: Für noch einen Wächter reicht der Platz nicht.
pub unsafe fn watch(item: &Arc<Later>, plan: &Arc<Plan>, milliseconds: u32) -> bool {
    let entry = Entry { item: item.clone(), plan: plan.clone(), due: after(milliseconds) };
    let mut watchers = WATCHERS.lock();
    for watcher in watchers.iter() {
        let mut entries = watcher.entries.lock();
        if plan.handle == 0 || entries.iter().filter(|entry| entry.plan.handle != 0).count() < HANDLES {
            // Kommt vorher sowieso etwas dran, sieht er es dann.
            let asleep = plan.handle == 0 && entries.iter().any(|other| other.due <= entry.due);
            entries.push(entry);
            drop(entries);
            if !asleep {
                sync::SetEvent(watcher.wake);
            }
            return true;
        }
    }
    let wake = sync::CreateEventW(0, 0, 0, core::ptr::null());
    if wake == 0 {
        return false;
    }
    let watcher = Arc::new(Watcher { entries: Mutex::new(Vec::from([entry])), wake });
    let own = Arc::into_raw(watcher.clone());
    match process::CreateThread(0, 0, keep_watch as *const () as u64, own as u64, 0, core::ptr::null_mut()) {
        0 => {
            drop(Arc::from_raw(own));
            NtClose(wake);
            false
        }
        thread => {
            NtClose(thread);
            watchers.push(watcher);
            true
        }
    }
}
/// Auf diesen Auftrag wartet niemand mehr.
pub unsafe fn unwatch(plan: &Arc<Plan>) {
    let watchers = WATCHERS.lock();
    for watcher in watchers.iter() {
        let mut entries = watcher.entries.lock();
        let Some(at) = entries.iter().position(|entry| Arc::ptr_eq(&entry.plan, plan)) else { continue };
        let entry = entries.swap_remove(at);
        drop(entries);
        // Bei einer Uhr wacht er einmal umsonst auf. Ein Objekt gehört aber gleich wieder dem Programm.
        if plan.handle != 0 {
            sync::SetEvent(watcher.wake);
        }
        drop(watchers);
        drop(entry);
        return;
    }
}
unsafe extern "system" fn keep_watch(watcher: *const Watcher) -> u32 {
    const TIMED_OUT: u32 = 0x102;
    let watcher = Arc::from_raw(watcher);
    let mut tired = false;
    loop {
        let (mut handles, mut plans) = (Vec::from([watcher.wake]), Vec::new());
        let mut due = NEVER;
        {
            let mut watchers = WATCHERS.lock();
            let entries = watcher.entries.lock();
            if tired && entries.is_empty() {
                watchers.retain(|other| !Arc::ptr_eq(other, &watcher));
                break;
            }
            for entry in entries.iter() {
                due = due.min(entry.due);
                if entry.plan.handle != 0 {
                    handles.push(entry.plan.handle);
                    plans.push(entry.plan.clone());
                }
            }
        }
        let patience = if due == NEVER && plans.is_empty() { (PATIENCE / 10_000) as u32 } else { u32::MAX };
        let left = if due == NEVER { patience } else { due.saturating_sub(time::GetTickCount64()).min(u64::from(u32::MAX - 1)) as u32 };
        let result = sync::wait_for(&handles, false, left);
        tired = result == TIMED_OUT && due == NEVER;
        let mut met = Vec::new();
        match result {
            0 | TIMED_OUT => {}
            // Ab 0x80: ein Mutex, dessen Besitzer beendet ist
            at if at & 0x7f <= plans.len() as u32 && at < 0x100 => met.extend((at & 0x7f).checked_sub(1).map(|at| (at as usize, true))),
            // Eines der Handles gibt es nicht mehr. Welches, zeigt sich einzeln, die anderen warten weiter.
            _ => met.extend((0..plans.len()).filter_map(|at| match sync::wait_for(&handles[at + 1..at + 2], false, 0) {
                TIMED_OUT => None,
                u32::MAX => Some((at, false)),
                _ => Some((at, true)),
            })),
        }
        let mut fired = Vec::new();
        {
            let now = time::GetTickCount64();
            let mut entries = watcher.entries.lock();
            for (at, good) in met {
                let Some(place) = entries.iter().position(|entry| Arc::ptr_eq(&entry.plan, &plans[at])) else { continue };
                let entry = entries.swap_remove(place);
                if good {
                    fired.push((entry.item, entry.plan, 0));
                }
            }
            let mut at = 0;
            while at < entries.len() {
                let entry = &mut entries[at];
                if entry.due > now {
                    at += 1;
                    continue;
                }
                fired.push((entry.item.clone(), entry.plan.clone(), TIMED_OUT));
                if entry.plan.handle == 0 && entry.plan.period != 0 {
                    // Eine Uhr wartet nicht auf ihren Aufruf. Wer nicht hinterherkommt, bekommt die verpassten Male nicht nachgereicht.
                    entry.due = (entry.due + u64::from(entry.plan.period)).max(now + 1);
                    at += 1;
                } else {
                    entries.swap_remove(at);
                }
            }
        }
        for (item, plan, result) in fired {
            fire(&item, plan, result);
        }
    }
    NtClose(watcher.wake);
    0
}
/// Die Zeit ist um, oder das Objekt meldet sich.
unsafe fn fire(item: &Arc<Later>, plan: Arc<Plan>, result: u32) {
    {
        let mut current = item.plan.lock();
        if !current.as_ref().is_some_and(|current| Arc::ptr_eq(current, &plan)) {
            return;
        }
        item.open.fetch_add(1, AcqRel);
        if plan.period == 0 {
            *current = None;
        }
    }
    item.settings.crew.0.push(item.clone(), Extra::Waited(plan, result));
}
