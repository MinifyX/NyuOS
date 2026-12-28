// SPDX-License-Identifier: GPL-2.0-or-later
//! Threadeigene Plätze, die ein Programm zur Laufzeit anfordert (`TlsAlloc`, `FlsAlloc`).
use crate::{loader, sync::Lock, *};
use core::ptr::null_mut;

/// 64 Plätze stehen direkt im TEB, der Rest in einem Block, der erst bei Bedarf entsteht.
const DIRECT: usize = 64;
const SLOTS: usize = DIRECT + 1024;
#[cfg(target_arch = "x86_64")]
mod place {
    pub const TEB_SLOTS: u64 = 0x1480;
    pub const TEB_MORE_SLOTS: u64 = 0x1780;
    pub const TEB_FIBER_SLOTS: u64 = 0x17c8;
}
#[cfg(target_arch = "x86")]
mod place {
    pub const TEB_SLOTS: u64 = 0xe10;
    pub const TEB_MORE_SLOTS: u64 = 0xf94;
    pub const TEB_FIBER_SLOTS: u64 = 0xfb4;
}
use place::*;
const FIBER_SLOTS: usize = 128;

type Callback = unsafe extern "system" fn(Word);
struct Used {
    slots: [bool; SLOTS],
    /// 0 = frei, 1 = belegt ohne Aufräumer, sonst Adresse des Aufräumers
    fibers: [usize; FIBER_SLOTS],
}
static LOCK: Lock = Lock::new();
static mut USED: Used = Used { slots: [false; SLOTS], fibers: [0; FIBER_SLOTS] };

/// Was Windows am Anfang eines Threads hier einträgt: die Fassung für OS/2. Daran erkennen Programme, dass er noch keine Faser ist.
pub unsafe fn start_thread() {
    const FIBER: u64 = if size_of::<Word>() == 8 { 0x20 } else { 0x10 };
    base::thread_field::<Word>(FIBER).write(0x1e00);
}
/// In älteren Fassungen von Windows steht im PEB, wo die Aufräumer liegen. Neuere lassen das Feld leer, dort ist alles anders aufgebaut.
pub unsafe fn start_process() {
    const PEB_FIBER_CALLBACKS: u64 = if size_of::<Word>() == 8 { 0x320 } else { 0x20c };
    base::process_field::<*mut usize>(PEB_FIBER_CALLBACKS).write(&raw mut USED.fibers as *mut usize);
}
/// Der Block eines Threads, bei Bedarf neu angelegt.
unsafe fn block(thread: u64, offset: u64, count: usize, create: bool) -> *mut Word {
    let place = (thread + offset) as *mut *mut Word;
    if (*place).is_null() && create {
        *place = heap::RtlAllocateHeap(&raw mut heap::MAIN, 8, count * size_of::<Word>()).cast();
    }
    *place
}
unsafe fn slot(thread: u64, index: usize, create: bool) -> *mut Word {
    if index < DIRECT {
        return ((thread + TEB_SLOTS) as *mut Word).add(index);
    }
    let more = block(thread, TEB_MORE_SLOTS, SLOTS - DIRECT, create);
    if more.is_null() { more } else { more.add(index - DIRECT) }
}

