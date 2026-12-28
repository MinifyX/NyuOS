// SPDX-License-Identifier: GPL-2.0-or-later
//! Wer gerade ruft. Während eines Aufrufs von außen darf das Objekt im Namen des anderen Programms auftreten, um zu sehen, wer es ist. Der Kernel
//! zeigt ihm dabei nur einen Ausweis (siehe `station::connect`), handeln kann damit niemand.
use super::*;
use alloc::{boxed::Box, collections::BTreeMap};
use com::Table;
use core::ptr::null;

#[bridge::import]
#[link(name = "advapi32", kind = "raw-dylib")]
extern "system" {
    fn ImpersonateNamedPipeClient(pipe: u64) -> i32;
    fn RevertToSelf() -> i32;
    fn OpenThreadToken(thread: u64, access: u32, as_self: i32, token: *mut u64) -> i32;
    fn GetTokenInformation(token: u64, class: u32, data: *mut u8, room: u32, needed: *mut u32) -> i32;
    fn LookupAccountSidW(system: *const u16, sid: *const u8, name: *mut u16, name_room: *mut u32, domain: *mut u16, domain_room: *mut u32, kind: *mut u32) -> i32;
}
#[bridge::import]
#[link(name = "kernel32", kind = "raw-dylib")]
extern "system" {
    fn ExitProcess(code: u32) -> !;
}
const CURRENT_THREAD: u64 = u64::MAX - 1;
const TOKEN_QUERY: u32 = 8;
const TOKEN_USER: u32 = 1;
const NO_CALL: u32 = 0x8001_0117; // RPC_E_CALL_COMPLETE
struct Call {
    pipe: u64,
    acting: bool,
    /// Wie der Aufrufer heißt, sobald jemand danach gefragt hat. Gilt bis zum Ende des Aufrufs.
    name: Option<Box<[u16]>>,
}
/// Was in welchem Thread gerade läuft. Wartet einer auf ein anderes Programm, kann es auch mehreres sein, das letzte zählt.
static CALLS: Mutex<BTreeMap<u32, Vec<Call>>> = Mutex::new(BTreeMap::new());

fn with_last<T>(work: impl FnOnce(&mut Call) -> T) -> Option<T> {
    CALLS.lock().get_mut(&unsafe { GetCurrentThreadId() }).and_then(|calls| calls.last_mut()).map(work)
}
/// Führt einen Auftrag aus, der über diese Leitung kam. Danach handelt der Thread wieder so wie davor.
pub unsafe fn within<T>(pipe: u64, work: impl FnOnce() -> T) -> T {
    let thread = GetCurrentThreadId();
    let outer = with_last(|call| Some(call.pipe).filter(|_| call.acting)).flatten();
    if outer.is_some() {
        RevertToSelf();
    }
    CALLS.lock().entry(thread).or_default().push(Call { pipe, acting: false, name: None });
    let result = work();
    let acting = {
        let mut calls = CALLS.lock();
        let own = calls.get_mut(&thread).and_then(Vec::pop);
        if calls.get(&thread).is_some_and(Vec::is_empty) {
            calls.remove(&thread);
        }
        own.is_some_and(|call| call.acting)
    };
    if acting {
        RevertToSelf();
    }
    if let Some(outer) = outer {
        // Der äußere Aufruf glaubt, noch im fremden Namen zu handeln. Mit dem eigenen dürfte er mehr, also lieber gar nicht weiter.
        if ImpersonateNamedPipeClient(outer) == 0 {
            ExitProcess(0xc000_010d);
        }
    }
    result
}
/// Kommt der laufende Aufruf aus einem anderen Programm?
pub fn is_called() -> bool {
    with_last(|_| ()).is_some()
}
pub unsafe fn impersonate() -> u32 {
    let Some(pipe) = with_last(|call| call.pipe) else { return NO_CALL };
    if ImpersonateNamedPipeClient(pipe) == 0 {
        return 0x8007_0000 | client::last_error() & 0xffff;
    }
    with_last(|call| call.acting = true);
    com::OK
}
pub unsafe fn revert() -> u32 {
    match with_last(|call| core::mem::replace(&mut call.acting, false)) {
        None => NO_CALL,
        Some(false) => com::OK,
        Some(true) if RevertToSelf() != 0 => com::OK,
        Some(true) => com::FAILED,
    }
}
/// `Rechner\Name` dessen, der ruft
unsafe fn name() -> Option<*const u16> {
    if let Some(known) = with_last(|call| call.name.as_ref().map(|name| name.as_ptr()))? {
        return Some(known);
    }
    let acting = with_last(|call| call.acting)?;
    if impersonate() != com::OK {
        return None;
    }
    let mut token = 0;
    let open = OpenThreadToken(CURRENT_THREAD, TOKEN_QUERY, 1, &mut token) != 0;
    if !acting {
        revert();
    }
    if !open {
        return None;
    }
    // TOKEN_USER: Zeiger auf die Kennung, Merkmale, dahinter die Kennung selbst
    let mut user = [0u64; 16];
    let known = GetTokenInformation(token, TOKEN_USER, user.as_mut_ptr().cast(), size_of_val(&user) as u32, &mut 0) != 0;
    CloseHandle(token);
    let (mut own, mut domain, mut sizes) = ([0u16; 257], [0u16; 257], [257u32; 2]);
    let [own_size, domain_size] = &mut sizes;
    if !known || LookupAccountSidW(null(), user.as_ptr().cast::<*const u8>().read(), own.as_mut_ptr(), own_size, domain.as_mut_ptr(), domain_size, &mut 0) == 0 {
        return None;
    }
    let text = |text: &[u16]| text.split(|&c| c == 0).next().unwrap_or(&[]).to_vec();
    let whole: Box<[u16]> = [text(&domain), alloc::vec![92], text(&own), alloc::vec![0]].concat().into();
    let place = whole.as_ptr();
    with_last(|call| call.name = Some(whole))?;
    Some(place)
}

