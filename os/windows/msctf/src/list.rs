// SPDX-License-Identifier: GPL-2.0-or-later
//! Aufzählungen der Textdienste (`IEnumTf…`). Sie haben alle dieselben Methoden in derselben Reihenfolge.
use crate::{faces::{inner, Many, Own, This}, table};
use alloc::vec::Vec;
use client::Mutex;
use com::{Guid, INVALID, NO, OK};
use core::{ptr::null, sync::atomic::{AtomicUsize, Ordering::SeqCst}};

pub struct List {
    kind: Guid,
    /// Bytes je Eintrag und die Einträge hintereinander. Zeiger auf Objekte stehen nie darin.
    size: usize,
    data: Vec<u8>,
    at: AtomicUsize,
    /// Zwei Threads dürfen nicht denselben Eintrag bekommen.
    lock: Mutex<()>,
}
impl List {
    pub fn new(kind: Guid, size: usize, data: Vec<u8>) -> Own<List> {
        Own::new(List { kind, size, data, at: AtomicUsize::new(0), lock: Mutex::new(()) })
    }
    pub fn empty(kind: Guid) -> Own<List> {
        List::new(kind, 1, Vec::new())
    }
    /// Geht höchstens `count` weiter und sagt, von wo und wie weit.
    fn advance(&self, count: u32) -> (usize, usize) {
        let _lock = self.lock.lock();
        let at = self.at.load(SeqCst);
        let step = (self.data.len() / self.size - at).min(count as usize);
        self.at.store(at + step, SeqCst);
        (at, step)
    }
}
impl Many for List {
    const KINDS: &'static [(Guid, usize)] = &[];
    fn tables() -> [*const *const (); crate::faces::FACES] {
        let mut tables = [null(); crate::faces::FACES];
        tables[0] = table!(List, 7, [copy, next, reset, skip]);
        tables
    }
    fn also(&self, kind: &Guid) -> bool {
        self.kind == *kind
    }
}
unsafe extern "system" fn copy(this: This<List>, result: *mut *mut ()) -> u32 {
    if result.is_null() {
        return INVALID;
    }
    let list = inner(this);
    let twin = List::new(list.kind, list.size, list.data.clone());
    twin.at.store(list.at.load(SeqCst), SeqCst);
    twin.give(result)
}
unsafe extern "system" fn next(this: This<List>, count: u32, result: *mut u8, got: *mut u32) -> u32 {
    let list = inner(this);
    if result.is_null() && count > 0 {
        return INVALID;
    }
    let (at, step) = list.advance(count);
    let part = &list.data[at * list.size..(at + step) * list.size];
    if !part.is_empty() {
        core::ptr::copy_nonoverlapping(part.as_ptr(), result, part.len());
    }
    if !got.is_null() {
        got.write(step as u32);
    }
    if step == count as usize { OK } else { NO }
}
unsafe extern "system" fn reset(this: This<List>) -> u32 {
    inner(this).at.store(0, SeqCst);
    OK
}
unsafe extern "system" fn skip(this: This<List>, count: u32) -> u32 {
    if inner(this).advance(count).1 == count as usize { OK } else { NO }
}
