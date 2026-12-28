// SPDX-License-Identifier: GPL-2.0-or-later
//! Vergabe von physischem Speicher (Buddy-Verfahren).
//!
//! Freie Blöcke haben 2^n Seiten. Fehlt ein kleiner, wird ein großer halbiert, beim
//! Zurückgeben verschmelzen Nachbarn wieder. So bleiben 2-MiB-Blöcke verfügbar.
//! Die Buchführung liegt getrennt vom vergebenen Speicher: Ein Schreibfehler dort
//! zerstört sie nicht, und doppeltes Freigeben fällt auf.
use super::{kept, pointer, Region, PAGE};
use crate::sync::SpinLock;
use core::mem::size_of;

/// 2^9 Seiten = 2 MiB
pub const MAX_ORDER: usize = 9;
const NONE: u32 = u32::MAX;

#[derive(Clone, Copy, PartialEq)]
#[repr(u8)]
enum State {
    /// Muss 0 sein, die Tabelle beginnt genullt und wird nie ausdrücklich so gesetzt.
    #[allow(dead_code)]
    Reserved = 0,
    Free,
    Used,
    /// Gehört zu einem Block, der weiter vorne beginnt.
    Inside,
}

#[derive(Clone, Copy)]
struct Frame {
    next: u32,
    previous: u32,
    state: State,
    order: u8,
}

struct Frames {
    table: *mut Frame,
    count: usize,
    lists: [u32; MAX_ORDER + 1],
    free: usize,
    /// Belegt, aber jederzeit wieder zu haben (siehe `kept`)
    kept: usize,
    /// Alle, die je zu vergeben waren
    all: usize,
}
unsafe impl Send for Frames {}
static FRAMES: SpinLock<Frames> = SpinLock::new(Frames {
    table: core::ptr::null_mut(),
    count: 0,
    lists: [NONE; MAX_ORDER + 1],
    free: 0,
    kept: 0,
    all: 0,
});

pub(super) fn table_pages(top: u64) -> u64 {
    (top / PAGE * size_of::<Frame>() as u64).div_ceil(PAGE)
}

/// `taken` ist der Teil der Regionen, der beim Start schon verbraucht wurde.
pub(super) unsafe fn init(table: u64, top: u64, regions: &[Region], taken: Region) {
    let mut frames = FRAMES.lock();
    frames.table = pointer(table).cast();
    frames.count = (top / PAGE) as usize;
    for region in regions {
        frames.add(region.start, region.end.min(taken.start));
        frames.add(region.start.max(taken.end), region.end);
    }
    frames.all = frames.free;
}

/// Liefert die physische Adresse von 2^order genullten Seiten.
pub fn allocate(order: usize) -> Option<u64> {
    allocate_above(order, 0)
}

/// Prüft und vergibt in einem Schritt. Dazwischen könnten sich sonst andere bedienen.
fn allocate_above(order: usize, reserve: usize) -> Option<u64> {
    let address = loop {
        {
            let mut frames = FRAMES.lock();
            if frames.free + frames.kept < reserve + (1 << order) {
                return None;
            }
            if let Some(index) = frames.take(order) {
                break index as u64 * PAGE;
            }
        }
        if !kept::give_up() {
            return None;
        }
    };
    // Immer leeren, damit nie Reste fremder Daten sichtbar werden.
    unsafe { pointer(address).write_bytes(0, (PAGE as usize) << order) };
    Some(address)
}

/// So viele Seiten bleiben immer für den Kernel übrig (8 MiB). Ein Programm kann das
/// System sonst zum Absturz bringen, indem es allen Speicher anfordert. Je weiterem Kern kommen 2 MiB dazu: So viele Aufrufe
/// können gleichzeitig geprüft haben, ob noch genug da ist, und danach etwas belegen.
fn reserve() -> usize {
    2048 + 512 * (crate::interrupts::core_count() - 1)
}

/// Wie viele Seiten Programme gerade noch bekommen können.
pub fn user_pages() -> usize {
    free_pages().saturating_sub(reserve())
}

/// Eine geleerte Seite im Auftrag eines Programms.
pub fn allocate_user() -> Option<u64> {
    allocate_above(0, reserve())
}

/// # Safety
/// Niemand darf den Block danach noch benutzen.
pub unsafe fn free(address: u64, order: usize) {
    FRAMES.lock().give_back((address / PAGE) as usize, order);
}

/// Von den belegten Seiten gehören so viele weitere jetzt zu den jederzeit entbehrlichen.
pub(super) fn keep(count: usize) {
    FRAMES.lock().kept += count;
}

/// # Safety
/// Wie `free`, und die Seite war mit `keep` gemeldet.
pub(super) unsafe fn free_kept(address: u64) {
    let mut frames = FRAMES.lock();
    frames.kept -= 1;
    frames.give_back((address / PAGE) as usize, 0);
}

pub(super) fn kept_pages() -> usize {
    FRAMES.lock().kept
}

pub fn all_pages() -> usize {
    FRAMES.lock().all
}

pub fn free_pages() -> usize {
    let frames = FRAMES.lock();
    frames.free + frames.kept
}

impl Frames {
    fn frame(&mut self, index: usize) -> &mut Frame {
        assert!(index < self.count, "Seite {index} gibt es nicht");
        unsafe { &mut *self.table.add(index) }
    }

    fn add(&mut self, start: u64, end: u64) {
        let (mut index, end) = ((start / PAGE) as usize, (end / PAGE) as usize);
        while index < end {
            let aligned = (index.trailing_zeros() as usize).min(MAX_ORDER);
            let order = aligned.min((end - index).ilog2() as usize);
            self.insert(index, order);
            self.free += 1 << order;
            index += 1 << order;
        }
    }

    fn insert(&mut self, index: usize, order: usize) {
        let next = self.lists[order];
        *self.frame(index) =
            Frame { next, previous: NONE, state: State::Free, order: order as u8 };
        if next != NONE {
            self.frame(next as usize).previous = index as u32;
        }
        self.lists[order] = index as u32;
    }

    fn remove(&mut self, index: usize, order: usize) {
        let Frame { next, previous, .. } = *self.frame(index);
        if previous == NONE {
            self.lists[order] = next;
        } else {
            self.frame(previous as usize).next = next;
        }
        if next != NONE {
            self.frame(next as usize).previous = previous;
        }
        self.frame(index).state = State::Inside;
    }

    fn take(&mut self, order: usize) -> Option<usize> {
        let mut found = (order..=MAX_ORDER).find(|&o| self.lists[o] != NONE)?;
        let index = self.lists[found] as usize;
        self.remove(index, found);
        while found > order {
            found -= 1;
            self.insert(index + (1 << found), found);
        }
        let frame = self.frame(index);
        frame.state = State::Used;
        frame.order = order as u8;
        self.free -= 1 << order;
        Some(index)
    }

    fn give_back(&mut self, mut index: usize, mut order: usize) {
        let Frame { state, order: known, .. } = *self.frame(index);
        assert!(state == State::Used, "Speicher doppelt freigegeben (Seite {index})");
        assert!(known as usize == order, "Speicher mit falscher Größe freigegeben");
        self.free += 1 << order;
        self.frame(index).state = State::Inside;
        while order < MAX_ORDER {
            let buddy = index ^ (1 << order);
            if buddy >= self.count {
                break;
            }
            let Frame { state, order: other, .. } = *self.frame(buddy);
            if state != State::Free || other as usize != order {
                break;
            }
            self.remove(buddy, order);
            index = index.min(buddy);
            order += 1;
        }
        self.insert(index, order);
    }
}