/// Dasselbe als Objekt (`IServerSecurity`). Es hat keinen eigenen Zustand, es fragt immer nach dem laufenden Aufruf.
struct Security(#[allow(dead_code)] &'static Table<7>);
static SECURITY: Security = Security(&Table([security_query as *const (), security_count as *const (), security_count as *const (), security_ask as *const (),
    security_act as *const (), security_back as *const (), security_acts as *const ()]));
pub unsafe fn context(kind: *const Guid, result: *mut u64) -> u32 {
    com::query(&raw const SECURITY as u64, kind, result)
}
#[bridge::callback]
unsafe extern "system" fn security_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [com::guid(0, 0, 0, SYSTEM), com::guid(0x13e, 0, 0, SYSTEM)].contains(&*kind);
    result.write(if known { this } else { 0 });
    if known { com::OK } else { com::NO_INTERFACE }
}
#[bridge::callback]
extern "system" fn security_count(_this: u64) -> u32 {
    1
}
/// Alles bleibt auf diesem Rechner: Der Kernel kennt den Aufrufer (10 und 6 wie bei Windows), und der weist sich nur aus.
#[bridge::callback]
unsafe extern "system" fn security_ask(_this: u64, login: *mut u32, rights: *mut u32, server: *mut nt::Word, level: *mut u32, acting: *mut u32, who: *mut nt::Word,
    able: *mut u32) -> u32 {
    if !is_called() {
        return NO_CALL;
    }
    for (place, value) in [(login, 10), (rights, 0), (level, 6), (acting, 1), (able, 0)] {
        if !place.is_null() {
            place.write(value);
        }
    }
    if !server.is_null() {
        server.write(0);
    }
    if !who.is_null() {
        who.write(0);
        let Some(name) = name() else { return com::FAILED };
        who.write(name as nt::Word);
    }
    com::OK
}
#[bridge::callback]
unsafe extern "system" fn security_act(_this: u64) -> u32 {
    impersonate()
}
#[bridge::callback]
unsafe extern "system" fn security_back(_this: u64) -> u32 {
    revert()
}
#[bridge::callback]
extern "system" fn security_acts(_this: u64) -> u32 {
    with_last(|call| call.acting).unwrap_or(false).into()
}
