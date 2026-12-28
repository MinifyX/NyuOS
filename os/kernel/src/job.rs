// SPDX-License-Identifier: GPL-2.0-or-later
//! Jobs: Gruppen von Prozessen mit gemeinsamen Grenzen. Browser sperren damit ihre Hilfsprozesse ein.
//!
//! Wer einmal in einem Job ist, kommt nicht mehr heraus, und was er startet, ist auch darin. Jobs lassen sich
//! verschachteln: Ein Prozess gehört dann zu seinem Job und zu allen darüber, und es gelten die Grenzen von allen.
//!
//! Sperren in dieser Reihenfolge: `CHANGE`, Adressraum eines Prozesses, `Job::state`, `Job::port`.
use crate::{object::Completion, process::{self, Process}, scheduler::{Event, Mutex}, memory::PAGE};
use alloc::{collections::BTreeMap, sync::{Arc, Weak}, vec::Vec};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
use nt::{job::*, system::CLASSES, Status};

/// Wer kommt und geht. Solange das gesperrt ist, ändert sich nicht, wer zu welchem Job gehört.
static CHANGE: Mutex<()> = Mutex::new(());
/// Tiefer verschachtelt nur, wer etwas Böses will.
const DEEPEST: usize = 64;

pub struct Job {
    /// Steht nur einmal fest und ändert sich dann nie mehr.
    parent: Mutex<Option<Arc<Job>>>,
    state: Mutex<State>,
    /// Wohin Meldungen gehen, und der Schlüssel dazu
    port: Mutex<Option<(Arc<Completion>, u64)>>,
    /// Belegte Seiten aller Prozesse, die meisten je zugleich, die meisten eines Prozesses
    used: AtomicU64,
    most: [AtomicU64; 2],
    /// Höchstens so viele Bytes je Prozess und zusammen, 0 = unbegrenzt
    bounds: [AtomicU64; 2],
    /// Nur eine feste Zeitgrenze würde es melden, und die gibt es noch nicht.
    pub over: Event,
}
#[derive(Default)]
struct State {
    processes: BTreeMap<u32, Weak<Process>>,
    limits: Limits,
    /// Was an der Oberfläche verboten ist
    surface: u32,
    total: u32,
    /// CPU-Zeit, fehlende Seiten und Zugriffe derer, die schon fertig sind
    past: Counts,
    /// Der letzte Zugang ist zu, und damit ist alles darin am Ende.
    dead: bool,
}
#[derive(Clone, Copy, Default)]
struct Counts {
    time: u64,
    faults: u64,
    traffic: [[u64; 3]; 2],
}
impl Counts {
    fn add(&mut self, process: &Process) {
        self.time += process.runtime.load(Relaxed) + crate::scheduler::runtime(process.id);
        self.faults += process.usage.faults.load(Relaxed);
        let traffic = process.traffic.numbers();
        self.traffic.iter_mut().flatten().zip(traffic.iter().flatten()).for_each(|(all, own)| *all = all.saturating_add(*own));
    }
}

/// Was ein Prozess davon weiß
#[derive(Default)]
pub struct Member {
    job: Option<Arc<Job>>,
    /// Er ist fertig und kommt nirgends mehr hinein.
    gone: bool,
    /// Der Job selbst hat ihn beendet. Einzeln gemeldet wird das nicht.
    swept: bool,
}

/// Der Zugang über Handles. Ist der letzte zu, enden je nach Merkmal alle Prozesse.
pub struct Access(pub Arc<Job>);
impl Drop for Access {
    fn drop(&mut self) {
        let _change = CHANGE.lock();
        let sweep = {
            let mut state = self.0.state.lock();
            state.dead = state.limits.flags & KILL_ON_CLOSE != 0;
            state.dead
        };
        if sweep {
            self.0.sweep(Status::SUCCESS);
        }
    }
}

