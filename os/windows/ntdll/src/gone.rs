// SPDX-License-Identifier: GPL-2.0-or-later
//! Was zuletzt entladen wurde. Danach fragen Absturzmelder wie Crashpad, auch von einem anderen Prozess aus: Sie lesen
//! den Zeiger auf die Liste in dem Prozess, der abgestürzt ist, an derselben Stelle wie bei sich.
use core::cell::UnsafeCell;
use core::ptr::null_mut;
use nt::Word;

const PLACES: usize = 64;

/// RTL_UNLOAD_EVENT_TRACE
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Gone {
    pub base: Word,
    pub size: Word,
    pub number: u32,
    pub time: u32,
    pub sum: u32,
    pub name: [u16; 32],
    /// Die Dateiversion, die höheren Stellen zuerst
    pub version: [u32; 2],
}
#[repr(C)]
struct Trace {
    /// Leer, bis das erste Mal etwas geht
    first: *mut Gone,
    size: u32,
    places: u32,
    count: u32,
    all: [Gone; PLACES],
}
struct Shared(UnsafeCell<Trace>);
unsafe impl Sync for Shared {}
static TRACE: Shared = Shared(UnsafeCell::new(Trace { first: null_mut(), size: size_of::<Gone>() as u32, places: PLACES as u32, count: 0,
    all: [Gone { base: 0, size: 0, number: 0, time: 0, sum: 0, name: [0; 32], version: [0; 2] }; PLACES] }));

/// Nur mit der Sperre des Laders rufen
pub unsafe fn note(mut gone: Gone) {
    let trace = &mut *TRACE.0.get();
    gone.number = trace.count;
    trace.all[trace.count as usize % PLACES] = gone;
    trace.count = trace.count.wrapping_add(1);
    trace.first = trace.all.as_mut_ptr();
}

/// Wie groß ein Eintrag ist, wie viele es gibt, und wo der Zeiger auf den ersten steht
#[bridge::export]
pub unsafe extern "system" fn RtlGetUnloadEventTraceEx(size: *mut Word, count: *mut Word, first: *mut Word) {
    let trace = TRACE.0.get();
    size.write(&raw const (*trace).size as Word);
    count.write(&raw const (*trace).places as Word);
    first.write(&raw const (*trace).first as Word);
}
