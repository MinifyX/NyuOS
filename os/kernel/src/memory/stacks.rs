// SPDX-License-Identifier: GPL-2.0-or-later
//! Stapel für Threads. Unter jedem liegt unbenutzter Adressraum, ein Überlauf löst
//! deshalb sofort einen Fehler aus.
use super::{frames, paging, PAGE};
use crate::{random, sync::SpinLock};
use alloc::vec::Vec;

pub(super) const BASE: u64 = 0xffff_d000_0000_0000;
const SLOT: u64 = 128 * 1024;
const SIZE: u64 = 64 * 1024;
const MAX_SLOTS: u64 = 1 << 20;

struct Slots {
    next: u64,
    free: Vec<u64>,
}
static SLOTS: SpinLock<Slots> = SpinLock::new(Slots { next: 0, free: Vec::new() });

/// Beginnt an einer zufälligen Stelle. Platz für alle Threads wird vorab geholt, damit
/// das Zurückgeben eines Stapels nie an Speichermangel scheitert.
pub fn init(threads: usize) {
    let mut slots = SLOTS.lock();
    assert!(slots.next == 0, "Stapel vor der zufälligen Startadresse vergeben");
    slots.next = random::below(MAX_SLOTS / 2);
    slots.free.reserve_exact(threads);
}

/// Gehört die Adresse zum Bereich der Stapel? Ein Fehler dort heißt: übergelaufen.
pub fn contains(address: u64) -> bool {
    (BASE..BASE + MAX_SLOTS * SLOT).contains(&address)
}

pub struct Stack(u64);

impl Stack {
    /// Für ein Programm nie aus der Reserve des Kernels.
    pub fn new(for_program: bool) -> Option<Self> {
        let slot = {
            let mut slots = SLOTS.lock();
            match slots.free.pop() {
                Some(slot) => slot,
                None if slots.next < MAX_SLOTS => {
                    slots.next += 1;
                    slots.next - 1
                }
                None => return None,
            }
        };
        let stack = Stack(slot);
        for i in 1..=SIZE / PAGE {
            // Bei Speichermangel räumt `drop` die schon eingeblendeten Seiten auf.
            let page = if for_program { frames::allocate_user() } else { frames::allocate(0) }?;
            if !unsafe { paging::map_stack_page(stack.top() - i * PAGE, page) } {
                unsafe { frames::free(page, 0) };
                return None;
            }
        }
        Some(stack)
    }

    pub fn top(&self) -> u64 {
        BASE + (self.0 + 1) * SLOT
    }
}

impl Drop for Stack {
    fn drop(&mut self) {
        unsafe { paging::unmap(self.top() - SIZE, SIZE / PAGE) };
        SLOTS.lock().free.push(self.0);
    }
}
