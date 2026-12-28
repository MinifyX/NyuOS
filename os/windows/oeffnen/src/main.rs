// SPDX-License-Identifier: GPL-2.0-or-later
//! Öffnet eine Datei mit dem Programm, das dazu gehört. Die Konsole ruft es, denn der Kernel kennt die Registry nicht.
//! Mit `/anmeldung` startet es stattdessen alles, was beim Anmelden mitstarten soll.
#![no_std]
#![no_main]
extern crate alloc;
#[path = "../../monitor/src/autostart.rs"]
#[allow(dead_code)] // Umstellen tut nur der Systemmonitor.
mod autostart;
#[path = "../../dienste/src/wire.rs"]
#[allow(dead_code)] // Hier geht nur eine einzige Nachricht hinaus.
mod wire;

use client::{Started, Startup};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn CreateProcessW(file: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64, folder: *const u16,
        startup: *const Startup, result: *mut Started) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn Sleep(milliseconds: u32);
}
#[bridge::import]
#[link(name = "shell32", kind = "raw-dylib")]
extern "system" {
    fn ShellExecuteExW(order: *mut Execute) -> i32;
}

/// SHELLEXECUTEINFOW, benannt nur, was wir brauchen
#[repr(C)]
struct Execute {
    size: u32,
    mask: u32,
    start: [nt::Word; 2],
    file: nt::Word,
    more: [nt::Word; 2],
    show: i32,
    rest: [nt::Word; 7],
}

/// Sagt der Dienstverwaltung, dass jemand da ist. Geplante Aufgaben warten darauf. Wer es ist, weiß sie vom Kernel.
unsafe fn announce() {
    const ARRIVED: u32 = 109;
    const READ_WRITE: u32 = 0xc000_0000;
    const EXISTING: u32 = 3;
    let name = gui::wide(wire::PIPE);
    // Kurz nach dem Einschalten ist sie vielleicht noch nicht so weit.
    for _ in 0..40 {
        let pipe = CreateFileW(name.as_ptr(), READ_WRITE, 0, 0, EXISTING, 0, 0);
        if pipe != u64::MAX {
            if wire::send(pipe, &wire::Writer::new(ARRIVED).0) {
                wire::receive(pipe);
            }
            CloseHandle(pipe);
            return;
        }
        Sleep(50);
    }
}
/// Der Reihe nach, erst was für alle gilt. Was fehlt oder Administratorrechte braucht, startet nicht mit, gefragt wird hier nicht.
unsafe fn start_all() {
    let mut all = autostart::entries();
    all.sort_by_key(|entry| !entry.everyone);
    let once = autostart::once();
    for command in all.into_iter().filter(|entry| entry.on).map(|entry| entry.command).chain(once) {
        let mut line = gui::wide(&command);
        let mut result = Started::default();
        if CreateProcessW(core::ptr::null(), line.as_mut_ptr(), 0, 0, 0, 0, 0, core::ptr::null(), &Startup::EMPTY, &mut result) != 0 {
            CloseHandle(client::sign(result.process));
            CloseHandle(client::sign(result.thread));
        }
    }
}
/// Am Ende der Befehlszeile steht der Pfad in Anführungszeichen, der eigene Name davor vielleicht auch.
#[bridge::export]
unsafe extern "system" fn start(_peb: u64) -> u32 {
    let line = base::text::slice(GetCommandLineW());
    if line.iter().copied().rev().take(10).eq("/anmeldung".bytes().rev().map(u16::from)) {
        start_all();
        announce();
        return 0;
    }
    let mut parts = line.rsplit(|&c| c == b'"'.into()).skip(1);
    let mut path = [0u16; 1024];
    let Some(name) = parts.next().filter(|name| !name.is_empty() && name.len() < path.len()) else { return 87 };
    path[..name.len()].copy_from_slice(name);
    // Schlägt es fehl, meldet `shell32` das selbst.
    let mut order = Execute { size: size_of::<Execute>() as u32, mask: 0, start: [0; 2], file: path.as_ptr() as nt::Word, more: [0; 2], show: 1, rest: [0; 7] };
    u32::from(ShellExecuteExW(&mut order) == 0)
}