#[bridge::export]
pub unsafe extern "system" fn RtlTlsAlloc(index: *mut u32) -> Status {
    let _guard = LOCK.lock();
    let slots = &mut *(&raw mut USED.slots);
    match slots.iter().position(|used| !used) {
        Some(free) => {
            slots[free] = true;
            *index = free as u32;
            Status::SUCCESS
        }
        None => Status::NO_MEMORY,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlTlsFree(index: u32) -> Status {
    // Der nächste Besitzer darf in keinem Thread alte Werte finden.
    loader::for_each_thread(|thread| {
        let _guard = LOCK.lock();
        let slots = &mut *(&raw mut USED.slots);
        match slots.get_mut(index as usize) {
            Some(used) if *used => {
                let place = slot(thread, index as usize, false);
                if !place.is_null() {
                    place.write(0);
                }
            }
            _ => {}
        }
    });
    let _guard = LOCK.lock();
    match (*(&raw mut USED.slots)).get_mut(index as usize) {
        Some(used) if *used => {
            *used = false;
            Status::SUCCESS
        }
        _ => Status::INVALID_PARAMETER,
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlTlsSetValue(index: u32, value: u64) -> Status {
    if index as usize >= SLOTS {
        return Status::INVALID_PARAMETER;
    }
    let place = slot(base::thread_block(TEB_SELF), index as usize, true);
    if place.is_null() {
        return Status::NO_MEMORY;
    }
    place.write(value as Word);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlTlsGetValue(index: u32, value: *mut u64) -> Status {
    if index as usize >= SLOTS {
        return Status::INVALID_PARAMETER;
    }
    let place = slot(base::thread_block(TEB_SELF), index as usize, false);
    *value = if place.is_null() { 0 } else { place.read().into() };
    Status::SUCCESS
}

#[bridge::export]
pub unsafe extern "system" fn RtlFlsAlloc(callback: usize, index: *mut u32) -> Status {
    let guard = LOCK.lock();
    let fibers = &mut *(&raw mut USED.fibers);
    // Platz 0 vergibt auch Windows nicht, manche Programme halten 0 für "keiner".
    match fibers.iter().skip(1).position(|&used| used == 0) {
        Some(free) => {
            fibers[free + 1] = callback.max(1);
            *index = free as u32 + 1;
            drop(guard);
            // Auch in einen freien Platz darf man schreiben. Wer ihn bekommt, findet trotzdem 0.
            loader::for_each_thread(|thread| clean(thread, free + 1, 0));
            Status::SUCCESS
        }
        None => Status::NO_MEMORY,
    }
}
fn callback(index: u32) -> usize {
    let _guard = LOCK.lock();
    unsafe { (*(&raw const USED.fibers)).get(index as usize).copied().unwrap_or(0) }
}
unsafe fn clean(thread: u64, index: usize, callback: usize) {
    let values = block(thread, TEB_FIBER_SLOTS, FIBER_SLOTS, false);
    if values.is_null() {
        return;
    }
    let value = values.add(index).replace(0);
    if value != 0 && callback > 1 {
        core::mem::transmute::<usize, Callback>(callback)(value);
    }
}
#[bridge::export]
pub unsafe extern "system" fn RtlFlsFree(index: u32) -> Status {
    let callback = callback(index);
    if callback == 0 {
        return Status::INVALID_PARAMETER;
    }
    loader::for_each_thread(|thread| clean(thread, index as usize, callback));
    let _guard = LOCK.lock();
    USED.fibers[index as usize] = 0;
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlFlsSetValue(index: u32, value: u64) -> Status {
    if !(1..FIBER_SLOTS as u32).contains(&index) {
        return Status::INVALID_PARAMETER;
    }
    let values = block(base::thread_block(TEB_SELF), TEB_FIBER_SLOTS, FIBER_SLOTS, true);
    if values.is_null() {
        return Status::NO_MEMORY;
    }
    values.add(index as usize).write(value as Word);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn RtlFlsGetValue(index: u32, value: *mut u64) -> Status {
    if !(1..FIBER_SLOTS as u32).contains(&index) || value.is_null() {
        return Status::INVALID_PARAMETER;
    }
    let values = block(base::thread_block(TEB_SELF), TEB_FIBER_SLOTS, FIBER_SLOTS, false);
    *value = if values.is_null() { 0 } else { values.add(index as usize).read().into() };
    Status::SUCCESS
}

/// Räumt vor dem Ende eines Threads alle Werte auf, für die es einen Aufräumer gibt.
pub unsafe fn end_thread() {
    let thread = base::thread_block(TEB_SELF);
    for index in 1..FIBER_SLOTS {
        clean(thread, index, callback(index as u32));
    }
}
/// Räumt die Plätze einer Faser auf, die es nicht mehr gibt. `flags`: 1 = Aufräumer rufen, 2 = Block freigeben
#[bridge::export]
pub unsafe extern "system" fn RtlProcessFlsData(values: *mut Word, flags: u32) {
    if values.is_null() {
        return;
    }
    for index in 1..FIBER_SLOTS {
        let callback = callback(index as u32);
        if flags & 1 != 0 && callback != 0 {
            let value = values.add(index).replace(0);
            if value != 0 && callback > 1 {
                core::mem::transmute::<usize, Callback>(callback)(value);
            }
        }
    }
    if flags & 2 != 0 {
        heap::RtlFreeHeap(&raw mut heap::MAIN, 0, values.cast());
    }
}
/// Danach darf der Thread keine Plätze mehr benutzen.
pub unsafe fn free_blocks() {
    let thread = base::thread_block(TEB_SELF);
    for offset in [TEB_FIBER_SLOTS, TEB_MORE_SLOTS] {
        let place = (thread + offset) as *mut *mut u8;
        heap::RtlFreeHeap(&raw mut heap::MAIN, 0, place.replace(null_mut()));
    }
}
/// Beim Beenden könnte ein angehaltener Thread die Sperre halten.
pub unsafe fn unlock() {
    (&raw const LOCK).cast_mut().write(Lock::new());
}
