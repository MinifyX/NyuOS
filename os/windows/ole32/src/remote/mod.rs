// SPDX-License-Identifier: GPL-2.0-or-later
//! Objekte in anderen Programmen. Dort läuft ein Objekt, hier gibt es dafür einen Stellvertreter mit denselben Methoden.
//!
//! Wer welche Klasse anbietet, weiß die Dienstverwaltung (`station::broker`). Danach reden beide Programme direkt über eine Leitung miteinander
//! (`station`), in beide Richtungen, denn auch ein Rückruf ist ein Aufruf. Was eine Methode nimmt, steht in der Typbibliothek ihrer Schnittstelle
//! (`shape`), und `values` packt es ein. Der Kernel sagt jeder Seite, wer am anderen Ende sitzt: Nur dasselbe Konto mit denselben Rechten darf hinein,
//! außerdem reden Administratoren mit Diensten des Systems (`service`). In wessen Namen ein Aufruf kommt, erfährt das Objekt über `caller`.
mod caller;
mod object;
mod rooms;
mod service;
mod shape;
mod station;
mod thunk;
mod values;
#[path = "../../../dienste/src/wire.rs"]
#[allow(dead_code)]
mod wire;

use crate::{classes::{home, setting, zero, Home, FACTORY}, *};
use alloc::{format, string::String, vec::Vec};
use client::Mutex;
use com::UNKNOWN;

pub use caller::{context, impersonate, is_called, revert};
pub use object::{disconnect, is_proxy};
pub use rooms::settle;
pub use station::finish;

const BAD_MESSAGE: u32 = 0x8001_000f; // RPC_E_INVALID_DATA
const SERVER_FAILED: u32 = 0x8008_0005;
/// So lange darf ein Programm brauchen, bis es seine Klasse anbietet. Windows wartet ebenso.
const PATIENCE: u64 = 30_000;
/// Ist es schon wieder zu Ende, hat es vielleicht ein anderes gestartet. Das bekommt noch so viel Zeit.
const AFTER_END: u64 = 2_000;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateThread(security: u64, stack: u64, entry: usize, argument: u64, flags: u32, id: *mut u32) -> u64;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
}

/// Startet einen Thread. `false`: Es ging nicht, `work` ist dann weg.
fn spawn(work: impl FnOnce() + 'static) -> bool {
    type Work = alloc::boxed::Box<dyn FnOnce()>;
    unsafe extern "system" fn run(work: *mut Work) -> u32 {
        alloc::boxed::Box::from_raw(work)();
        0
    }
    let work = alloc::boxed::Box::into_raw(alloc::boxed::Box::new(alloc::boxed::Box::new(work) as Work));
    unsafe {
        let thread = CreateThread(0, 0, run as *const () as usize, work as u64, 0, null_mut());
        if thread == 0 {
            drop(alloc::boxed::Box::from_raw(work));
            return false;
        }
        CloseHandle(thread);
    }
    true
}

/// Bietet eine Klasse des eigenen Programms anderen an.
pub unsafe fn announce(class: &Guid) -> Result<(), u32> {
    settle(home());
    station::open()?;
    station::broker(wire::CLASS_OFFER, |to| to.guid(class).text(&station::name())).map(|_| ())
}
pub unsafe fn withdraw(class: &Guid) {
    _ = station::broker(wire::CLASS_WITHDRAW, |to| to.guid(class));
}
/// Ein Thread meldet sich ab. Seine Objekte erreicht danach niemand mehr.
pub unsafe fn leave(home: Home) {
    object::leave(home);
    rooms::leave(home);
}

/// Holt das Klassenobjekt aus einem anderen Programm und startet das bei Bedarf.
pub unsafe fn class(class: &Guid, interface: &Guid, result: *mut u64) -> u32 {
    // Bietet es die Klasse nur einmal an, kann ein anderer schneller sein. Dann hilft ein eigenes.
    if let Some(peer) = station::find(class) {
        match object::class(&peer, class, interface) {
            Ok(object) => {
                result.write(object);
                return com::OK;
            }
            Err(CLASS_NOT_REGISTERED | station::UNAVAILABLE) => {}
            Err(error) => return error,
        }
    }
    if let Some(name) = service::of(class) {
        return service::class(class, interface, &name, result);
    }
    let line = setting(&format!(r"CLSID\{}\LocalServer32", text(class)), "").filter(|line| !line.is_empty());
    let Some(line) = line else { return CLASS_NOT_REGISTERED };
    let mut line: Vec<u16> = line.into_iter().chain(" -Embedding\0".encode_utf16()).collect();
    let mut started = client::Started::default();
    if CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &client::Startup::EMPTY, &mut started) == 0 {
        return 0x8007_0000 | client::last_error() & 0xffff;
    }
    let process = client::sign(started.process);
    CloseHandle(client::sign(started.thread));
    let mut end = GetTickCount64() + PATIENCE;
    let mut running = true;
    let answer = loop {
        if let Some(peer) = station::find(class) {
            match object::class(&peer, class, interface) {
                Ok(object) => {
                    result.write(object);
                    break com::OK;
                }
                Err(CLASS_NOT_REGISTERED | station::UNAVAILABLE) => {}
                Err(error) => break error,
            }
        }
        if GetTickCount64() >= end {
            break SERVER_FAILED;
        }
        if !running {
            Sleep(20);
        } else if WaitForSingleObject(process, 20) == 0 {
            running = false;
            end = end.min(GetTickCount64() + AFTER_END);
        }
    };
    CloseHandle(process);
    answer
}
