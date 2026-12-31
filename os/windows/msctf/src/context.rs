// SPDX-License-Identifier: GPL-2.0-or-later
//! Dokumente (`ITfDocumentMgr`) und die Texte darin (`ITfContext`). Den Text selbst hat das Programm (`ITextStoreACP`): Wer daran will, bittet
//! um eine Sperre und bekommt sie, sobald es dem Programm passt.
use crate::{compartment::{clear, find, Shelf, Shelved, COMPARTMENTS, EMPTY}, faces::{inner, Many, Own, This, FACES}, list::List, manager, number, old, table, Sinks, SOURCE};
use alloc::{collections::VecDeque, vec::Vec};
use client::Mutex;
use com::{guid, object::{Held, Ref, This as One}, refuse, Guid, FAILED, INVALID, NO, OK};
use core::ptr::{null, null_mut};

const DOCUMENT: Guid = old(0xaa80_e7f4);
const CONTEXT: Guid = old(0xaa80_e7fd);
const COMPOSITION: Guid = guid(0xd40c_8aae, 0xac92, 0x4fc7, [0x9a, 0x11, 0x0e, 0xe0, 0xe2, 0x3a, 0xa3, 0x9b]);
const OWNER: Guid = guid(0x8646_2810, 0x593b, 0x4916, [0x97, 0x64, 0x19, 0xc0, 0x8e, 0x9c, 0xe1, 0x10]);
const STORE: Guid = guid(0x2888_8fe3, 0xc2a0, 0x483a, [0xa3, 0xea, 0x8c, 0xb1, 0xce, 0x51, 0xff, 0x3d]);
const STORE_SINK: Guid = guid(0x22d4_4c94, 0xa419, 0x4542, [0xa2, 0x72, 0xae, 0x26, 9, 0x3e, 0xce, 0xcf]);
const EDIT_SINK: Guid = guid(0x8127_d409, 0xccd3, 0x4683, [0x96, 0x7a, 0xb4, 0x3d, 0x5b, 0x48, 0x2b, 0xf7]);
const RECORD: Guid = guid(0x42d4_d099, 0x7c1a, 0x4a89, [0xb8, 0x36, 0x6c, 0x6f, 0x22, 0x16, 0x0d, 0xf0]);
const VIEWS: Guid = guid(0x5efd_22ba, 0x7838, 0x46cb, [0x88, 0xe2, 0xca, 0xdb, 0x14, 0x12, 0x4f, 0x8f]);
/// TF_E_STACKFULL, TF_E_LOCKED, TF_E_DISCONNECTED, TS_E_READONLY, TF_S_ASYNC
const FULL: u32 = 0x8004_0501;
const LOCKED: u32 = 0x8004_0500;
const DISCONNECTED: u32 = 0x8004_0504;
const READ_ONLY: u32 = 0x8004_0209;
const LATER: u32 = 0x0004_0300;
/// Wünsche an eine Sitzung und Sperre
const NOW: u32 = 1;
const READ: u32 = 2;
const WRITE: u32 = 4;
/// Alles, was ein Text melden kann
const EVERYTHING: u32 = 0x1f;

