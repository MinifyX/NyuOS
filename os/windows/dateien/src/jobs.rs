// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Warteschlange: Ein Thread arbeitet einen Auftrag nach dem anderen ab, das Fenster schaut nur zu.
use crate::{disk::{self, spawn, Real}, store};
use alloc::{boxed::Box, collections::VecDeque, format, string::String, vec::Vec};
use client::{kernel32::{GetTickCount64, Sleep}, Mutex};
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};
use krypto::Secret;
use ordner::{work::*, Path};
use restzeit::{Amount, Estimate, Price};

/// Fertig: Auftrag samt Ergebnis (`Done`). Fortschritt und Fragen holt sich das Fenster selbst.
pub const FINISHED: u32 = 0x8001;

pub struct Order {
    /// Was gerade geschieht, etwa „Kopieren nach Bilder“
    pub title: String,
    pub task: Task,
    pub window: u64,
    /// Der Ordner, von dem er ausging. Sein Tab zeigt den Auftrag.
    pub pane: u32,
}
pub struct Done {
    pub order: Order,
    pub outcome: Outcome,
}
#[derive(Clone)]
pub struct Question {
    pub to: Path,
    pub new: Info,
    pub old: Info,
}
/// An archive that needs a password
#[derive(Clone)]
pub struct Locked {
    pub path: Path,
    /// Even the names in there are encrypted.
    pub names: bool,
    /// The last one did not fit.
    pub wrong: bool,
    /// Archives that come after this one
    pub next: Vec<Path>,
    /// There is an answer, and it is being tried.
    pub checking: bool,
    /// Each time it asks has its own number.
    pub number: u32,
}
#[derive(Clone, Default)]
pub struct State {
    pub title: String,
    pub pane: u32,
    pub now: Path,
    pub progress: Progress,
    /// Seit wann, ohne die Pausen
    pub worked: u64,
    pub waiting: usize,
    pub question: Option<Question>,
    pub locked: Option<Locked>,
    pub estimate: Option<Estimate>,
    /// Wann es zuletzt weiterging
    pub moved: u64,
}
struct Queue {
    orders: VecDeque<Order>,
    running: bool,
    state: State,
    answer: Option<(Choice, bool)>,
    /// The password, and whether it also counts for the archives behind it
    password: Option<(Secret, bool)>,
    asked: u32,
}
impl State {
    /// The number of the password question that is open right now
    pub fn locked(&self) -> Option<u32> {
        self.locked.as_ref().filter(|locked| !locked.checking).map(|locked| locked.number)
    }
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { orders: VecDeque::new(), running: false, state: State { title: String::new(), pane: 0, now: Vec::new(),
    progress: Progress { files: 0, all_files: 0, bytes: 0, all_bytes: 0, counting: false }, worked: 0, waiting: 0, question: None, locked: None, estimate: None, moved: 0 }, answer: None,
    password: None, asked: 0 });
const RUN: u8 = 0;
const PAUSE: u8 = 1;
const STOP: u8 = 2;
static WISH: AtomicU8 = AtomicU8::new(RUN);

pub fn add(order: Order) {
    let start = {
        let mut queue = QUEUE.lock();
        queue.orders.push_back(order);
        !core::mem::replace(&mut queue.running, true)
    };
    if start {
        spawn(Box::new(work));
    }
}
/// Was gerade läuft
pub fn state() -> Option<State> {
    let queue = QUEUE.lock();
    queue.running.then(|| State { waiting: queue.orders.len(), ..queue.state.clone() })
}
pub fn paused() -> bool {
    WISH.load(SeqCst) == PAUSE
}
pub fn pause(on: bool) {
    let _ = WISH.compare_exchange(if on { RUN } else { PAUSE }, if on { PAUSE } else { RUN }, SeqCst, SeqCst);
}
/// Bricht ab, was läuft. Was dahinter wartet, kommt danach dran.
pub fn stop() {
    WISH.store(STOP, SeqCst);
}
/// No password for this archive. The question is gone at once, not only when the other thread looks.
pub fn leave_locked() {
    QUEUE.lock().state.locked = None;
    stop();
}
/// Bricht alles ab und wartet, bis nichts Halbes mehr daliegt.
pub fn stop_all() {
    QUEUE.lock().orders.clear();
    while QUEUE.lock().running {
        stop();
        unsafe { Sleep(20) };
    }
}
/// Antwort auf die Frage, `all` = auch für alle weiteren in diesem Auftrag
pub fn answer(choice: Choice, all: bool) {
    let mut queue = QUEUE.lock();
    if queue.state.question.take().is_some() {
        queue.answer = Some((choice, all));
    }
}
/// The answer to the question for a password. With `keep` the archives right behind it get it too, it is never written down.
pub fn unlock(password: Secret, keep: bool) {
    let mut queue = QUEUE.lock();
    if let Some(locked) = queue.state.locked.as_mut().filter(|locked| !locked.checking) {
        locked.checking = true;
        queue.password = Some((password, keep));
    }
}

