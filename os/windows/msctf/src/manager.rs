// SPDX-License-Identifier: GPL-2.0-or-later
//! Der Verwalter eines Threads (`ITfThreadMgr`): Er kennt die Dokumente und weiß, welches den Fokus hat. Je Thread gibt es genau einen.
use crate::{compartment::{clear, find, Shelf, Shelved, COMPARTMENTS}, context::Document, faces::{inner, Many, Own, This, FACES}, list::List, number, old, table, Sinks, NO_CONNECTION, SOURCE};
use alloc::vec::Vec;
use client::Mutex;
use com::{guid, object::Held, refuse, Guid, INVALID, NO, OK, UNEXPECTED};
use core::ptr::null_mut;
use nt::{SignedWord, Word};

const MANAGER: Guid = old(0xaa80_e801);
const MANAGER_EX: Guid = guid(0x3e90_ade3, 0x7594, 0x4cb0, [0xbb, 0x58, 0x69, 0x62, 0x8f, 0x5f, 0x45, 0x8c]);
const KEYS: Guid = old(0xaa80_e7f0);
const PUMP: Guid = guid(0x8f1b_8ad8, 0x0b6b, 0x4874, [0x90, 0xc5, 0xbd, 0x76, 1, 0x1e, 0x8f, 0x7c]);
const SINGLE: Guid = guid(0x7313_1f9c, 0x56a9, 0x49dd, [0xb0, 0xee, 0xd0, 0x46, 0x63, 0x3f, 0x75, 0x28]);
const ELEMENTS: Guid = guid(0xea1e_a135, 0x19df, 0x11d7, [0xa6, 0xd2, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const CLIENTS: Guid = guid(0xd60a_7b49, 0x1b9f, 0x4be2, [0xb7, 2, 0x47, 0xe9, 0xdc, 5, 0xde, 0xc3]);
const EVENT_SINK: Guid = old(0xaa80_e80e);
/// Hört, wenn eine Eingabehilfe ihre Vorschläge zeigt. Ohne Hilfe kommt das nie vor.
const ELEMENT_SINK: Guid = guid(0xea1e_a136, 0x19df, 0x11d7, [0xa6, 0xd2, 0, 6, 0x5b, 0x84, 0x43, 0x5c]);
const TRACE_SINK: Guid = guid(0x1cd4_c13b, 0x1c36, 0x4191, [0xa7, 0x0a, 0x7f, 0x3e, 0x61, 0x1f, 0x36, 0x7d]);
const ALL_ELEMENTS: Guid = guid(0x887a_a91e, 0xacba, 0x4931, [0x84, 0xda, 0x3c, 0x52, 8, 0xcf, 0x54, 0x3f]);

type Hook = unsafe extern "system" fn(i32, Word, SignedWord) -> SignedWord;
#[bridge::import]
#[link(name = "user32", kind = "raw-dylib")]
extern "system" {
    #[link_name = "GetFocus"]
    fn focused_window() -> u64;
    fn IsWindow(window: u64) -> i32;
    fn GetForegroundWindow() -> u64;
    fn GetWindowThreadProcessId(window: u64, process: *mut u32) -> u32;
    fn PeekMessageA(message: *mut (), window: u64, first: u32, last: u32, remove: u32) -> i32;
    fn PeekMessageW(message: *mut (), window: u64, first: u32, last: u32, remove: u32) -> i32;
    fn GetMessageA(message: *mut (), window: u64, first: u32, last: u32) -> i32;
    fn GetMessageW(message: *mut (), window: u64, first: u32, last: u32) -> i32;
    fn SetWindowsHookExW(kind: i32, work: Option<Hook>, module: u64, thread: u32) -> u64;
    fn UnhookWindowsHookEx(hook: u64) -> i32;
    fn CallNextHookEx(hook: u64, code: i32, first: u64, second: i64) -> i64;
}
fn thread() -> u32 {
    unsafe { client::kernel32::GetCurrentThreadId() }
}

/// Zuhörer, denen etwas erst durch einen Haken in den Nachrichten des Threads auffällt
pub struct Watch {
    kind: i32,
    work: Hook,
    sink: Guid,
    list: Mutex<Vec<Watcher>>,
}
struct Watcher {
    thread: u32,
    place: u32,
    /// Einer je Thread, alle seine Zuhörer teilen ihn sich.
    hook: u64,
    sink: Held,
}
impl Watch {
    pub const fn new(kind: i32, work: Hook, sink: Guid) -> Self {
        Watch { kind, work, sink, list: Mutex::new(Vec::new()) }
    }
    pub unsafe fn add(&self, sink: *mut (), result: *mut u32) -> u32 {
        let (mut found, thread) = (0, thread());
        if com::query(sink as u64, &self.sink, &mut found) != OK {
            return crate::CANNOT_CONNECT;
        }
        let sink = Held::taken(found as *mut ());
        let known = self.list.lock().iter().find(|known| known.thread == thread).map(|known| known.hook);
        let hook = known.unwrap_or_else(|| SetWindowsHookExW(self.kind, Some(self.work), 0, thread));
        if hook == 0 {
            return com::FAILED;
        }
        let place = number();
        self.list.lock().push(Watcher { thread, place, hook, sink });
        result.write(place);
        OK
    }
    pub unsafe fn remove(&self, place: u32) -> u32 {
        let mut list = self.list.lock();
        let Some(at) = list.iter().position(|known| known.place == place) else { return NO_CONNECTION };
        let gone = list.remove(at);
        let last = !list.iter().any(|known| known.hook == gone.hook);
        drop(list);
        if last {
            UnhookWindowsHookEx(gone.hook);
        }
        OK
    }
    /// Die Zuhörer des laufenden Threads
    pub fn here(&self) -> Vec<Held> {
        let thread = thread();
        self.list.lock().iter().filter(|known| known.thread == thread).map(|known| known.sink.clone()).collect()
    }
}
static TRACE: Watch = Watch::new(2, key, TRACE_SINK);
/// WH_KEYBOARD: Der Thread hat sich gerade eine Taste geholt.
unsafe extern "system" fn key(code: i32, first: Word, second: SignedWord) -> SignedWord {
    // Nur für Tasten, die an einen Text gehen könnten
    if code == 0 && has_focus() && current().is_some_and(|manager| manager.focus().is_some()) {
        let up = second as u32 >> 31;
        for sink in TRACE.here() {
            sink.method::<unsafe extern "system" fn(*mut (), Word, SignedWord) -> u32>(3 + up as usize)(sink.raw(), first, second);
        }
    }
    CallNextHookEx(0, code, first as u64, second as i64) as SignedWord
}
unsafe fn has_focus() -> bool {
    let window = GetForegroundWindow();
    window != 0 && GetWindowThreadProcessId(window, null_mut()) == thread()
}

/// Angemeldete Teilnehmer. Mit Klasse, wenn einer unter ihr nach seiner Nummer gefragt hat.
static KNOWN: Mutex<Vec<(u32, Option<Guid>)>> = Mutex::new(Vec::new());
pub fn is_client(client: u32) -> bool {
    KNOWN.lock().iter().any(|known| known.0 == client)
}

#[derive(Default)]
struct State {
    /// So oft angemeldet, unter dieser Nummer und mit diesen Wünschen
    active: u32,
    client: u32,
    flags: u32,
    focus: Option<Own<Document>>,
    /// Fenster und ihre Dokumente. Sie halten die Dokumente nicht am Leben.
    windows: Vec<(u64, This<Document>)>,
}
pub struct Manager {
    thread: u32,
    state: Mutex<State>,
    shelf: Shelf,
    sinks: Sinks,
}
/// Alle, ohne sie am Leben zu halten. Wer geht, streicht sich selbst.
static ALL: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
pub unsafe fn current() -> Option<Own<Manager>> {
    let thread = thread();
    let all = ALL.lock();
    all.iter().find(|known| known.0 == thread).map(|known| Own::of(known.1 as This<Manager>))
}
pub unsafe fn of_thread() -> Own<Manager> {
    if let Some(known) = current() {
        return known;
    }
    let thread = thread();
    let new = Own::new(Manager { thread, state: Mutex::new(State::default()), shelf: Shelf::new(), sinks: Sinks::new() });
    ALL.lock().push((thread, new.raw() as usize));
    new
}
impl Drop for Manager {
    fn drop(&mut self) {
        ALL.lock().retain(|known| known.0 != self.thread);
        let client = self.state.lock().client;
        KNOWN.lock().retain(|known| known.0 != client);
    }
}
impl Manager {
    /// Ein Fenster mit eigenem Dokument geht vor.
    unsafe fn focus(&self) -> Option<Own<Document>> {
        let window = focused_window();
        let state = self.state.lock();
        match state.windows.iter().find(|known| window != 0 && known.0 == window) {
            Some(known) => Some(Own::of(known.1)),
            None => state.focus.clone(),
        }
    }
    unsafe fn tell(&self, at: usize, first: *mut (), second: *mut ()) {
        for sink in self.sinks.of(&EVENT_SINK) {
            match at {
                5 => { sink.method::<unsafe extern "system" fn(*mut (), *mut (), *mut ()) -> u32>(5)(sink.raw(), first, second); }
                _ => { sink.method::<unsafe extern "system" fn(*mut (), *mut ()) -> u32>(at)(sink.raw(), first); }
            }
        }
    }
}
/// `ITfThreadMgrEventSink`: 3 Dokument angelegt, 4 Dokument geht, 6 Text aufgelegt, 7 Text weggenommen
pub unsafe fn tell(at: usize, what: *mut ()) {
    if let Some(manager) = current() {
        manager.tell(at, what, null_mut());
    }
}
/// Das Dokument gibt es nicht mehr.
pub unsafe fn forget(document: *const Document) {
    // Auch andere Threads können es einem Fenster gegeben haben. Solange die Liste gesperrt ist, geht keiner ihrer Verwalter.
    for known in ALL.lock().iter() {
        let manager: &Manager = inner(known.1 as This<Manager>);
        manager.state.lock().windows.retain(|known| !core::ptr::eq(inner(known.1), document));
    }
}

type Me = This<Manager>;
impl Many for Manager {
    const KINDS: &'static [(Guid, usize)] = &[(MANAGER, 0), (MANAGER_EX, 0), (KEYS, 1), (PUMP, 2), (SOURCE, 3), (SINGLE, 4), (ELEMENTS, 5), (CLIENTS, 6), (COMPARTMENTS, 7)];
    fn tables() -> [*const *const (); FACES] {
        [table!(Manager, 16, [activate, deactivate, create, refuse::<2>, get_focus, set_focus, associate, is_focused, refuse::<3>, refuse::<2>, refuse::<2>, activate_with, flags]),
            table!(Manager, 17, [refuse::<4>, refuse::<2>, foreground, press, press, press, press, refuse::<4>, refuse::<4>, refuse::<6>, refuse::<3>, refuse::<4>, refuse::<3>, refuse::<4>]),
            table!(Manager, 7, [peek_ansi, get_ansi, peek, get]),
            table!(Manager, 5, [advise, unadvise]),
            table!(Manager, 5, [refuse::<4>, refuse::<3>]),
            table!(Manager, 8, [refuse::<4>, refuse::<2>, refuse::<2>, element, elements]),
            table!(Manager, 4, [client]),
            table!(Manager, 6, [find::<Manager>, clear::<Manager>, refuse::<2>])]
    }
}
impl Shelved for Manager {
    fn shelf(&self) -> &Shelf {
        &self.shelf
    }
}
unsafe extern "system" fn activate(this: Me, client: *mut u32) -> u32 {
    activate_with(this, client, 0)
}
unsafe extern "system" fn activate_with(this: Me, client: *mut u32, flags: u32) -> u32 {
    if client.is_null() {
        return INVALID;
    }
    let mut state = inner(this).state.lock();
    if state.active == 0 {
        (state.client, state.flags) = (number(), flags);
        KNOWN.lock().push((state.client, None));
    }
    state.active += 1;
    client.write(state.client);
    OK
}
unsafe extern "system" fn deactivate(this: Me) -> u32 {
    let mut state = inner(this).state.lock();
    if state.active == 0 {
        return UNEXPECTED;
    }
    state.active -= 1;
    if state.active == 0 {
        let client = core::mem::take(&mut state.client);
        KNOWN.lock().retain(|known| known.0 != client);
        let focus = state.focus.take();
        drop(state);
        drop(focus);
    }
    OK
}
unsafe extern "system" fn flags(this: Me, result: *mut u32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(inner(this).state.lock().flags);
    OK
}
unsafe extern "system" fn create(_: Me, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { Own::new(Document::new()).give(result) }
}
unsafe extern "system" fn get_focus(this: Me, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    match inner(this).focus() {
        Some(document) => document.give(result),
        None => {
            result.write(null_mut());
            NO
        }
    }
}
unsafe extern "system" fn set_focus(this: Me, document: *mut ()) -> u32 {
    // Mit nichts bleibt unter Windows alles, wie es ist.
    if document.is_null() {
        return OK;
    }
    let Some(new) = Own::<Document>::known(document) else { return INVALID };
    let this = Own::of(this);
    let before = this.state.lock().focus.replace(new.clone());
    let old = before.as_ref().map_or(null_mut(), Own::raw);
    if old != new.raw() {
        this.tell(5, new.raw(), old);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn associate(this: Me, window: u64, document: *mut (), before: *mut *mut ()) -> u32 {
    if before.is_null() {
        return INVALID;
    }
    before.write(null_mut());
    let new = Own::<Document>::known(document);
    if IsWindow(window) == 0 || (new.is_none() && !document.is_null()) {
        return INVALID;
    }
    let mut state = inner(this).state.lock();
    // Verschwundene Fenster sagen nicht Bescheid.
    state.windows.retain(|known| IsWindow(known.0) != 0);
    if let Some(at) = state.windows.iter().position(|known| known.0 == window) {
        Own::<Document>::of(state.windows.remove(at).1).give(before);
    }
    if let Some(new) = new {
        state.windows.push((window, new.raw().cast()));
    }
    OK
}
unsafe extern "system" fn is_focused(_: Me, result: *mut i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(has_focus().into());
    OK
}

unsafe extern "system" fn foreground(_: Me, class: *mut Guid) -> u32 {
    if class.is_null() {
        return INVALID;
    }
    class.write([0; 16]);
    NO
}
/// Ohne Eingabehilfe nimmt keine Taste jemand an.
unsafe extern "system" fn press(_: Me, _: Word, _: SignedWord, eaten: *mut i32) -> u32 {
    if eaten.is_null() {
        return INVALID;
    }
    eaten.write(0);
    OK
}

unsafe fn pumped(answer: i32, result: *mut i32) -> u32 {
    if !result.is_null() {
        result.write(answer);
    }
    OK
}
#[bridge::callback]
unsafe extern "system" fn peek_ansi(_: Me, message: *mut (), window: u64, first: u32, last: u32, remove: u32, result: *mut i32) -> u32 {
    pumped(PeekMessageA(message, window, first, last, remove), result)
}
#[bridge::callback]
unsafe extern "system" fn get_ansi(_: Me, message: *mut (), window: u64, first: u32, last: u32, result: *mut i32) -> u32 {
    pumped(GetMessageA(message, window, first, last), result)
}
#[bridge::callback]
unsafe extern "system" fn peek(_: Me, message: *mut (), window: u64, first: u32, last: u32, remove: u32, result: *mut i32) -> u32 {
    pumped(PeekMessageW(message, window, first, last, remove), result)
}
#[bridge::callback]
unsafe extern "system" fn get(_: Me, message: *mut (), window: u64, first: u32, last: u32, result: *mut i32) -> u32 {
    pumped(GetMessageW(message, window, first, last), result)
}

unsafe extern "system" fn advise(this: Me, kind: *const Guid, sink: *mut (), result: *mut u32) -> u32 {
    if !kind.is_null() && !sink.is_null() && !result.is_null() && *kind == TRACE_SINK {
        return TRACE.add(sink, result);
    }
    inner(this).sinks.add(&[EVENT_SINK, ELEMENT_SINK], kind, sink, result)
}
unsafe extern "system" fn unadvise(this: Me, place: u32) -> u32 {
    match inner(this).sinks.remove(place) {
        OK => OK,
        _ => TRACE.remove(place),
    }
}
unsafe extern "system" fn element(_: Me, _: u32, _: *mut *mut ()) -> u32 {
    INVALID // Es gibt keine.
}
unsafe extern "system" fn elements(_: Me, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { List::empty(ALL_ELEMENTS).give(result) }
}
unsafe extern "system" fn client(_: Me, class: *const Guid, result: *mut u32) -> u32 {
    if class.is_null() || result.is_null() {
        return INVALID;
    }
    let mut known = KNOWN.lock();
    let found = known.iter().find(|known| known.1 == Some(*class)).map(|known| known.0);
    let found = found.unwrap_or_else(|| {
        let new = number();
        known.push((new, Some(*class)));
        new
    });
    result.write(found);
    OK
}
