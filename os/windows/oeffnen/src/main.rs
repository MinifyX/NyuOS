// SPDX-License-Identifier: GPL-2.0-or-later
//! Öffnet eine Datei mit dem Programm, das dazu gehört. Die Konsole ruft es, denn der Kernel kennt die Registry nicht.
//! Mit `/paket` davor bittet es den Kernel, ein Paket (MSIX) zu installieren, mit `/paket-entfernen`, eins zu entfernen.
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
mod befehl;

use client::{Started, Startup};
use nt::package::*;

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn GetCommandLineW() -> *const u16;
    fn CreateProcessW(file: *const u16, line: *mut u16, process: u64, thread: u64, inherit: i32, flags: u32, environment: u64, folder: *const u16,
        startup: *const Startup, result: *mut Started) -> i32;
    fn CloseHandle(handle: u64) -> i32;
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: u64, how: u32, flags: u32, template: u64) -> u64;
    fn Sleep(milliseconds: u32);
    fn GetStdHandle(which: u32) -> u64;
    fn WriteFile(file: u64, buffer: *const u8, length: u32, count: *mut u32, overlapped: u64) -> i32;
}
#[bridge::import]
#[link(name = "comdlg32", kind = "raw-dylib")]
extern "system" {
    fn GetOpenFileNameW(request: *mut Choice) -> i32;
}

/// OPENFILENAMEW, benannt nur, was wir brauchen
#[repr(C)]
struct Choice {
    size: u32,
    start: [nt::Word; 2],
    filter: *const u16,
    custom: nt::Word,
    custom_size: u32,
    filter_index: u32,
    file: *mut u16,
    file_size: u32,
    more: [nt::Word; 3],
    caption: *const u16,
    flags: u32,
    offsets: u32,
    rest: [nt::Word; 7],
}
// Verrutscht hier ein Feld, stürzt der Dialog ab.
const _: () = assert!(core::mem::offset_of!(Choice, file) == if size_of::<usize>() == 8 { 48 } else { 28 });
/// Für „Ausführen“: lässt eine Datei auswählen und schreibt ihren Pfad in die Ausgabe. Dort liest ihn der Kernel.
unsafe fn browse() {
    const OUTPUT: u32 = -11i32 as u32;
    let (mut file, filter, caption) = ([0u16; 1024], gui::wide("Programme\0*.exe;*.com;*.bat;*.cmd\0Alle Dateien\0*.*\0"), gui::wide("Durchsuchen"));
    // OFN_FILEMUSTEXIST, OFN_PATHMUSTEXIST, OFN_HIDEREADONLY
    let mut choice = Choice { size: size_of::<Choice>() as u32, start: [0; 2], filter: filter.as_ptr(), custom: 0, custom_size: 0, filter_index: 1, file: file.as_mut_ptr(), file_size: file.len() as u32,
        more: [0; 3], caption: caption.as_ptr(), flags: 0x1804, offsets: 0, rest: [0; 7] };
    if GetOpenFileNameW(&mut choice) != 0 {
        let (path, mut count) = (alloc::string::String::from_utf16_lossy(base::text::slice(file.as_ptr())), 0);
        WriteFile(GetStdHandle(OUTPUT), path.as_ptr(), path.len() as u32, &mut count, 0);
    }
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
    if line.iter().copied().rev().take(12).eq("/durchsuchen".bytes().rev().map(u16::from)) {
        browse();
        return 0;
    }
    // Das Programm davor steht in Anführungszeichen oder hat keine Leerzeichen.
    let whole = alloc::string::String::from_utf16_lossy(line);
    let rest = whole.strip_prefix('"').map_or_else(|| whole.split_once(' '), |rest| rest.split_once('"')).map_or("", |two| two.1);
    let write = |bytes: &[u8]| {
        const OUTPUT: u32 = -11i32 as u32;
        WriteFile(GetStdHandle(OUTPUT), bytes.as_ptr(), bytes.len() as u32, &mut 0, 0);
    };
    if let Some(code) = befehl::run(rest, write) {
        return code;
    }
    let mut parts = line.rsplit(|&c| c == b'"'.into()).skip(1);
    let (mut path, order) = ([0u16; 1024], parts.clone().nth(1).unwrap_or_default());
    let Some(name) = parts.next().filter(|name| !name.is_empty() && name.len() < path.len()) else { return 87 };
    for (word, action) in [("/paket", PACKAGE_INSTALL), ("/paket-entfernen", PACKAGE_REMOVE)] {
        // Davor steht der eigene Name, mit oder ohne Anführungszeichen.
        if order.split(|&c| c == b' '.into()).rfind(|word| !word.is_empty()).is_some_and(|last| last.iter().copied().eq(word.encode_utf16())) {
            let name = alloc::string::String::from_utf16_lossy(name);
            return u32::from(client::ntdll::NyuChangePackage(action, name.as_ptr(), name.len() as u64) != nt::Status::SUCCESS);
        }
    }
    path[..name.len()].copy_from_slice(name);
    // Schlägt es fehl, meldet `shell32` das selbst.
    let mut order = Execute { size: size_of::<Execute>() as u32, mask: 0, start: [0; 2], file: path.as_ptr() as nt::Word, more: [0; 2], show: 1, rest: [0; 7] };
    u32::from(ShellExecuteExW(&mut order) == 0)
}