struct Watcher {
    always: Option<Choice>,
    last: u64,
    /// The password from the archive before this one
    kept: Option<Secret>,
    /// It was already tried here.
    tried: bool,
    /// Did a password come from the user for this archive?
    typed: bool,
    names: bool,
}
impl Watcher {
    /// Wartet, solange pausiert ist. `false` = abbrechen
    fn wait(&mut self) -> bool {
        loop {
            match WISH.load(SeqCst) {
                RUN => return true,
                STOP => return false,
                _ => unsafe {
                    Sleep(30);
                    self.last = GetTickCount64();
                },
            }
        }
    }
}
impl Control for Watcher {
    fn go(&mut self, now: &[u16], progress: &Progress) -> bool {
        if !self.wait() {
            return false;
        }
        let time = unsafe { GetTickCount64() };
        let mut queue = QUEUE.lock();
        let state = &mut queue.state;
        if !progress.counting {
            state.worked += time - self.last;
            let amount = |files, bytes| Amount { files, bytes };
            if let Some(estimate) = &mut state.estimate {
                estimate.see(state.worked, amount(progress.files, progress.bytes), amount(progress.all_files, progress.all_bytes));
            }
        }
        self.last = time;
        if state.progress != *progress {
            state.moved = time;
        }
        state.progress = *progress;
        // Something came out, so the password was right.
        if progress.bytes > 0 {
            state.locked = None;
        }
        if queue.state.now != now {
            queue.state.now = now.to_vec();
        }
        true
    }
    fn ask(&mut self, clash: &Clash) -> Choice {
        if let Some(choice) = self.always {
            return choice;
        }
        QUEUE.lock().state.question = Some(Question { to: clash.to.to_vec(), new: clash.new, old: clash.old });
        loop {
            unsafe { Sleep(30) };
            let mut queue = QUEUE.lock();
            if WISH.load(SeqCst) == STOP {
                queue.state.question = None;
                return Choice::Stop;
            }
            if let Some((choice, all)) = queue.answer.take() {
                drop(queue);
                self.last = unsafe { GetTickCount64() };
                self.always = all.then_some(choice);
                return choice;
            }
        }
    }
    fn password(&mut self, archive: &[u16], error: u32) -> Result<Secret, u32> {
        self.names |= error == LOCKED_NAMES;
        if let Some(kept) = self.kept.as_ref().filter(|_| !self.tried) {
            self.tried = true;
            return Ok(kept.clone());
        }
        {
            let mut queue = QUEUE.lock();
            queue.asked = queue.asked.wrapping_add(1);
            let next = queue.orders.iter().map_while(|order| if let Task::Unpack(path) = &order.task { Some(path.clone()) } else { None }).collect();
            // A kept one that does not fit here was nobody's mistake.
            let locked = Locked { path: archive.to_vec(), names: self.names, wrong: error == WRONG && self.typed, next, checking: false, number: queue.asked };
            (queue.state.locked, queue.password) = (Some(locked), None);
        }
        loop {
            unsafe { Sleep(30) };
            let mut queue = QUEUE.lock();
            if WISH.load(SeqCst) == STOP {
                queue.state.locked = None;
                return Err(STOPPED);
            }
            if let Some((password, keep)) = queue.password.take() {
                drop(queue);
                self.last = unsafe { GetTickCount64() };
                (self.typed, self.tried) = (true, true);
                self.kept = keep.then(|| password.clone());
                return Ok(password);
            }
        }
    }
}
/// Was ein Gerät beim letzten Mal gekostet hat, liegt hier. Dateinamen stehen nie darin.
const PRICES: &str = r"Software\NyuOS\Tempo";
/// Mehr Geräte merkt es sich nicht.
const DEVICES: usize = 200;

/// Unter diesem Namen merkt es sich den Preis: was geschieht und auf welchen Datenträgern
fn device(task: &Task) -> Option<String> {
    let (what, from, to) = match task {
        Task::Copy { from, to } => ("Kopieren", from.first()?, to),
        Task::Move { from, to } => ("Verschieben", from.first()?, to),
        Task::Delete(all) => ("Löschen", all.first()?, all.first()?),
        Task::Pack { from, to, .. } => ("Packen", from.first()?, to),
        Task::Fresh { from, to } => ("Kopieren", from, to),
        Task::Unpack(from) => ("Entpacken", from, from),
        _ => return None,
    };
    let (from, to) = (disk::serial(from)?, disk::serial(to)?);
    Some(format!("{what} {from:08x} {to:08x}"))
}
fn known(device: &str) -> Option<Price> {
    let number = |part| store::number(PRICES, &format!("{device} {part}"));
    Price::unpack([number("Datei")?, number("Byte")?])
}
fn remember(device: &str, price: Price) {
    let old = store::numbers(PRICES);
    if old.len() >= 2 * DEVICES {
        old.iter().for_each(|one| store::remove(PRICES, &one.0));
    }
    for (part, value) in ["Datei", "Byte"].into_iter().zip(price.pack()) {
        store::set_number(PRICES, &format!("{device} {part}"), value);
    }
}
fn work() {
    let mut kept = None;
    loop {
        let order = {
            let mut queue = QUEUE.lock();
            (queue.answer, queue.password) = (None, None);
            let Some(order) = queue.orders.pop_front() else {
                queue.running = false;
                return;
            };
            WISH.store(RUN, SeqCst);
            queue.state = State { title: order.title.clone(), pane: order.pane, moved: unsafe { GetTickCount64() }, ..State::default() };
            order
        };
        let device = device(&order.task);
        QUEUE.lock().state.estimate = Some(Estimate::new(device.as_deref().and_then(known)));
        kept = kept.filter(|_| matches!(order.task, Task::Unpack(_)));
        let mut watcher = Watcher { always: None, last: unsafe { GetTickCount64() }, kept: kept.take(), tried: false, typed: false, names: false };
        let outcome = run(&mut Real, &mut watcher, &order.task);
        kept = watcher.kept.take();
        let learned = QUEUE.lock().state.estimate.as_ref().and_then(Estimate::learned);
        if let (Some(device), Some(price)) = (device, learned) {
            remember(&device, price);
        }
        let window = order.window;
        let done = Box::into_raw(Box::new(Done { order, outcome }));
        unsafe {
            if gui::PostMessageW(window, FINISHED, 0, done as i64) == 0 {
                drop(Box::from_raw(done)); // Das Fenster ist zu.
            }
        }
    }
}
