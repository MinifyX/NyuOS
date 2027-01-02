// SPDX-License-Identifier: GPL-2.0-or-later
//! Threads und ihre Verteilung auf die CPU.
//!
//! Wie bei Windows gibt es 32 Prioritäten: 1 bis 15 für normale Arbeit, ab 16 für
//! Echtzeit wie Audio. Es läuft immer der wichtigste bereite Thread, gleich wichtige
//! wechseln sich ab. Wer im normalen Bereich zu lange wartet, kommt trotzdem dran.
//!
//! Alle Kerne holen sich ihre Arbeit aus denselben Warteschlangen, unter einer gemeinsamen Sperre. Wer sie ändert, sieht
//! auch nach, ob ein anderer Kern etwas Unwichtigeres macht, und stößt ihn an. So laufen immer die wichtigsten Threads.
use crate::{apic, cpu, interrupts::{self, this_core, MAX_CORES}, memory::{paging, shared, tlb, space::Roots, stacks::{self, Stack}}, process, rules,
    sync::{Guard, SpinLock}, time::{self, MILLISECOND}};
use alloc::{borrow::Cow, boxed::Box, string::String, sync::Arc, vec::Vec};
use core::{arch::{asm, global_asm}, cell::UnsafeCell, ops::{Deref, DerefMut}, sync::atomic::Ordering::Relaxed};
use nt::Status;

const IDLE: u8 = 0;
pub const NORMAL: u8 = 8;
pub const INTERACTIVE: u8 = 10;
pub const REALTIME: u8 = 16;

const SLICE: u64 = 10 * MILLISECOND;
/// So wichtig ist mindestens, wer eine Sperre hält, auf die andere warten: über jedem Programm, unter der Echtzeit.
/// Sonst bremst ein rechnendes Programm den Kernel für alle aus, denn nach jedem Warten in der Sperre, etwa auf den
/// Datenträger, käme der Halter erst nach `PATIENCE` wieder dran.
const CONTENDED: u8 = 15;
/// So lange darf ein bereiter Thread höchstens übergangen werden.
const PATIENCE: u64 = 300 * MILLISECOND;
pub const FOREVER: u64 = u64::MAX;

/// Platz dafür wird vorab geholt, damit der Scheduler selbst nie Speicher braucht.
const MAX_THREADS: usize = 4096;
/// Den Rest behält der Kernel für sich.
const MAX_PROGRAM_THREADS: usize = MAX_THREADS - 96;

#[derive(Clone, Copy, PartialEq)]
pub enum State {
    Ready,
    Running,
    Blocked,
    Dead,
}

struct Thread {
    /// Für den Debugger
    #[allow(dead_code)]
    name: Cow<'static, str>,
    /// Aktuelle Priorität, kann über `base` liegen, solange andere auf uns warten.
    priority: u8,
    base: u8,
    /// Ein Programm, auf dessen Ereignis hin es weitergeht, bekommt für eine Zeitscheibe eine Stufe mehr. Sonst stünde
    /// ein Fenster nach jeder Eingabe und jedem Lesen erst hinter allen an, die nur rechnen. Windows macht es genauso.
    boost: u8,
    state: State,
    stack_pointer: u64,
    /// Aufgabe eines neuen Threads, bis er sie sich zum ersten Mal abholt.
    work: Option<Work>,
    /// Bei Thread 0 leer, der nutzt den Stapel aus linker.ld.
    _stack: Option<Stack>,
    /// Nachbarn in der Warteschlange
    next: Option<usize>,
    previous: Option<usize>,
    ready_since: u64,
    /// Von einem Wichtigeren verdrängt: So viel seiner Zeitscheibe steht ihm noch zu.
    rest: u64,
    runtime: u64,
    /// Der Kern, auf dem er läuft oder zuletzt lief
    core: usize,
    /// Auf diesen Kernen darf er laufen, ein Bit je Kern.
    allowed: u64,
    deadline: u64,
    event: *const Event,
    mutex: *const UnsafeCell<Lock>,
    /// Bei `wait_several`: worauf er wartet und welches Ereignis es dann war.
    several: Option<Several>,
    taken: usize,
    /// Durch das Ereignis geweckt, nicht durch Zeitablauf.
    signaled: bool,
    /// Gehaltene Sperren, über `Lock::next_held` verkettet.
    held: *const UnsafeCell<Lock>,
    /// Leer bei Threads des Kernels.
    program: Option<Program>,
    /// Wartet im Auftrag eines Programms und darf dafür abgebrochen werden.
    interruptible: bool,
    /// Another thread may call off what this one is waiting for, see `call_off`.
    revocable: bool,
}

/// Was beim Wechsel zu einem Programm zusätzlich zum Stapel gehört.
struct Program {
    thread: Arc<process::Thread>,
    /// `None`, wenn der Thread den Adressraum schon verlassen hat.
    roots: Option<Roots>,
    float: Box<cpu::FloatState>,
}

/// Warteschlange. Ein Thread steht immer in höchstens einer.
struct Queue {
    head: Option<usize>,
    tail: Option<usize>,
}
impl Queue {
    const fn new() -> Self {
        Queue { head: None, tail: None }
    }
}

/// Was jeder Kern für sich hat
#[derive(Clone, Copy)]
struct Core {
    current: usize,
    idle: usize,
    slice_end: u64,
    running_since: u64,
    /// Der laufende Thread kam wegen zu langem Warten dran.
    rescued: bool,
    /// Zuletzt gelaufener Prozess
    last_process: u32,
    /// So lange liefen hier Programme, auch schon beendete, und seit wann er mitmacht.
    programs: u64,
    since: u64,
    /// Darauf steht sein Wecker.
    alarm: u64,
    /// Er weiß schon, dass er neu entscheiden soll.
    kicked: bool,
}

struct Scheduler {
    cores: [Core; MAX_CORES],
    /// Kerne, die mitmachen, ein Bit je Kern
    online: u64,
    threads: Vec<Option<Box<Thread>>>,
    ready: [Queue; 32],
    /// Nächster Weckzeitpunkt am Ende. Hat vorab Platz für alle Threads.
    sleeping: Vec<(u64, usize)>,
    dead: Vec<usize>,
    /// Threads in `wait_several`, der älteste zuerst.
    watching: Vec<usize>,
    /// Vorher wird niemand gerettet, damit dazwischen immer der wichtigste drankommt.
    next_rescue: u64,
    /// So oft wechselte der Thread.
    switches: u64,
}
unsafe impl Send for Scheduler {}