impl Job {
    pub fn new() -> Self {
        Job {
            parent: Mutex::new(None),
            state: Mutex::new(State { limits: Limits { class: 0x20, scheduling: 5, ..Limits::default() }, ..State::default() }),
            port: Mutex::new(None),
            used: AtomicU64::new(0),
            most: [AtomicU64::new(0), AtomicU64::new(0)],
            bounds: [AtomicU64::new(0), AtomicU64::new(0)],
            over: Event::new(true),
        }
    }
    /// Er selbst und alle darüber
    fn chain(self: &Arc<Self>) -> impl Iterator<Item = Arc<Job>> {
        core::iter::successors(Some(self.clone()), |job| job.parent.lock().clone())
    }
    /// Geht eine Meldung verloren, weil der Port voll ist, ist das wie bei Windows kein Fehler.
    fn tell(&self, message: u32, process: u32) {
        let port = self.port.lock().clone();
        if let Some((port, key)) = port {
            let _ = port.add([key, process.into(), 0, message.into()]);
        }
    }
    /// Beendet alles darin. `CHANGE` ist gesperrt.
    fn sweep(&self, status: Status) {
        let all: Vec<Arc<Process>> = self.state.lock().processes.values().filter_map(Weak::upgrade).collect();
        for process in all {
            process.member.lock().swept = true;
            process.terminate(status);
        }
    }
    /// Beendet alles darin für immer: Auch was gerade erst entsteht, kommt nicht mehr hinein.
    pub fn close(&self, status: Status) {
        let _change = CHANGE.lock();
        self.state.lock().dead = true;
        self.sweep(status);
    }
    pub fn terminate(&self, status: Status) {
        let _change = CHANGE.lock();
        self.sweep(status);
    }

    /// Nimmt einen Prozess auf. Ist er schon in einem anderen, wird dieser hier zu einem Teil davon, wenn das geht.
    pub fn enter(self: &Arc<Self>, process: &Arc<Process>) -> Result<(), Status> {
        let _change = CHANGE.lock();
        let (now, gone) = {
            let member = process.member.lock();
            (member.job.clone(), member.gone)
        };
        if gone || process.status() != Status::PENDING {
            return Err(Status::ACCESS_DENIED);
        }
        let mut joined: Vec<Arc<Job>> = self.chain().collect();
        if let Some(now) = &now {
            if now.chain().any(|job| Arc::ptr_eq(&job, self)) {
                return Ok(());
            }
            match joined.iter().position(|job| Arc::ptr_eq(job, now)) {
                Some(at) => joined.truncate(at),
                None => {
                    // Nur ein unbenutzter lässt sich noch irgendwo einhängen. In sich selbst liegt er dann sicher nicht.
                    if joined.len() > 1 || self.state.lock().total != 0 || now.chain().count() >= DEEPEST {
                        return Err(Status::ACCESS_DENIED);
                    }
                    *self.parent.lock() = Some(now.clone());
                }
            }
        }
        for job in &joined {
            let state = job.state.lock();
            if state.dead {
                return Err(Status::ACCESS_DENIED);
            }
            if state.limits.flags & ACTIVE_PROCESS != 0 && state.processes.len() >= state.limits.active as usize {
                drop(state);
                job.tell(ACTIVE_PROCESS_LIMIT, 0);
                return Err(Status::QUOTA_EXCEEDED);
            }
        }
        // Ab jetzt zählt sein Speicher mit. Fertig ist er noch nicht, sonst wäre `gone` gesetzt.
        if let Some(space) = process.space.lock().as_mut() {
            space.join(self.clone(), process.id, &joined);
        }
        process.member.lock().job = Some(self.clone());
        for job in &joined {
            {
                let mut state = job.state.lock();
                state.processes.insert(process.id, Arc::downgrade(process));
                state.total += 1;
            }
            job.tell(NEW_PROCESS, process.id);
        }
        if let Some(class) = class_of(self) {
            process.apply_priority(class);
        }
        Ok(())
    }

