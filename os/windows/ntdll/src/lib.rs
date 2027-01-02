// SPDX-License-Identifier: GPL-2.0-or-later
//! Unterste Schicht für Windows-Programme: Systemaufrufe, Laden von Bibliotheken,
//! Speicherverwaltung, Sperren und Ausnahmen. Verhalten nach der öffentlichen Doku von
//! Microsoft und eigenen Tests, kein Code von Windows.
#![no_std]
#![allow(non_snake_case, clippy::missing_safety_doc)]
extern crate alloc;

mod addresses;
mod alert;
mod assembly;
mod basics;
mod bits;
mod debug;
mod error;
mod error_ranges;
mod filter;
mod folder;
mod gone;
mod heap;
mod keys;
mod loader;
mod locks;
mod local;
#[cfg(target_arch = "x86")]
mod native_32;
mod records;
mod registers;
mod rights;
mod search;
#[path = "../../../netz/src/sha256.rs"]
#[allow(dead_code)]
mod sha256;
mod start;
mod strings;
/// Den Ordner je Laufwerk merken sich nur Programme mit `kernel32`.
fn drive_folder(_drive: u16) -> Option<alloc::vec::Vec<u16>> {
    None
}
#[path = "../../kernel32/src/path.rs"]
#[allow(dead_code)]
mod path;
mod sync;
mod version;
#[cfg_attr(target_arch = "x86", path = "unwind_32.rs")]
mod unwind;

use core::fmt::{self, Write};
use nt::{offset::*, Status, Word, CURRENT_PROCESS};

#[cfg(not(target_arch = "x86"))]
nt::syscalls!(nt::call_stubs);
nt::calls!();

