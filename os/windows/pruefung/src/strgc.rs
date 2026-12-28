// SPDX-License-Identifier: GPL-2.0-or-later
//! Strg+C und Strg+Untbr: wer gefragt wird, in welcher Reihenfolge und was danach gilt
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

type Handler = unsafe extern "system" fn(u32) -> i32;
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32;
    fn GenerateConsoleCtrlEvent(event: u32, group: u32) -> i32;
    fn GetCurrentThreadId() -> u32;
    fn GetLastError() -> u32;
    fn Sleep(milliseconds: u32);
}
#[bridge::import]
#[link(name = "msvcrt", kind = "raw-dylib")]
extern "C" {
    fn signal(number: i32, handler: usize) -> usize;
}

/// Je Aufruf eine Ziffer, der letzte hinten
static SEEN: AtomicU32 = AtomicU32::new(0);
static THREAD: AtomicU32 = AtomicU32::new(0);
fn note(digit: u32) {
    SEEN.try_update(SeqCst, SeqCst, |seen| Some(seen * 10 + digit)).unwrap();
    THREAD.store(unsafe { GetCurrentThreadId() }, SeqCst);
}
unsafe extern "system" fn passes(event: u32) -> i32 {
    note(1 + event);
    0
}
unsafe extern "system" fn takes(event: u32) -> i32 {
    note(3 + event);
    1
}
unsafe extern "C" fn on_signal(number: i32) {
    note(5 + number as u32); // SIGINT ist 2
}
unsafe fn press(event: u32, wanted: u32) {
    SEEN.store(0, SeqCst);
    assert!(GenerateConsoleCtrlEvent(event, 0) == 1, "{}", GetLastError());
    for _ in 0..400 {
        if SEEN.load(SeqCst) == wanted && wanted != 0 {
            break;
        }
        Sleep(if wanted == 0 { 1 } else { 5 });
    }
    assert!(SEEN.load(SeqCst) == wanted, "{} statt {wanted}", SEEN.load(SeqCst));
}

pub unsafe fn run() {
    // Ob es übergangen wird, erbt ein Programm von dem, das es startet.
    assert!(SetConsoleCtrlHandler(None, 0) == 1);
    assert!(SetConsoleCtrlHandler(Some(takes), 1) == 1);
    press(0, 3);
    assert!(THREAD.load(SeqCst) != GetCurrentThreadId());
    press(1, 4);
    // Der zuletzt dazugekommene zuerst. Lehnt er ab, ist der davor dran.
    assert!(SetConsoleCtrlHandler(Some(passes), 1) == 1);
    press(0, 13);
    press(1, 24);
    assert!(SetConsoleCtrlHandler(Some(passes), 1) == 1);
    press(0, 113);
    assert!([0; 2].map(|_| SetConsoleCtrlHandler(Some(passes), 0)) == [1; 2]);
    assert!(SetConsoleCtrlHandler(Some(passes), 0) == 0 && GetLastError() == 87, "{}", GetLastError());
    press(0, 3);
    // Übergehen gilt nur für Strg+C.
    assert!(SetConsoleCtrlHandler(None, 1) == 1);
    press(0, 0);
    press(1, 4);
    assert!(SetConsoleCtrlHandler(None, 0) == 1);
    press(0, 3);
    // Die C-Bibliothek meldet es einmal, danach gilt wieder das Übliche.
    assert!(signal(2, on_signal as *const () as usize) == 0);
    press(0, 7);
    press(0, 3);
    assert!(signal(2, on_signal as *const () as usize) == 0 && signal(2, 1) == on_signal as *const () as usize);
    press(0, 0);
    assert!(signal(2, 0) == 1);
    press(0, 3);
    assert!(SetConsoleCtrlHandler(Some(takes), 0) == 1);
}
/// Will niemand, endet das Programm mit 0xC000013A.
pub unsafe fn end() {
    SetConsoleCtrlHandler(None, 0);
    assert!(SetConsoleCtrlHandler(Some(passes), 1) == 1);
    GenerateConsoleCtrlEvent(0, 0);
    Sleep(10_000);
}
