// SPDX-License-Identifier: GPL-2.0-or-later
//! Lädt die Bibliothek hinter einem Menüeintrag, siehe `handler.rs` in `assoc`: fragt sie nach dem Namen oder führt ihn aus.
use alloc::{string::String, vec::Vec};
use base::text::slice;
use com::{guid, method, Guid};

#[bridge::import]
#[link(name = "ole32", kind = "raw-dylib")]
extern "system" {
    fn CoInitializeEx(reserved: u64, kind: u32) -> u32;
    fn CoUninitialize();
    fn CoCreateInstance(class: *const Guid, outer: u64, context: u32, interface: *const Guid, result: *mut u64) -> u32;
    fn CLSIDFromString(text: *const u16, result: *mut Guid) -> u32;
    fn CoTaskMemFree(memory: *mut u16);
}
/// `IExplorerCommand`
const COMMAND: Guid = guid(0xa08c_e4d0, 0xfa25, 0x44ab, [0xb5, 0x7c, 0xc7, 0xb1, 0xc3, 0x23, 0xe0, 0xb9]);
const START: &str = "/befehl {";
const QUESTION: &str = " /frage";

/// `rest` ist die Befehlszeile hinter dem Programm. `None`, wenn sie nichts hiervon will.
pub unsafe fn run(rest: &str, write: impl FnOnce(&[u8])) -> Option<u32> {
    let rest = rest.trim_start();
    rest.strip_prefix(START)?;
    let (class, files) = rest[START.len() - 1..].split_once(' ')?;
    let asks = files.ends_with(QUESTION);
    let paths: Vec<Vec<u16>> = files.split('"').skip(1).step_by(2).filter(|path| !path.is_empty()).map(|path| path.encode_utf16().collect()).collect();
    let mut id = [0; 16];
    if paths.is_empty() || CLSIDFromString(gui::wide(class).as_ptr(), &mut id) != 0 {
        return Some(87);
    }
    // COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE
    CoInitializeEx(0, 6);
    let mut command = 0;
    // CLSCTX_INPROC_SERVER, CLSCTX_LOCAL_SERVER
    let mut code = CoCreateInstance(&id, 0, 5, &COMMAND, &mut command);
    if code == com::OK && command != 0 {
        let files = com::items(paths);
        code = if asks { ask(command, files, write) } else {
            method::<unsafe extern "system" fn(nt::Word, nt::Word, nt::Word) -> u32>(command, 8)(command as nt::Word, files as nt::Word, 0)
        };
        com::release(files);
        com::release(command);
    }
    CoUninitialize();
    Some(code)
}
/// Schreibt `1` oder `0`, je nachdem ob er wählbar ist, und dahinter den Namen.
unsafe fn ask(command: u64, files: u64, write: impl FnOnce(&[u8])) -> u32 {
    let (this, files) = (command as nt::Word, files as nt::Word);
    let (mut state, mut flags, mut text) = (0, 0, core::ptr::null_mut());
    // Der zweite Wert erlaubt ihm, sich Zeit zu lassen, denn hier wartet kein Fenster.
    let code = method::<unsafe extern "system" fn(nt::Word, nt::Word, i32, *mut u32) -> u32>(command, 7)(this, files, 1, &mut state);
    if code != com::OK {
        return code | 1;
    }
    let known = method::<unsafe extern "system" fn(nt::Word, *mut u32) -> u32>(command, 9)(this, &mut flags) == com::OK;
    // ECS_HIDDEN, ECF_HASSUBCOMMANDS: Untermenüs gibt es hier noch nicht.
    if state & 2 != 0 || known && flags & 1 != 0 {
        return 1;
    }
    let mut answer = String::from(if state & 1 != 0 { "0" } else { "1" });
    if method::<unsafe extern "system" fn(nt::Word, nt::Word, *mut *mut u16) -> u32>(command, 3)(this, files, &mut text) == com::OK && !text.is_null() {
        answer.extend(base::text::from_utf16(slice(text)).take(200));
        CoTaskMemFree(text);
    }
    write(answer.as_bytes());
    0
}
