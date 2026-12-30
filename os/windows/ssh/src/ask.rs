// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragen an der Konsole stellen, auch nach einem Kennwort. Das benutzen auch die kleinen Programme aus `werkzeuge`.
use crate::sys;
use alloc::{vec, vec::Vec};
use client::Mutex;
use core::ptr::{null, null_mut};
use krypto::{wipe, Secret};

#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn CreateFileW(name: *const u16, access: u32, share: u32, security: *const sys::Security, disposition: u32, flags: u32, template: u64) -> u64;
    fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32;
    fn SetConsoleMode(handle: u64, mode: u32) -> i32;
    fn ReadConsoleW(handle: u64, text: *mut u16, length: u32, count: *mut u32, control: *mut [u32; 4]) -> i32;
    fn WriteConsoleW(handle: u64, text: *const u16, length: u32, count: *mut u32, reserved: u64) -> i32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
}
const PROCESSED: u32 = 1;
pub const LINES: u32 = 2;
const ECHO: u32 = 4;

/// So war die Konsole vorher eingestellt.
static BEFORE: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
pub fn change(handle: u64, mode: impl FnOnce(u32) -> u32) -> bool {
    let mut old = 0;
    unsafe {
        if GetConsoleMode(handle, &mut old) == 0 {
            return false;
        }
        let mut before = BEFORE.lock();
        if before.is_empty() {
            SetConsoleCtrlHandler(leaving, 1);
        }
        before.push((handle, old));
        SetConsoleMode(handle, mode(old)) != 0
    }
}
/// Stellt die Konsole wieder ein wie vorher.
pub fn restore() {
    let before = core::mem::take(&mut *BEFORE.lock());
    before.into_iter().rev().for_each(|(handle, mode)| {
        unsafe { SetConsoleMode(handle, mode) };
    });
}
/// Strg+C beendet uns, aber nicht mit einer Konsole, die nichts mehr anzeigt.
unsafe extern "system" fn leaving(_event: u32) -> i32 {
    restore();
    0
}
pub fn show(handle: u64, text: &str) -> bool {
    let units: Vec<u16> = text.encode_utf16().collect();
    units.chunks(8000).all(|units| unsafe { WriteConsoleW(handle, units.as_ptr(), units.len() as u32, &mut 0, 0) != 0 })
}
/// Fragt an der Konsole, auch wenn Ein- und Ausgabe umgeleitet sind. `None`: Es ist keine da, oder jemand hat abgebrochen.
pub fn ask(question: &str, visible: bool) -> Option<Secret> {
    let open = |name: &str| {
        let name: Vec<u16> = name.encode_utf16().collect();
        // Die Anzeige abschalten darf nur, wer auch schreiben darf.
        Some(unsafe { CreateFileW(name.as_ptr(), 0xc000_0000, 3, null(), 3, 0, 0) }).filter(|&handle| handle != u64::MAX)
    };
    let (input, output) = (open("CONIN$\0")?, open("CONOUT$\0")?);
    show(output, question);
    let mut units = vec![0u16; 1024];
    let mut used = 0;
    // Lässt sich die Anzeige nicht abschalten, stünde das Kennwort da. Dann lieber gar nicht.
    let ready = change(input, |_| PROCESSED | LINES | if visible { ECHO } else { 0 });
    let done = ready && unsafe { ReadConsoleW(input, units.as_mut_ptr(), units.len() as u32, &mut used, null_mut()) } != 0 && used > 0;
    restore();
    if !visible || !done {
        show(output, "\r\n");
    }
    let mut text = [0u8; 4];
    let mut answer = Secret::default();
    for c in char::decode_utf16(units[..used as usize].iter().copied()).map(|c| c.unwrap_or('\u{fffd}')).take_while(|c| !matches!(c, '\r' | '\n')) {
        answer.extend(c.encode_utf8(&mut text).as_bytes());
    }
    wipe(&mut units);
    wipe(&mut text);
    [input, output].into_iter().for_each(sys::close);
    // Strg+Z am Anfang heißt: nichts mehr.
    (done && answer.first() != Some(&26)).then_some(answer)
}
