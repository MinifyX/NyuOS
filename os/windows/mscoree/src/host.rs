// SPDX-License-Identifier: GPL-2.0-or-later
//! Programme ohne .NET, die eine Laufzeit in sich starten: `ICLRRuntimeHost` und das ältere `ICorRuntimeHost`
use crate::{mono, put, text, NO_RUNTIME};
use com::{guid, kind, object::{Ref, This}, Guid, NOT_IMPLEMENTED, NULL_POINTER, OK};
use nt::Word;

const NEW_CLASS: Guid = guid(0x90f1_a06e, 0x7712, 0x4762, [0x86, 0xb5, 0x7a, 0x5e, 0xba, 0x6b, 0xdb, 0x02]);
const NEW: Guid = guid(0x90f1_a06c, 0x7712, 0x4762, [0x86, 0xb5, 0x7a, 0x5e, 0xba, 0x6b, 0xdb, 0x02]);
const OLD_CLASS: Guid = guid(0xcb2f_6723, 0xab3a, 0x11d2, [0x9c, 0x40, 0x00, 0xc0, 0x4f, 0xa3, 0x0a, 0x3e]);
const OLD: Guid = guid(0xcb2f_6722, 0xab3a, 0x11d2, [0x9c, 0x40, 0x00, 0xc0, 0x4f, 0xa3, 0x0a, 0x3e]);
/// CLASS_E_CLASSNOTAVAILABLE
const NO_CLASS: u32 = 0x8004_0111;

pub unsafe fn create(class: &Guid, interface: *const Guid, result: *mut *mut ()) -> u32 {
    result.write(core::ptr::null_mut());
    match *class {
        NEW_CLASS => Ref::new(Host).query(interface, result),
        OLD_CLASS => Ref::new(OldHost).query(interface, result),
        _ => NO_CLASS,
    }
}
unsafe fn begin() -> u32 {
    if mono::start().is_ok() { OK } else { NO_RUNTIME }
}

struct Host;
kind!(Host, [NEW], 12, [start, stop, set_control, com::refuse::<2>, com::refuse::<3>, run_there, current, com::refuse::<7>, run_default]);
#[bridge::callback]
unsafe extern "system" fn start(_: This<Host>) -> u32 {
    begin()
}
/// Mono lässt sich in einem Prozess nur einmal starten, es bleibt deshalb bis zum Ende.
#[bridge::callback]
unsafe extern "system" fn stop(_: This<Host>) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn set_control(_: This<Host>, _control: u64) -> u32 {
    NOT_IMPLEMENTED
}
#[bridge::callback]
unsafe extern "system" fn run_there(_: This<Host>, _domain: u32, work: u64, value: u64) -> u32 {
    if work == 0 {
        return NULL_POINTER;
    }
    match begin() {
        OK => bridge::call!(work; unsafe extern "system" fn(u64) -> u32; value),
        error => error,
    }
}
#[bridge::callback]
unsafe extern "system" fn current(_: This<Host>, number: *mut u32) -> u32 {
    /// HOST_E_CLRNOTAVAILABLE
    const NOT_STARTED: u32 = 0x8013_1022;
    let Some(running) = mono::running() else { return NOT_STARTED };
    put((running.mono.mono_domain_get_id)(running.domain) as u32, number)
}
#[bridge::callback]
unsafe extern "system" fn run_default(_: This<Host>, path: *const u16, class: *const u16, method: *const u16, value: *const u16, answer: *mut u32) -> u32 {
    if path.is_null() || class.is_null() || method.is_null() {
        return NULL_POINTER;
    }
    match mono::call(&text(path), &text(class), &text(method), &text(value)) {
        Ok(_) if answer.is_null() => OK,
        Ok(number) => put(number as u32, answer),
        Err(error) => error,
    }
}

struct OldHost;
kind!(OldHost, [OLD], 22, [fine, fine, com::refuse::<2>, com::refuse::<2>, number, com::refuse::<3>, com::refuse::<2>, old_start, fine, com::refuse::<4>, domain, com::refuse::<2>,
    com::refuse::<3>, com::refuse::<2>, com::refuse::<5>, com::refuse::<2>, com::refuse::<2>, com::refuse::<2>, domain]);
#[bridge::callback]
unsafe extern "system" fn fine(_: This<OldHost>) -> u32 {
    OK
}
#[bridge::callback]
unsafe extern "system" fn number(_: This<OldHost>, count: *mut u32) -> u32 {
    put(0, count)
}
#[bridge::callback]
unsafe extern "system" fn old_start(_: This<OldHost>) -> u32 {
    begin()
}
#[bridge::callback]
unsafe extern "system" fn domain(_: This<OldHost>, result: *mut Word) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    match mono::domain_object() {
        Ok(object) => put(object as Word, result),
        Err(error) => error,
    }
}
