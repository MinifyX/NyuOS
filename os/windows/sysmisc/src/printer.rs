// SPDX-License-Identifier: GPL-2.0-or-later
//! `winspool.drv`: welche Drucker es gibt und was sie können. Bisher ist das einer, „Als PDF sichern“, siehe `base::printer`.
use alloc::vec::Vec;
use base::{printer::{is_named, Mode, DOTS, DRIVER, NAME, PAPERS, PORT}, text::{from_ansi, slice, utf16}};
use client::set_last_error;
use nt::Word;

const INVALID_HANDLE: u32 = 6;
const TOO_SMALL: u32 = 122;
const WRONG_LEVEL: u32 = 124;
const UNKNOWN_PRINTER: u32 = 1801;
const NULL_POINTER: u32 = 1780; // RPC_X_NULL_REF_POINTER
/// Das eine Handle. Es zu schließen ändert nichts, also dürfen es sich alle teilen.
const PRINTER: u64 = 0x5044_4600;
/// Hier am Rechner und der Standard
const ATTRIBUTES: u32 = 0x44;

/// Eine Angabe in PRINTER_INFO_…
#[derive(Clone, Copy)]
enum Field {
    Text(&'static str),
    /// Zeiger, der leer bleibt
    None,
    Mode,
    Number(u32),
}
use Field::*;
fn fields(level: u32) -> Option<&'static [Field]> {
    Some(match level {
        1 => &[Number(0x80_0000), Text(NAME), Text(NAME), Text("")],
        2 => &[None, Text(NAME), Text(""), Text(PORT), Text(DRIVER), Text(""), Text(""), Mode, Text(""), Text("winprint"), Text("RAW"), Text(""), None,
            Number(ATTRIBUTES), Number(1), Number(1), Number(0), Number(0), Number(0), Number(0), Number(0)],
        4 => &[Text(NAME), None, Number(ATTRIBUTES)],
        5 => &[Text(NAME), Text(PORT), Number(ATTRIBUTES), Number(15_000), Number(45_000)],
        8 | 9 => &[Mode],
        _ => return Option::None,
    })
}
/// Schreibt die Angaben, dahinter liegt, worauf sie zeigen. `None`, wenn der Platz nicht reicht, in `needed` steht immer, wie viel es braucht.
unsafe fn describe(fields: &[Field], narrow: bool, buffer: *mut u8, size: u32, needed: &mut u32) -> bool {
    let (word, unit) = (size_of::<Word>(), if narrow { 1 } else { 2 });
    let width = |field: &Field| if matches!(field, Number(_)) { 4 } else { word };
    // Zeiger stehen immer an ihrer eigenen Größe ausgerichtet.
    let place = |at: usize, field: &Field| at.next_multiple_of(width(field));
    let head = fields.iter().fold(0, |at, field| place(at, field) + width(field)).next_multiple_of(word);
    let tail = |field: &Field| match field {
        Text(text) => (text.len() + 1) * unit,
        Mode => Mode::length(narrow),
        _ => 0,
    }.next_multiple_of(4);
    let all = head + fields.iter().map(tail).sum::<usize>();
    *needed = all as u32;
    if buffer.is_null() || (size as usize) < all {
        return false;
    }
    let (mut at, mut free) = (0, head);
    for field in fields {
        at = place(at, field);
        let target = buffer.add(free);
        match field {
            Number(value) => buffer.add(at).cast::<u32>().write_unaligned(*value),
            None => buffer.add(at).cast::<usize>().write_unaligned(0),
            Text(text) => copy(text, target, narrow),
            Mode => Mode::DEFAULT.write(target, narrow),
        }
        if tail(field) > 0 {
            buffer.add(at).cast::<usize>().write_unaligned(target as usize);
        }
        (at, free) = (at + width(field), free + tail(field));
    }
    true
}
unsafe fn copy(text: &str, target: *mut u8, narrow: bool) {
    for (i, c) in text.bytes().chain([0]).enumerate() {
        if narrow { target.add(i).write(c) } else { target.add(2 * i).cast::<u16>().write_unaligned(c.into()) }
    }
}
unsafe fn read(text: *const u8, narrow: bool) -> Vec<u16> {
    match (text.is_null(), narrow) {
        (true, _) => Vec::new(),
        (_, true) => utf16(from_ansi(slice(text))).collect(),
        _ => slice(text.cast::<u16>()).to_vec(),
    }
}
/// Hinter dem Namen dürfen nach einem Komma Wünsche stehen.
unsafe fn is_ours(name: *const u8, narrow: bool) -> bool {
    let name = read(name, narrow);
    is_named(name.split(|&unit| unit == u16::from(b',')).next().unwrap_or(&[]).iter().copied())
}
fn fail(error: u32) -> i32 {
    set_last_error(error);
    0
}

