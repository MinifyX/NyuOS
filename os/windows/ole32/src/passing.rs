// SPDX-License-Identifier: GPL-2.0-or-later
//! Objekte von einem Thread an einen anderen geben. Ohne Stellvertreter geht das nur, wo das Objekt selbst mitkommen darf:
//! zwischen freien Threads, im selben Thread und wenn es ausdrücklich überall benutzt werden kann.
use crate::{classes::{home, Home}, *};
use alloc::{boxed::Box, collections::BTreeMap};
use client::Mutex;
use com::{drop_count, hold, method, query, release, Table, NO_INTERFACE, NULL_POINTER, OK, UNKNOWN};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};

pub const MARSHAL: Guid = guid(3, 0, 0, SYSTEM);
pub const AGILE: Guid = guid(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
/// Klasse, an der man den Helfer für frei bewegliche Objekte erkennt
const FREE_CLASS: Guid = guid(0x33a, 0, 0, SYSTEM);
const NOT_INITIALIZED: u32 = 0x8004_01f0;
const NOT_CONNECTED: u32 = 0x8001_01fd; // CO_E_OBJNOTCONNECTED
/// So beginnt ein Paket, dahinter steht nur seine Nummer. Ein Zeiger aus einem fremden Datenstrom wäre eine Einladung.
const MAGIC: u64 = u64::from_le_bytes(*b"NyuPaket");

#[derive(Clone, Copy)]
struct Entry {
    object: u64,
    home: Home,
    everywhere: bool,
}
struct Entries {
    all: BTreeMap<u32, Entry>,
    next: u32,
}
static ENTRIES: Mutex<Entries> = Mutex::new(Entries { all: BTreeMap::new(), next: 0x100 });

pub unsafe fn everywhere(object: u64) -> bool {
    // Ein Stellvertreter ist für alle Threads da.
    if remote::is_proxy(object) {
        return true;
    }
    let mut other = 0;
    if query(object, &AGILE, &mut other) == OK && other != 0 {
        release(other);
        return true;
    }
    if query(object, &MARSHAL, &mut other) != OK || other == 0 {
        return false;
    }
    let mut class = [0; 16];
    let ask: unsafe extern "system" fn(nt::Word, *const Guid, nt::Word, u32, nt::Word, u32, *mut Guid) -> u32 = method(other, 3);
    // Im selben Programm (3), ohne besondere Wünsche
    let answer = ask(other as nt::Word, &UNKNOWN, object as nt::Word, 3, 0, 0, &mut class);
    release(other);
    answer == OK && class == FREE_CLASS
}
unsafe fn store(object: u64, interface: *const Guid) -> Result<u32, u32> {
    let Some(home) = home() else { return Err(NOT_INITIALIZED) };
    if object == 0 || interface.is_null() {
        return Err(INVALID_ARGUMENT);
    }
    let mut wanted = 0;
    let answer = query(object, interface, &mut wanted);
    if answer as i32 >= 0 && wanted != 0 {
        let entry = Entry { object: wanted, home, everywhere: everywhere(wanted) };
        let mut entries = ENTRIES.lock();
        while entries.next == 0 || entries.all.contains_key(&entries.next) {
            entries.next = entries.next.wrapping_add(1);
        }
        let number = entries.next;
        entries.next = number.wrapping_add(1);
        entries.all.insert(number, entry);
        return Ok(number);
    }
    Err(if answer as i32 >= 0 { com::FAILED } else { answer })
}
unsafe fn fetch(number: u32, missing: u32, interface: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    let Some(here) = home() else { return NOT_INITIALIZED };
    let object = {
        let entries = ENTRIES.lock();
        let Some(entry) = entries.all.get(&number) else { return missing };
        if !entry.everywhere && entry.home != here {
            return NO_INTERFACE;
        }
        // Gleich mitzählen: Nach der Sperre könnte ein anderer Thread den Eintrag schon entfernen.
        hold(entry.object);
        entry.object
    };
    let answer = query(object, interface, result);
    release(object);
    answer
}
unsafe fn forget(number: u32) -> bool {
    let old = ENTRIES.lock().all.remove(&number);
    old.map(|entry| release(entry.object)).is_some()
}

#[bridge::export]
pub unsafe extern "system" fn CoMarshalInterface(stream: u64, interface: *const Guid, object: u64, target: u32, _reserved: u64, _flags: u32) -> u32 {
    if stream == 0 {
        return INVALID_ARGUMENT;
    }
    // Nur innerhalb des Programms (3) und seiner Threads (4)
    if !matches!(target, 3 | 4) {
        return NO_INTERFACE;
    }
    let number = match store(object, interface) {
        Ok(number) => number,
        Err(error) => return error,
    };
    let (parcel, mut count) = ([MAGIC, number.into()], 0);
    let answer = method::<unsafe extern "system" fn(nt::Word, *const u8, u32, *mut u32) -> u32>(stream, 4)(stream as nt::Word, (&raw const parcel).cast(), 16, &mut count);
    if answer as i32 >= 0 && count == 16 {
        return OK;
    }
    forget(number);
    if answer as i32 >= 0 { stream::FULL } else { answer }
}
unsafe fn number(stream: u64) -> Result<u32, u32> {
    let (mut parcel, mut count) = ([0u64; 2], 0);
    if stream == 0 {
        return Err(INVALID_ARGUMENT);
    }
    let answer = method::<unsafe extern "system" fn(nt::Word, *mut u8, u32, *mut u32) -> u32>(stream, 3)(stream as nt::Word, (&raw mut parcel).cast(), 16, &mut count);
    if answer as i32 >= 0 && count == 16 && parcel[0] == MAGIC { Ok(parcel[1] as u32) } else { Err(NOT_CONNECTED) }
}
#[bridge::export]
pub unsafe extern "system" fn CoUnmarshalInterface(stream: u64, interface: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || interface.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    match number(stream) {
        Ok(number) => {
            let answer = fetch(number, NOT_CONNECTED, interface, result);
            if answer == OK {
                forget(number);
            }
            answer
        }
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn CoReleaseMarshalData(stream: u64) -> u32 {
    match number(stream) {
        Ok(number) => if forget(number) { OK } else { NOT_CONNECTED },
        Err(error) => error,
    }
}
#[bridge::export]
pub unsafe extern "system" fn CoMarshalInterThreadInterfaceInStream(interface: *const Guid, object: u64, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    result.write(0);
    let mut stream = 0;
    let mut answer = stream::CreateStreamOnHGlobal(0, 1, &mut stream);
    if answer == OK {
        answer = CoMarshalInterface(stream, interface, object, 3, 0, 0);
        if answer != OK {
            release(stream);
            return answer;
        }
        stream::rewind(stream);
        result.write(stream);
    }
    answer
}
#[bridge::export]
pub unsafe extern "system" fn CoGetInterfaceAndReleaseStream(stream: u64, interface: *const Guid, result: *mut u64) -> u32 {
    let answer = CoUnmarshalInterface(stream, interface, result);
    release(stream);
    answer
}

/// Macht ein Objekt frei beweglich. Es steckt in einem anderen, dessen Schnittstellen es mitbenutzt.
#[repr(C)]
struct Helper {
    /// Die eigene IUnknown, danach IMarshal
    main: &'static Table<3>,
    marshal: &'static Table<9>,
    count: AtomicU32,
    outer: nt::Word,
}
static HELPER: Table<3> = Table([helper_query as *const (), helper_hold as *const (), helper_release as *const ()]);
static HELPER_MARSHAL: Table<9> = Table([outer_query as *const (), outer_hold as *const (), outer_release as *const (),
    helper_class as *const (), helper_size as *const (), helper_pack as *const (), helper_unpack as *const (),
    helper_drop as *const (), helper_part as *const ()]);
#[bridge::export]
pub unsafe extern "system" fn CoCreateFreeThreadedMarshaler(outer: u64, result: *mut u64) -> u32 {
    if result.is_null() {
        return INVALID_ARGUMENT;
    }
    let helper = Box::into_raw(Box::new(Helper { main: &HELPER, marshal: &HELPER_MARSHAL, count: AtomicU32::new(1), outer: 0 }));
    // Allein ist es sein eigenes Äußeres.
    (*helper).outer = if outer == 0 { (helper as u64) as nt::Word } else { outer as nt::Word };
    result.write(helper as u64);
    OK
}
#[bridge::callback]
unsafe extern "system" fn helper_query(this: *mut Helper, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() {
        return NULL_POINTER;
    }
    let found = match *kind {
        UNKNOWN => this as u64,
        MARSHAL => &raw const (*this).marshal as u64,
        _ => 0,
    };
    result.write(found);
    if found == 0 {
        return NO_INTERFACE;
    }
    hold(found);
    OK
}
unsafe extern "system" fn helper_hold(this: *mut Helper) -> u32 {
    (*this).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn helper_release(this: *mut Helper) -> u32 {
    let left = drop_count(&(*this).count);
    if left == 0 {
        drop(Box::from_raw(this));
    }
    left
}
unsafe fn outer(this: u64) -> u64 {
    client::sign((*((this - size_of::<nt::Word>() as u64) as *const Helper)).outer)
}
#[bridge::callback]
unsafe extern "system" fn outer_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    query(outer(this), kind, result)
}
#[bridge::callback]
unsafe extern "system" fn outer_hold(this: u64) -> u32 {
    let outer = outer(this);
    method::<unsafe extern "system" fn(nt::Word) -> u32>(outer, 1)(outer as nt::Word)
}
#[bridge::callback]
unsafe extern "system" fn outer_release(this: u64) -> u32 {
    let outer = outer(this);
    method::<unsafe extern "system" fn(nt::Word) -> u32>(outer, 2)(outer as nt::Word)
}
#[bridge::callback]
unsafe extern "system" fn helper_class(_this: u64, _kind: u64, _object: u64, target: u32, _more: u64, _flags: u32, class: *mut Guid) -> u32 {
    if class.is_null() {
        return NULL_POINTER;
    }
    // In ein anderes Programm (alles außer 3 und 4) bräuchte es einen Stellvertreter.
    let inside = matches!(target, 3 | 4);
    class.write(if inside { FREE_CLASS } else { [0; 16] });
    if inside { OK } else { NO_INTERFACE }
}
#[bridge::callback]
unsafe extern "system" fn helper_size(_this: u64, _kind: u64, _object: u64, _target: u32, _more: u64, _flags: u32, size: *mut u32) -> u32 {
    if size.is_null() {
        return NULL_POINTER;
    }
    size.write(16);
    OK
}
#[bridge::callback]
unsafe extern "system" fn helper_pack(_this: u64, stream: u64, kind: *const Guid, object: u64, target: u32, more: u64, flags: u32) -> u32 {
    CoMarshalInterface(stream, kind, object, target, more, flags)
}
#[bridge::callback]
unsafe extern "system" fn helper_unpack(_this: u64, stream: u64, kind: *const Guid, result: *mut u64) -> u32 {
    CoUnmarshalInterface(stream, kind, result)
}
#[bridge::callback]
unsafe extern "system" fn helper_drop(_this: u64, stream: u64) -> u32 {
    CoReleaseMarshalData(stream)
}
#[bridge::callback]
extern "system" fn helper_part(_this: u64, _reserved: u32) -> u32 {
    OK
}

/// Ablage für das ganze Programm (`IGlobalInterfaceTable`): hinterlegen, vergessen, holen
struct Shared(#[allow(dead_code)] &'static Table<6>);
static SHARED: Shared = Shared(&SHARED_TABLE);
static SHARED_TABLE: Table<6> = Table([shared_query as *const (), shared_count as *const (), shared_count as *const (),
    shared_store as *const (), shared_forget as *const (), shared_fetch as *const ()]);
pub unsafe fn shared_table(kind: *const Guid, result: *mut u64) -> u32 {
    wide_shared_query(&raw const SHARED as u64, kind, result)
}
#[bridge::callback]
unsafe extern "system" fn shared_query(this: u64, kind: *const Guid, result: *mut u64) -> u32 {
    let known = [UNKNOWN, AGILE, guid(0x146, 0, 0, SYSTEM)].contains(&*kind);
    result.write(if known { this } else { 0 });
    if known { OK } else { NO_INTERFACE }
}
#[bridge::callback]
extern "system" fn shared_count(_this: u64) -> u32 {
    1
}
#[bridge::callback]
unsafe extern "system" fn shared_store(_this: u64, object: u64, interface: *const Guid, cookie: *mut u32) -> u32 {
    if cookie.is_null() {
        return INVALID_ARGUMENT;
    }
    cookie.write(0);
    match store(object, interface) {
        Ok(number) => {
            cookie.write(number);
            OK
        }
        Err(error) => error,
    }
}
#[bridge::callback]
unsafe extern "system" fn shared_forget(_this: u64, cookie: u32) -> u32 {
    if forget(cookie) { OK } else { INVALID_ARGUMENT }
}
#[bridge::callback]
unsafe extern "system" fn shared_fetch(_this: u64, cookie: u32, interface: *const Guid, result: *mut u64) -> u32 {
    fetch(cookie, INVALID_ARGUMENT, interface, result)
}
