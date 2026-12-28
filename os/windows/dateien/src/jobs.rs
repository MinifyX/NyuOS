// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Warteschlange: Ein Thread arbeitet einen Auftrag nach dem anderen ab, das Fenster schaut nur zu.
use crate::disk::{spawn, Real};
use alloc::{boxed::Box, collections::VecDeque, string::String, vec::Vec};
use client::{kernel32::{GetTickCount64, Sleep}, Mutex};
use core::sync::atomic::{AtomicU8, Ordering::SeqCst};
use ordner::{work::*, Path};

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
}
struct Queue {
    orders: VecDeque<Order>,
    running: bool,
    state: State,
    answer: Option<(Choice, bool)>,
}
static QUEUE: Mutex<Queue> = Mutex::new(Queue { orders: VecDeque::new(), running: false, state: State { title: String::new(), pane: 0, now: Vec::new(),
    progress: Progress { files: 0, all_files: 0, bytes: 0, all_bytes: 0 }, worked: 0, waiting: 0, question: None }, answer: None });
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

struct Watcher {
    always: Option<Choice>,
    last: u64,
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
        queue.state.worked += time - self.last;
        self.last = time;
        queue.state.progress = *progress;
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
}
fn work() {
    loop {
        let order = {
            let mut queue = QUEUE.lock();
            queue.answer = None;
            let Some(order) = queue.orders.pop_front() else {
                queue.running = false;
                return;
            };
            WISH.store(RUN, SeqCst);
            queue.state = State { title: order.title.clone(), pane: order.pane, ..State::default() };
            order
        };
        let mut watcher = Watcher { always: None, last: unsafe { GetTickCount64() } };
        let outcome = run(&mut Real, &mut watcher, &order.task);
        let window = order.window;
        let done = Box::into_raw(Box::new(Done { order, outcome }));
        unsafe {
            if gui::PostMessageW(window, FINISHED, 0, done as i64) == 0 {
                drop(Box::from_raw(done)); // Das Fenster ist zu.
            }
        }
    }
}