pub struct Document {
    /// Höchstens zwei, der letzte liegt oben.
    stack: Mutex<Vec<Own<Context>>>,
    /// Der Text, solange keiner aufliegt
    empty: Mutex<Option<Own<Context>>>,
}
impl Document {
    pub fn new() -> Self {
        Document { stack: Mutex::new(Vec::new()), empty: Mutex::new(None) }
    }
    unsafe fn show(&self, this: This<Document>, found: Option<Own<Context>>, result: *mut *mut ()) -> u32 {
        if result.is_null() {
            return INVALID;
        }
        found.unwrap_or_else(|| {
            let mut empty = self.empty.lock();
            empty.get_or_insert_with(|| {
                let new = Context::new(this, None);
                new.shelf.put(&EMPTY, 1);
                new
            }).clone()
        }).give(result)
    }
}
impl Drop for Document {
    fn drop(&mut self) {
        unsafe { manager::forget(self) };
        let mut all = core::mem::take(&mut *self.stack.lock());
        all.extend(self.empty.lock().take());
        unsafe {
            while let Some(context) = all.pop() {
                *context.document.lock() = null_mut();
                context.disconnect();
            }
        }
    }
}
type Me = This<Document>;
impl Many for Document {
    const KINDS: &'static [(Guid, usize)] = &[(DOCUMENT, 0)];
    fn tables() -> [*const *const (); FACES] {
        let mut tables = [null(); FACES];
        tables[0] = table!(Document, 9, [create, push, pop, top, bottom, refuse::<2>]);
        tables
    }
}
unsafe extern "system" fn create(this: Me, _client: u32, flags: u32, owner: *mut (), result: *mut *mut (), cookie: *mut u32) -> u32 {
    if result.is_null() || cookie.is_null() || flags != 0 {
        return INVALID;
    }
    let mut store = 0;
    if !owner.is_null() {
        com::query(owner as u64, &STORE, &mut store);
    }
    let context = Context::new(this, (store != 0).then(|| Held::taken(store as *mut ())));
    cookie.write(number());
    context.give(result)
}
unsafe extern "system" fn push(this: Me, context: *mut ()) -> u32 {
    let (this, context) = (Own::of(this), Own::<Context>::known(context));
    let Some(context) = context.filter(|context| *context.document.lock() == this.raw().cast()) else { return INVALID };
    let first = {
        let mut stack = this.stack.lock();
        if stack.len() == 2 {
            return FULL;
        }
        if stack.iter().any(|known| known.raw() == context.raw()) {
            return INVALID;
        }
        stack.push(context.clone());
        stack.len() == 1
    };
    let status = context.connect();
    if status as i32 >= 0 {
        if first {
            manager::tell(3, this.raw());
        }
        manager::tell(6, context.raw());
        return OK;
    }
    this.stack.lock().retain(|known| known.raw() != context.raw());
    status
}
unsafe extern "system" fn pop(this: Me, flags: u32) -> u32 {
    if flags > 1 {
        return INVALID;
    }
    let this = Own::of(this);
    // Den untersten nimmt nur weg, wer alle meint.
    let mut gone = {
        let mut stack = this.stack.lock();
        if flags == 0 && stack.len() < 2 {
            return FAILED;
        }
        let from = if flags == 1 { 0 } else { stack.len() - 1 };
        stack.split_off(from)
    };
    let any = !gone.is_empty();
    while let Some(context) = gone.pop() {
        manager::tell(7, context.raw());
        context.disconnect();
    }
    if flags == 1 && any {
        manager::tell(4, this.raw());
    }
    OK
}
unsafe extern "system" fn top(this: Me, result: *mut *mut ()) -> u32 {
    let document = inner(this);
    let found = document.stack.lock().last().cloned();
    document.show(this, found, result)
}
unsafe extern "system" fn bottom(this: Me, result: *mut *mut ()) -> u32 {
    let document = inner(this);
    let found = document.stack.lock().first().cloned();
    document.show(this, found, result)
}
/// Eine Bitte um den Text (`ITfEditSession`)
struct Request {
    number: u32,
    session: Held,
    client: u32,
    write: bool,
}
#[derive(Default)]
struct Work {
    waiting: VecDeque<Request>,
    /// Ergebnis der letzten Sitzung und ihre Nummer
    done: (u32, u32),
    /// Diese Sperre gilt gerade, und für diesen Teilnehmer.
    lock: u32,
    client: u32,
    /// Seit der letzten Sperre hat das Programm Text oder Auswahl geändert.
    changed: bool,
    selected: bool,
}
pub struct Context {
    /// Zeigt nur dorthin. Geht das Dokument, steht hier nichts mehr.
    document: Mutex<This<Document>>,
    store: Option<Held>,
    /// Hört dem Text zu, solange er aufliegt.
    ear: Mutex<Option<Ref<Ear>>>,
    work: Mutex<Work>,
    shelf: Shelf,
    sinks: Sinks,
}
impl Context {
    fn new(document: This<Document>, store: Option<Held>) -> Own<Context> {
        Own::new(Context { document: Mutex::new(document), store, ear: Mutex::new(None), work: Mutex::new(Work::default()), shelf: Shelf::new(), sinks: Sinks::new() })
    }
    /// Der Text, falls er aufliegt
    fn open(&self) -> Option<Held> {
        self.ear.lock().as_ref().and(self.store.clone())
    }
    /// `ITextStoreACP::RequestLock`: ob es die Bitte verstanden hat und was bei der Sperre herauskam
    unsafe fn lock(store: &Held, flags: u32) -> (u32, u32) {
        let mut result = FAILED;
        let status = store.method::<unsafe extern "system" fn(*mut (), u32, *mut u32) -> u32>(5)(store.raw(), flags, &mut result);
        (status, result)
    }
    /// `ITextStoreACP::GetStatus`
    unsafe fn status(store: &Held) -> Result<[u32; 2], u32> {
        let mut state = [0; 2];
        match store.method::<unsafe extern "system" fn(*mut (), *mut [u32; 2]) -> u32>(6)(store.raw(), &mut state) {
            OK => Ok(state),
            error => Err(error),
        }
    }
    unsafe fn disconnect(&self) {
        let ear = self.ear.lock().take();
        if let (Some(ear), Some(store)) = (ear, &self.store) {
            store.method::<unsafe extern "system" fn(*mut (), *mut ()) -> u32>(4)(store.raw(), ear.raw());
        }
    }
}
impl Own<Context> {
    unsafe fn connect(&self) -> u32 {
        let Some(store) = &self.store else { return OK };
        let ear = Ref::new(Ear(self.clone()));
        *self.ear.lock() = Some(ear.clone());
        let status = store.method::<unsafe extern "system" fn(*mut (), *const Guid, *mut (), u32) -> u32>(3)(store.raw(), &STORE_SINK, ear.raw(), EVERYTHING);
        if (status as i32) < 0 {
            self.ear.lock().take();
        }
        status
    }
    /// Das Programm hat selbst etwas geändert. Wer zuhört, darf danach lesen.
    unsafe fn changed(&self, selection: bool) -> u32 {
        {
            let mut work = self.work.lock();
            if work.lock != 0 {
                return OK;
            }
            work.changed = true;
            work.selected |= selection;
        }
        if let Some(store) = self.open() {
            Context::lock(&store, READ);
        }
        OK
    }
    /// `OnLockGranted`: Die Bitten sind dran, danach erfahren die Zuhörer von Änderungen.
    unsafe fn granted(&self, flags: u32) -> u32 {
        let mut answer = OK;
        loop {
            let next = {
                let mut work = self.work.lock();
                let at = work.waiting.iter().position(|request| !request.write || flags & WRITE != 0);
                let next = at.and_then(|at| work.waiting.remove(at));
                if let Some(request) = &next {
                    (work.lock, work.client) = (if request.write { READ | WRITE } else { READ }, request.client);
                }
                next
            };
            let Some(request) = next else { break };
            answer = request.session.method::<unsafe extern "system" fn(*mut (), u32) -> u32>(3)(request.session.raw(), number());
            let mut work = self.work.lock();
            (work.lock, work.done) = (0, (request.number, answer));
        }
        let selected = {
            let mut work = self.work.lock();
            if !core::mem::take(&mut work.changed) {
                return answer;
            }
            work.lock = READ;
            core::mem::take(&mut work.selected)
        };
        let record = Ref::new(Record(selected));
        for sink in self.sinks.of(&EDIT_SINK) {
            sink.method::<unsafe extern "system" fn(*mut (), *mut (), u32, *mut ()) -> u32>(3)(sink.raw(), self.raw(), number(), record.raw());
        }
        self.work.lock().lock = 0;
        answer
    }
}
type Text = This<Context>;
impl Many for Context {
    const KINDS: &'static [(Guid, usize)] = &[(CONTEXT, 0), (SOURCE, 1), (COMPARTMENTS, 2), (COMPOSITION, 3), (OWNER, 3)];
    fn tables() -> [*const *const (); FACES] {
        [table!(Context, 18, [request, is_writing, refuse::<6>, refuse::<4>, refuse::<3>, refuse::<3>, refuse::<2>, refuse::<2>, status, refuse::<3>, refuse::<3>, refuse::<6>, refuse::<2>, document,
            refuse::<4>]),
            table!(Context, 5, [advise, unadvise]),
            table!(Context, 6, [find::<Context>, clear::<Context>, refuse::<2>]),
            table!(Context, 8, [refuse::<5>, compositions, compositions_at, refuse::<5>, terminate]),
            null(), null(), null(), null()]
    }
}
impl Shelved for Context {
    fn shelf(&self) -> &Shelf {
        &self.shelf
    }
}
unsafe extern "system" fn request(this: Text, client: u32, session: *mut (), flags: u32, result: *mut u32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write(FAILED);
    if session.is_null() || flags & READ == 0 {
        return INVALID;
    }
    let this = Own::of(this);
    let Some(store) = this.open() else {
        result.write(DISCONNECTED);
        return OK;
    };
    if this.work.lock().lock != 0 {
        result.write(LOCKED);
        return OK;
    }
    let write = flags & WRITE != 0;
    if write && Context::status(&store).is_ok_and(|state| state[0] & 1 != 0) {
        result.write(READ_ONLY);
        return OK;
    }
    let own = number();
    this.work.lock().waiting.push_back(Request { number: own, session: Held::new(session), client, write });
    let (status, _) = Context::lock(&store, flags & (NOW | READ | WRITE));
    let mut work = this.work.lock();
    let waiting = work.waiting.iter().position(|request| request.number == own);
    result.write(match waiting {
        None if flags & NOW == 0 => OK,
        None => work.done.1,
        // Später ist nur recht, wer nicht sofort wollte und wen das Programm auch vorgemerkt hat.
        Some(_) if flags & NOW == 0 && status as i32 >= 0 => LATER,
        Some(_) => LOCKED,
    });
    let gone = waiting.filter(|_| *result == LOCKED).and_then(|at| work.waiting.remove(at));
    drop(work);
    drop(gone);
    OK
}
unsafe extern "system" fn is_writing(this: Text, client: u32, result: *mut i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let work = inner(this).work.lock();
    result.write((work.lock & WRITE != 0 && work.client == client).into());
    OK
}
unsafe extern "system" fn status(this: Text, result: *mut [u32; 2]) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let Some(store) = inner(this).open() else { return DISCONNECTED };
    match Context::status(&store) {
        Ok(state) => {
            result.write(state);
            OK
        }
        Err(error) => error,
    }
}
unsafe extern "system" fn document(this: Text, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let document = inner(this).document.lock();
    if document.is_null() {
        result.write(null_mut());
        return NO;
    }
    Own::of(*document).give(result)
}
unsafe extern "system" fn advise(this: Text, kind: *const Guid, sink: *mut (), result: *mut u32) -> u32 {
    inner(this).sinks.add(&[EDIT_SINK], kind, sink, result)
}
unsafe extern "system" fn unadvise(this: Text, place: u32) -> u32 {
    inner(this).sinks.remove(place)
}
/// Zusammengesetzt wird nur mit einer Eingabehilfe, die Liste ist deshalb leer.
unsafe extern "system" fn compositions(_: Text, result: *mut *mut ()) -> u32 {
    if result.is_null() { INVALID } else { List::empty(VIEWS).give(result) }
}
unsafe extern "system" fn compositions_at(this: Text, _cookie: u32, _range: *mut (), result: *mut *mut ()) -> u32 {
    compositions(this, result)
}
/// Ohne Angabe beendet es alle, also hier keine.
unsafe extern "system" fn terminate(_: Text, composition: *mut ()) -> u32 {
    if composition.is_null() { OK } else { INVALID }
}

