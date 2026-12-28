// SPDX-License-Identifier: GPL-2.0-or-later
//! Benachrichtigung über Ereignisse oder Fensternachrichten
use crate::{socket::{info, set_non_blocking}, *};
use alloc::collections::BTreeMap;
use client::{kernel32::{GetProcAddress, LoadLibraryW}, ntdll::*, Mutex};
use core::ptr::null;
use nt::{net::*, CURRENT_PROCESS};

/// Ereignisse von Winsock, die es hier nie gibt: Dringendes, Dienstgüte, geänderte Wege. Wer sie nur mit anwählt, verpasst nichts.
const NEVER: u32 = 0x3c4;

type Post = unsafe extern "system" fn(nt::Word, u32, nt::Word, nt::SignedWord) -> i32;
#[derive(Clone, Copy)]
enum Target {
    Event(u64),
    Window(u64, u32),
}
struct Watched {
    all: BTreeMap<u64, (Target, u32)>,
    /// Ereignis und Funktion des Threads, der Nachrichten schickt. Er entsteht erst, wenn ein Programm ihn braucht.
    poster: Option<(u64, Post)>,
}
static WATCHED: Mutex<Watched> = Mutex::new(Watched { all: BTreeMap::new(), poster: None });

pub fn watches(s: u64) -> bool {
    WATCHED.lock().all.contains_key(&s)
}
pub fn forget(s: u64) {
    WATCHED.lock().all.remove(&s);
}
/// Ein angenommener Anschluss meldet sich wie der, an dem er ankam.
pub fn inherit(from: u64, new: u64) {
    let target = WATCHED.lock().all.get(&from).copied();
    if let Some((target, mask)) = target {
        let _ = set(new, target, mask);
    }
}
fn set(s: u64, target: Target, mask: u32) -> Result<()> {
    info(s)?;
    let mask = mask & !NEVER;
    if mask & !EVENT_ALL != 0 {
        return Err(INVALID);
    }
    if mask == 0 {
        forget(s);
        return check(unsafe { NyuWatchSocket(s, 0, 0) });
    }
    let event = match target {
        Target::Event(event) => event,
        Target::Window(..) => poster()?,
    };
    // Unter der Sperre, damit zwei Threads nicht verschiedene Ziele eintragen und anmelden. Der Kernel wartet hier nie.
    let mut watched = WATCHED.lock();
    let old = watched.all.insert(s, (target, mask));
    let result = check(unsafe { NyuWatchSocket(s, event, mask) });
    if result.is_ok() {
        set_non_blocking(s, true);
        return Ok(());
    }
    match old {
        Some(old) => drop(watched.all.insert(s, old)),
        None => drop(watched.all.remove(&s)),
    }
    // Der Anschluss stimmt, also war es das Ereignis.
    result.map_err(|error| if error == NOT_A_SOCKET { INVALID } else { error })
}
/// Ereignis für den Thread, der Nachrichten schickt. Geladen wird ohne Sperre: Wer selbst gerade eine Bibliothek lädt, darf
/// dabei ruhig Anschlüsse schließen.
fn poster() -> Result<u64> {
    if let Some((event, _)) = WATCHED.lock().poster {
        return Ok(event);
    }
    unsafe {
        // Nur wer Fenster hat, braucht `user32`, und der hat sie schon geladen.
        let name: Vec<u16> = "user32.dll\0".encode_utf16().collect();
        let post = GetProcAddress(LoadLibraryW(name.as_ptr()), c"PostMessageW".as_ptr().cast());
        if post == 0 {
            return Err(NOT_SUPPORTED);
        }
        let (mut event, mut thread) = (0, 0);
        check(NtCreateEvent(&mut event, nt::access::EVENT_ALL, 0, 1, 0))?;
        let mut watched = WATCHED.lock();
        if let Some((first, _)) = watched.poster {
            NtClose(event); // Ein anderer war schneller.
            return Ok(first);
        }
        let created = check(NtCreateThreadEx(&mut thread, nt::access::THREAD_ALL, 0, CURRENT_PROCESS, deliver, event, 0, 0, 0, 0, 0));
        if created.is_err() {
            NtClose(event);
        }
        created?;
        NtClose(thread);
        watched.poster = Some((event, core::mem::transmute::<usize, Post>(post as usize)));
        Ok(event)
    }
}
extern "system" fn deliver(event: nt::Word) -> ! {
    let event = client::sign(event);
    loop {
        unsafe { NtWaitForSingleObject(event, 0, null()) };
        let all: Vec<u64> = WATCHED.lock().all.keys().copied().collect();
        for s in all {
            // Nachsehen und abholen in einem: Inzwischen kann das Programm ein anderes Ziel gewählt haben.
            let (window, message, post, happened) = {
                let watched = WATCHED.lock();
                let (Some(&(Target::Window(window, message), _)), Some((_, post))) = (watched.all.get(&s), watched.poster) else { continue };
                let mut happened = [0; 2];
                if unsafe { NyuReadSocketEvents(s, 0, &mut happened) } != Status::SUCCESS {
                    continue;
                }
                (window, message, post, happened)
            };
            for bit in [EVENT_CONNECT, EVENT_ACCEPT, EVENT_WRITE, EVENT_READ, EVENT_CLOSE] {
                if happened[0] & bit != 0 {
                    unsafe { post(window as nt::Word, message, s as nt::Word, (bit | error_for(bit, happened[1]) << 16) as nt::SignedWord) };
                }
            }
        }
    }
}
fn error_for(event: u32, status: u32) -> u32 {
    if status != 0 && event & (EVENT_CONNECT | EVENT_CLOSE) != 0 { error_of(Status(status)) } else { 0 }
}

