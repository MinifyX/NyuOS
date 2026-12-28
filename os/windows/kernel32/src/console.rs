// SPDX-License-Identifier: GPL-2.0-or-later
//! Konsole. Text ist überall UTF-8.
use crate::*;
use alloc::{format, string::String};
use client::Mutex;
use core::{ptr::null_mut, sync::atomic::{AtomicBool, Ordering::Relaxed}};
use nt::{console::KEEP, offset::*, FILE_DEVICE_CONSOLE};

pub const INPUT: u32 = -10i32 as u32;
pub const OUTPUT: u32 = -11i32 as u32;
const ERRORS: u32 = -12i32 as u32;

fn place(which: u32) -> Option<*mut Word> {
    Some(base::parameters(match which {
        INPUT => PARAMETERS_STDIN,
        OUTPUT => PARAMETERS_STDOUT,
        ERRORS => PARAMETERS_STDERR,
        _ => return None,
    }))
}
#[bridge::export]
pub unsafe extern "system" fn GetStdHandle(which: u32) -> u64 {
    match place(which) {
        Some(place) => client::sign(place.read()),
        None => {
            fail(6);
            INVALID_HANDLE
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetStdHandle(which: u32, handle: u64) -> i32 {
    match place(which) {
        Some(place) => {
            place.write(handle as Word);
            1
        }
        None => fail(6),
    }
}

unsafe fn check(handle: u64) -> bool {
    match file::device(handle) {
        Ok(FILE_DEVICE_CONSOLE) => true,
        _ => {
            fail(6);
            false
        }
    }
}
/// Einstellung, Spalten, Zeilen, Schreibstelle. Mit `mode` wird sie geändert, wenn es das hier gibt.
pub unsafe fn control(handle: u64, mode: u32) -> Option<[u32; 5]> {
    if !check(handle) {
        return None;
    }
    let mut state = [0; 5];
    // Eingabe erkennt man daran, dass man das Handle lesen darf.
    let status = match NyuControlConsole(handle, 0, mode, &mut state) {
        Status::ACCESS_DENIED => NyuControlConsole(handle, 1, mode, &mut state),
        status => status,
    };
    (done(status) != 0).then_some(state)
}
#[bridge::export]
pub unsafe extern "system" fn GetConsoleMode(handle: u64, mode: *mut u32) -> i32 {
    let Some(state) = control(handle, KEEP) else { return 0 };
    mode.write(state[0]);
    1
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleMode(handle: u64, mode: u32) -> i32 {
    if mode == KEEP {
        return fail(ERROR_INVALID_PARAMETER);
    }
    control(handle, mode).is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn WriteConsoleA(handle: u64, buffer: *const u8, length: u32, count: *mut u32,
    _reserved: u64) -> i32 {
    if !check(handle) {
        return 0;
    }
    file::WriteFile(handle, buffer, length, count, null_mut())
}
#[bridge::export]
pub unsafe extern "system" fn WriteConsoleW(handle: u64, buffer: *const u16, length: u32, count: *mut u32,
    _reserved: u64) -> i32 {
    if !check(handle) {
        return 0;
    }
    let text = if length == 0 { &[] } else { core::slice::from_raw_parts(buffer, length as usize) };
    let bytes = narrow(text);
    let written = file::WriteFile(handle, bytes.as_ptr(), bytes.len() as u32, null_mut(), null_mut());
    if !count.is_null() {
        count.write(if written != 0 { length } else { 0 });
    }
    written
}
/// CONSOLE_READCONSOLE_CONTROL
#[repr(C)]
pub struct Control {
    size: u32,
    /// So viele Zeichen stehen schon in der Zeile.
    given: u32,
    /// Diese Steuerzeichen geben sie sofort zurück, je Zeichen ein Bit.
    wake: u32,
    /// Umschalttaste und Ähnliches dabei
    keys: u32,
}
pub const ABORTED: u32 = 995;
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleW(handle: u64, buffer: *mut u16, length: u32, count: *mut u32,
    control: *mut Control) -> i32 {
    if !check(handle) {
        return 0;
    }
    // Was schon in der Zeile steht, hat das Programm selbst angezeigt.
    let (mut given, mut wake) = (Vec::new(), 0);
    if !control.is_null() {
        if (*control).size != 16 || (*control).given > length {
            return fail(ERROR_INVALID_PARAMETER);
        }
        given = narrow(core::slice::from_raw_parts(buffer, (*control).given as usize));
        wake = (*control).wake;
        if given.len() > length as usize {
            return fail(ERROR_INVALID_PARAMETER);
        }
    }
    // Ein Zeichen in UTF-8 wird nie zu mehr Einheiten in UTF-16, es passt also immer.
    let mut bytes = alloc::vec![0; length as usize];
    bytes[..given.len()].copy_from_slice(&given);
    let mut result = [0; 2];
    match NyuReadConsole(handle, &[given.len() as u32, wake], bytes.as_mut_ptr(), length, &mut result) {
        Status::SUCCESS => {}
        // Strg+C
        Status::CANCELLED => {
            count.write(0);
            set_last_error(ABORTED);
            return 1;
        }
        status => return done(status),
    }
    let [used, state] = result;
    if !control.is_null() {
        const SHIFT: u32 = 0x10;
        (*control).keys = if state & 2 != 0 { SHIFT } else { 0 };
    }
    let target = core::slice::from_raw_parts_mut(buffer, length as usize);
    count.write(match length {
        0 => 0,
        _ => text::put(text::utf16(text::from_utf8(&bytes[..used as usize])), target).unwrap_or(0) as u32,
    });
    // Vielleicht ein Kennwort. Der Puffer liegt danach frei im Heap.
    bytes.iter_mut().for_each(|byte| core::ptr::write_volatile(byte, 0));
    1
}
#[bridge::export]
pub unsafe extern "system" fn ReadConsoleA(handle: u64, buffer: *mut u8, length: u32, count: *mut u32,
    _control: u64) -> i32 {
    i32::from(check(handle) && file::ReadFile(handle, buffer, length, count, null_mut()) != 0)
}

pub const UTF8: u32 = 65001;
#[bridge::export]
pub extern "system" fn GetConsoleCP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn GetConsoleOutputCP() -> u32 {
    UTF8
}
#[bridge::export]
pub extern "system" fn SetConsoleCP(page: u32) -> i32 {
    if page == UTF8 { 1 } else { fail(ERROR_INVALID_PARAMETER) }
}
#[bridge::export]
pub extern "system" fn SetConsoleOutputCP(page: u32) -> i32 {
    SetConsoleCP(page)
}
type Handler = unsafe extern "system" fn(u32) -> i32;
/// Wer bei Strg+C gefragt werden will, der Letzte zuerst
static HANDLERS: Mutex<Vec<Handler>> = Mutex::new(Vec::new());
static IGNORED: AtomicBool = AtomicBool::new(false);
static WATCHED: AtomicBool = AtomicBool::new(false);

/// Fragt alle, bis sich einer darum gekümmert hat. Will keiner, endet das Programm.
unsafe fn interrupted(event: u32) {
    if event == 0 && IGNORED.load(Relaxed) {
        return;
    }
    let all: Vec<Handler> = HANDLERS.lock().iter().rev().copied().collect();
    if !all.into_iter().any(|handler| handler(event) != 0) {
        RtlExitUserProcess(Status::CONTROL_C_EXIT);
    }
}
unsafe extern "system" fn watch(mut seen: u32) -> u32 {
    loop {
        let before = seen;
        if NyuWaitBreak(&mut seen, u32::MAX) != Status::SUCCESS {
            return 0;
        }
        if seen != before {
            interrupted(0);
        }
    }
}
/// Meldet Strg+C an `handler`, auf einem eigenen Thread. Ohne `handler` geht es nur darum, es zu übergehen oder nicht.
#[bridge::export]
pub unsafe extern "system" fn SetConsoleCtrlHandler(handler: Option<Handler>, add: i32) -> i32 {
    match (handler, add != 0) {
        (None, on) => IGNORED.store(on, Relaxed),
        (Some(handler), true) => HANDLERS.lock().push(handler),
        (Some(handler), false) => {
            let mut all = HANDLERS.lock();
            let Some(at) = all.iter().rposition(|&other| other as usize == handler as usize) else {
                drop(all);
                return fail(ERROR_INVALID_PARAMETER);
            };
            all.remove(at);
        }
    }
    if add != 0 && !WATCHED.swap(true, Relaxed) {
        // Erst danach gilt: Der Kernel beendet uns dabei nicht mehr.
        let mut seen = 0;
        NyuWaitBreak(&mut seen, 0);
        let thread = process::CreateThread(0, 0, watch as *const () as u64, seen.into(), 0, null_mut());
        if thread == 0 {
            WATCHED.store(false, Relaxed);
            return 0;
        }
        NtClose(thread);
    }
    1
}
/// Löst Strg+C oder Strg+Untbr selbst aus. Das geht nur im eigenen Programm.
#[bridge::export]
pub unsafe extern "system" fn GenerateConsoleCtrlEvent(event: u32, _group: u32) -> i32 {
    if event > 1 {
        return fail(ERROR_INVALID_PARAMETER);
    }
    unsafe extern "system" fn run(event: u32) -> u32 {
        interrupted(event);
        0
    }
    match process::CreateThread(0, 0, run as *const () as u64, event.into(), 0, null_mut()) {
        0 => 0,
        thread => {
            NtClose(thread);
            1
        }
    }
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTitleW(title: *const u16) -> i32 {
    set_title(text::slice(title))
}
unsafe fn set_title(title: &[u16]) -> i32 {
    // Mehr passt ohnehin auf keinen Tab.
    done(NyuSetConsoleTitle(&nt::Text::new(&title[..title.len().min(250)])))
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTitleA(title: *const u8) -> i32 {
    set_title(&wide(title))
}

/// Womit gerade geschrieben wird, nach dem Ende ist alles wie vorher.
static COLORS: core::sync::atomic::AtomicU16 = core::sync::atomic::AtomicU16::new(7);
pub fn colors() -> i16 {
    COLORS.load(Relaxed) as i16
}
#[bridge::export]
pub unsafe extern "system" fn SetConsoleTextAttribute(handle: u64, colors: u16) -> i32 {
    use nt::console::SEQUENCES;
    const REVERSE: u16 = 0x4000;
    const UNDERLINED: u16 = 0x8000;
    let Some(state) = control(handle, KEEP) else { return 0 };
    // Bei Windows ist Bit 0 Blau, in den Steuerfolgen Rot.
    let color = |bits: u16| (bits & 1) << 2 | bits & 2 | bits >> 2 & 1;
    let mut text = String::from("\u{1b}[0");
    if colors & 15 != 7 {
        text += &format!(";{}", color(colors) + if colors & 8 != 0 { 90 } else { 30 });
    }
    if colors >> 4 & 15 != 0 {
        text += &format!(";{}", color(colors >> 4) + if colors & 0x80 != 0 { 100 } else { 40 });
    }
    text += if colors & UNDERLINED != 0 { ";4" } else { "" };
    text += if colors & REVERSE != 0 { ";7m" } else { "m" };
    // Ab hier gelten für dieses Programm die Steuerfolgen, sonst wäre die Farbe gleich wieder weg. Zeichen schreibt es weiter wie bisher.
    if state[0] & SEQUENCES == 0 && control(handle, state[0] | nt::console::USUAL_OUTPUT | SEQUENCES).is_none() {
        return 0;
    }
    COLORS.store(colors, Relaxed);
    file::WriteFile(handle, text.as_ptr(), text.len() as u32, null_mut(), null_mut())
}
/// Die Konsole ist immer ein Fenster, nie der ganze Bildschirm.
#[bridge::export]
pub unsafe extern "system" fn GetConsoleDisplayMode(mode: *mut u32) -> i32 {
    mode.write(0);
    1
}
/// COORD: Spalte in der unteren Hälfte, Zeile in der oberen, beide ab 0
#[bridge::export]
pub unsafe extern "system" fn SetConsoleCursorPosition(handle: u64, place: u32) -> i32 {
    use nt::console::SEQUENCES;
    let Some(state) = control(handle, KEEP) else { return 0 };
    let (column, row) = (place & 0xffff, place >> 16);
    if column >= state[1] || row >= state[2] {
        return fail(ERROR_INVALID_PARAMETER);
    }
    if state[0] & SEQUENCES == 0 && control(handle, state[0] | nt::console::USUAL_OUTPUT | SEQUENCES).is_none() {
        return 0;
    }
    let text = format!("\u{1b}[{};{}H", row + 1, column + 1);
    let done = file::WriteFile(handle, text.as_ptr(), text.len() as u32, null_mut(), null_mut());
    control(handle, state[0]);
    done
}
