// SPDX-License-Identifier: GPL-2.0-or-later
//! Ein Objekt aus einem Thread, der allein für seine Objekte da ist, darf nur dort laufen. Aufrufe von außen kommen deshalb als Nachricht an ein
//! verstecktes Fenster dieses Threads. Wartet er selbst auf ein anderes Programm, nimmt er sie trotzdem an, sonst warteten beide ewig aufeinander.
use super::*;
use crate::drag::Message;
use alloc::{boxed::Box, collections::BTreeMap};
use nt::Word;

#[repr(C)]
struct Class {
    size: u32,
    style: u32,
    proc: Word,
    extra: [i32; 2],
    instance: Word,
    icon: Word,
    cursor: Word,
    background: Word,
    menu: Word,
    name: *const u16,
    small_icon: Word,
}
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    fn RegisterClassExW(class: *const Class) -> u16;
    fn CreateWindowExW(ex_style: u32, class: *const u16, text: *const u16, style: u32, x: i32, y: i32, width: i32, height: i32, parent: u64, menu: u64,
        instance: u64, parameter: u64) -> u64;
    fn DestroyWindow(window: u64) -> i32;
    fn PostMessageW(window: u64, message: u32, first: u64, second: i64) -> i32;
    fn PeekMessageW(target: *mut Message, window: u64, from: u32, to: u32, flags: u32) -> i32;
    fn DispatchMessageW(message: *const Message) -> i64;
    fn DefWindowProcW(window: u64, message: u32, first: u64, second: i64) -> i64;
    fn MsgWaitForMultipleObjectsEx(count: u32, handles: *const Word, milliseconds: u32, wake: u32, flags: u32) -> u32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn OpenThread(access: u32, inherit: i32, id: u32) -> u64;
    fn GetTickCount64() -> nt::Full;
    fn WaitForMultipleObjects(count: u32, handles: *const Word, all: i32, milliseconds: u32) -> u32;
}
const DO: u32 = 0x400;
const FOREVER: u32 = u32::MAX;

struct Task<'a> {
    work: &'a mut dyn FnMut(),
    done: u64,
}
static WINDOWS: Mutex<BTreeMap<u32, u64>> = Mutex::new(BTreeMap::new());