macro_rules! both {
    ($($wide:ident $ansi:ident ($($value:ident: $kind:ty),*) $narrow:ident $work:block)*) => { $(
        #[bridge::export]
        pub unsafe extern "system" fn $wide($($value: $kind),*) -> i32 { let $narrow = false; $work }
        #[bridge::export]
        pub unsafe extern "system" fn $ansi($($value: $kind),*) -> i32 { let $narrow = true; $work }
    )* };
}
both! {
    EnumPrintersW EnumPrintersA(flags: u32, name: *const u8, level: u32, buffer: *mut u8, size: u32, needed: *mut u32, count: *mut u32) narrow {
        if needed.is_null() || count.is_null() {
            return fail(NULL_POINTER);
        }
        needed.write(0);
        count.write(0);
        let Some(fields) = fields(level).filter(|_| level < 6) else { return fail(WRONG_LEVEL) };
        // Hier am Rechner, der Standard oder alle ohne Namen eines anderen Rechners
        if flags & 3 == 0 && (flags & 8 == 0 || !name.is_null()) {
            return 1;
        }
        if !describe(fields, narrow, buffer, size, &mut *needed) {
            return fail(TOO_SMALL);
        }
        count.write(1);
        1
    }
    GetPrinterW GetPrinterA(printer: u64, level: u32, buffer: *mut u8, size: u32, needed: *mut u32) narrow {
        if printer != PRINTER {
            return fail(INVALID_HANDLE);
        }
        if needed.is_null() {
            return fail(NULL_POINTER);
        }
        let Some(fields) = fields(level) else { return fail(WRONG_LEVEL) };
        if describe(fields, narrow, buffer, size, &mut *needed) { 1 } else { fail(TOO_SMALL) }
    }
    GetDefaultPrinterW GetDefaultPrinterA(name: *mut u8, size: *mut u32) narrow {
        if size.is_null() {
            return fail(87);
        }
        let (room, needed) = (size.read(), NAME.len() as u32 + 1);
        size.write(needed);
        if name.is_null() || room < needed {
            return fail(TOO_SMALL);
        }
        copy(NAME, name, narrow);
        1
    }
    SetDefaultPrinterW SetDefaultPrinterA(name: *const u8) narrow {
        if name.is_null() || is_ours(name, narrow) { 1 } else { fail(UNKNOWN_PRINTER) }
    }
    OpenPrinterW OpenPrinterA(name: *const u8, handle: *mut u64, _defaults: u64) narrow {
        let found = !handle.is_null() && is_ours(name, narrow);
        if !handle.is_null() {
            handle.write(if found { PRINTER } else { 0 });
        }
        if found { 1 } else { fail(UNKNOWN_PRINTER) }
    }
    DocumentPropertiesW DocumentPropertiesA(_window: u64, printer: u64, name: *const u8, output: *mut u8, input: *const u8, mode: u32) narrow {
        if printer != PRINTER && !is_ours(name, narrow) {
            return fail(INVALID_HANDLE) - 1;
        }
        if mode == 0 {
            return Mode::length(narrow) as i32;
        }
        let mut wish = Mode::DEFAULT;
        if mode & 8 != 0 {
            wish.merge(input, narrow);
        }
        if mode & 2 != 0 && !output.is_null() {
            wish.write(output, narrow);
        }
        1 // Einzustellen gibt es hier nichts, was nicht im Druckfenster steht.
    }
    DeviceCapabilitiesW DeviceCapabilitiesA(name: *const u8, _port: u64, capability: u16, output: *mut u8, mode: *const u8) narrow {
        if !is_ours(name, narrow) {
            return fail(UNKNOWN_PRINTER) - 1;
        }
        let mut wish = Mode::DEFAULT;
        wish.merge(mode, narrow);
        let count = PAPERS.len() as i32;
        let pair = |x: i16, y: i16| i32::from(x) & 0xffff | i32::from(y) << 16;
        let each = |work: &dyn Fn(usize)| if !output.is_null() { (0..PAPERS.len()).for_each(work) };
        match capability {
            1 => Mode::FIELDS as i32,
            2 => {
                each(&|i| output.add(2 * i).cast::<i16>().write_unaligned(PAPERS[i].number));
                count
            }
            3 => {
                each(&|i| output.add(8 * i).cast::<[i32; 2]>().write_unaligned([PAPERS[i].size.0.into(), PAPERS[i].size.1.into()]));
                count
            }
            16 => {
                let room = if narrow { 64 } else { 128 };
                each(&|i| {
                    output.add(room * i).write_bytes(0, room);
                    copy(PAPERS[i].name, output.add(room * i), narrow);
                });
                count
            }
            4 => pair(254, 254),
            5 => pair(8410, 11890),
            // Ein Fach
            6 => {
                if !output.is_null() {
                    output.cast::<i16>().write_unaligned(15);
                }
                1
            }
            12 => {
                if !output.is_null() {
                    output.write_bytes(0, if narrow { 24 } else { 48 });
                    copy("Automatisch", output, narrow);
                }
                1
            }
            13 => {
                if !output.is_null() {
                    output.cast::<[i32; 2]>().write_unaligned([DOTS; 2]);
                }
                1
            }
            8 => Mode::length(narrow) as i32,
            10 => 0x401,
            17 => 90,
            18 | 32 => 1, // ein Exemplar, in Farbe
            7 | 9 | 11 | 14 | 15 | 22 => 0,
            _ => -1,
        }
    }
}
#[bridge::export]
pub extern "system" fn ClosePrinter(printer: u64) -> i32 {
    if printer == PRINTER { 1 } else { fail(INVALID_HANDLE) }
}