#[bridge::export]
pub extern "system" fn WSAAsyncSelect(s: u64, window: u64, message: u32, events: u32) -> i32 {
    if window == 0 {
        return answer(Err(INVALID));
    }
    answer(set(s, Target::Window(window, message), events))
}
#[bridge::export]
pub extern "system" fn WSAEventSelect(s: u64, event: u64, events: u32) -> i32 {
    if event == 0 && events != 0 {
        return answer(Err(INVALID));
    }
    answer(set(s, Target::Event(event), events))
}
/// WSANETWORKEVENTS: eingetretene Ereignisse, dann je Ereignis ein Fehler
#[bridge::export]
pub unsafe extern "system" fn WSAEnumNetworkEvents(s: u64, event: u64, target: *mut [i32; 11]) -> i32 {
    if target.is_null() {
        return answer(Err(FAULT));
    }
    let mut happened = [0; 2];
    let result = info(s).and_then(|_| match watches(s) {
        true => check(NyuReadSocketEvents(s, event, &mut happened)),
        false => Ok(()), // Nichts angewählt, also auch nichts geschehen
    });
    if result.is_ok() {
        let mut out = [0; 11];
        out[0] = happened[0] as i32;
        for bit in 0..10 {
            if happened[0] & 1 << bit != 0 {
                out[1 + bit] = error_for(1 << bit, happened[1]) as i32;
            }
        }
        target.write(out);
    }
    answer(result)
}

fn yes(status: Status) -> i32 {
    match check(status) {
        Ok(()) => 1,
        Err(_) => {
            set_last_error(6);
            0
        }
    }
}
#[bridge::export]
pub extern "system" fn WSACreateEvent() -> u64 {
    let mut event = 0;
    let created = check(unsafe { NtCreateEvent(&mut event, nt::access::EVENT_ALL, 0, 0, 0) });
    created.map_or_else(|error| { set_last_error(error); 0 }, |()| event)
}
#[bridge::export]
pub extern "system" fn WSACloseEvent(event: u64) -> i32 {
    yes(unsafe { NtClose(event) })
}
#[bridge::export]
pub extern "system" fn WSASetEvent(event: u64) -> i32 {
    yes(unsafe { NtSetEvent(event, core::ptr::null_mut()) })
}
#[bridge::export]
pub extern "system" fn WSAResetEvent(event: u64) -> i32 {
    yes(unsafe { NtResetEvent(event, core::ptr::null_mut()) })
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn WaitForMultipleObjectsEx(count: u32, handles: *const nt::Word, all: i32, milliseconds: u32, alertable: i32) -> u32;
}
#[bridge::export]
pub unsafe extern "system" fn WSAWaitForMultipleEvents(count: u32, events: *const nt::Word, all: i32, time: u32, alertable: i32) -> u32 {
    WaitForMultipleObjectsEx(count, events, all, time, alertable)
}
