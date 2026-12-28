// SPDX-License-Identifier: GPL-2.0-or-later
//! Jeder Kern merkt sich, wohin Adressen zeigen. Ändert einer die Tabellen, müssen das alle vergessen, die sie gerade
//! benutzen, und zwar bevor der Speicher dahinter einen neuen Besitzer bekommt.
use super::{frames, paging, space::Roots, PAGE};
use crate::{apic, interrupts::{self, core, core_count, this_core}, sync::SpinLock};
use core::{arch::asm, sync::atomic::{fence, AtomicU64, Ordering::{Acquire, Relaxed, Release, SeqCst}}};

/// Der laufende Auftrag. Es gibt immer nur einen.
static BUSY: SpinLock<()> = SpinLock::new(());
/// Tabelle, um die es geht. 0 = der Kernel, der ist in allen zu sehen.
static ROOT: AtomicU64 = AtomicU64::new(0);
static START: AtomicU64 = AtomicU64::new(0);
static END: AtomicU64 = AtomicU64::new(0);
/// Diese Kerne sind noch nicht fertig.
static WAITING: AtomicU64 = AtomicU64::new(0);

/// Ab so vielen Seiten geht es schneller, alles zu vergessen.
const MANY: u64 = 32;

/// Erledigt den laufenden Auftrag, falls er diesen Kern betrifft. Nur mit ausgeschalteten Interrupts.
/// Auch wer auf eine Sperre wartet, ruft es auf: Der Auftraggeber hält sie womöglich.
pub fn serve() {
    if WAITING.load(Relaxed) == 0 {
        return;
    }
    let bit = 1 << this_core();
    if WAITING.load(Acquire) & bit != 0 {
        forget(ROOT.load(Relaxed), START.load(Relaxed), END.load(Relaxed));
        WAITING.fetch_and(!bit, Release);
    }
}

fn forget(root: u64, start: u64, end: u64) {
    let me = core(this_core());
    if root != 0 && root != me.active() {
        return; // Seit dem Umschalten ist ohnehin alles vergessen.
    }
    if root != 0 && me.is_lazy() {
        // Braucht hier niemand mehr. Sonst käme bei jeder weiteren Änderung wieder ein Auftrag.
        return unsafe { interrupts::set_roots(paging::kernel_roots()) };
    }
    unsafe {
        if (end - start) / PAGE <= MANY {
            for address in (start..end).step_by(PAGE as usize) {
                asm!("invlpg [{}]", in(reg) address, options(nostack, preserves_flags));
            }
        } else if root != 0 {
            asm!("mov {0}, cr3", "mov cr3, {0}", out(reg) _, options(nostack, preserves_flags));
        } else {
            everything();
        }
    }
}
/// Vergisst auch, was für alle Tabellen gilt.
///
/// # Safety
/// Interrupts müssen aus sein.
pub unsafe fn everything() {
    asm!("mov {0}, cr4", "mov {1}, {0}", "xor {1}, 0x80", "mov cr4, {1}", "mov cr4, {0}",
        "mov {0}, cr3", "mov cr3, {0}", out(reg) _, out(reg) _, options(nostack));
}

/// Lässt alle Kerne diesen Bereich vergessen und kehrt erst danach zurück. `root` 0 = Bereich des Kernels
pub fn shoot(root: u64, start: u64, end: u64) {
    // Erst müssen alle die neuen Tabellen sehen, dann zählt, wer sie benutzt. Beim Umschalten ist es umgekehrt.
    fence(SeqCst);
    let users = || (0..core_count()).filter(|&i| root == 0 || core(i).uses(root)).fold(0u64, |all, i| all | 1 << i);
    if users() == 0 {
        return;
    }
    let _busy = BUSY.lock(); // Interrupts sind jetzt aus.
    let (all, me) = (users(), 1 << this_core());
    if all & me != 0 {
        forget(root, start, end);
    }
    let others = all & !me;
    if others == 0 {
        return;
    }
    ROOT.store(root, Relaxed);
    START.store(start, Relaxed);
    END.store(end, Relaxed);
    WAITING.store(others, SeqCst);
    (0..64).filter(|i| others >> i & 1 != 0).for_each(|i| apic::send(i, interrupts::TABLES));
    while WAITING.load(Acquire) != 0 {
        core::hint::spin_loop();
    }
}

/// Sammelt ausgetragene Seiten. Frei werden sie erst, wenn kein Kern sie mehr erreicht.
pub struct Removed {
    root: u64,
    /// Dieser Bereich ist betroffen. Leer, solange niemand etwas davon benutzt hat.
    start: u64,
    end: u64,
    pages: [u64; 64],
    count: usize,
}
impl Removed {
    pub fn new(roots: Roots) -> Self {
        Removed { root: roots.kernel, start: u64::MAX, end: 0, pages: [0; 64], count: 0 }
    }
    /// Unter dieser Adresse gilt etwas Neues.
    pub fn touch(&mut self, address: u64) {
        (self.start, self.end) = (self.start.min(address), self.end.max(address + PAGE));
    }
    /// Gibt eine Seite frei, sobald es geht.
    pub fn free(&mut self, page: u64) {
        if self.count == self.pages.len() {
            self.finish();
        }
        self.pages[self.count] = page;
        self.count += 1;
    }
    pub fn finish(&mut self) {
        if self.start < self.end {
            shoot(self.root, self.start, self.end);
            (self.start, self.end) = (u64::MAX, 0);
        }
        for page in &self.pages[..core::mem::take(&mut self.count)] {
            unsafe { frames::free(*page, 0) };
        }
    }
}
impl Drop for Removed {
    fn drop(&mut self) {
        self.finish();
    }
}