    /// Ändert die Grenzen. Ohne `bounds` ist es die kurze Angabe, dann bleibt, was nur die lange kennt.
    pub fn set_limits(self: &Arc<Self>, mut new: Limits, bounds: Option<[u64; 2]>) -> Result<(), Status> {
        const KNOWN: u32 = ACTIVE_PROCESS | PRIORITY_CLASS | PROCESS_MEMORY | JOB_MEMORY | DIE_ON_EXCEPTION | BREAKAWAY_OK | SILENT_BREAKAWAY | KILL_ON_CLOSE;
        if new.flags & !0x3fff != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        // Zeit, Arbeitsspeicher im engeren Sinn und CPUs lassen sich noch nicht begrenzen.
        if new.flags & !KNOWN != 0 {
            return Err(Status::NOT_SUPPORTED);
        }
        if new.flags & PRIORITY_CLASS != 0 {
            find_class(new.class).ok_or(Status::INVALID_PARAMETER)?;
        }
        let _change = CHANGE.lock();
        let all: Vec<Arc<Process>> = {
            let mut state = self.state.lock();
            let old = state.limits;
            if bounds.is_none() {
                new.flags |= old.flags & !0xff;
            }
            state.limits = Limits {
                active: if new.flags & ACTIVE_PROCESS != 0 { new.active } else { 0 },
                class: if new.flags & PRIORITY_CLASS != 0 { new.class } else { old.class },
                scheduling: old.scheduling,
                flags: new.flags,
            };
            state.processes.values().filter_map(Weak::upgrade).collect()
        };
        if let Some([each, all]) = bounds {
            for (bound, (flag, value)) in self.bounds.iter().zip([(PROCESS_MEMORY, each), (JOB_MEMORY, all)]) {
                bound.store(if new.flags & flag != 0 { value } else { 0 }, Relaxed);
            }
        }
        if new.flags & PRIORITY_CLASS != 0 {
            for process in all {
                let job = process.member.lock().job.clone();
                if let Some(class) = job.as_ref().and_then(class_of) {
                    process.apply_priority(class);
                }
            }
        }
        Ok(())
    }
    /// Grenzen, dann Speicher je Prozess und zusammen
    pub fn limits(&self) -> (Limits, [u64; 2]) {
        (self.state.lock().limits, self.bounds.each_ref().map(|bound| bound.load(Relaxed)))
    }
    /// Höchststände in Bytes: ein Prozess, alle zusammen
    pub fn peaks(&self) -> [u64; 2] {
        [&self.most[1], &self.most[0]].map(|most| most.load(Relaxed) * PAGE)
    }
    pub fn surface(&self) -> u32 {
        self.state.lock().surface
    }
    pub fn set_surface(&self, forbidden: u32) -> Result<(), Status> {
        if forbidden & !0xff != 0 {
            return Err(Status::INVALID_PARAMETER);
        }
        self.state.lock().surface = forbidden;
        Ok(())
    }
    /// Der Port lässt sich setzen, aber nicht gegen einen anderen tauschen.
    pub fn set_port(&self, port: Option<(Arc<Completion>, u64)>) -> Result<(), Status> {
        let mut own = self.port.lock();
        if own.is_some() && port.is_some() {
            return Err(Status::INVALID_PARAMETER);
        }
        let old = core::mem::replace(&mut *own, port);
        drop(own);
        drop(old);
        Ok(())
    }
    /// Nummern der laufenden Prozesse
    pub fn processes(&self) -> Vec<u32> {
        self.state.lock().processes.keys().copied().collect()
    }
    /// JOBOBJECT_BASIC_ACCOUNTING_INFORMATION und IO_COUNTERS
    pub fn accounting(&self) -> [u64; 12] {
        let (mut counts, total, all) = {
            let state = self.state.lock();
            (state.past, state.total, state.processes.values().filter_map(Weak::upgrade).collect::<Vec<_>>())
        };
        all.iter().for_each(|process| counts.add(process));
        let mut answer = [0; 12];
        let time = counts.time / 100;
        (answer[0], answer[2]) = (time, time);
        answer[4] = counts.faults & 0xffff_ffff | u64::from(total) << 32;
        answer[5] = all.len() as u64;
        answer[6..].copy_from_slice(counts.traffic.as_flattened());
        answer
    }