/// Darf der Aufrufer auf dieses Objekt warten? Dafür braucht das Handle SYNCHRONIZE.
unsafe fn can_wait(handle: u64) -> Status {
    // OBJECT_BASIC_INFORMATION, an zweiter Stelle stehen die Rechte.
    let mut facts = [0u32; 14];
    let status = NtQueryObject(handle, 0, facts.as_mut_ptr().cast(), 56, core::ptr::null_mut());
    if status != Status::SUCCESS { status } else if facts[1] & 0x10_0000 == 0 { Status::ACCESS_DENIED } else { Status::SUCCESS }
}
/// Meldet das eine Objekt und wartet auf das andere. Dazwischen kann ein anderer Thread drankommen, bei Windows nicht.
/// Lässt sich auf das zweite nicht warten, bleibt das erste, wie es war.
#[bridge::export]
pub unsafe extern "system" fn NtSignalAndWaitForSingleObject(signal: u64, wait: u64, alertable: u8, timeout: *const i64) -> Status {
    let ready = can_wait(wait);
    if ready != Status::SUCCESS {
        return ready;
    }
    let mut status = NtSetEvent(signal, core::ptr::null_mut());
    if status == Status::OBJECT_TYPE_MISMATCH {
        status = NtReleaseMutant(signal, core::ptr::null_mut());
    }
    if status == Status::OBJECT_TYPE_MISMATCH {
        status = NtReleaseSemaphore(signal, 1, core::ptr::null_mut());
    }
    if status == Status::SUCCESS { NtWaitForSingleObject(wait, alertable, timeout) } else { status }
}
/// Die Sandbox von Firefox und Chrome holt sich diese beiden hier und nicht aus der C-Bibliothek.
#[bridge::export]
pub unsafe extern "C" fn wcslen(text: *const u16) -> usize {
    (0..).take_while(|&at| text.add(at).read() != 0).count()
}
/// Vergleicht höchstens `count` Zeichen, ohne auf große und kleine Buchstaben von A bis Z zu achten.
#[bridge::export]
pub unsafe extern "C" fn _strnicmp(a: *const u8, b: *const u8, count: usize) -> i32 {
    for at in 0..count {
        let (a, b) = (a.add(at).read().to_ascii_lowercase(), b.add(at).read().to_ascii_lowercase());
        if a != b || a == 0 {
            return i32::from(a) - i32::from(b);
        }
    }
    0
}
/// Erweiterte Merkmale einer Datei, unter Windows etwa von WSL benutzt. Unser Dateisystem merkt sich keine.
#[bridge::export]
pub unsafe extern "system" fn NtSetEaFile(_file: u64, result: *mut [Word; 2], _list: *const u8, _length: u32) -> Status {
    no_attributes(result)
}
#[bridge::export]
pub unsafe extern "system" fn NtQueryEaFile(_file: u64, result: *mut [Word; 2], _target: *mut u8, _length: u32, _single: u8, _names: *const u8, _names_length: u32,
    _index: *const u32, _restart: u8) -> Status {
    no_attributes(result)
}
unsafe fn no_attributes(result: *mut [Word; 2]) -> Status {
    result.write([Status::EAS_NOT_SUPPORTED.0 as Word, 0]);
    Status::EAS_NOT_SUPPORTED
}
/// Bricht einen Auftrag ab, `result` ist die Adresse seines IO_STATUS_BLOCK, 0 = alle. Überwachte Ordner kennt nur `kernel32`.
#[bridge::export]
pub unsafe extern "system" fn NtCancelIoFileEx(file: u64, result: u64, own: *mut [Word; 2]) -> Status {
    cancel(file, result, 0, own)
}
/// Bricht ab, was dieser Thread mit der Datei vorhat.
#[bridge::export]
pub unsafe extern "system" fn NtCancelIoFile(file: u64, own: *mut [Word; 2]) -> Status {
    match cancel(file, 0, 1, own) {
        Status::NOT_FOUND => Status::SUCCESS,
        status => status,
    }
}
/// Ends what this thread is waiting for without a request of its own.
#[bridge::export]
pub unsafe extern "system" fn NtCancelSynchronousIoFile(thread: u64, _result: u64, own: *mut [Word; 2]) -> Status {
    cancel(thread, 0, nt::net::CANCEL_THREAD, own)
}
unsafe fn cancel(file: u64, result: u64, own_thread: u32, own: *mut [Word; 2]) -> Status {
    let status = NyuCancelRequest(file, result, own_thread);
    if !own.is_null() {
        own.write([status.0 as Word, 0]);
    }
    status
}

/// Fehlerausgabe des Programms.
struct Errors;
impl Write for Errors {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        unsafe {
            let handle = base::parameters::<Word>(PARAMETERS_STDERR).read().into();
            NtWriteFile(handle, 0, 0, 0, &mut [0; 2], text.as_ptr(), text.len() as u32, 0, 0);
        }
        Ok(())
    }
}

/// Warum sich etwas nicht laden lässt. Ohne Konsole kommt es ins Protokoll des Systems, sonst läse es niemand.
fn complain(text: &str) {
    unsafe {
        let handle = base::parameters::<Word>(PARAMETERS_STDERR).read().into();
        let line = alloc::format!("{text}\n");
        if NtWriteFile(handle, 0, 0, 0, &mut [0; 2], line.as_ptr(), line.len() as u32, 0, 0) != Status::SUCCESS {
            NyuLastWords(text.as_ptr(), text.len() as u64, 0);
        }
    }
}

/// Beendet das Programm sofort, ohne dass noch etwas anderes läuft.
fn die(status: Status, reason: fmt::Arguments) -> ! {
    let _ = writeln!(Errors, "{reason}");
    unsafe { NtTerminateProcess(CURRENT_PROCESS, status) };
    loop {}
}

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    // Der Ort reicht. Er steht fest in der Datei, dafür braucht es keinen Platz.
    if let Some(place) = info.location() {
        unsafe { NyuLastWords(place.file().as_ptr(), place.file().len() as u64, panic as *const () as u64) };
    }
    die(Status(0xe000_0001), format_args!("ntdll: {info}"))
}
