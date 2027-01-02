// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Sperren von Lader und PEB, wie Programme sie von außen nehmen, und wer hören will, was der Lader tut.
use crate::{loader, strings::Counted, sync::*, unwind::RtlRaiseStatus, *};
use alloc::vec::Vec;
use core::cell::UnsafeCell;

pub struct Shared(UnsafeCell<CriticalSection>);
unsafe impl Sync for Shared {}
pub static PEB: Shared = Shared(UnsafeCell::new(unsafe { core::mem::zeroed() }));

pub unsafe fn start() {
    const PEB_LOCK: u64 = if size_of::<Word>() == 8 { 0x38 } else { 0x1c };
    RtlInitializeCriticalSection(PEB.0.get());
    base::process_field::<*mut CriticalSection>(PEB_LOCK).write(PEB.0.get());
}
#[bridge::export]
pub unsafe extern "system" fn RtlAcquirePebLock() -> Status {
    RtlEnterCriticalSection(PEB.0.get())
}
#[bridge::export]
pub unsafe extern "system" fn RtlReleasePebLock() -> Status {
    RtlLeaveCriticalSection(PEB.0.get())
}

const RAISE: u32 = 1;
const ONLY_TRY: u32 = 2;
fn ticket() -> Word {
    // Nur wer die Sperre nahm, darf sie zurückgeben. Mehr braucht der Schein nicht zu sagen.
    own_id() | 1 << 24
}
unsafe fn answer(flags: u32, status: Status) -> Status {
    if flags & RAISE != 0 && status != Status::SUCCESS {
        RtlRaiseStatus(status);
    }
    status
}
/// Mit 2 wartet es nicht, dann steht in `state`, ob es die Sperre bekam (1) oder nicht (2).
#[bridge::export]
pub unsafe extern "system" fn LdrLockLoaderLock(flags: u32, state: *mut u32, cookie: *mut Word) -> Status {
    if !state.is_null() {
        state.write(0);
    }
    if !cookie.is_null() {
        cookie.write(0);
    }
    if flags & !(RAISE | ONLY_TRY) != 0 {
        return answer(flags, Status::INVALID_PARAMETER_1);
    }
    if cookie.is_null() {
        return answer(flags, Status::INVALID_PARAMETER_3);
    }
    if state.is_null() && flags & ONLY_TRY != 0 {
        return answer(flags, Status::INVALID_PARAMETER_2);
    }
    if flags & ONLY_TRY != 0 && RtlTryEnterCriticalSection(loader::section()) == 0 {
        state.write(2);
        return Status::SUCCESS;
    } else if flags & ONLY_TRY == 0 {
        RtlEnterCriticalSection(loader::section());
    }
    if !state.is_null() {
        state.write(1);
    }
    cookie.write(ticket());
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LdrUnlockLoaderLock(flags: u32, cookie: u64) -> Status {
    if flags & !RAISE != 0 {
        return answer(flags, Status::INVALID_PARAMETER_1);
    }
    if cookie == 0 {
        return Status::SUCCESS;
    }
    if cookie != u64::from(ticket()) {
        return answer(flags, Status::INVALID_PARAMETER_2);
    }
    RtlLeaveCriticalSection(loader::section())
}

/// LDR_DLL_NOTIFICATION_DATA
#[repr(C)]
pub struct News {
    flags: u32,
    path: *const Counted<u16>,
    name: *const Counted<u16>,
    base: Word,
    size: u32,
}
type Listener = unsafe extern "system" fn(u32, *const News, Word);
struct Listeners(UnsafeCell<(Word, Vec<(Word, Listener, Word)>)>);
unsafe impl Sync for Listeners {}
/// Zugriff nur mit der Sperre des Laders. Jeder bekommt eine Nummer, mit der er wieder geht.
static LISTENERS: Listeners = Listeners(UnsafeCell::new((0, Vec::new())));

/// Sagt allen Bescheid, wenn ein Modul kommt (1) oder geht (2). Wer dabei ist, darf auch selbst gehen.
pub unsafe fn tell(what: u32, path: *const Counted<u16>, name: *const Counted<u16>, base: Word, size: u32) {
    let news = News { flags: 0, path, name, base, size };
    let mut last = 0;
    loop {
        let list = &(*LISTENERS.0.get()).1;
        let Some(&(number, work, data)) = list.iter().find(|&&(number, ..)| number > last) else { return };
        last = number;
        work(what, &news, data);
    }
}
#[bridge::export]
pub unsafe extern "system" fn LdrRegisterDllNotification(flags: u32, work: Option<Listener>, data: Word, cookie: *mut Word) -> Status {
    let Some(work) = work.filter(|_| flags == 0 && !cookie.is_null()) else { return Status::INVALID_PARAMETER };
    RtlEnterCriticalSection(loader::section());
    let (count, list) = &mut *LISTENERS.0.get();
    *count += 1;
    list.push((*count, work, data));
    cookie.write(*count);
    RtlLeaveCriticalSection(loader::section());
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LdrUnregisterDllNotification(cookie: Word) -> Status {
    RtlEnterCriticalSection(loader::section());
    let list = &mut (*LISTENERS.0.get()).1;
    let place = list.iter().position(|&(number, ..)| number == cookie);
    if let Some(place) = place {
        list.remove(place);
    }
    RtlLeaveCriticalSection(loader::section());
    if place.is_some() { Status::SUCCESS } else { Status::DLL_NOT_FOUND }
}
