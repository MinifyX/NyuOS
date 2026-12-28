// SPDX-License-Identifier: GPL-2.0-or-later
//! Sperre für gemeinsame Daten. Interrupts bleiben aus, solange sie gehalten wird,
//! sonst könnte eine Interrupt-Routine ewig auf dieselbe Sperre warten.
use crate::{interrupts, memory::tlb};
use core::{arch::asm, cell::UnsafeCell, ops::{Deref, DerefMut}, sync::atomic::{AtomicBool, Ordering}};

/// Wie viele Sperren dieser Kern gerade hält. Damit fällt auf, wenn jemand mit einer
/// gehaltenen Sperre schlafen will, was das System blockieren würde.
pub fn held() -> u32 {
    interrupts::held()
}

pub struct SpinLock<T> {
    locked: AtomicBool,
    value: UnsafeCell<T>,
}
unsafe impl<T: Send> Sync for SpinLock<T> {}

pub struct Guard<'a, T> {
    lock: &'a SpinLock<T>,
    interrupts_were_on: bool,
}

impl<T> SpinLock<T> {
    pub const fn new(value: T) -> Self {
        SpinLock { locked: AtomicBool::new(false), value: UnsafeCell::new(value) }
    }

    pub fn lock(&self) -> Guard<'_, T> {
        let flags: u64;
        unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
        while self.locked.swap(true, Ordering::Acquire) {
            while self.locked.load(Ordering::Relaxed) {
                // Wer die Sperre hält, wartet womöglich darauf, dass wir geänderte Tabellen neu lesen.
                tlb::serve();
                core::hint::spin_loop();
            }
        }
        interrupts::hold(true);
        Guard { lock: self, interrupts_were_on: flags & 0x200 != 0 }
    }

    /// # Safety
    /// Nur für einen neuen Thread, dem die Sperre beim Wechsel übergeben wurde.
    pub unsafe fn force_unlock(&self) {
        interrupts::hold(false);
        self.locked.store(false, Ordering::Release);
    }
}

impl<T> Deref for Guard<'_, T> {
    type Target = T;
    fn deref(&self) -> &T {
        unsafe { &*self.lock.value.get() }
    }
}
impl<T> DerefMut for Guard<'_, T> {
    fn deref_mut(&mut self) -> &mut T {
        unsafe { &mut *self.lock.value.get() }
    }
}
impl<T> Drop for Guard<'_, T> {
    fn drop(&mut self) {
        unsafe { self.lock.force_unlock() };
        if self.interrupts_were_on {
            unsafe { asm!("sti") };
        }
    }
}
