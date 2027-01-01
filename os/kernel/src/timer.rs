// SPDX-License-Identifier: GPL-2.0-or-later
//! Zeitgeber, auf die Programme warten können. Ein einziger Thread wartet auf den nächsten, der fällig wird.
use crate::{scheduler::{self, Event, Mutex, INTERACTIVE}, sync::SpinLock, time::{self, SystemTime}};
use alloc::{collections::BTreeMap, sync::{Arc, Weak}};
use core::sync::atomic::{AtomicU64, Ordering::Relaxed};

pub struct Timer {
    /// Abgelaufen
    pub over: Event,
    number: u64,
    /// Welche Liste und welcher Zeitpunkt darin. Ändert sich nur mit gesperrtem `PLAN`.
    place: SpinLock<Option<(usize, u64)>>,
}
struct Due {
    timer: Weak<Timer>,
    /// In Millisekunden, 0 = nur einmal
    period: u32,
}
type List = BTreeMap<(u64, u64), Due>;
/// Nach `time::now()` und nach der Uhr. Wird sie gestellt, verschieben sich nur die zweiten.
const AFTER: usize = 0;
const AT: usize = 1;
static PLAN: Mutex<[List; 2]> = Mutex::new([List::new(), List::new()]);
static CHANGED: Event = Event::new(false);

pub fn init() {
    scheduler::spawn("Zeitgeber", INTERACTIVE, run).expect("Speicher voll");
}
/// Die Uhr wurde gestellt.
pub fn look_again() {
    CHANGED.signal();
}

impl Timer {
    /// `manual`: Bleibt abgelaufen, bis ihn jemand neu stellt, sonst weckt er genau einen.
    pub fn new(manual: bool) -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        Timer { over: Event::new(manual), number: NEXT.fetch_add(1, Relaxed), place: SpinLock::new(None) }
    }
    /// `due` wie bei NT: negativ ab jetzt, sonst eine Uhrzeit. Liefert, ob er gerade abgelaufen war.
    pub fn set(self: &Arc<Self>, due: i64, period: u32) -> bool {
        let mut plan = PLAN.lock();
        self.leave(&mut plan);
        let old = self.over.reset();
        let (list, time) = match due {
            ..0 => (AFTER, time::now().saturating_add(due.unsigned_abs().saturating_mul(100))),
            _ => (AT, due as u64),
        };
        self.enter(&mut plan, list, time, period);
        drop(plan);
        CHANGED.signal();
        old
    }
    /// Ob er abgelaufen ist, bleibt, wie es war.
    pub fn cancel(&self) -> bool {
        self.leave(&mut PLAN.lock());
        self.over.is_set()
    }
    /// Wie lange noch, in Schritten von 100 ns. Ohne Auftrag und nach dem einzigen Mal 0.
    pub fn left(&self) -> i64 {
        let _plan = PLAN.lock();
        let place = *self.place.lock();
        match place {
            Some((AFTER, time)) => (time as i64 - time::now() as i64) / 100,
            Some((_, time)) => time as i64 - SystemTime::now().0 as i64,
            None => 0,
        }
    }
    fn enter(self: &Arc<Self>, plan: &mut [List; 2], list: usize, time: u64, period: u32) {
        *self.place.lock() = Some((list, time));
        plan[list].insert((time, self.number), Due { timer: Arc::downgrade(self), period });
    }
    fn leave(&self, plan: &mut [List; 2]) {
        let place = self.place.lock().take();
        if let Some((list, time)) = place {
            plan[list].remove(&(time, self.number));
        }
    }
}
impl Drop for Timer {
    fn drop(&mut self) {
        self.leave(&mut PLAN.lock());
    }
}

/// Lässt einen fälligen Zeitgeber ablaufen. Ist keiner fällig, kommt zurück, wann der nächste es ist.
fn next() -> Result<Option<Arc<Timer>>, u64> {
    let mut plan = PLAN.lock();
    let (now, clock) = (time::now(), SystemTime::now().0);
    let mut soonest = u64::MAX;
    for (list, reached) in [(AFTER, now), (AT, clock)] {
        let Some((&(time, _), _)) = plan[list].first_key_value() else { continue };
        if time > reached {
            let wait = if list == AT { (time - clock).saturating_mul(100) } else { time - now };
            soonest = soonest.min(now.saturating_add(wait));
            continue;
        }
        let Some((_, due)) = plan[list].pop_first() else { continue };
        // Sein letztes Handle geht vielleicht gerade zu, dann räumt `drop` nichts mehr weg.
        let Some(timer) = due.timer.upgrade() else { return Ok(None) };
        *timer.place.lock() = None;
        if due.period != 0 {
            // Wie bei Windows vom letzten Mal an gerechnet, damit sich nichts aufsummiert. Verpasstes holt er nicht nach.
            let step = u64::from(due.period) * 1_000_000;
            let start = if list == AFTER { time } else { now };
            timer.enter(&mut plan, AFTER, (start + step).max(now), due.period);
        }
        // Noch mit der Sperre: Wer ihn danach abstellt, bekommt kein verspätetes Signal.
        timer.over.set();
        return Ok(Some(timer));
    }
    Err(soonest)
}
fn run() {
    loop {
        // Vielleicht war das der letzte Verweis, dann braucht `drop` die Sperre selbst.
        match next() {
            Ok(timer) => drop(timer),
            Err(soonest) => {
                CHANGED.wait(soonest);
            }
        }
    }
}
