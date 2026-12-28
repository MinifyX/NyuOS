// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Konsole direkt, an `stdin` und `stdout` vorbei (`conio.h`).
use crate::*;
use alloc::vec::Vec;
use base::text;
use client::Mutex;
use core::sync::atomic::{AtomicU64, Ordering::*};

const END: i32 = -1;
const NO_WIDE: u16 = 0xffff;

unsafe fn open(name: &str, access: u32, place: &AtomicU64) -> Option<u64> {
    let known = place.load(Acquire);
    if known != 0 {
        return Some(known);
    }
    let name: Vec<u16> = name.encode_utf16().collect();
    let new = CreateFileW(name.as_ptr(), access, 3, 0, 3, 0, 0);
    if new == u64::MAX {
        set_system_error();
        return None;
    }
    match place.compare_exchange(0, new, AcqRel, Acquire) {
        Ok(_) => Some(new),
        Err(other) => {
            CloseHandle(new);
            Some(other)
        }
    }
}
pub unsafe fn show(bytes: &[u8]) -> bool {
    static OUTPUT: AtomicU64 = AtomicU64::new(0);
    let Some(console) = open("CONOUT$\0", 0xc000_0000, &OUTPUT) else { return false };
    let mut used = 0;
    WriteFile(console, bytes.as_ptr(), bytes.len() as u32, &mut used, 0) != 0
}
/// Zurückgelegtes Zeichen
static HELD: Mutex<Option<u16>> = Mutex::new(None);

#[bridge::export]
pub unsafe extern "C" fn _getche() -> i32 {
    read(false)
}
unsafe fn read(single: bool) -> i32 {
    if let Some(c) = HELD.lock().take() {
        return c.into();
    }
    static INPUT: AtomicU64 = AtomicU64::new(0);
    let Some(console) = open("CONIN$\0", 0x8000_0000, &INPUT) else { return END };
    let (mut byte, mut used, mut mode) = (0u8, 0, 0);
    // Eine Taste, sofort und ohne Anzeige. Geht das nicht, dann gar nicht: Darüber werden Kennwörter eingetippt.
    if single && (GetConsoleMode(console, &mut mode) == 0 || SetConsoleMode(console, 0) == 0) {
        set_system_error();
        return END;
    }
    let done = ReadFile(console, &mut byte, 1, &mut used, 0) != 0 && used != 0;
    if single {
        SetConsoleMode(console, mode);
    }
    if done { byte.into() } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _getch() -> i32 {
    read(true)
}
#[bridge::export]
pub extern "C" fn _kbhit() -> i32 {
    HELD.lock().is_some().into()
}
#[bridge::export]
pub extern "C" fn _ungetch(c: i32) -> i32 {
    let mut held = HELD.lock();
    if c == END || held.is_some() {
        return END;
    }
    *held = Some(c as u16);
    c
}
#[bridge::export]
pub unsafe extern "C" fn _getwche() -> u16 {
    read_wide(false)
}
unsafe fn read_wide(single: bool) -> u16 {
    let first = read(single);
    let length = match first {
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        0xf0..0x100 => 4,
        _ => return first as u16, // auch das Ende
    };
    let mut bytes = [first as u8, 0, 0, 0];
    bytes[1..length].iter_mut().for_each(|byte| *byte = read(single) as u8);
    let mut units = text::utf16(text::from_utf8(&bytes[..length]));
    let unit = units.next().unwrap_or(NO_WIDE);
    if let Some(second) = units.next() {
        _ungetch(second.into());
    }
    unit
}
#[bridge::export]
pub unsafe extern "C" fn _getwch() -> u16 {
    read_wide(true)
}
#[bridge::export]
pub extern "C" fn _ungetwch(c: u16) -> u16 {
    if c == NO_WIDE { c } else { _ungetch(c.into()) as u16 }
}
#[bridge::export]
pub unsafe extern "C" fn _putch(c: i32) -> i32 {
    if show(&[c as u8]) { c & 0xff } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _putwch(c: u16) -> u16 {
    let bytes: Vec<u8> = text::utf8(text::from_utf16(&[c])).collect();
    if show(&bytes) { c } else { NO_WIDE }
}
#[bridge::export]
pub unsafe extern "C" fn _cputs(text: *const u8) -> i32 {
    if show(text::slice(text)) { 0 } else { END }
}
#[bridge::export]
pub unsafe extern "C" fn _cputws(text: *const u16) -> i32 {
    let bytes: Vec<u8> = text::utf8(text::from_utf16(text::slice(text))).collect();
    if show(&bytes) { 0 } else { END }
}
/// Das erste Byte sagt, wie viel hineinpasst. Danach steht dort die Länge, ab dem dritten der Text.
#[bridge::export]
pub unsafe extern "C" fn _cgets(place: *mut u8) -> *mut u8 {
    let (most, text) = (usize::from(place.read()), place.add(2));
    let mut used = 0;
    while used + 1 < most {
        match _getche() {
            END | 10 => break,
            13 => {}
            c => {
                text.add(used).write(c as u8);
                used += 1;
            }
        }
    }
    text.add(used).write(0);
    place.add(1).write(used as u8);
    text
}
