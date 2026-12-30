// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Seite, die unter Windows in jedem Prozess an derselben Stelle liegt und nur lesbar ist (`KUSER_SHARED_DATA`). Programme von Go
//! lesen dort Datum und vergangene Zeit, ohne den Kernel zu fragen.
//!
//! Ein Prozess bekommt sie erst, wenn er hinsieht. Nur solange ein Thread eines solchen Prozesses läuft, geht die Uhr darin im Takt
//! einer Millisekunde weiter. Alle anderen stört sie nicht.
use super::{frames, pointer, PAGE};
use crate::time::{self, SystemTime, MILLISECOND};
use core::sync::atomic::{fence, AtomicBool, AtomicU64, Ordering::{AcqRel, Acquire, Release}};

pub const START: u64 = 0x7ffe_0000;
/// Den ganzen Block bekommt sonst niemand, so wie unter Windows.
pub const END: u64 = START + super::space::GRANULARITY;
pub const TICK: u64 = MILLISECOND;

static PLACE: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);

pub fn meets(start: u64, end: u64) -> bool {
    start < END && end > START
}
/// Ihre physische Adresse, mit der Zeit von jetzt. Beim ersten Mal entsteht sie dabei. Zurückgegeben wird sie nie.
pub fn page() -> Option<u64> {
    let mut page = PLACE.load(Acquire);
    if page == 0 {
        page = frames::allocate(0)?;
        unsafe {
            pointer(page).write_bytes(0, PAGE as usize);
            fill(pointer(page));
        }
        if let Err(first) = PLACE.compare_exchange(0, page, AcqRel, Acquire) {
            unsafe { frames::free(page, 0) };
            page = first;
        }
    }
    refresh();
    Some(page)
}
/// Was sich nie ändert. Die Stellen sind dieselben wie unter Windows.
unsafe fn fill(page: *mut u8) {
    let short = |at: usize, value: u16| page.add(at).cast::<u16>().write(value);
    let long = |at: usize, value: u32| page.add(at).cast::<u32>().write(value);
    // Millisekunden je Takt von 1/64 Sekunde, mal 2^24
    long(0x4, 0x0fa0_0000);
    short(0x2c, 0x8664);
    short(0x2e, 0x8664);
    for (i, unit) in r"C:\Windows".encode_utf16().enumerate() {
        short(0x30 + 2 * i, unit);
    }
    // Version, Arbeitsplatz statt Server, AMD64
    long(0x260, 19045);
    long(0x264, 1);
    page.add(0x268).write(1);
    short(0x26a, 9);
    long(0x26c, 10);
    // Dieselben, die auch `IsProcessorFeaturePresent` kennt und die jede dieser CPUs hat
    for feature in [3, 6, 8, 10, 12, 23] {
        page.add(0x274 + feature).write(1);
    }
    let bits = core::arch::x86_64::__cpuid(1).ecx;
    let seven = if core::arch::x86_64::__cpuid(0).eax >= 7 { core::arch::x86_64::__cpuid_count(7, 0).ebx } else { 0 };
    let wide = crate::cpu::has_wide();
    for (feature, present) in [(13, bits & 1 != 0), (14, bits >> 13 & 1 != 0), (17, wide), (36, bits >> 9 & 1 != 0), (37, bits >> 19 & 1 != 0),
        (38, bits >> 20 & 1 != 0), (39, wide), (40, wide && seven >> 5 & 1 != 0)] {
        page.add(0x274 + feature).write(present.into());
    }
    if wide {
        // XSTATE_CONFIGURATION: welche Teile, wie groß alles ist, und je Teil Anfang und Größe
        page.add(0x3d8).cast::<[u64; 2]>().write([crate::cpu::WIDE_PARTS; 2]);
        long(0x3e8, (crate::cpu::WIDE_AT + nt::WIDE_SIZE) as u32);
        page.add(0x3f0).cast::<[u32; 6]>().write([0, 160, 160, 256, 576, 256]);
    }
    page.add(0x300).cast::<u64>().write(10_000_000);
    long(0x3c0, crate::scheduler::online().count_ones());
    page.add(0x3c4).write(1);
}
/// Stellt die Uhren darin. Tut das schon ein anderer Kern, ist es damit erledigt.
pub fn refresh() {
    let page = PLACE.load(Acquire);
    if page == 0 || BUSY.swap(true, Acquire) {
        return;
    }
    let (since, clock) = (time::now(), SystemTime::now());
    let zone = clock.0.wrapping_sub(clock.local().0);
    for (at, value) in [(0x8, since / 100), (0x14, clock.0), (0x20, zone)] {
        unsafe { write(pointer(page).add(at).cast(), value) };
    }
    unsafe {
        let ticks = since / (1_000_000_000 / 64);
        pointer(page).add(0x320).cast::<u64>().write_volatile(ticks);
        pointer(page).add(0x328).cast::<u32>().write_volatile((ticks >> 32) as u32);
    }
    BUSY.store(false, Release);
}
/// Die obere Hälfte steht zweimal da. Wer liest, nimmt den Wert nur, wenn beide gleich sind.
unsafe fn write(place: *mut u32, value: u64) {
    let (low, high) = (value as u32, (value >> 32) as u32);
    place.add(2).write_volatile(high);
    fence(Release);
    place.write_volatile(low);
    fence(Release);
    place.add(1).write_volatile(high);
}
