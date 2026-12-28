// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer jede Ausnahme zuerst und wer sie zuletzt sieht, für 64 und 32 Bit gleich.
use crate::{unwind::Pointers, *};
use core::sync::atomic::{AtomicUsize, Ordering::*};

type Filter = unsafe extern "system" fn(*const Pointers) -> i32;
static UNHANDLED: AtomicUsize = AtomicUsize::new(0);
static VECTORED: [AtomicUsize; 16] = [const { AtomicUsize::new(0) }; 16];

/// Letzte Station für Ausnahmen, die niemand behandelt.
#[bridge::export]
pub unsafe extern "system" fn RtlSetUnhandledExceptionFilter(filter: usize) -> usize {
    UNHANDLED.swap(filter, AcqRel)
}
#[bridge::export]
pub unsafe extern "system" fn RtlAddVectoredExceptionHandler(first: u32, handler: usize) -> usize {
    let take = |i: &usize| VECTORED[*i].compare_exchange(0, handler, AcqRel, Relaxed).is_ok();
    let mut places = 0..VECTORED.len();
    let place = if first != 0 { places.find(take) } else { places.rfind(take) };
    place.map_or(0, |i| i + 1)
}
#[bridge::export]
pub unsafe extern "system" fn RtlRemoveVectoredExceptionHandler(handle: usize) -> u32 {
    let place = handle.checked_sub(1).and_then(|i| VECTORED.get(i));
    u32::from(place.is_some_and(|place| place.swap(0, AcqRel) != 0))
}

/// Fragt alle, die jede Ausnahme zuerst sehen wollen. Wahr: Es geht weiter, wo es passiert ist.
pub unsafe fn first(pointers: &Pointers) -> bool {
    VECTORED.iter().map(|place| place.load(Acquire)).filter(|&handler| handler != 0)
        .any(|handler| core::mem::transmute::<usize, Filter>(handler)(pointers) == -1)
}
/// Niemand war zuständig. Wahr: Es geht trotzdem weiter.
pub unsafe fn last(pointers: &Pointers) -> bool {
    let filter = UNHANDLED.load(Acquire);
    if filter == 0 {
        return false;
    }
    let answer = core::mem::transmute::<usize, Filter>(filter)(pointers);
    if answer == 1 {
        NtTerminateProcess(CURRENT_PROCESS, (*pointers.record).code);
    }
    answer == -1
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
