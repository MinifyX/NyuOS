// SPDX-License-Identifier: GPL-2.0-or-later
//! Fragen stellen, Tasten einzeln lesen, Ausgabe des Servers zeigen
use crate::sys;
use alloc::{string::String, vec, vec::Vec};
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
    fn GetConsoleScreenBufferInfo(handle: u64, info: *mut [i16; 11]) -> i32;
    fn SetConsoleCtrlHandler(handler: unsafe extern "system" fn(u32) -> i32, add: i32) -> i32;
    fn CreateEventW(security: u64, manual: i32, set: i32, name: *const u16) -> u64;
    fn SetEvent(event: u64) -> i32;
    fn WaitForSingleObject(handle: u64, milliseconds: u32) -> u32;
    fn CreateThread(security: u64, stack: u64, entry: unsafe extern "system" fn(u64) -> u32, argument: u64, flags: u32, id: *mut u32) -> u64;
}
const PROCESSED: u32 = 1;
const LINES: u32 = 2;
const ECHO: u32 = 4;
/// Pfeile und andere Tasten kommen als Steuerfolgen.
const KEYS_AS_TEXT: u32 = 0x200;
/// Steuerzeichen, Umbruch, Steuerfolgen, und ein Zeilenvorschub geht nur nach unten.
const TERMINAL: u32 = 1 | 2 | 4 | 8;

/// So war die Konsole vorher eingestellt.
static BEFORE: Mutex<Vec<(u64, u32)>> = Mutex::new(Vec::new());
fn change(handle: u64, mode: impl FnOnce(u32) -> u32) -> bool {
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
fn show(handle: u64, text: &str) -> bool {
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

/// Spalten und Zeilen
pub fn size() -> Option<(u32, u32)> {
    let mut info = [0; 11];
    let known = [1, 2].into_iter().any(|channel| unsafe { GetConsoleScreenBufferInfo(sys::standard(channel), &mut info) } != 0);
    let span = |from: i16, to: i16| (i32::from(to) - i32::from(from) + 1).clamp(1, 1000) as u32;
    known.then(|| (span(info[5], info[7]), span(info[6], info[8])))
}
/// Ab jetzt geht jede Taste an den Server, auch Strg+C, und die Konsole versteht Steuerfolgen. Falsch: Die versteht sie nicht.
pub fn raw() -> bool {
    change(sys::standard(0), |_| KEYS_AS_TEXT);
    !sys::is_console(sys::standard(1)) || change(sys::standard(1), |_| TERMINAL)
}
/// Schreibt Ausgabe des Servers. Ein Zeichen kann auf zwei Pakete verteilt sein, der Anfang wartet dann.
pub struct Output {
    handle: u64,
    console: bool,
    rest: Vec<u8>,
}
impl Output {
    pub fn new(channel: usize) -> Self {
        let handle = sys::standard(channel);
        Output { handle, console: sys::is_console(handle), rest: Vec::new() }
    }
    pub fn write(&mut self, bytes: &[u8]) -> bool {
        if !self.console {
            return sys::write_all(self.handle, bytes);
        }
        self.rest.extend_from_slice(bytes);
        let whole = match core::str::from_utf8(&self.rest) {
            Err(error) if error.error_len().is_none() => error.valid_up_to(),
            _ => match self.rest.utf8_chunks().last() {
                // Weiter vorn war etwas falsch, hinten kann trotzdem ein Anfang stehen.
                Some(last) if last.invalid().len() < 4 && core::str::from_utf8(last.invalid()).is_err_and(|error| error.error_len().is_none()) =>
                    self.rest.len() - last.invalid().len(),
                _ => self.rest.len(),
            },
        };
        let text = String::from_utf8_lossy(&self.rest[..whole]).into_owned();
        self.rest.drain(..whole);
        show(self.handle, &text)
    }
}

/// Was getippt wurde oder aus einer Datei kommt. Ein eigener Thread liest es, sonst müsste der Server darauf warten.
pub struct Input {
    pub bytes: Vec<u8>,
    pub is_over: bool,
}
static INPUT: Mutex<Input> = Mutex::new(Input { bytes: Vec::new(), is_over: false });
static EVENTS: Mutex<[u64; 2]> = Mutex::new([0; 2]);
const ENOUGH: usize = 1 << 17;

/// Beginnt zu lesen. Das Ereignis meldet, dass etwas da ist.
pub fn listen() -> u64 {
    let events = unsafe { [CreateEventW(0, 0, 0, null()), CreateEventW(0, 0, 0, null())] };
    *EVENTS.lock() = events;
    unsafe { sys::close(CreateThread(0, 0, reader, 0, 0, null_mut())) };
    events[0]
}
/// Holt höchstens so viel. Danach darf der andere Thread weiterlesen.
pub fn take(most: usize) -> (Vec<u8>, bool) {
    let mut input = INPUT.lock();
    let count = most.min(input.bytes.len());
    let bytes = input.bytes.drain(..count).collect();
    let [ready, free] = *EVENTS.lock();
    unsafe {
        SetEvent(free);
        if !input.bytes.is_empty() || input.is_over {
            SetEvent(ready);
        }
    }
    (bytes, input.is_over && input.bytes.is_empty())
}
unsafe extern "system" fn reader(_: u64) -> u32 {
    let handle = sys::standard(0);
    let mut mode = 0;
    let console = GetConsoleMode(handle, &mut mode) != 0;
    let [ready, free] = *EVENTS.lock();
    let (mut units, mut start, mut bytes) = (vec![0u16; 4096], 0, vec![0u8; 32768]);
    loop {
        let mut text = Vec::new();
        if console {
            let mut used = 0;
            let done = ReadConsoleW(handle, units.as_mut_ptr().add(start), (units.len() - start) as u32, &mut used, null_mut()) != 0;
            // Strg+Z am Anfang einer Zeile ist das Ende.
            if done && !(mode & LINES != 0 && (used == 0 || units[0] == 26)) {
                let mut count = start + used as usize;
                // Die Hälfte eines Zeichens wartet auf die andere.
                let half = count > 0 && matches!(units[count - 1], 0xd800..0xdc00);
                count -= usize::from(half);
                text = String::from_utf16_lossy(&units[..count]).into_bytes();
                units[0] = units[count.min(4095)];
                start = usize::from(half);
                if mode & LINES != 0 {
                    text.retain(|&byte| byte != b'\r');
                } else if text.is_empty() {
                    continue;
                }
            }
        } else {
            let used = sys::read(handle, &mut bytes);
            text.extend_from_slice(&bytes[..used]);
        }
        let is_over = text.is_empty();
        let mut input = INPUT.lock();
        input.bytes.append(&mut text);
        input.is_over = is_over;
        let mut count = input.bytes.len();
        drop(input);
        SetEvent(ready);
        if is_over {
            return 0;
        }
        while count > ENOUGH {
            WaitForSingleObject(free, u32::MAX);
            count = INPUT.lock().bytes.len();
        }
    }
}