static SCHEDULER: SpinLock<Scheduler> = SpinLock::new(Scheduler {
    cores: [Core { current: 0, idle: 0, slice_end: 0, running_since: 0, rescued: false, last_process: 0, programs: 0, since: 0, alarm: FOREVER,
        kicked: false }; MAX_CORES],
    online: 1,
    threads: Vec::new(),
    ready: [const { Queue::new() }; 32],
    sleeping: Vec::new(),
    dead: Vec::new(),
    watching: Vec::new(),
    next_rescue: 0,
    switches: 0,
});

global_asm!(
    // Sichert, was laut Aufrufkonvention erhalten bleiben muss, und tauscht den Stapel.
    ".global switch_stack, thread_start",
    "switch_stack:",
    "push rbp",
    "push rbx",
    "push r12",
    "push r13",
    "push r14",
    "push r15",
    "mov [rdi], rsp",
    "mov rsp, rsi",
    "pop r15",
    "pop r14",
    "pop r13",
    "pop r12",
    "pop rbx",
    "pop rbp",
    "ret",
    "thread_start:",
    "xor ebp, ebp",
    "call {main}",
    "ud2",
    main = sym thread_main,
);
extern "sysv64" {
    fn switch_stack(old: *mut u64, new: u64);
    fn thread_start();
}

type Work = Box<dyn FnOnce() + Send>;

extern "sysv64" fn thread_main() -> ! {
    // Die Sperre hat der Thread genommen, der zu uns gewechselt hat.
    unsafe {
        SCHEDULER.force_unlock();
        asm!("sti", options(nostack));
    }
    let work = {
        let mut s = SCHEDULER.lock();
        let current = s.current();
        s.thread(current).work.take()
    };
    work.expect("Thread ohne Aufgabe")();
    if program().is_some() {
        process::enter();
    }
    exit()
}

/// Beendet den laufenden Thread. Er darf keine Sperren und keine Daten mehr halten.
pub fn exit() -> ! {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    s.thread(current).state = State::Dead;
    s.dead.push(current);
    s.schedule();
    unreachable!()
}

impl Scheduler {
    /// Der Thread, der gerade läuft
    fn current(&self) -> usize {
        self.cores[this_core()].current
    }
    fn is_online(&self, core: usize) -> bool {
        self.online >> core & 1 != 0
    }
    /// So lange läuft dieser Thread schon am Stück.
    fn running(&self, thread: &Thread, now: u64) -> u64 {
        if thread.state == State::Running { now.saturating_sub(self.cores[thread.core].running_since) } else { 0 }
    }

    fn thread(&mut self, index: usize) -> &mut Thread {
        self.threads[index].as_mut().expect("Thread gibt es nicht mehr")
    }

    fn push(&mut self, queue: *mut Queue, index: usize) {
        let last = unsafe { (*queue).tail.replace(index) };
        let thread = self.thread(index);
        (thread.previous, thread.next) = (last, None);
        match last {
            None => unsafe { (*queue).head = Some(index) },
            Some(last) => self.thread(last).next = Some(index),
        }
    }

    fn unlink(&mut self, queue: *mut Queue, index: usize) {
        let thread = self.thread(index);
        let (before, after) = (thread.previous.take(), thread.next.take());
        match before {
            None => unsafe {
                assert!((*queue).head == Some(index), "Thread fehlt in seiner Warteschlange");
                (*queue).head = after;
            },
            Some(before) => self.thread(before).next = after,
        }
        match after {
            None => unsafe { (*queue).tail = before },
            Some(after) => self.thread(after).previous = before,
        }
    }

    /// Wer verdrängt wurde, kommt nicht hinten, sondern vorn wieder dran und behält seinen Rest. So macht es auch Windows. Sonst käme
    /// neben Programmen, die nur rechnen, kaum voran, wer oft unterbrochen wird: Jedes Mal ginge die ganze Runde an die anderen.
    fn put_back(&mut self, index: usize, rest: u64) {
        self.make_ready(index);
        let thread = self.thread(index);
        thread.rest = rest;
        let queue: *mut Queue = &mut self.ready[thread.priority as usize];
        self.unlink(queue, index);
        let first = unsafe { (*queue).head.replace(index) };
        self.thread(index).next = first;
        match first {
            None => unsafe { (*queue).tail = Some(index) },
            Some(first) => self.thread(first).previous = Some(index),
        }
    }

    fn make_ready(&mut self, index: usize) {
        let thread = self.thread(index);
        thread.state = State::Ready;
        thread.ready_since = time::now();
        let priority = thread.priority as usize;
        let queue: *mut Queue = &mut self.ready[priority];
        self.push(queue, index);
    }

    /// Weckt einen blockierten Thread. `signaled` = nicht durch Zeitablauf.
    fn wake(&mut self, index: usize, signaled: bool) {
        let thread = self.thread(index);
        // Bei einer Sperre nicht: Wie wichtig ihr Halter ist, entscheiden die Wartenden.
        if signaled && thread.mutex.is_null() && thread.program.is_some() && thread.base < CONTENDED {
            thread.boost = 1;
            let priority = self.effective_priority(index);
            self.thread(index).priority = priority;
        }
        let thread = self.thread(index);
        thread.signaled = signaled;
        let deadline = core::mem::replace(&mut thread.deadline, FOREVER);
        let event = core::mem::replace(&mut thread.event, core::ptr::null());
        thread.mutex = core::ptr::null();
        thread.interruptible = false;
        if let Some(several) = thread.several.take() {
            for event in unsafe { &*several.events } {
                unsafe { (*event.state.get()).watchers -= 1 };
            }
            self.watching.retain(|&i| i != index);
        }
        if deadline != FOREVER {
            let at = self.sleeping.binary_search_by(|s| (deadline, index).cmp(s));
            self.sleeping.remove(at.expect("Schlafender Thread fehlt"));
        }
        if !signaled && !event.is_null() {
            self.unlink(unsafe { &mut (*(*event).state.get()).waiters }, index);
        }
        self.make_ready(index);
    }

    /// Der erste aus dieser Warteschlange, der auf dem Kern laufen darf
    fn first_for(&self, core: usize, priority: usize) -> Option<usize> {
        let mut at = self.ready[priority].head;
        while let Some(index) = at {
            let thread = self.threads[index].as_ref()?;
            if thread.allowed >> core & 1 != 0 {
                return at;
            }
            at = thread.next;
        }
        None
    }
    /// Der wichtigste bereite Thread für diesen Kern und seine Priorität
    fn best_ready(&self, core: usize) -> Option<(usize, usize)> {
        (1..32).rev().find_map(|p| Some((p, self.first_for(core, p)?)))
    }
    /// So wichtig ist, was ein Kern gerade macht.
    fn rank(&self, core: usize, now: u64) -> usize {
        let core = &self.cores[core];
        let priority = self.threads[core.current].as_ref().map_or(0, |thread| thread.priority);
        usize::from(if core.rescued && now < core.slice_end { priority.max(15) } else { priority })
    }