#[bridge::callback]
unsafe extern "system" fn arrive(window: u64, message: u32, first: u64, second: i64) -> i64 {
    if message != DO || first == 0 {
        return DefWindowProcW(window, message, first, second);
    }
    let task = first as *mut Task;
    ((*task).work)();
    // Danach gibt es den Auftrag nicht mehr.
    SetEvent((*task).done);
    0
}
/// Richtet den laufenden Thread darauf ein, Aufrufe anzunehmen.
pub unsafe fn settle(home: Option<Home>) {
    let Some(Home::Single(thread)) = home else { return };
    if thread != GetCurrentThreadId() || WINDOWS.lock().contains_key(&thread) {
        return;
    }
    let name = zero("NyuComRaum");
    let class = Class { size: size_of::<Class>() as u32, style: 0, proc: arrive as *const () as Word, extra: [0; 2], instance: 0, icon: 0, cursor: 0,
        background: 0, menu: 0, name: name.as_ptr(), small_icon: 0 };
    RegisterClassExW(&class);
    const ONLY_MESSAGES: u64 = -3i64 as u64;
    let window = CreateWindowExW(0, name.as_ptr(), core::ptr::null(), 0, 0, 0, 0, 0, ONLY_MESSAGES, 0, 0, 0);
    if window != 0 {
        WINDOWS.lock().insert(thread, window);
    }
}
pub unsafe fn leave(home: Home) {
    let Home::Single(thread) = home else { return };
    // Danach schickt niemand mehr etwas, und was schon da ist, wird noch erledigt.
    let window = WINDOWS.lock().remove(&thread);
    if let Some(window) = window {
        take(window);
        DestroyWindow(window);
    }
}
/// Wartet auf Handles. Aufrufe aus anderen Threads kommen solange an, mit `WINDOWS_TOO` auch alle übrigen Nachrichten.
#[bridge::export]
pub unsafe extern "system" fn CoWaitForMultipleHandles(flags: u32, milliseconds: u32, count: u32, handles: *const Word, which: *mut u32) -> u32 {
    const ALL: u32 = 1;
    const WINDOWS_TOO: u32 = 16;
    const QUIT: u32 = 0x12;
    const TIMEOUT: u32 = 258;
    if handles.is_null() || which.is_null() {
        return 0x8007_0057; // E_INVALIDARG
    }
    if count == 0 {
        which.write(0);
        return 0x8001_0120; // RPC_E_NO_SYNC
    }
    let window = WINDOWS.lock().get(&GetCurrentThreadId()).copied();
    let start = GetTickCount64();
    let left = || if milliseconds == FOREVER { FOREVER } else { u64::from(milliseconds).saturating_sub(GetTickCount64() - start) as u32 };
    let result = match window {
        Some(window) if flags & ALL == 0 => loop {
            let first = MsgWaitForMultipleObjectsEx(count, handles, left(), 0x4ff, 4);
            if first != count {
                break first;
            }
            take(window);
            let mut message: Message = core::mem::zeroed();
            // Das Ende des Programms muss dessen eigene Schleife sehen.
            while flags & WINDOWS_TOO != 0 && PeekMessageW(&mut message, 0, 0, 0, 0) != 0 && message.message != QUIT {
                if PeekMessageW(&mut message, 0, 0, 0, 1) != 0 {
                    DispatchMessageW(&message);
                }
            }
            // Was liegen bleibt, weckt sonst sofort wieder.
            let second = WaitForMultipleObjects(count, handles, 0, left().min(5));
            if second != TIMEOUT || left() == 0 {
                break second;
            }
        },
        _ => WaitForMultipleObjects(count, handles, (flags & ALL) as i32, milliseconds),
    };
    match result {
        TIMEOUT => 0x8001_0115, // RPC_S_CALLPENDING
        u32::MAX => 0x8007_0000 | client::last_error(),
        first => {
            which.write(first);
            0
        }
    }
}
unsafe fn take(window: u64) {
    let mut message = core::mem::zeroed();
    while PeekMessageW(&mut message, window, DO, DO, 1) != 0 {
        DispatchMessageW(&message);
    }
}
/// Erledigt etwas dort, wo das Objekt zu Hause ist. `false`: Diesen Thread gibt es nicht mehr.
pub unsafe fn run_at(home: Home, work: &mut dyn FnMut()) -> bool {
    let thread = match home {
        Home::Single(thread) if thread != GetCurrentThreadId() => thread,
        _ => {
            work();
            return true;
        }
    };
    const SYNCHRONIZE: u32 = 0x10_0000;
    let (done, alive) = (CreateEventW(0, 1, 0, core::ptr::null()), OpenThread(SYNCHRONIZE, 0, thread));
    let mut task = Task { work, done };
    let mut good = false;
    if done != 0 && alive != 0 {
        let sent = {
            let windows = WINDOWS.lock();
            windows.get(&thread).is_some_and(|&window| PostMessageW(window, DO, &raw mut task as u64, 0) != 0)
        };
        good = sent && WaitForMultipleObjects(2, [done as Word, alive as Word].as_ptr(), 0, FOREVER) == 0;
    }
    [done, alive].into_iter().filter(|&handle| handle != 0).for_each(|handle| _ = CloseHandle(handle));
    good
}
/// Wartet auf etwas, das dauern kann, ohne dabei die Objekte dieses Threads zu blockieren.
pub unsafe fn without_blocking<T: 'static>(work: impl FnOnce() -> Result<T, u32> + 'static) -> Result<T, u32> {
    let window = WINDOWS.lock().get(&GetCurrentThreadId()).copied();
    let Some(window) = window else { return work() };
    let done = CreateEventW(0, 1, 0, core::ptr::null());
    if done == 0 {
        return Err(com::NO_MEMORY);
    }
    let place = Box::into_raw(Box::new(None));
    let started = spawn(move || {
        place.write(Some(work()));
        SetEvent(done);
    });
    if started {
        while MsgWaitForMultipleObjectsEx(1, [done as Word].as_ptr(), FOREVER, 0x4ff, 4) != 0 {
            take(window);
        }
    }
    CloseHandle(done);
    Box::from_raw(place).unwrap_or(Err(com::NO_MEMORY))
}
