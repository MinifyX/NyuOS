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
static INPUT: AtomicU64 = AtomicU64::new(0);
unsafe fn read(single: bool) -> i32 {
    if let Some(c) = HELD.lock().take() {
        return c.into();
    }
    if single {
        return match next_byte() {
            Some(byte) => byte.into(),
            None => END,
        };
    }
    let Some(console) = open("CONIN$\0", 0x8000_0000, &INPUT) else { return END };
    let (mut byte, mut used) = (0u8, 0);
    if ReadFile(console, &mut byte, 1, &mut used, 0) != 0 && used != 0 { byte.into() } else { END }
}

/// Was von der letzten Taste noch nicht abgeholt ist: Einheiten in UTF-16 für `_getwch`, Bytes für `_getch`
static UNITS: Mutex<Vec<u16>> = Mutex::new(Vec::new());
static BYTES: Mutex<Vec<u8>> = Mutex::new(Vec::new());
fn first<T>(from: &Mutex<Vec<T>>) -> Option<T> {
    let mut all = from.lock();
    (!all.is_empty()).then(|| all.remove(0))
}
/// Art, gedrückt, wie oft, Nummer, Nummer der Tastatur, Zeichen, was gehalten wird
type Record = [u16; 10];
/// Was eine Taste ohne Zeichen liefert: 0 oder 0xe0, danach ihre Nummer. So kennt es jeder aus `conio.h`.
fn special(code: u16, held: u32) -> Option<[u16; 2]> {
    let (shift, control, alt) = (held & 0x10 != 0, held & 0xc != 0, held & 3 != 0);
    const NAMES: [(u16, u16, u16); 10] = [(0x26, 0x48, 0x8d), (0x28, 0x50, 0x91), (0x25, 0x4b, 0x73), (0x27, 0x4d, 0x74), (0x24, 0x47, 0x77), (0x23, 0x4f, 0x75),
        (0x21, 0x49, 0x86), (0x22, 0x51, 0x76), (0x2d, 0x52, 0x92), (0x2e, 0x53, 0x93)];
    let choose = |[plain, shifted, controlled, other]: [u16; 4]| if alt { other } else if control { controlled } else if shift { shifted } else { plain };
    match code {
        0x70..=0x79 => Some([0, code - 0x70 + choose([0x3b, 0x54, 0x5e, 0x68])]),
        0x7a | 0x7b => Some([0xe0, code - 0x7a + choose([0x85, 0x87, 0x89, 0x8b])]),
        _ => NAMES.iter().find(|name| name.0 == code).map(|&(_, plain, controlled)| [0xe0, if control { controlled } else { plain }]),
    }
}
/// Schreibt diese Taste etwas?
fn units(record: &Record) -> Option<[u16; 2]> {
    let [kind, _, down, _, _, code, _, unit, held, more] = *record;
    if kind != 1 || down == 0 {
        return None;
    }
    if unit != 0 { Some([unit, NOTHING]) } else { special(code, u32::from(held) | u32::from(more) << 16) }
}
const NOTHING: u16 = 0xffff;

/// Eine Taste, sofort und ohne Anzeige
unsafe fn next_unit() -> Option<u16> {
    if let Some(unit) = first(&UNITS) {
        return Some(unit);
    }
    let console = open("CONIN$\0", 0x8000_0000, &INPUT)?;
    let mut mode = 0;
    // Geht das nicht, dann gar nicht: Darüber werden Kennwörter eingetippt.
    if GetConsoleMode(console, &mut mode) == 0 || SetConsoleMode(console, 0) == 0 {
        set_system_error();
        return None;
    }
    let (mut record, mut used) = ([0u16; 10], 0);
    let found = loop {
        if ReadConsoleInputW(console, &mut record, 1, &mut used) == 0 || used == 0 {
            break None;
        }
        if let Some(units) = units(&record) {
            break Some(units);
        }
    };
    SetConsoleMode(console, mode);
    let [unit, second] = found?;
    if second != NOTHING {
        UNITS.lock().push(second);
    }
    Some(unit)
}
/// Dasselbe in UTF-8. Was zu einer Taste ohne Zeichen gehört, bleibt je ein Byte.
unsafe fn next_byte() -> Option<u8> {
    if let Some(byte) = first(&BYTES) {
        return Some(byte);
    }
    let unit = next_unit()?;
    if unit < 0x80 || unit == 0xe0 && !UNITS.lock().is_empty() {
        return Some(unit as u8);
    }
    let mut all = alloc::vec![unit];
    if (0xd800..0xdc00).contains(&unit) {
        all.extend(next_unit());
    }
    let bytes: Vec<u8> = text::utf8(text::from_utf16(&all)).collect();
    BYTES.lock().extend_from_slice(&bytes);
    first(&BYTES)
}
#[bridge::export]
pub unsafe extern "C" fn _getch() -> i32 {
    read(true)
}
#[bridge::export]
pub unsafe extern "C" fn _kbhit() -> i32 {
    if HELD.lock().is_some() || !UNITS.lock().is_empty() || !BYTES.lock().is_empty() {
        return 1;
    }
    let Some(console) = open("CONIN$\0", 0x8000_0000, &INPUT) else { return 0 };
    let (mut records, mut used) = ([[0u16; 10]; 64], 0);
    (PeekConsoleInputW(console, records.as_mut_ptr(), 64, &mut used) != 0 && records[..used as usize].iter().any(|record| units(record).is_some())).into()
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
    let first = read(false);
    let length = match first {
        0xc0..0xe0 => 2,
        0xe0..0xf0 => 3,
        0xf0..0x100 => 4,
        _ => return first as u16, // auch das Ende
    };
    let mut bytes = [first as u8, 0, 0, 0];
    bytes[1..length].iter_mut().for_each(|byte| *byte = read(false) as u8);
    let mut units = text::utf16(text::from_utf8(&bytes[..length]));
    let unit = units.next().unwrap_or(NO_WIDE);
    if let Some(second) = units.next() {
        _ungetch(second.into());
    }
    unit
}
#[bridge::export]
pub unsafe extern "C" fn _getwch() -> u16 {
    match HELD.lock().take() {
        Some(c) => c,
        None => next_unit().unwrap_or(NO_WIDE),
    }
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
