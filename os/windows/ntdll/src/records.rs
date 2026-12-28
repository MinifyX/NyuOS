// SPDX-License-Identifier: GPL-2.0-or-later
//! Die Listen der geladenen Module, wie sie Programme im PEB erwarten (`PEB_LDR_DATA`, `LDR_DATA_TABLE_ENTRY`). Der Lader selbst braucht
//! sie nicht, er schreibt nur hinein. Was öffentlich nicht beschrieben ist, bleibt leer.
use crate::{strings::Counted, *};
use core::{cell::UnsafeCell, ptr::null_mut};

/// LIST_ENTRY
#[repr(C)]
pub struct Link {
    next: *mut Link,
    previous: *mut Link,
}
impl Link {
    const NONE: Link = Link { next: null_mut(), previous: null_mut() };
}
/// Zeigt auf sich selbst, also eine leere Liste.
unsafe fn alone(link: *mut Link) {
    link.write(Link { next: link, previous: link });
}
unsafe fn append(list: *mut Link, link: *mut Link) {
    let last = (*list).previous;
    link.write(Link { next: list, previous: last });
    (*last).next = link;
    (*list).previous = link;
}
/// Eigene Zeiger bleiben stehen, damit weiterkommt, wer gerade hier liest.
unsafe fn unlink(link: *mut Link) {
    let Link { next, previous } = link.read();
    if !next.is_null() {
        (*previous).next = next;
        (*next).previous = previous;
    }
}

pub const IS_LIBRARY: u32 = 4;
const PROCESSED: u32 = 0x4000;
/// `DllMain` lief schon.
const ATTACHED: u32 = 0x8_0000;
/// LDR_DATA_TABLE_ENTRY bis zum Knoten der Abhängigkeiten. Dessen Aufbau ist nicht beschrieben, er fehlt, so wie bei älteren Fassungen.
#[repr(C)]
pub struct Record {
    by_load: Link,
    by_memory: Link,
    by_start: Link,
    base: Word,
    entry: Word,
    size: u32,
    path: Counted<u16>,
    name: Counted<u16>,
    flags: u32,
    uses: i16,
    tls: i16,
    by_name: Link,
    time: u32,
    more: [Word; 40],
}
impl Record {
    pub const EMPTY: UnsafeCell<Record> = UnsafeCell::new(Record { by_load: Link::NONE, by_memory: Link::NONE, by_start: Link::NONE, base: 0,
        entry: 0, size: 0, path: Counted { length: 0, most: 0, text: null_mut() },
        name: Counted { length: 0, most: 0, text: null_mut() }, flags: 0, uses: 0, tls: 0, by_name: Link::NONE, time: 0, more: [0; 40] });
}
/// PEB_LDR_DATA
#[repr(C)]
struct Lists {
    length: u32,
    ready: u8,
    handle: Word,
    by_load: Link,
    by_memory: Link,
    by_start: Link,
    in_progress: Word,
    ending: u8,
    ending_thread: Word,
}
struct ListsCell(UnsafeCell<Lists>);
unsafe impl Sync for ListsCell {}
/// Nur mit der Sperre des Laders ändern.
static LISTS: ListsCell = ListsCell(UnsafeCell::new(Lists { length: size_of::<Lists>() as u32, ready: 1, handle: 0, by_load: Link::NONE,
    by_memory: Link::NONE, by_start: Link::NONE, in_progress: 0, ending: 0, ending_thread: 0 }));

struct Names([Link; 32]);
unsafe impl Sync for Names {}
/// Nur mit der Sperre des Laders ändern.
static mut BY_NAME: Names = Names([Link::NONE; 32]);
/// x65599, bei Windows das übliche Verfahren
pub fn hash(text: &[u16], any_case: bool) -> u32 {
    let up = |c: u16| if any_case { nt::upper(c) } else { c };
    text.iter().fold(0u32, |all, &c| all.wrapping_mul(65599).wrapping_add(up(c).into()))
}

pub unsafe fn start() {
    const PEB_LISTS: u64 = if size_of::<Word>() == 8 { 0x18 } else { 0x0c };
    let lists = LISTS.0.get();
    alone(&raw mut (*lists).by_load);
    alone(&raw mut (*lists).by_memory);
    alone(&raw mut (*lists).by_start);
    base::process_field::<*mut Lists>(PEB_LISTS).write(lists);
}
/// Was der Lader über ein Modul weiß. Beide Texte enden mit einer 0 und bleiben so lange wie `record`.
pub struct About<'a> {
    pub base: u64,
    pub entry: u64,
    pub size: u64,
    pub path: &'a [u16],
    pub name: &'a [u16],
    pub flags: u32,
    pub has_tls: bool,
    pub time: u32,
}
pub unsafe fn add(record: *mut Record, about: About) {
    let text = |text: &[u16]| Counted { length: 2 * text.len() as u16, most: 2 * text.len() as u16 + 2, text: text.as_ptr().cast_mut() };
    record.write(Record { base: about.base as Word, entry: about.entry as Word, size: about.size as u32, path: text(about.path), name: text(about.name),
        flags: about.flags | PROCESSED, uses: -1, tls: if about.has_tls { -1 } else { 0 }, time: about.time, ..Record::EMPTY.into_inner() });
    let lists = LISTS.0.get();
    append(&raw mut (*lists).by_load, &raw mut (*record).by_load);
    append(&raw mut (*lists).by_memory, &raw mut (*record).by_memory);
    // In einem von 32 Fächern, je nach Name. So finden Programme ein Modul schneller.
    let list = (&raw mut BY_NAME.0).cast::<Link>().add(hash(about.name, true) as usize % 32);
    if (*list).next.is_null() {
        alone(list);
    }
    append(list, &raw mut (*record).by_name);
    tell(1, record);
}
unsafe fn tell(what: u32, record: *mut Record) {
    locks::tell(what, &raw const (*record).path, &raw const (*record).name, (*record).base, (*record).size);
}
/// Das Modul ist bereit.
pub unsafe fn started(record: *mut Record) {
    (*record).flags |= ATTACHED;
    append(&raw mut (*LISTS.0.get()).by_start, &raw mut (*record).by_start);
}
/// Ein zweites Mal schadet nicht.
pub unsafe fn remove(record: *mut Record) {
    if core::mem::take(&mut (*record).uses) == 0 {
        return;
    }
    tell(2, record);
    unlink(&raw mut (*record).by_load);
    unlink(&raw mut (*record).by_memory);
    unlink(&raw mut (*record).by_start);
    unlink(&raw mut (*record).by_name);
}