    fn kick(&mut self, core: usize) {
        if !core::mem::replace(&mut self.cores[core].kicked, true) {
            apic::send(core, interrupts::RESCHEDULE);
        }
    }
    /// Verteilt, was noch bereitsteht, auf die anderen Kerne.
    fn spread(&mut self, me: usize, now: u64) {
        let mut free = self.online & !(1 << me);
        for priority in (1..32).rev() {
            let mut at = self.ready[priority].head;
            while let Some(index) = at.filter(|_| free != 0) {
                let thread = self.thread(index);
                let (allowed, last) = (thread.allowed & free, thread.core);
                at = thread.next;
                let cores = || (0..MAX_CORES).filter(move |i| allowed >> i & 1 != 0);
                let Some(best) = cores().min_by_key(|&i| (self.rank(i, now), !self.cores[i].kicked, i != last)) else { continue };
                if self.rank(best, now) < priority {
                    free &= !(1 << best);
                    self.kick(best);
                    continue;
                }
                // Alle machen etwas mindestens so Wichtiges. Dann müssen sie sich abwechseln, und dafür brauchen sie den Wecker.
                free &= !allowed;
                for core in cores() {
                    if self.cores[core].alarm > self.cores[core].slice_end {
                        self.kick(core);
                    }
                }
            }
        }
    }

    /// Der am längsten übergangene Thread, falls es zu lange ist. Echtzeit geht immer vor.
    fn starving(&self, me: usize, now: u64) -> Option<usize> {
        let current = self.threads[self.cores[me].current].as_ref()?;
        let realtime = current.state == State::Running && current.priority >= 16;
        if realtime || self.best_ready(me)?.0 >= 16 {
            return None;
        }
        (1..16).filter_map(|p| self.first_for(me, p))
            .map(|i| (self.threads[i].as_ref().map_or(now, |t| t.ready_since), i))
            .min().filter(|&(since, _)| now.saturating_sub(since) > PATIENCE)
            .map(|(_, index)| index)
    }

    /// Entscheidet, wer weiterläuft, stellt den Zeitgeber und wechselt bei Bedarf.
    /// Kehrt erst zurück, wenn der aufrufende Thread wieder dran ist.
    fn schedule(&mut self) {
        if self.threads.is_empty() {
            return; // noch nicht gestartet
        }
        let (me, now) = (this_core(), time::now());
        self.cores[me].kicked = false;
        while let Some(&(deadline, index)) = self.sleeping.last() {
            if deadline > now {
                break;
            }
            self.wake(index, false);
        }

        let Core { current, idle, slice_end, rescued, running_since, .. } = self.cores[me];
        let expired = now >= slice_end;
        if expired && core::mem::take(&mut self.thread(current).boost) > 0 {
            let priority = self.effective_priority(current);
            self.thread(current).priority = priority;
        }
        let best = self.best_ready(me);
        let (state, rank) = (self.thread(current).state, self.rank(me, now));
        let misplaced = self.thread(current).allowed >> me & 1 == 0;
        // Hat ein anderer Kern weniger Wichtiges zu tun, soll der ihn nehmen.
        let elsewhere = |s: &Self, index: usize| s.threads[index].as_ref().is_some_and(|thread|
            (0..MAX_CORES).any(|i| i != me && s.online & thread.allowed & 1 << i != 0 && s.rank(i, now) < rank));
        // Hängt nicht an der Zeitscheibe. Die läuft nie ab, wenn wichtige Threads ständig
        // blockieren und sich gegenseitig wecken.
        let starving = if now >= self.next_rescue { self.starving(me, now) } else { None };
        let switch = state != State::Running || misplaced
            || best.is_some_and(|(b, index)| (b > rank || expired && b == rank && current != idle) && !elsewhere(self, index))
            || starving.is_some();

        let mut slice = SLICE;
        if switch {
            if current == idle {
                self.thread(current).state = State::Ready; // steht in keiner Warteschlange
            } else if state == State::Running && !expired {
                self.put_back(current, slice_end - now);
            } else if state == State::Running {
                self.make_ready(current);
            }
            let next = starving.or_else(|| Some(self.best_ready(me)?.1));
            if let Some(next) = next {
                let priority = self.thread(next).priority as usize;
                let queue: *mut Queue = &mut self.ready[priority];
                self.unlink(queue, next);
            }
            self.cores[me].rescued = starving.is_some();
            if starving.is_some() {
                self.next_rescue = now + 2 * SLICE;
            }
            let next = next.unwrap_or(idle);
            let passed = now.saturating_sub(running_since);
            self.thread(current).runtime += passed;
            if self.thread(current).program.is_some() {
                self.cores[me].programs += passed;
            }
            self.switches += 1;
            let thread = self.thread(next);
            (thread.state, thread.core) = (State::Running, me);
            slice = match core::mem::take(&mut thread.rest) {
                0 => SLICE,
                rest => rest,
            };
            (self.cores[me].running_since, self.cores[me].current) = (now, next);
        }
        if switch || expired {
            self.cores[me].slice_end = now + slice;
            self.cores[me].rescued = rescued && !switch && !expired || switch && starving.is_some();
        }
        self.spread(me, now);

        // Den Nächsten zu wecken genügt einmal, sonst wachten dafür alle Kerne auf.
        let mut alarm = self.sleeping.last().map_or(FOREVER, |s| s.0);
        if (0..MAX_CORES).any(|i| i != me && self.is_online(i) && self.cores[i].alarm <= alarm) {
            alarm = FOREVER;
        }
        if self.best_ready(me).is_some() {
            alarm = alarm.min(self.cores[me].slice_end);
        }
        let running = self.cores[me].current;
        if self.thread(running).program.as_ref().is_some_and(|program| program.thread.process.usage.clock.load(Relaxed)) {
            shared::refresh();
            alarm = alarm.min(now + shared::TICK);
        }
        self.cores[me].alarm = alarm;
        time::set_alarm(alarm);

        if self.cores[me].current != current {
            assert!(crate::sync::held() == 1, "Threadwechsel mit gehaltener Sperre");
            let new = self.prepare(current);
            let old: *mut u64 = &mut self.thread(current).stack_pointer;
            // Die Sperre bleibt zu und wird vom nächsten Thread geöffnet.
            unsafe { switch_stack(old, new) };
        }
    }