/// `ITextStoreACPSink`: Darüber sagt das Programm, was sich am Text getan hat.
struct Ear(Own<Context>);
com::kind!(Ear, [STORE_SINK], 11, [text_changed, selection_changed, moved, state_changed, look_changed, granted, transaction, transaction]);
unsafe extern "system" fn text_changed(this: One<Ear>, _flags: u32, change: *const [i32; 3]) -> u32 {
    if change.is_null() { INVALID } else { Ref::of(this).0.changed(false) }
}
unsafe extern "system" fn selection_changed(this: One<Ear>) -> u32 {
    Ref::of(this).0.changed(true)
}
/// Die Lage braucht nur eine Hilfe, die ihre Vorschläge daneben zeigt.
unsafe extern "system" fn moved(_: One<Ear>, _code: u32, _view: u32) -> u32 {
    OK
}
unsafe extern "system" fn state_changed(_: One<Ear>, _flags: u32) -> u32 {
    OK
}
unsafe extern "system" fn look_changed(_: One<Ear>, _start: i32, _end: i32, _count: u32, _kinds: *const Guid) -> u32 {
    OK
}
unsafe extern "system" fn granted(this: One<Ear>, flags: u32) -> u32 {
    Ref::of(this).0.granted(flags)
}
unsafe extern "system" fn transaction(_: One<Ear>) -> u32 {
    OK
}

/// `ITfEditRecord`: Hat sich auch die Auswahl geändert?
struct Record(bool);
com::kind!(Record, [RECORD], 5, [selection, refuse::<5>]);
unsafe extern "system" fn selection(this: One<Record>, result: *mut i32) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    result.write((*this).inner.0.into());
    OK
}
