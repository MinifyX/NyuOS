// SPDX-License-Identifier: GPL-2.0-or-later
//! Funktionen, die Nachrichten eines Threads vor allen anderen sehen (`SetWindowsHookEx`)
//!
//! Das geht nur im eigenen Programm. Bei anderen mitzulesen, was dort ankommt oder getippt wird, geht nicht.
use crate::{message::*, *};
use core::sync::atomic::{AtomicU32, Ordering::*};

type Work = unsafe extern "system" fn(code: i32, first: nt::Word, second: nt::SignedWord) -> nt::SignedWord;
#[derive(Clone, Copy)]
struct Hook {
    handle: u64,
    kind: i32,
    thread: u32,
    work: Work,
}
struct Hooks {
    list: Vec<Hook>,
    last: u64,
    /// Welche gerade laufen, `CallNextHookEx` macht dahinter weiter.
    running: Vec<(u32, Hook)>,
}
static HOOKS: Mutex<Hooks> = Mutex::new(Hooks { list: Vec::new(), last: 0x4_0000, running: Vec::new() });
/// Ohne Hooks soll keine Nachricht darauf warten müssen.
static COUNT: AtomicU32 = AtomicU32::new(0);

const KEYBOARD: i32 = 2;
const GET_MESSAGE: i32 = 3;
const BEFORE: i32 = 4;
const MOUSE: i32 = 7;
const AFTER: i32 = 12;

#[bridge::export]
pub extern "system" fn SetWindowsHookExW(kind: i32, work: Option<Work>, _module: u64, thread: u32) -> u64 {
    const NOT_SUPPORTED: u32 = 50;
    const BAD_THREAD: u32 = 1444;
    let Some(work) = work else { return fail(1427) as u64 };
    if thread == 0 || !matches!(kind, KEYBOARD | GET_MESSAGE | BEFORE | MOUSE | AFTER) {
        return fail(NOT_SUPPORTED) as u64;
    }
    if thread != crate::thread() && !state().windows.values().any(|window| window.thread == thread) {
        return fail(BAD_THREAD) as u64;
    }
    let mut hooks = HOOKS.lock();
    hooks.last += 16;
    let handle = hooks.last;
    hooks.list.push(Hook { handle, kind, thread, work });
    COUNT.fetch_add(1, Relaxed);
    handle
}
#[bridge::export]
pub extern "system" fn SetWindowsHookExA(kind: i32, work: Option<Work>, module: u64, thread: u32) -> u64 {
    SetWindowsHookExW(kind, work, module, thread)
}
#[bridge::export]
pub extern "system" fn UnhookWindowsHookEx(handle: u64) -> i32 {
    let mut hooks = HOOKS.lock();
    let Some(at) = hooks.list.iter().position(|hook| hook.handle == handle) else { return fail(1404) };
    hooks.list.remove(at);
    COUNT.fetch_sub(1, Relaxed);
    1
}
/// Ruft den neuesten Hook dieser Art auf, der älter als `before` ist.
unsafe fn run(kind: i32, before: u64, code: i32, first: u64, second: i64) -> i64 {
    let thread = crate::thread();
    let hook = {
        let mut hooks = HOOKS.lock();
        let found = hooks.list.iter().rev().find(|hook| (hook.kind, hook.thread) == (kind, thread) && hook.handle < before).copied();
        let Some(hook) = found else { return 0 };
        hooks.running.push((thread, hook));
        hook
    };
    let result = (hook.work)(code, first as nt::Word, second as nt::SignedWord);
    let mut hooks = HOOKS.lock();
    if let Some(at) = hooks.running.iter().rposition(|(owner, _)| *owner == thread) {
        hooks.running.remove(at);
    }
    i64::from(result)
}
#[bridge::export]
pub unsafe extern "system" fn CallNextHookEx(_hook: u64, code: i32, first: u64, second: i64) -> i64 {
    let thread = crate::thread();
    let now = HOOKS.lock().running.iter().rev().find(|(owner, _)| *owner == thread).map(|(_, hook)| *hook);
    now.map_or(0, |hook| run(hook.kind, hook.handle, code, first, second))
}

/// Umgibt den Aufruf einer Fensterfunktion.
pub unsafe fn around(window: u64, message: u32, first: u64, second: i64, work: impl FnOnce() -> i64) -> i64 {
    if COUNT.load(Relaxed) == 0 {
        return work();
    }
    // CWPSTRUCT und CWPRETSTRUCT, beide rückwärts
    let call = [second as u64, first, message.into(), window];
    run(BEFORE, u64::MAX, 0, 0, call.as_ptr() as i64);
    let result = work();
    let done = [result as u64, second as u64, first, message.into(), window];
    run(AFTER, u64::MAX, 0, 0, done.as_ptr() as i64);
    result
}
/// MOUSEHOOKSTRUCT
#[repr(C)]
struct Mouse {
    place: Point,
    window: nt::Word,
    part: u32,
    extra: nt::Word,
}
/// Zeigt eine Nachricht aus der Warteschlange her. `false`: Jemand hat sie verschluckt.
pub unsafe fn show(message: &mut Message, remove: bool) -> bool {
    if COUNT.load(Relaxed) == 0 {
        return true;
    }
    let code = if remove { 0 } else { 3 };
    let swallowed = match message.message {
        0x100 | 0x101 | 0x104 | 0x105 => run(KEYBOARD, u64::MAX, code, client::sign(message.first), i64::from(message.second)),
        0x200..=0x20e | 0xa0..=0xa9 => {
            let part = if message.message >= 0x200 { 1 } else { message.first as u32 };
            let mouse = Mouse { place: message.place, window: message.window, part, extra: 0 };
            run(MOUSE, u64::MAX, code, message.message.into(), &raw const mouse as i64)
        }
        _ => 0,
    };
    if swallowed != 0 {
        return false;
    }
    run(GET_MESSAGE, u64::MAX, 0, remove.into(), message as *mut Message as i64);
    true
}