    /// Bereitet die CPU auf den neuen Thread vor und liefert dessen Stapel.
    fn prepare(&mut self, old: usize) -> u64 {
        if let Some(program) = &mut self.thread(old).program {
            program.float.save();
        }
        let me = this_core();
        let Core { current: new, last_process, .. } = self.cores[me];
        let thread = self.thread(new);
        let top = thread._stack.as_ref().map_or(0, Stack::top);
        // Threads des Kernels brauchen keinen eigenen Adressraum und behalten den
        // vorherigen. Das spart den Wechsel, wenn danach dasselbe Programm weiterläuft.
        interrupts::core(me).set_lazy(true);
        if let Some(program) = &thread.program {
            let id = program.thread.process.id;
            unsafe {
                if let Some(roots) = program.roots {
                    interrupts::switch_program(roots, top, program.thread.block, program.thread.block_32());
                }
            }
            program.float.load();
            let process = &program.thread.process;
            cpu::confine(interrupts::core(me), process.token.is_confined() || process.rules.has(rules::STORES));
            if id != last_process {
                cpu::forget_predictions();
                self.cores[me].last_process = id;
            }
        }
        self.thread(new).stack_pointer
    }

    fn block(&mut self, deadline: u64) {
        let current = self.current();
        assert!(current != self.cores[this_core()].idle, "Leerlauf darf nicht warten");
        let thread = self.thread(current);
        thread.state = State::Blocked;
        thread.deadline = deadline;
        if deadline != FOREVER {
            let at = self.sleeping.binary_search_by(|s| (deadline, current).cmp(s)).unwrap_or_else(|at| at);
            self.sleeping.insert(at, (deadline, current));
        }
        self.schedule();
    }

    /// `None`, wenn `limit` Threads erreicht sind.
    fn add(&mut self, thread: Box<Thread>, limit: usize) -> Option<usize> {
        let index = match self.threads.iter().position(Option::is_none) {
            Some(index) => index,
            None if self.threads.len() < MAX_THREADS => {
                self.threads.push(None);
                self.threads.len() - 1
            }
            None => return None,
        };
        if index >= limit {
            return None;
        }
        self.threads[index] = Some(thread);
        Some(index)
    }
}

