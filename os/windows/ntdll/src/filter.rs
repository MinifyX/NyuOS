// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer jede Ausnahme zuerst und wer sie zuletzt sieht, für 64 und 32 Bit gleich.
use crate::{unwind::Pointers, *};
use core::sync::atomic::{AtomicIsize, AtomicUsize, Ordering::*};

type Filter = unsafe extern "system" fn(*const Pointers) -> i32;
static UNHANDLED: AtomicUsize = AtomicUsize::new(0);
/// Wer gefragt wird und wann: Der kleinste ist zuerst dran.
struct Place(AtomicUsize, AtomicIsize);
type List = [Place; 16];
const EMPTY: Place = Place(AtomicUsize::new(0), AtomicIsize::new(0));
/// Solange noch nicht feststeht, wann er dran ist, fragt ihn niemand.
const TAKEN: usize = 1;
static VECTORED: List = [EMPTY; 16];
/// Sie kommen erst dran, wenn feststeht, dass es weitergeht, oder wenn niemand zuständig war.
static CONTINUED: List = [EMPTY; 16];
static COUNT: AtomicIsize = AtomicIsize::new(1);

/// Letzte Station für Ausnahmen, die niemand behandelt.
#[bridge::export]
pub unsafe extern "system" fn RtlSetUnhandledExceptionFilter(filter: usize) -> usize {
    UNHANDLED.swap(filter, AcqRel)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddVectoredExceptionHandler(first: u32, handler: usize) -> usize {
    add(&VECTORED, first, handler)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddVectoredContinueHandler(first: u32, handler: usize) -> usize {
    add(&CONTINUED, first, handler)
}
fn add(list: &List, first: u32, handler: usize) -> usize {
    let Some(i) = list.iter().position(|place| place.0.compare_exchange(0, TAKEN, AcqRel, Relaxed).is_ok()) else { return 0 };
    // Wer nach vorn will, kommt vor alle, die schon da sind, und sonst hinter alle.
    let count = COUNT.fetch_add(1, Relaxed);
    list[i].1.store(if first != 0 { -count } else { count }, Relaxed);
    list[i].0.store(handler, Release);
    i + 1
}
#[bridge::export]
pub unsafe extern "system" fn RtlRemoveVectoredExceptionHandler(handle: usize) -> u32 {
    remove(&VECTORED, handle)
}
#[bridge::export]
pub unsafe extern "system" fn RtlRemoveVectoredContinueHandler(handle: usize) -> u32 {
    remove(&CONTINUED, handle)
}
fn remove(list: &List, handle: usize) -> u32 {
    let place = handle.checked_sub(1).and_then(|i| list.get(i));
    u32::from(place.is_some_and(|place| place.0.swap(0, AcqRel) != 0))
}
unsafe fn ask(list: &List, pointers: &Pointers) -> bool {
    let mut all = [(isize::MAX, 0); 16];
    for (one, place) in all.iter_mut().zip(list) {
        let handler = place.0.load(Acquire);
        if handler > TAKEN {
            *one = (place.1.load(Relaxed), handler);
        }
    }
    all.sort_unstable();
    all.iter().take_while(|one| one.1 != 0).any(|one| core::mem::transmute::<usize, Filter>(one.1)(pointers) == -1)
}

/// Fragt alle, die jede Ausnahme zuerst sehen wollen. Wahr: Es geht weiter, wo es passiert ist.
pub unsafe fn first(pointers: &Pointers) -> bool {
    ask(&VECTORED, pointers)
}
/// Gleich läuft das Programm dort weiter, wo die Ausnahme herkam. Die Antwort ändert daran nichts mehr.
pub unsafe fn continues(pointers: &Pointers) {
    ask(&CONTINUED, pointers);
}
/// Niemand war zuständig. Wahr: Es geht trotzdem weiter.
pub unsafe fn last(pointers: &Pointers) -> bool {
    let filter = UNHANDLED.load(Acquire);
    if filter == 0 {
        return ask(&CONTINUED, pointers);
    }
    let answer = core::mem::transmute::<usize, Filter>(filter)(pointers);
    if answer == 1 {
        NtTerminateProcess(CURRENT_PROCESS, (*pointers.record).code);
    }
    answer == -1 || ask(&CONTINUED, pointers)
}

/// Die innersten Stellen, damit eine Absturzmeldung sagt, welche Bibliothek es war. `next` liefert eine Stelle und ob noch eine kommt.
pub unsafe fn trail(mut next: impl FnMut() -> (u64, bool)) -> nt::Trail {
    struct Text(nt::Trail, usize);
    impl fmt::Write for Text {
        fn write_str(&mut self, text: &str) -> fmt::Result {
            // Das letzte Byte bleibt 0.
            for &b in text.as_bytes().iter().take(319 - self.1) {
                self.0.text[self.1] = b;
                self.1 += 1;
            }
            Ok(())
        }
    }
    let mut text = Text(nt::Trail { magic: nt::TRAIL_MAGIC, text: [0; 320] }, 0);
    for i in 0..10 {
        let (pc, more) = next();
        let _ = text.write_str(if i > 0 { " < " } else { "" });
        let _ = match loader::modules().find(|module| module.contains(pc)) {
            Some(module) => write!(text, "{}+{:x}", module.name(), pc - module.base),
            None => write!(text, "{pc:x}"),
        };
        if !more {
            break;
        }
    }
    text.0
}
