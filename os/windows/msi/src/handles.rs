// SPDX-License-Identifier: GPL-2.0-or-later
//! `MSIHANDLE`: Zahlen, hinter denen Datensätze und Datenbanken stecken. Ein Datensatz gehört immer diesem Prozess, alles andere kann auch
//! in der Installation liegen, die eine eigene Aktion gerufen hat.
use alloc::collections::BTreeMap;
use client::Mutex;
use crate::host;
use msikern::{calls::{Answer, Ask, Op, Shared, Store}, code, install::Session, Record};

#[derive(Clone)]
pub enum Item {
    Record(Record),
    /// Nummer in `STORE`
    Own(u32),
    /// Ein Paket, das `MsiOpenPackage` hier geöffnet hat, und ein Objekt darin. 0 ist das Paket selbst.
    Session(u32, u32),
    /// Dasselbe in der Installation, für die dieser Prozess eine Aktion ausführt
    Far(u32),
}
pub static HANDLES: Mutex<(BTreeMap<u32, Item>, u32)> = Mutex::new((BTreeMap::new(), 0));
pub static STORE: Mutex<Store> = Mutex::new(Store::new());
/// Pakete, die hier offen sind. Zu jedem gehören seine Objekte.
pub static SESSIONS: Mutex<BTreeMap<u32, Session>> = Mutex::new(BTreeMap::new());
/// Was zuletzt schiefging, für `MsiGetLastErrorRecord`
pub static LAST: Mutex<Option<Record>> = Mutex::new(None);

pub fn add(item: Item) -> u32 {
    let mut all = HANDLES.lock();
    all.1 += 1;
    let number = all.1;
    all.0.insert(number, item);
    number
}
pub fn add_record(record: Record) -> u32 {
    add(Item::Record(record))
}
pub fn with_record<T>(handle: u32, work: impl FnOnce(&mut Record) -> T) -> Option<T> {
    match HANDLES.lock().0.get_mut(&handle) {
        Some(Item::Record(record)) => Some(work(record)),
        _ => None,
    }
}
fn find(handle: u32) -> Option<Item> {
    HANDLES.lock().0.get(&handle).filter(|item| !matches!(item, Item::Record(_))).cloned()
}
/// Eine Datenbank in diesem Prozess
pub fn database(handle: u32) -> Option<Shared> {
    match find(handle)? {
        Item::Own(number) => STORE.lock().database(number),
        Item::Session(session, number) => SESSIONS.lock().get(&session)?.store.database(number),
        _ => None,
    }
}
/// Schickt einen Aufruf dorthin, wo das Objekt liegt. Ein neues Objekt hat danach ein Handle von hier.
pub fn call(op: Op, handle: u32, numbers: &[i64], texts: &[&str], record: Option<Record>) -> Answer {
    let Some(item) = find(handle) else { return Answer::code(code::INVALID_HANDLE) };
    let ask = |number: u32| Ask::new(op, number, numbers, texts).with(record);
    match item {
        Item::Own(number) => taken(STORE.lock().run(&ask(number)), Item::Own),
        Item::Session(session, number) => {
            let answer = SESSIONS.lock().get_mut(&session).map_or(Answer::code(code::INVALID_HANDLE), |session| session.answer(&ask(number)));
            taken(answer, |number| Item::Session(session, number))
        }
        Item::Far(number) => taken(host::ask(&ask(number)), Item::Far),
        Item::Record(_) => Answer::code(code::INVALID_HANDLE),
    }
}
pub fn taken(mut answer: Answer, item: impl FnOnce(u32) -> Item) -> Answer {
    if answer.code != code::SUCCESS && answer.code != code::NO_MORE_ITEMS {
        *LAST.lock() = answer.record.clone();
    }
    if answer.handle != 0 {
        answer.handle = add(item(answer.handle));
    }
    answer
}
pub fn add_session(session: Session) -> u32 {
    let mut all = SESSIONS.lock();
    let number = all.keys().next_back().map_or(1, |last| last + 1);
    all.insert(number, session);
    drop(all);
    add(Item::Session(number, 0))
}
pub fn close(handle: u32) -> u32 {
    // Null zu schließen ist kein Fehler.
    if handle == 0 {
        return code::SUCCESS;
    }
    let item = HANDLES.lock().0.remove(&handle);
    let end = |number: u32| Ask::new(Op::Close, number, &[], &[]);
    match item {
        None => code::INVALID_HANDLE,
        Some(Item::Record(_)) => code::SUCCESS,
        Some(Item::Own(number)) => STORE.lock().run(&end(number)).code,
        // Mit dem Paket gehen auch seine Objekte.
        Some(Item::Session(session, 0)) => {
            let old = SESSIONS.lock().remove(&session);
            drop(old);
            code::SUCCESS
        }
        Some(Item::Session(session, number)) => SESSIONS.lock().get_mut(&session).map_or(code::SUCCESS, |session| session.answer(&end(number)).code),
        Some(Item::Far(number)) => host::close(number),
    }
}
pub fn close_all() -> u32 {
    let all: alloc::vec::Vec<u32> = HANDLES.lock().0.keys().copied().collect();
    all.into_iter().filter(|&handle| close(handle) == code::SUCCESS).count() as u32
}