fn thread(name: Cow<'static, str>, priority: u8, work: Option<Work>, for_program: bool)
    -> Option<Box<Thread>> {
    let mut thread = Thread {
        name, priority, base: priority, boost: 0, state: State::Running, stack_pointer: 0, work: None,
        _stack: None, next: None, previous: None, ready_since: 0, rest: 0, runtime: 0, core: 0, allowed: u64::MAX, deadline: FOREVER, event: core::ptr::null(),
        several: None, taken: 0,
        mutex: core::ptr::null(), signaled: false, held: core::ptr::null(),
        program: None, interruptible: false, revocable: false,
    };
    if let Some(work) = work {
        let stack = Stack::new(for_program)?;
        // So, wie `switch_stack` es vorfinden will: r15 r14 r13 r12 rbx rbp, Rücksprung.
        let frame = [0, 0, 0, 0, 0, 0, thread_start as *const () as u64];
        thread.stack_pointer = stack.top() - size_of_val(&frame) as u64;
        unsafe { (thread.stack_pointer as *mut [u64; 7]).write(frame) };
        thread._stack = Some(stack);
        thread.work = Some(work);
    }
    Some(Box::new(thread))
}

/// Macht den laufenden Ablauf zu Thread 0. Danach dürfen Interrupts an sein.
pub fn init() {
    stacks::init(MAX_THREADS); // vor dem ersten Stapel, sonst läge er immer gleich
    let first = thread("Eingabe".into(), INTERACTIVE, None, false).unwrap();
    let idle: Work = Box::new(|| rest());
    let idle = thread("Leerlauf".into(), IDLE, Some(idle), false).expect("Speicher voll");
    {
        let mut s = SCHEDULER.lock();
        s.threads.reserve_exact(MAX_THREADS);
        s.dead.reserve_exact(MAX_THREADS);
        s.watching.reserve_exact(MAX_THREADS);
        s.sleeping.reserve_exact(MAX_THREADS);
        s.add(first, MAX_THREADS);
        s.cores[0].idle = s.add(idle, MAX_THREADS).unwrap();
        s.cores[0].running_since = time::now();
        s.cores[0].slice_end = s.cores[0].running_since + SLICE;
    }
    unsafe { asm!("sti", options(nostack)) };
}

/// Was ein Kern tut, wenn es nichts zu tun gibt
fn rest() -> ! {
    loop {
        clean_up();
        unsafe { asm!("hlt", options(nomem, nostack)) };
    }
}

/// Legt den Leerlauf eines weiteren Kerns an. Er startet gleich darin. Liefert das obere Ende seines Stapels.
pub fn prepare_core(core: usize) -> Option<u64> {
    let mut idle = thread("Leerlauf".into(), IDLE, None, false)?;
    let stack = Stack::new(false)?;
    let top = stack.top();
    (idle._stack, idle.core) = (Some(stack), core);
    let mut s = SCHEDULER.lock();
    let index = s.add(idle, MAX_THREADS)?;
    (s.cores[core].idle, s.cores[core].current) = (index, index);
    Some(top)
}
/// Ab jetzt bekommt er Arbeit.
pub fn open_core(core: usize) {
    let mut s = SCHEDULER.lock();
    let now = time::now();
    (s.cores[core].running_since, s.cores[core].since) = (now, now);
    s.online |= 1 << core;
    s.schedule();
}
/// Der Leerlauf eines weiteren Kerns
pub fn run_core(core: usize) -> ! {
    while !SCHEDULER.lock().is_online(core) {
        // Für die anderen gehört er schon dazu, sie warten also womöglich auf ihn.
        tlb::serve();
        core::hint::spin_loop();
    }
    // Was sich vorher geändert hat, hat ihm niemand gesagt.
    unsafe { tlb::everything() };
    unsafe { asm!("sti", options(nostack)) };
    tick();
    rest()
}

/// Gibt den Speicher beendeter Threads frei. Selbst können sie das nicht, sie
/// stehen beim Beenden noch auf ihrem Stapel.
pub fn clean_up() {
    loop {
        let thread = {
            let mut s = SCHEDULER.lock();
            let Some(index) = s.dead.pop() else { return };
            s.threads[index].take()
        };
        drop(thread);
    }
}

pub struct Handle(Arc<Event>);
impl Handle {
    /// Wartet, bis der Thread fertig ist.
    #[cfg_attr(not(feature = "selftest"), allow(dead_code))]
    pub fn join(self) {
        self.0.wait(FOREVER);
    }
}

/// Startet einen Thread. `None` bei Speichermangel.
pub fn spawn(name: &'static str, priority: u8, work: impl FnOnce() + Send + 'static)
    -> Option<Handle> {
    assert!((1..32).contains(&priority), "ungültige Priorität");
    clean_up();
    let finished = Arc::new(Event::new(true));
    let signal = finished.clone();
    let new = thread(name.into(), priority, Some(Box::new(move || {
        work();
        signal.signal();
    })), false)?;
    let mut s = SCHEDULER.lock();
    let index = s.add(new, MAX_THREADS)?;
    s.make_ready(index);
    s.schedule();
    Some(Handle(finished))
}

/// Startet den Kernel-Teil eines Programm-Threads. Er wechselt über `process::enter`
/// ins Programm.
pub fn spawn_program(program: Arc<process::Thread>, priority: u8) -> Result<(), Status> {
    clean_up();
    let name = String::from(&*program.process.name);
    let mut new = thread(name.into(), priority, Some(Box::new(|| {})), true)
        .ok_or(Status::NO_MEMORY)?;
    let (roots, affinity) = (Some(program.process.roots()), program.process.clone());
    new.program = Some(Program { thread: program, roots, float: Box::new(cpu::FloatState::new()) });
    let mut s = SCHEDULER.lock();
    // Unter der Sperre, sonst entginge der neue Thread einer Änderung, die gerade alle anderen trifft.
    new.allowed = affinity.affinity.load(Relaxed);
    let index = s.add(new, MAX_PROGRAM_THREADS).ok_or(Status::TOO_MANY_THREADS)?;
    s.make_ready(index);
    s.schedule();
    Ok(())
}

/// Programm-Thread, der gerade läuft. `None` bei Threads des Kernels.
pub fn program() -> Option<Arc<process::Thread>> {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    s.thread(current).program.as_ref().map(|p| p.thread.clone())
}

/// Hält der laufende Thread keinen `Mutex`?
pub fn holds_nothing() -> bool {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    s.thread(current).held.is_null()
}

pub fn program_is_ending() -> bool {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    // Wer den Adressraum schon verlassen hat, räumt nur noch auf, und zwar zu Ende.
    s.thread(current).program.as_ref().is_some_and(|p| p.roots.is_some() && p.thread.is_ending())
}

/// Wie es für einen Thread weitergeht, der ins Programm zurückkehren will
pub enum Way {
    Back,
    /// Er ist angehalten.
    Wait,
    End,
}
pub fn program_way() -> Way {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    match &s.thread(current).program {
        Some(p) if p.roots.is_some() && p.thread.is_ending() => Way::End,
        Some(p) if unsafe { (*p.thread.released.state.get()).count } == 0 => Way::Wait,
        _ => Way::Back,
    }
}

/// Der laufende Thread verlässt den Adressraum seines Programms, damit der freigegeben
/// werden kann.
pub fn leave_program() {
    let mut s = SCHEDULER.lock();
    let current = s.current();
    if let Some(program) = &mut s.thread(current).program {
        program.roots = None;
    }
    unsafe { interrupts::set_roots(paging::kernel_roots()) };
}

/// Verbrauchte CPU-Zeit des aufrufenden Threads.
pub fn own_runtime() -> u64 {
    let s = SCHEDULER.lock();
    let (current, now) = (s.current(), time::now());
    let thread = s.threads[current].as_ref().expect("Thread gibt es nicht mehr");
    thread.runtime + s.running(thread, now)
}

/// Verbrauchte CPU-Zeit eines Threads, der noch läuft.
pub fn thread_runtime(program: &Arc<process::Thread>) -> Option<u64> {
    let s = SCHEDULER.lock();
    let now = time::now();
    let thread = s.threads.iter().flatten().find(|t| t.program.as_ref().is_some_and(|p| Arc::ptr_eq(&p.thread, program)))?;
    Some(thread.runtime + s.running(thread, now))
}

/// Verbrauchte CPU-Zeit aller laufenden Threads eines Prozesses.
pub fn runtime(process: u32) -> u64 {
    let s = SCHEDULER.lock();
    let now = time::now();
    s.threads.iter().filter_map(|t| {
        let t = t.as_ref()
            .filter(|t| t.program.as_ref().is_some_and(|p| p.roots.is_some() && p.thread.process.id == process))?;
        Some(t.runtime + s.running(t, now))
    }).sum()
}

/// Ruft `work` für jeden Thread eines Programms auf.
pub fn visit_programs(mut work: impl FnMut(&Arc<process::Thread>)) {
    let s = SCHEDULER.lock();
    s.threads.iter().flatten().filter_map(|t| t.program.as_ref()).for_each(|p| work(&p.thread));
}

/// Womit er ins Programm zurückkehren wird. `false`, solange er auf einem Kern läuft oder noch nie dort war.
pub fn registers_of(program: &process::Thread, frame: &mut interrupts::Frame, float: &mut cpu::FloatState) -> bool {
    let s = SCHEDULER.lock();
    let found = s.threads.iter().position(|t| t.as_ref().is_some_and(|t|
        t.program.as_ref().is_some_and(|p| core::ptr::eq(&*p.thread, program))));
    let Some(index) = found else { return false };
    if !program.entered.load(core::sync::atomic::Ordering::Acquire) || (0..MAX_CORES).any(|core| s.is_online(core) && s.cores[core].current == index) {
        return false;
    }
    let Some(thread) = &s.threads[index] else { return false };
    let (Some(program), Some(stack)) = (&thread.program, &thread._stack) else { return false };
    // Jeder Eintritt aus dem Programm legt die Register ganz oben ab. Solange er nicht läuft, ändert sie niemand.
    *frame = unsafe { (*((stack.top() - size_of::<interrupts::Frame>() as u64) as *const interrupts::Frame)).clone() };
    float.0 = program.float.0;
    true
}

/// Holt alle passenden Threads in den Kernel, die gerade auf einem anderen Kern im Programm laufen. Beim Rückweg sehen sie nach,
/// ob sie noch dürfen.
pub fn nudge(matches: impl Fn(&Arc<process::Thread>) -> bool) {
    SCHEDULER.lock().nudge(&matches);
}
impl Scheduler {
    fn nudge(&self, matches: &dyn Fn(&Arc<process::Thread>) -> bool) {
        let me = this_core();
        for core in (0..MAX_CORES).filter(|&core| core != me && self.is_online(core)) {
            let thread = self.threads[self.cores[core].current].as_ref();
            if thread.and_then(|thread| thread.program.as_ref()).is_some_and(|program| matches(&program.thread)) {
                apic::send(core, interrupts::RESCHEDULE);
            }
        }
    }
}

/// Bricht das Warten aller passenden Programm-Threads ab, damit sie ihr Ende bemerken.
pub fn interrupt(matches: impl Fn(&Arc<process::Thread>) -> bool) {
    let mut s = SCHEDULER.lock();
    for index in 0..s.threads.len() {
        let waiting = s.threads[index].as_ref().is_some_and(|t| t.state == State::Blocked
            && t.interruptible && t.program.as_ref().is_some_and(|p| matches(&p.thread)));
        if waiting {
            s.wake(index, false);
        }
    }
    s.nudge(&matches);
    s.schedule();
}

/// Ends the input or output this thread is waiting for right now. `false`, if there is none.
pub fn call_off(program: &Arc<process::Thread>) -> bool {
    let mut s = SCHEDULER.lock();
    let found = s.threads.iter().position(|t| t.as_ref().is_some_and(|t| t.state == State::Blocked && t.revocable
        && t.program.as_ref().is_some_and(|p| Arc::ptr_eq(&p.thread, program))));
    if let Some(index) = found {
        s.wake(index, false);
        s.schedule();
    }
    found.is_some()
}

/// Jetzige und eigentliche Priorität, solange es ihn gibt
pub fn priority_of(program: &Arc<process::Thread>) -> Option<(u8, u8)> {
    let s = SCHEDULER.lock();
    let mut threads = s.threads.iter().flatten();
    threads.find(|t| t.program.as_ref().is_some_and(|p| Arc::ptr_eq(&p.thread, program))).map(|t| (t.priority, t.base))
}
pub fn set_priority(program: &Arc<process::Thread>, priority: u8) {
    let mut s = SCHEDULER.lock();
    let found = s.threads.iter().position(|t| t.as_ref().is_some_and(|t|
        t.program.as_ref().is_some_and(|p| Arc::ptr_eq(&p.thread, program))));
    let Some(index) = found else { return };
    let thread = s.thread(index);
    (thread.base, thread.boost) = (priority, 0);
    let new = s.effective_priority(index);
    let thread = s.thread(index);
    let old = core::mem::replace(&mut thread.priority, new);
    if thread.state == State::Ready && old != new {
        let queue: *mut Queue = &mut s.ready[old as usize];
        s.unlink(queue, index);
        let queue: *mut Queue = &mut s.ready[new as usize];
        s.push(queue, index);
    }
    let mutex = s.thread(index).mutex;
    s.inherit(mutex, new);
    s.schedule();
}

/// Stellt den Zeitgeber dieses Kerns neu, wenn sich geändert hat, was der laufende Thread braucht.
pub fn look_again() {
    SCHEDULER.lock().schedule();
}
/// Gibt den Rest der Zeitscheibe ab.
pub fn give_way() {
    let mut s = SCHEDULER.lock();
    s.cores[this_core()].slice_end = 0;
    s.schedule();
}

pub fn sleep_until(deadline: u64) {
    if deadline > time::now() {
        SCHEDULER.lock().block(deadline);
    }
}

/// Vom Zeitgeber-Interrupt und nach `Event::set`.
pub fn tick() {
    SCHEDULER.lock().schedule();
}

/// Ein Thread eines Programms, wie er gerade dasteht
pub struct Seen {
    pub priority: u8,
    pub base: u8,
    pub state: State,
    pub runtime: u64,
}
/// Alle Threads von Programmen, die noch im Programm sind
pub fn seen() -> Vec<(Arc<process::Thread>, Seen)> {
    // Platz vorher besorgen, unter der Sperre des Schedulers wartet der ganze PC.
    let count = SCHEDULER.lock().threads.len();
    let mut found = Vec::with_capacity(count + 8);
    let s = SCHEDULER.lock();
    let now = time::now();
    for thread in &s.threads {
        let Some(thread) = thread else { continue };
        let Some(program) = thread.program.as_ref().filter(|program| program.roots.is_some()) else { continue };
        if found.len() < found.capacity() {
            let runtime = thread.runtime + s.running(thread, now);
            found.push((program.thread.clone(), Seen { priority: thread.priority, base: thread.base, state: thread.state, runtime }));
        }
    }
    found
}
/// Je Kern: Zeit, seit er mitmacht, davon Leerlauf und Programme. Alles aus demselben Augenblick, sonst liefe eine daraus
/// berechnete Zeit manchmal rückwärts.
pub fn core_times() -> Vec<[u64; 3]> {
    let mut found = Vec::with_capacity(MAX_CORES); // vorher, siehe `seen`
    let s = SCHEDULER.lock();
    let now = time::now();
    for core in (0..MAX_CORES).filter(|&core| s.is_online(core)) {
        let core = &s.cores[core];
        let idle = s.threads[core.idle].as_ref().map_or(0, |thread| thread.runtime + s.running(thread, now));
        let current = s.threads[core.current].as_ref().filter(|thread| thread.program.is_some());
        found.push([now.saturating_sub(core.since), idle, core.programs + current.map_or(0, |thread| s.running(thread, now))]);
    }
    found
}
/// So oft wechselte bisher der Thread.
pub fn switches() -> u64 {
    SCHEDULER.lock().switches
}
/// Kerne, die mitmachen, ein Bit je Kern
pub fn online() -> u64 {
    SCHEDULER.lock().online
}

/// Auf diesen Kernen darf ein Thread laufen.
pub fn affinity(program: &Arc<process::Thread>) -> u64 {
    let s = SCHEDULER.lock();
    let thread = s.threads.iter().flatten().find(|t| t.program.as_ref().is_some_and(|p| Arc::ptr_eq(&p.thread, program)));
    thread.map_or(0, |thread| thread.allowed) & s.online
}
/// Dasselbe für einen Thread, aber nie mehr, als sein Prozess darf. Geprüft unter der Sperre, sonst käme eine Änderung des Prozesses
/// dazwischen. Liefert, ob es geklappt hat.
pub fn set_thread_affinity(program: &Arc<process::Thread>, allowed: u64) -> bool {
    let mut s = SCHEDULER.lock();
    if allowed == 0 || allowed & !(program.process.affinity.load(Relaxed) & s.online) != 0 {
        return false;
    }
    s.limit(|other| Arc::ptr_eq(other, program), allowed);
    true
}
/// Beschränkt alle passenden Threads auf diese Kerne. Wer gerade auf einem anderen läuft, wechselt sofort.
pub fn set_affinity(matches: impl Fn(&Arc<process::Thread>) -> bool, allowed: u64) {
    SCHEDULER.lock().limit(matches, allowed);
}
impl Scheduler {
    fn limit(&mut self, matches: impl Fn(&Arc<process::Thread>) -> bool, allowed: u64) {
        for index in 0..self.threads.len() {
            let Some(thread) = &mut self.threads[index] else { continue };
            if thread.program.as_ref().is_some_and(|program| matches(&program.thread)) {
                thread.allowed = allowed;
                let (core, running) = (thread.core, thread.state == State::Running);
                if running && allowed >> core & 1 == 0 && core != this_core() {
                    self.kick(core);
                }
            }
        }
        self.schedule();
    }
}

struct Signal {
    /// Wie oft noch jemand ohne Warten durchkommt. Bei Ereignissen 0 oder 1.
    count: u32,
    waiters: Queue,
    /// Threads, die über `wait_several` auch auf dieses hier warten.
    watchers: u32,
    /// Ändert sich mit jedem Signal, siehe `Event::turn`.
    turn: u32,
}

/// Ereignis, auf das Threads warten können. Wie bei Windows in drei Arten: `manual` weckt
/// alle und bleibt gesetzt, ein automatisches weckt genau einen, und eine Semaphore zählt
/// bis `limit`.
pub struct Event {
    manual: bool,
    limit: u32,
    /// Zugriff nur mit gesperrtem SCHEDULER.
    state: UnsafeCell<Signal>,
}
unsafe impl Sync for Event {}
unsafe impl Send for Event {}

impl Event {
    pub const fn new(manual: bool) -> Self {
        Event {
            manual,
            limit: 1,
            state: UnsafeCell::new(Signal { count: 0, waiters: Queue::new(), watchers: 0, turn: 0 }),
        }
    }

    pub const fn semaphore(count: u32, limit: u32) -> Self {
        let state = Signal { count, waiters: Queue::new(), watchers: 0, turn: 0 };
        Event { manual: false, limit, state: UnsafeCell::new(state) }
    }

    /// Auch aus Interrupts erlaubt. Weckt es einen wichtigeren Thread, läuft der sofort.
    /// Liefert, ob es schon gesetzt war.
    pub fn signal(&self) -> bool {
        let mut s = SCHEDULER.lock();
        let old = self.raise(&mut s, 1);
        s.schedule();
        old != 0
    }

    /// Wie `signal`, aber der Aufrufer läuft auf jeden Fall weiter. Muss er mehrere
    /// Threads wecken, würde sonst schon der erste ihn verdrängen und die übrigen
    /// blieben liegen. Danach `tick` aufrufen.
    pub fn set(&self) {
        self.raise(&mut SCHEDULER.lock(), 1);
    }

    /// Erhöht eine Semaphore. Liefert den alten Stand, `None` falls das zu viel wäre.
    pub fn release(&self, count: u32) -> Option<u32> {
        let mut s = SCHEDULER.lock();
        if count > self.limit - unsafe { (*self.state.get()).count } {
            return None;
        }
        let old = self.raise(&mut s, count);
        s.schedule();
        Some(old)
    }

    fn raise(&self, s: &mut Scheduler, mut count: u32) -> u32 {
        let state = unsafe { &mut *self.state.get() };
        let old = state.count;
        state.turn = state.turn.wrapping_add(1);
        while let Some(index) = state.waiters.head.filter(|_| self.manual || count > 0) {
            s.unlink(&mut state.waiters, index);
            s.wake(index, true);
            if !self.manual {
                count -= 1;
            }
        }
        state.count = old.saturating_add(count).min(self.limit);
        if state.count > 0 && state.watchers > 0 {
            s.wake_watchers();
        }
        old
    }

    pub fn is_set(&self) -> bool {
        self.count() != 0
    }
    pub fn count(&self) -> u32 {
        let _s = SCHEDULER.lock();
        unsafe { (*self.state.get()).count }
    }
    pub fn limit(&self) -> u32 {
        self.limit
    }
    pub fn is_manual(&self) -> bool {
        self.manual
    }
    /// Liefert, ob es gesetzt war.
    pub fn reset(&self) -> bool {
        let _s = SCHEDULER.lock();
        core::mem::take(unsafe { &mut (*self.state.get()).count }) != 0
    }

    /// Liefert `false`, wenn vorher `deadline` erreicht ist.
    pub fn wait(&self, deadline: u64) -> bool {
        self.wait_inner(deadline, false, None)
    }

    /// Wie `wait`, endet aber auch, sobald das wartende Programm beendet wird.
    pub fn wait_program(&self, deadline: u64) -> bool {
        self.wait_inner(deadline, true, None)
    }

    /// Stand für `wait_change`. Wer unter einer Sperre nachsieht und nichts findet, merkt ihn sich dort und wartet danach.
    /// Mit `reset` ginge das nur, solange alle auf dasselbe warten: Sonst löscht einer das Signal, das ein anderer noch
    /// nicht gesehen hat, und der schläft für immer.
    pub fn turn(&self) -> u32 {
        let _s = SCHEDULER.lock();
        unsafe { (*self.state.get()).turn }
    }

    /// Wie `wait_program`, wartet aber auf das erste Signal nach `turn`. Nur für Ereignisse, die alle wecken.
    pub fn wait_change(&self, turn: u32, deadline: u64) -> bool {
        self.wait_inner(deadline, true, Some(turn))
    }
    /// The same for input and output that `call_off` can end. Then it returns `false`.
    pub fn wait_revocable(&self, turn: u32) -> bool {
        let mark = |on| {
            let mut s = SCHEDULER.lock();
            let current = s.current();
            s.thread(current).revocable = on;
        };
        mark(true);
        let signaled = self.wait_inner(FOREVER, true, Some(turn));
        mark(false);
        signaled
    }

    fn wait_inner(&self, deadline: u64, interruptible: bool, since: Option<u32>) -> bool {
        let mut s = SCHEDULER.lock();
        let state = unsafe { &mut *self.state.get() };
        if since.is_some_and(|turn| turn != state.turn) {
            return true;
        }
        if since.is_none() && state.count > 0 {
            state.count -= u32::from(!self.manual);
            return true;
        }
        if !s.may_wait(deadline, interruptible) {
            return false;
        }
        let current = s.current();
        s.thread(current).event = self;
        s.push(&mut state.waiters, current);
        s.block(deadline);
        s.thread(current).signaled
    }
}

/// Wartet auf eines von mehreren Ereignissen oder auf `all`e gemeinsam. Liefert, welches
/// es war (bei `all` 0), `None` bei Zeitablauf oder Ende des Programms. Verbraucht wird
/// entweder alles Verlangte oder nichts. `events` darf kein Ereignis doppelt enthalten.
pub fn wait_several(events: &[&Event], all: bool, deadline: u64) -> Option<usize> {
    let mut s = SCHEDULER.lock();
    // Die Lebensdauer verlängern ist erlaubt, siehe unten.
    let events: &[&'static Event] = unsafe { core::mem::transmute(events) };
    let several = Several { events, all };
    if let Some(index) = unsafe { several.take() } {
        return Some(index);
    }
    if !s.may_wait(deadline, true) {
        return None;
    }
    for event in events {
        unsafe { (*event.state.get()).watchers += 1 };
    }
    let current = s.current();
    // `events` lebt auf unserem Stapel und bleibt gültig, bis `wake` das hier austrägt.
    s.thread(current).several = Some(several);
    s.watching.push(current);
    s.block(deadline);
    let thread = s.thread(current);
    thread.signaled.then_some(thread.taken)
}

/// Worauf ein Thread über `wait_several` wartet.
#[derive(Clone, Copy)]
struct Several {
    events: *const [&'static Event],
    all: bool,
}
impl Several {
    unsafe fn take(&self) -> Option<usize> {
        let events = &*self.events;
        let ready = |event: &&Event| (*event.state.get()).count > 0;
        let consume = |event: &Event| (*event.state.get()).count -= u32::from(!event.manual);
        if self.all {
            events.iter().all(ready).then(|| events.iter().for_each(|event| consume(event)))?;
            return Some(0);
        }
        let index = events.iter().position(ready)?;
        consume(events[index]);
        Some(index)
    }
}

impl Scheduler {
    /// Merkt sich, ob das Warten abgebrochen werden darf, und prüft, ob es sich lohnt.
    fn may_wait(&mut self, deadline: u64, interruptible: bool) -> bool {
        if deadline <= time::now() {
            return false;
        }
        let current = self.current();
        let thread = self.thread(current);
        // Unter der Sperre prüfen, sonst ginge ein Abbruch genau jetzt verloren.
        if interruptible && thread.program.as_ref().is_some_and(|p| p.thread.is_ending()) {
            return false;
        }
        thread.interruptible = interruptible;
        true
    }

    /// Weckt der Reihe nach alle, deren Wunsch jetzt erfüllt ist.
    fn wake_watchers(&mut self) {
        let mut at = 0;
        while let Some(&index) = self.watching.get(at) {
            let several = self.thread(index).several.expect("Wartender ohne Ereignisse");
            match unsafe { several.take() } {
                Some(taken) => {
                    self.thread(index).taken = taken;
                    self.wake(index, true); // trägt ihn aus `watching` aus
                }
                None => at += 1,
            }
        }
    }
}

struct Lock {
    owner: Option<usize>,
    waiters: Queue,
    next_held: *const UnsafeCell<Lock>,
}

/// Sperre, bei der Wartende schlafen. Für längere Arbeiten wie Bildschirmausgaben.
/// Wer sie hält, erbt die Priorität des wichtigsten Wartenden, mindestens `CONTENDED`. Sonst könnte ein
/// unwichtiger Thread einen wichtigen beliebig lange aufhalten.
pub struct Mutex<T> {
    lock: UnsafeCell<Lock>,
    value: UnsafeCell<T>,
}
unsafe impl<T: Send> Sync for Mutex<T> {}
unsafe impl<T: Send> Send for Mutex<T> {}

pub struct MutexGuard<'a, T>(&'a Mutex<T>);

impl Scheduler {
    /// Die eigene Priorität oder die des wichtigsten Threads, der auf uns wartet, dann aber mindestens `CONTENDED`.
    fn effective_priority(&mut self, index: usize) -> u8 {
        let thread = self.thread(index);
        let (mut highest, mut mutex) = (thread.base + thread.boost, thread.held);
        while !mutex.is_null() {
            let lock = unsafe { &*(*mutex).get() };
            let mut at = lock.waiters.head;
            while let Some(waiting) = at {
                let thread = self.thread(waiting);
                highest = highest.max(thread.priority).max(CONTENDED);
                at = thread.next;
            }
            mutex = lock.next_held;
        }
        highest
    }

    fn inherit(&mut self, mut mutex: *const UnsafeCell<Lock>, priority: u8) {
        while !mutex.is_null() {
            let Some(owner) = (unsafe { (*(*mutex).get()).owner }) else { return };
            let priority = priority.max(CONTENDED);
            let thread = self.thread(owner);
            if thread.priority >= priority {
                return;
            }
            let old = core::mem::replace(&mut thread.priority, priority) as usize;
            let (state, waits_for) = (thread.state, thread.mutex);
            if state == State::Ready {
                let queue: *mut Queue = &mut self.ready[old];
                self.unlink(queue, owner);
                let queue: *mut Queue = &mut self.ready[priority as usize];
                self.push(queue, owner);
            }
            mutex = waits_for;
        }
    }
}

impl<T> Mutex<T> {
    pub const fn new(value: T) -> Self {
        Mutex {
            lock: UnsafeCell::new(Lock { owner: None, waiters: Queue::new(), next_held: core::ptr::null() }),
            value: UnsafeCell::new(value),
        }
    }

    pub fn lock(&self) -> MutexGuard<'_, T> {
        let mut s: Guard<Scheduler> = SCHEDULER.lock();
        let lock = unsafe { &mut *self.lock.get() };
        let current = s.current();
        let Some(owner) = lock.owner else {
            lock.owner = Some(current);
            // Vor `init` gibt es noch keine Threads.
            if let Some(Some(thread)) = s.threads.get_mut(current) {
                lock.next_held = core::mem::replace(&mut thread.held, &self.lock);
            }
            return MutexGuard(self);
        };
        assert!(owner != current, "Thread wartet auf seine eigene Sperre");
        let thread = s.thread(current);
        thread.mutex = &self.lock;
        let priority = thread.priority;
        s.inherit(&self.lock, priority);
        s.push(&mut lock.waiters, current);
        // `unlock` übergibt die Sperre direkt an uns.
        s.block(FOREVER);
        MutexGuard(self)
    }

    /// Zugriff ohne Sperre, nur für den Fehlerbildschirm.
    pub fn force(&self) -> *mut T {
        self.value.get()
    }
}

impl<T> Deref for MutexGuard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.0.value.get() }
    }
}
impl<T> DerefMut for MutexGuard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.0.value.get() }
    }
}
impl<T> Drop for MutexGuard<'_, T> {
    fn drop(&mut self) {
        let mut s = SCHEDULER.lock();
        let current = s.current();
        let released: *const UnsafeCell<Lock> = &self.0.lock;
        let lock = unsafe { &mut *self.0.lock.get() };
        if let Some(Some(thread)) = s.threads.get_mut(current) {
            // Aus der Liste nehmen. Meist steht sie ganz vorne.
            let mut link = &mut thread.held;
            while !link.is_null() && *link != released {
                link = unsafe { &mut (*(**link).get()).next_held };
            }
            if !link.is_null() {
                *link = lock.next_held;
            }
        }
        lock.next_held = core::ptr::null();
        // Der Reihe nach, nicht nach Priorität. Sonst könnten wenige wichtige Threads, die
        // ständig sperren, alle anderen für immer aussperren.
        let next = lock.waiters.head;
        lock.owner = next;
        if let Some(index) = next {
            s.unlink(&mut lock.waiters, index);
            lock.next_held = core::mem::replace(&mut s.thread(index).held, released);
            // Der neue Besitzer erbt von denen, die noch warten.
            let priority = s.effective_priority(index);
            s.thread(index).priority = priority;
            s.wake(index, true);
        }
        if !s.threads.is_empty() {
            // Nur behalten, was andere gehaltene Sperren noch verlangen.
            let priority = s.effective_priority(current);
            s.thread(current).priority = priority;
        }
        s.schedule();
    }
}
