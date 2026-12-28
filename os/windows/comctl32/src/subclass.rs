// SPDX-License-Identifier: GPL-2.0-or-later
//! Mehrere Funktionen hintereinander vor die eigentliche Fensterfunktion schalten. Die neueste kommt zuerst dran.
use alloc::{collections::BTreeMap, vec::Vec};
use client::{kernel32::GetCurrentThreadId, Mutex};
use gui::*;

type Work = unsafe extern "system" fn(window: nt::Word, message: u32, first: nt::Word, second: nt::SignedWord, id: nt::Word, data: nt::Word) -> nt::SignedWord;
struct Entry {
    work: Work,
    id: u64,
    data: u64,
}
struct Chain {
    /// Fensterfunktion von vorher
    original: i64,
    entries: Vec<Entry>,
}
struct State {
    chains: BTreeMap<u64, Chain>,
    /// Laufende Aufrufe: Thread, Fenster und wie viele Einträge noch davor stehen
    running: Vec<(u32, u64, usize)>,
}
static STATE: Mutex<State> = Mutex::new(State { chains: BTreeMap::new(), running: Vec::new() });
const PROC: i32 = -4;
const LAST_MESSAGE: u32 = 0x82; // WM_NCDESTROY

fn same(entry: &Entry, work: Work, id: u64) -> bool {
    entry.work as usize == work as usize && entry.id == id
}
#[bridge::export]
pub unsafe extern "system" fn SetWindowSubclass(window: u64, work: Option<Work>, id: u64, data: u64) -> i32 {
    let Some(work) = work.filter(|_| IsWindow(window) != 0) else { return 0 };
    let new = {
        let mut state = STATE.lock();
        let is_new = !state.chains.contains_key(&window);
        let chain = state.chains.entry(window).or_insert(Chain { original: 0, entries: Vec::new() });
        match chain.entries.iter_mut().find(|entry| same(entry, work, id)) {
            Some(entry) => entry.data = data,
            None => chain.entries.push(Entry { work, id, data }),
        }
        is_new
    };
    if new {
        let original = SetWindowLongPtrW(window, PROC, proc as *const () as i64);
        if let Some(chain) = STATE.lock().chains.get_mut(&window) {
            chain.original = original;
        }
    }
    1
}
#[bridge::export]
pub unsafe extern "system" fn GetWindowSubclass(window: u64, work: Option<Work>, id: u64, data: *mut u64) -> i32 {
    let state = STATE.lock();
    let entries = state.chains.get(&window).map_or(&[][..], |chain| &chain.entries);
    let found = work.and_then(|work| entries.iter().find(|entry| same(entry, work, id)));
    if !data.is_null() {
        data.write(found.map_or(0, |entry| entry.data));
    }
    found.is_some().into()
}
#[bridge::export]
pub unsafe extern "system" fn RemoveWindowSubclass(window: u64, work: Option<Work>, id: u64) -> i32 {
    let last = {
        let mut state = STATE.lock();
        let State { chains, running } = &mut *state;
        let Some(chain) = chains.get_mut(&window) else { return 0 };
        let Some(at) = work.and_then(|work| chain.entries.iter().position(|entry| same(entry, work, id))) else { return 0 };
        chain.entries.remove(at);
        // Laufende Aufrufe überspringen sonst jemanden.
        for (_, _, left) in running.iter_mut().filter(|(_, other, left)| *other == window && *left > at) {
            *left -= 1;
        }
        chain.entries.is_empty().then_some(chain.original)
    };
    if let Some(original) = last {
        // Hat sich inzwischen noch jemand anders davorgesetzt, bleiben wir stehen und reichen nur durch.
        if GetWindowLongPtrW(window, PROC) == proc as *const () as i64 {
            SetWindowLongPtrW(window, PROC, original);
            // Ein laufender Aufruf braucht die alte Funktion noch.
            let mut state = STATE.lock();
            if !state.running.iter().any(|(_, other, _)| *other == window) {
                state.chains.remove(&window);
            }
        }
    }
    1
}
/// Ruft auf, was vor Eintrag `left` steht, ganz am Ende die Fensterfunktion selbst.
unsafe fn pass(window: u64, message: u32, first: u64, second: i64, left: usize) -> i64 {
    let thread = GetCurrentThreadId();
    let next = {
        let mut state = STATE.lock();
        let Some(chain) = state.chains.get(&window) else { return DefWindowProcW(window, message, first, second) };
        let left = left.min(chain.entries.len());
        let next = left.checked_sub(1).map(|at| (chain.entries[at].work, chain.entries[at].id, chain.entries[at].data));
        let original = chain.original;
        if next.is_some() {
            state.running.push((thread, window, left - 1));
        }
        next.ok_or(original)
    };
    match next {
        Err(original) => CallWindowProcW(original, window, message, first, second),
        Ok((work, id, data)) => {
            let result = work(window as nt::Word, message, first as nt::Word, second as nt::SignedWord, id as nt::Word, data as nt::Word);
            let mut state = STATE.lock();
            if let Some(at) = state.running.iter().rposition(|(owner, _, _)| *owner == thread) {
                state.running.remove(at);
            }
            i64::from(result)
        }
    }
}
#[bridge::callback]
unsafe extern "system" fn proc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let result = pass(window, message, first, second, usize::MAX);
    if message == LAST_MESSAGE {
        STATE.lock().chains.remove(&window);
    }
    result
}
/// Reicht die Nachricht aus einer dieser Funktionen an die nächste weiter.
#[bridge::export]
pub unsafe extern "system" fn DefSubclassProc(window: u64, message: u32, first: u64, second: i64) -> i64 {
    let thread = GetCurrentThreadId();
    let left = STATE.lock().running.iter().rev().find(|(owner, other, _)| (*owner, *other) == (thread, window))
        .map(|(_, _, left)| *left);
    match left {
        Some(left) => pass(window, message, first, second, left),
        None => DefWindowProcW(window, message, first, second),
    }
}
