// SPDX-License-Identifier: GPL-2.0-or-later
//! Listen aus einzelnen Bits im Speicher des Programms (`RTL_BITMAP`). Grenzen prüft Windows dabei nicht.

#[repr(C)]
pub struct Bits {
    count: u32,
    words: *mut u32,
}
impl Bits {
    unsafe fn has(&self, at: u32) -> bool {
        self.words.add(at as usize / 32).read() >> (at % 32) & 1 != 0
    }
    unsafe fn change(&self, start: u32, count: u32, on: bool) {
        for at in start..start.saturating_add(count) {
            let word = self.words.add(at as usize / 32);
            word.write(if on { word.read() | 1 << (at % 32) } else { word.read() & !(1 << (at % 32)) });
        }
    }
    /// Die ersten `count` freien nebeneinander ab dieser Stelle
    unsafe fn free(&self, start: u32, count: u32) -> Option<u32> {
        let mut run = 0;
        for at in start..self.count {
            run = if self.has(at) { 0 } else { run + 1 };
            if run == count {
                return Some(at + 1 - count);
            }
        }
        None
    }
}

#[bridge::export]
pub unsafe extern "system" fn RtlInitializeBitMap(bits: *mut Bits, words: *mut u32, count: u32) {
    bits.write(Bits { count, words });
}
#[bridge::export]
pub unsafe extern "system" fn RtlSetBits(bits: *const Bits, start: u32, count: u32) {
    (*bits).change(start, count, true);
}
#[bridge::export]
pub unsafe extern "system" fn RtlClearBits(bits: *const Bits, start: u32, count: u32) {
    (*bits).change(start, count, false);
}
/// Sucht ab `hint` und dann von vorn. Kommt die Stelle zurück, ist sie schon belegt, sonst kommt -1.
#[bridge::export]
pub unsafe extern "system" fn RtlFindClearBitsAndSet(bits: *const Bits, count: u32, hint: u32) -> u32 {
    let bits = &*bits;
    let hint = if hint < bits.count { hint } else { 0 };
    if count == 0 {
        return hint & !7;
    }
    let Some(found) = bits.free(hint, count).or_else(|| bits.free(0, count)) else { return u32::MAX };
    bits.change(found, count, true);
    found
}