    /// Dürfen zu den `own` Seiten eines Prozesses noch `more` dazu? Wenn ja, zählen sie ab jetzt.
    pub fn take(self: &Arc<Self>, process: u32, own: u64, more: u64) -> Result<(), Status> {
        let mut done: Vec<Arc<Job>> = Vec::new();
        for job in self.chain() {
            let [each, all] = job.bounds.each_ref().map(|bound| bound.load(Relaxed) / PAGE);
            // Erst prüfen, dann zählen: Sonst scheiterten andere an etwas, das es gar nicht gibt.
            let taken = job.used.try_update(Relaxed, Relaxed, |used| Some(used + more).filter(|&now| all == 0 || now <= all));
            let message = match (each != 0 && own + more > each, taken) {
                (true, _) => {
                    if taken.is_ok() {
                        job.used.fetch_sub(more, Relaxed);
                    }
                    PROCESS_MEMORY_LIMIT
                }
                (_, Err(_)) => JOB_MEMORY_LIMIT,
                (_, Ok(before)) => {
                    let now = before + more;
                    job.most[0].fetch_max(now, Relaxed);
                    job.most[1].fetch_max(own + more, Relaxed);
                    done.push(job);
                    continue;
                }
            };
            for job in &done {
                job.used.fetch_sub(more, Relaxed);
            }
            job.tell(message, process);
            return Err(Status::COMMITMENT_LIMIT);
        }
        Ok(())
    }
    pub fn give_back(self: &Arc<Self>, pages: u64) {
        for job in self.chain() {
            job.used.fetch_sub(pages, Relaxed);
        }
    }
    /// Was er beim Eintreten schon belegt, zählt mit, auch über die Grenze.
    pub fn count(&self, pages: u64) {
        let now = self.used.fetch_add(pages, Relaxed) + pages;
        self.most[0].fetch_max(now, Relaxed);
        self.most[1].fetch_max(pages, Relaxed);
    }
}

fn find_class(class: u32) -> Option<(u8, u8)> {
    // Die Nummern von `SetPriorityClass`, in der Reihenfolge von `CLASSES`
    [0x40, 0x4000, 0x20, 0x8000, 0x80, 0x100].iter().position(|&known| known == class).map(|at| CLASSES[at])
}
/// Klasse, die der Job seinen Prozessen vorschreibt. Bei mehreren gilt die niedrigste.
fn class_of(job: &Arc<Job>) -> Option<(u8, u8)> {
    job.chain().filter_map(|job| {
        let limits = job.state.lock().limits;
        (limits.flags & PRIORITY_CLASS != 0).then(|| find_class(limits.class))?
    }).min_by_key(|class| class.1)
}

/// Der Job, zu dem ein Prozess gehört, der innerste
pub fn of(process: &Process) -> Option<Arc<Job>> {
    process.member.lock().job.clone()
}
pub fn is_in(process: &Process, job: Option<&Arc<Job>>) -> bool {
    of(process).is_some_and(|own| job.is_none_or(|job| own.chain().any(|one| Arc::ptr_eq(&one, job))))
}
/// Schreibt der Job die Priorität vor? Dann ändert sie sonst niemand.
pub fn fixes_priority(process: &Process) -> bool {
    of(process).as_ref().is_some_and(|job| class_of(job).is_some())
}
/// Verbietet einer seiner Jobs etwas davon?
pub fn forbids(process: &Process, what: u32) -> Result<(), Status> {
    let forbidden = of(process).is_some_and(|job| job.chain().any(|job| job.surface() & what != 0));
    if forbidden { Err(Status::ACCESS_DENIED) } else { Ok(()) }
}
/// Beendet ein Absturz ihn ohne Nachfrage?
pub fn dies_quietly(process: &Process) -> bool {
    of(process).is_some_and(|job| job.chain().any(|job| job.state.lock().limits.flags & DIE_ON_EXCEPTION != 0))
}
/// In welchen Job kommt, was dieser Prozess startet? `leave`: Es soll heraus.
pub fn for_child(process: &Process, leave: bool) -> Result<Option<Arc<Job>>, Status> {
    let Some(job) = of(process) else { return Ok(None) };
    let allowed = if leave { BREAKAWAY_OK | SILENT_BREAKAWAY } else { SILENT_BREAKAWAY };
    let stays = job.chain().find(|job| job.state.lock().limits.flags & allowed == 0);
    match stays {
        Some(stays) if leave && Arc::ptr_eq(&stays, &job) => Err(Status::ACCESS_DENIED),
        stays => Ok(stays),
    }
}
/// Ein Prozess ist fertig.
pub fn left(process: &Process) {
    let _change = CHANGE.lock();
    let (job, swept) = {
        let mut member = process.member.lock();
        member.gone = true;
        (member.job.clone(), member.swept)
    };
    let Some(job) = job else { return };
    let status = process.status();
    for job in job.chain() {
        let empty = {
            let mut state = job.state.lock();
            state.processes.remove(&process.id);
            state.past.add(process);
            state.processes.is_empty()
        };
        if !swept {
            job.tell(if process::is_crash(status) { ABNORMAL_EXIT } else { EXIT_PROCESS }, process.id);
        }
        if empty {
            job.tell(ACTIVE_PROCESS_ZERO, 0);
        }
    }
}
