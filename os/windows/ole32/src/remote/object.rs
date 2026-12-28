// SPDX-License-Identifier: GPL-2.0-or-later
//! Beide Enden eines Aufrufs. `Proxy` steht hier für ein Objekt in einem anderen Programm, `Export` hält ein eigenes für andere fest.
use super::{rooms::run_at, shape::{shape, Method, Shape}, station::Peer, values::*, *};
use alloc::{boxed::Box, collections::BTreeMap, sync::Arc};
use com::{NO_INTERFACE, NULL_POINTER, OK};
use core::sync::atomic::{AtomicU32, AtomicUsize, Ordering::SeqCst};
use typen::Type;

const MARSHAL: Guid = guid(3, 0, 0, SYSTEM);
const AGILE: Guid = guid(0x94ea_2b94, 0xe9cc, 0x49e0, [0xc0, 0xff, 0xee, 0x64, 0xca, 0x8f, 0x5b, 0x90]);
const DISCONNECTED: u32 = 0x8001_0108;
/// Über diese Schnittstelle weiß niemand genug, um sie weiterzureichen (REGDB_E_IIDNOTREG).
const UNKNOWN_SHAPE: u32 = 0x8004_0155;

const CALL: u8 = 1;
const QUERY: u8 = 2;
const RELEASE: u8 = 3;
const CLASS: u8 = 4;
const CREATE: u8 = 5;

/// Eine Schnittstelle des Stellvertreters. Darauf zeigt, was das Programm in der Hand hält.
#[repr(C)]
struct Facet {
    table: usize,
    proxy: *const Proxy,
    shape: Arc<Shape>,
}
struct Proxy {
    peer: Arc<Peer>,
    number: u64,
    count: AtomicU32,
    /// So oft hat uns die andere Seite das Objekt schon gegeben.
    owed: AtomicU32,
    /// Die erste ist `IUnknown`. Keine verschwindet vor dem Stellvertreter.
    facets: Mutex<Vec<Box<Facet>>>,
}
/// Für dasselbe Objekt gibt es immer nur einen, sonst wären zwei Zeiger darauf verschieden.
struct Proxies(Vec<*const Proxy>);
static PROXIES: Mutex<Proxies> = Mutex::new(Proxies(Vec::new()));

/// Drei Tabellen: gewöhnlich, `IDispatch` und `IClassFactory`
static TABLES: AtomicUsize = AtomicUsize::new(0);
type Tables = [[usize; thunk::COUNT]; 3];
fn tables() -> usize {
    let known = TABLES.load(SeqCst);
    if known != 0 {
        return known;
    }
    let mut row: Vec<usize> = (0..thunk::COUNT).map(|i| thunk::place(i) as usize).collect();
    for (place, own) in [facet_query as *const (), facet_hold as *const (), facet_release as *const ()].into_iter().enumerate() {
        row[place] = own as usize;
    }
    let mut all = row.repeat(3);
    // Aufrufe über Namen gehen noch nicht durch.
    let refused = [com::refuse::<2> as *const (), com::refuse::<4> as *const (), com::refuse::<6> as *const (), com::refuse::<9> as *const ()];
    for (i, own) in refused.into_iter().enumerate() {
        all[thunk::COUNT + 3 + i] = own as usize;
    }
    all[2 * thunk::COUNT + 3] = factory_create as *const () as usize;
    let new = Box::into_raw(all.into_boxed_slice()) as *mut usize as usize;
    match TABLES.compare_exchange(0, new, SeqCst, SeqCst) {
        Ok(_) => new,
        Err(other) => {
            drop(unsafe { Box::from_raw(core::ptr::slice_from_raw_parts_mut(new as *mut usize, 3 * thunk::COUNT)) });
            other
        }
    }
}
/// # Safety
/// `object` muss auf ein COM-Objekt zeigen.
pub unsafe fn is_proxy(object: u64) -> bool {
    let (table, base) = ((object as *const usize).read(), TABLES.load(SeqCst));
    base != 0 && (base..base + size_of::<Tables>()).contains(&table)
}
unsafe fn proxy_of<'a>(object: u64) -> Option<&'a Proxy> {
    is_proxy(object).then(|| &*(*(object as *const Facet)).proxy)
}
fn facet(proxy: &Proxy, shape: Arc<Shape>) -> u64 {
    let mut facets = proxy.facets.lock();
    if let Some(known) = facets.iter().find(|facet| facet.shape.guid == shape.guid) {
        return &raw const **known as u64;
    }
    let row = match shape.guid {
        FACTORY => 2,
        _ if shape.is_dispatch => 1,
        _ => 0,
    };
    let new = Box::new(Facet { table: tables() + row * size_of::<[usize; thunk::COUNT]>(), proxy, shape });
    let place = &raw const *new as u64;
    facets.push(new);
    place
}
/// Der Stellvertreter für ein Objekt, das `peer` uns gerade gegeben hat. Eine Bindung gehört dem Aufrufer.
unsafe fn adopt(peer: &Arc<Peer>, number: u64) -> *const Proxy {
    let new = {
        let mut proxies = PROXIES.lock();
        let known = proxies.0.iter().copied().find(|&proxy| Arc::ptr_eq(&(*proxy).peer, peer) && (*proxy).number == number);
        if let Some(known) = known {
            (*known).count.fetch_add(1, SeqCst);
            (*known).owed.fetch_add(1, SeqCst);
            return known;
        }
        let new = Box::into_raw(Box::new(Proxy { peer: peer.clone(), number, count: AtomicU32::new(1), owed: AtomicU32::new(1), facets: Mutex::new(Vec::new()) }));
        proxies.0.push(new);
        new
    };
    peer.ensure();
    new
}
unsafe fn let_go(proxy: *const Proxy) -> u32 {
    {
        let mut proxies = PROXIES.lock();
        let left = com::drop_count(&(*proxy).count);
        if left != 0 {
            return left;
        }
        proxies.0.retain(|&other| other != proxy);
    }
    let proxy = Box::from_raw(proxy.cast_mut());
    let mut out = Out::new(RELEASE);
    out.full(proxy.number).long(proxy.owed.load(SeqCst));
    // Gibt es das andere Programm nicht mehr, ist auch nichts freizugeben.
    _ = proxy.peer.ask(out);
    0
}

#[bridge::callback]
unsafe extern "system" fn facet_query(this: *mut Facet, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    let (proxy, kind) = (&*(*this).proxy, kind.read());
    let known = proxy.facets.lock().iter().find(|facet| facet.shape.guid == kind).map(|facet| &raw const **facet as u64);
    let found = match known {
        Some(known) => known,
        // Wohin er darf, weiß `passing` selbst.
        None if [MARSHAL, AGILE].contains(&kind) => return NO_INTERFACE,
        None => {
            let Some(shape) = shape(&kind) else { return NO_INTERFACE };
            if kind != UNKNOWN {
                let mut out = Out::new(QUERY);
                out.full(proxy.number).bytes(&kind);
                if let Err(error) = proxy.peer.ask(out) {
                    return error;
                }
            }
            facet(proxy, shape)
        }
    };
    proxy.count.fetch_add(1, SeqCst);
    result.write(found);
    OK
}
unsafe extern "system" fn facet_hold(this: *mut Facet) -> u32 {
    (*(*this).proxy).count.fetch_add(1, SeqCst) + 1
}
unsafe extern "system" fn facet_release(this: *mut Facet) -> u32 {
    let_go((*this).proxy)
}
#[bridge::callback]
unsafe extern "system" fn factory_create(this: *mut Facet, outer: u64, kind: *const Guid, result: *mut u64) -> u32 {
    if result.is_null() || kind.is_null() {
        return NULL_POINTER;
    }
    result.write(0);
    if outer != 0 {
        return NO_AGGREGATION;
    }
    let proxy = &*(*this).proxy;
    let mut out = Out::new(CREATE);
    out.full(proxy.number).bytes(&*kind);
    match proxy.peer.ask(out).and_then(|answer| unpack(&*kind, &mut In(&answer, &proxy.peer))) {
        Ok(object) => {
            result.write(object as u64);
            OK
        }
        Err(error) => error,
    }
}
pub unsafe fn class(peer: &Arc<Peer>, class: &Guid, interface: &Guid) -> Result<u64, u32> {
    let mut out = Out::new(CLASS);
    out.bytes(class).bytes(interface);
    let answer = peer.ask(out)?;
    unpack(interface, &mut In(&answer, peer)).map(|object| object as u64)
}

fn is_out(flags: u16) -> bool {
    flags & typen::OUT != 0
}
/// Ohne Angabe geht ein Wert hinein.
fn is_in(flags: u16) -> bool {
    flags & typen::IN != 0 || !is_out(flags)
}
/// Jemand hat eine Methode eines Stellvertreters gerufen. Zurück kommen ihr Ergebnis und wie viele Wörter sie bekommen hat.
pub unsafe fn called(place: usize, words: *mut usize, float: &mut dyn FnMut(usize) -> usize) -> (usize, usize) {
    let facet = &*(words.read() as *const Facet);
    let Some(Some(method)) = facet.shape.methods.get(place) else { return (com::NOT_IMPLEMENTED as usize, 1) };
    let count = 1 + method.values.iter().map(|value| shape::words(&value.kind).unwrap_or(1)).sum::<usize>();
    let result = send(facet, method, place, words, float).unwrap_or_else(|error| {
        // Was nur herauskommen sollte, ist dann leer.
        let mut at = 1;
        for value in &method.values {
            if let Some(inner) = target(&value.kind).filter(|_| !is_in(value.flags)) {
                let place = words.add(at).read() as *mut u8;
                if let Ok(size) = size(inner).map(|size| if place.is_null() { 0 } else { size }) {
                    core::ptr::write_bytes(place, 0, size);
                }
            }
            at += shape::words(&value.kind).unwrap_or(1);
        }
        error
    });
    (result as usize, count)
}
unsafe fn send(facet: &Facet, method: &Method, place: usize, words: *mut usize, float: &mut dyn FnMut(usize) -> usize) -> Result<u32, u32> {
    let proxy = &*facet.proxy;
    let mut out = Out::new(CALL);
    out.full(proxy.number).bytes(&facet.shape.guid).long(place as u32);
    let mut sack = Sack { peer: &proxy.peer };
    let mut at = 1;
    for value in &method.values {
        let word = words.add(at);
        if let Some(inner) = target(&value.kind) {
            let place = word.read() as *const u8;
            out.flag(!place.is_null());
            if !place.is_null() && is_in(value.flags) {
                pack(inner, place, &mut out, &mut sack)?;
            }
        } else if by_address(&value.kind) {
            pack(&value.kind, word.read() as *const u8, &mut out, &mut sack)?;
        } else if is_float(&value.kind) && size_of::<usize>() == 8 {
            let bits = float(at);
            pack(&value.kind, (&raw const bits).cast(), &mut out, &mut sack)?;
        } else {
            pack(&value.kind, word.cast::<u8>(), &mut out, &mut sack)?;
        }
        at += shape::words(&value.kind)?;
    }
    let answer = proxy.peer.ask(out)?;
    let mut from = In(&answer, &proxy.peer);
    let result = from.long()?;
    let (mut at, mut trouble) = (1, Ok(()));
    for value in &method.values {
        if let Some(inner) = target(&value.kind).filter(|_| is_out(value.flags)) {
            let place = words.add(at).read() as *mut u8;
            if !place.is_null() && trouble.is_ok() {
                if is_in(value.flags) {
                    clear(inner, place)?;
                }
                trouble = super::values::unpack(inner, place, &mut from);
            }
        }
        at += shape::words(&value.kind)?;
    }
    trouble.map(|()| result)
}

/// Ein eigenes Objekt, das andere Programme in der Hand halten
struct Export {
    /// Seine `IUnknown`. Daran erkennt man es wieder.
    object: u64,
    home: Home,
    /// Programme und wie oft sie es bekommen haben
    holders: BTreeMap<u32, u32>,
    faces: BTreeMap<Guid, u64>,
}
impl Export {
    unsafe fn release(self) {
        self.faces.values().for_each(|&face| com::release(face));
        com::release(self.object);
    }
}
struct Exports {
    all: BTreeMap<u64, Export>,
    next: u64,
}
static EXPORTS: Mutex<Exports> = Mutex::new(Exports { all: BTreeMap::new(), next: 1 });

/// Wohin Objekte gehen, die jemand mit einpackt
pub struct Sack<'a> {
    pub peer: &'a Arc<Peer>,
}
const NOTHING: u8 = 0;
const MINE: u8 = 1;
const YOURS: u8 = 2;
impl Sack<'_> {
    pub unsafe fn pack(&mut self, object: usize, interface: &Guid, to: &mut Out) -> Result<(), u32> {
        let object = object as u64;
        if object == 0 {
            to.bytes(&[NOTHING]);
            return Ok(());
        }
        // Was von dort kommt, geht als das Original zurück und nicht als Stellvertreter eines Stellvertreters.
        if let Some(proxy) = proxy_of(object).filter(|proxy| Arc::ptr_eq(&proxy.peer, self.peer)) {
            to.bytes(&[YOURS]).full(proxy.number).bytes(interface);
            return Ok(());
        }
        let mut face = 0;
        let answer = com::query(object, interface, &mut face);
        if (answer as i32) < 0 || face == 0 {
            return Err(if (answer as i32) < 0 { answer } else { NO_INTERFACE });
        }
        let number = export(face, interface, self.peer.process);
        com::release(face);
        to.bytes(&[MINE]).full(number?).bytes(interface);
        Ok(())
    }
}
unsafe fn export(face: u64, interface: &Guid, process: u32) -> Result<u64, u32> {
    shape(interface).ok_or(UNKNOWN_SHAPE)?;
    station::open()?;
    let mut object = 0;
    let answer = com::query(face, &UNKNOWN, &mut object);
    if (answer as i32) < 0 || object == 0 {
        return Err(com::FAILED);
    }
    let home = if passing::everywhere(face) { Home::Free } else { home().unwrap_or(Home::Free) };
    settle(Some(home));
    com::hold(face);
    let (number, spare) = {
        let mut exports = EXPORTS.lock();
        let known = exports.all.iter().find(|(_, export)| export.object == object).map(|(&number, _)| number);
        let number = known.unwrap_or(exports.next);
        if known.is_none() {
            exports.next += 1;
            exports.all.insert(number, Export { object, home, holders: BTreeMap::new(), faces: BTreeMap::new() });
        }
        let export = exports.all.get_mut(&number).unwrap();
        *export.holders.entry(process).or_insert(0) += 1;
        let twice = export.faces.contains_key(interface);
        if !twice {
            export.faces.insert(*interface, face);
        }
        (number, [if known.is_some() { object } else { 0 }, if twice { face } else { 0 }])
    };
    spare.into_iter().for_each(|spare| com::release(spare));
    Ok(number)
}
/// Packt ein Objekt aus. Danach gehört es dem Aufrufer.
pub unsafe fn unpack(interface: &Guid, from: &mut In) -> Result<usize, u32> {
    let kind = from.array::<1>()?[0];
    if kind == NOTHING {
        return Ok(0);
    }
    let (number, guid) = (from.full()?, from.array::<16>()?);
    if guid != *interface || !matches!(kind, MINE | YOURS) {
        return Err(BAD_MESSAGE);
    }
    if kind == YOURS {
        return own(number, interface, from.1.process).map(|object| object as usize);
    }
    let proxy = adopt(from.1, number);
    // `IUnknown` kommt immer zuerst dran, daran hängt, ob zwei Zeiger dasselbe Objekt meinen.
    if let Some(unknown) = shape(&UNKNOWN) {
        facet(&*proxy, unknown);
    }
    match shape(interface) {
        Some(shape) => Ok(facet(&*proxy, shape) as usize),
        None => {
            let_go(proxy);
            Err(UNKNOWN_SHAPE)
        }
    }
}
/// Ein eigenes Objekt nach seiner Nummer, mit einer Bindung für den Aufrufer. Nur wer es bekommen hat, darf danach fragen.
unsafe fn own(number: u64, interface: &Guid, process: u32) -> Result<u64, u32> {
    let (object, found) = {
        let exports = EXPORTS.lock();
        let export = exports.all.get(&number).filter(|export| export.holders.contains_key(&process)).ok_or(DISCONNECTED)?;
        let face = export.faces.get(interface).copied();
        let object = face.unwrap_or(export.object);
        // Zählen ist harmlos. Nach der Sperre könnte das andere Programm es schon loslassen.
        com::hold(object);
        (object, face.is_some())
    };
    if found {
        return Ok(object);
    }
    let mut face = 0;
    let answer = com::query(object, interface, &mut face);
    com::release(object);
    if answer as i32 >= 0 && face != 0 { Ok(face) } else { Err(NO_INTERFACE) }
}
fn home_of(number: u64) -> Result<Home, u32> {
    EXPORTS.lock().all.get(&number).map(|export| export.home).ok_or(DISCONNECTED)
}
unsafe fn at_home(pipe: u64, home: Home, mut work: impl FnMut() -> Result<Out, u32>) -> Result<Out, u32> {
    let mut answer = Err(DISCONNECTED);
    run_at(home, &mut || answer = caller::within(pipe, &mut work));
    answer
}

/// Beantwortet einen Auftrag, der über diese Leitung kam.
pub unsafe fn answer(mut from: In, pipe: u64) -> Vec<u8> {
    let mut out = Out::default();
    match answer_one(&mut from, pipe) {
        Ok(answer) => out.long(0).bytes(&answer.0),
        // Ein Fehler ist nie 0, sonst suchte die andere Seite dahinter etwas.
        Err(error) => out.long(if error == 0 { com::FAILED } else { error }),
    };
    out.0
}
unsafe fn answer_one(from: &mut In, pipe: u64) -> Result<Out, u32> {
    let (kind, peer) = (from.array::<1>()?[0], from.1);
    match kind {
        CALL => {
            let (number, guid, place) = (from.full()?, from.array::<16>()?, from.long()? as usize);
            let shape = shape(&guid).ok_or(UNKNOWN_SHAPE)?;
            let method = shape.methods.get(place).and_then(Option::as_ref).ok_or(com::NOT_IMPLEMENTED)?;
            let rest = from.0;
            at_home(pipe, home_of(number)?, || {
                let object = own(number, &guid, peer.process)?;
                let answer = perform(object, method, place, In(rest, peer));
                com::release(object);
                answer
            })
        }
        QUERY => {
            let (number, guid) = (from.full()?, from.array::<16>()?);
            shape(&guid).ok_or(NO_INTERFACE)?;
            at_home(pipe, home_of(number)?, || {
                let face = own(number, &guid, peer.process)?;
                let spare = {
                    let mut exports = EXPORTS.lock();
                    match exports.all.get_mut(&number) {
                        Some(export) if !export.faces.contains_key(&guid) => {
                            export.faces.insert(guid, face);
                            0
                        }
                        _ => face,
                    }
                };
                com::release(spare);
                Ok(Out::default())
            })
        }
        RELEASE => {
            let (number, count) = (from.full()?, from.long()?);
            let gone = {
                let mut exports = EXPORTS.lock();
                let export = exports.all.get_mut(&number).ok_or(DISCONNECTED)?;
                let left = export.holders.get(&peer.process).copied().ok_or(DISCONNECTED)?.saturating_sub(count);
                if left > 0 {
                    export.holders.insert(peer.process, left);
                } else {
                    export.holders.remove(&peer.process);
                }
                if export.holders.is_empty() { exports.all.remove(&number) } else { None }
            };
            // Vor der Antwort: Danach darf sich der andere darauf verlassen, dass sein Objekt weg ist.
            drop_all(gone);
            Ok(Out::default())
        }
        CLASS => {
            let (class, interface) = (from.array::<16>()?, from.array::<16>()?);
            let (object, home) = classes::outside(&class).ok_or(CLASS_NOT_REGISTERED)?;
            at_home(pipe, home, || {
                let mut out = Out::default();
                let answer = Sack { peer }.pack(object as usize, &interface, &mut out);
                com::release(object);
                answer.map(|()| core::mem::take(&mut out))
            })
        }
        CREATE => {
            let (number, interface) = (from.full()?, from.array::<16>()?);
            at_home(pipe, home_of(number)?, || {
                let factory = own(number, &FACTORY, peer.process)?;
                let mut object = 0;
                let answer = bridge::call!(com::address(factory, 3); unsafe extern "system" fn(u64, u64, *const Guid, *mut u64) -> u32; factory, 0, &raw const interface, &raw mut object);
                com::release(factory);
                if (answer as i32) < 0 {
                    return Err(answer);
                }
                let mut out = Out::default();
                let packed = Sack { peer }.pack(object as usize, &interface, &mut out);
                com::release(object);
                packed.map(|()| out)
            })
        }
        _ => Err(BAD_MESSAGE),
    }
}
/// Ruft die Methode mit den Werten aus der Nachricht.
unsafe fn perform(object: u64, method: &Method, place: usize, mut from: In) -> Result<Out, u32> {
    /// Groß genug für jeden Wert, auch für eine Variante
    type Cell = [u64; 3];
    let mut cells: Vec<Cell> = alloc::vec![[0; 3]; method.values.len()];
    let mut words = alloc::vec![object as usize];
    let mut read = || {
        for (value, cell) in method.values.iter().zip(&mut cells) {
            let cell = (&raw mut *cell).cast::<u8>();
            if let Some(inner) = target(&value.kind) {
                let there = from.flag()?;
                if there {
                    size(inner)?;
                    if is_in(value.flags) {
                        super::values::unpack(inner, cell, &mut from)?;
                    }
                }
                words.push(if there { cell as usize } else { 0 });
                continue;
            }
            super::values::unpack(&value.kind, cell, &mut from)?;
            if by_address(&value.kind) {
                words.push(cell as usize);
            } else {
                (0..shape::words(&value.kind)?).for_each(|i| words.push(cell.cast::<usize>().add(i).read()));
            }
        }
        Ok(())
    };
    let mut answer: Result<(), u32> = read();
    let mut out = Out::default();
    if answer.is_ok() {
        let given: Vec<bool> = {
            let mut at = 1;
            method.values.iter().map(|value| {
                let there = words[at] != 0;
                at += shape::words(&value.kind).unwrap_or(1);
                there
            }).collect()
        };
        let result = thunk::invoke(com::address(object, place), &mut words);
        out.long(result as u32);
        for ((value, cell), there) in method.values.iter().zip(&cells).zip(given) {
            if let Some(inner) = target(&value.kind).filter(|_| there && is_out(value.flags) && answer.is_ok()) {
                answer = pack(inner, (&raw const *cell).cast(), &mut out, &mut Sack { peer: from.1 });
            }
        }
    }
    // Leere Plätze sind 0, also schadet Aufräumen dort nicht.
    for (value, cell) in method.values.iter().zip(&mut cells) {
        _ = clear(target(&value.kind).unwrap_or(&value.kind), (&raw mut *cell).cast());
    }
    answer.map(|()| out)
}
/// Worauf ein Zeiger zeigt. Ein Zeiger auf ein Objekt ist selbst ein Wert.
fn target(kind: &Type) -> Option<&Type> {
    match kind {
        Type::Pointer(inner) if object(kind).is_none() => Some(inner),
        _ => None,
    }
}
/// Zu groß für ein Register, dann steht dort seine Adresse.
fn by_address(kind: &Type) -> bool {
    size_of::<usize>() == 8 && size(kind).is_ok_and(|size| size > 8)
}

unsafe fn drop_all(gone: impl IntoIterator<Item = Export>) {
    for export in gone {
        let home = export.home;
        let mut export = Some(export);
        run_at(home, &mut || if let Some(export) = export.take() { export.release() });
    }
}
unsafe fn take(which: impl Fn(&mut Export) -> bool) -> Vec<Export> {
    let mut exports = EXPORTS.lock();
    let numbers: Vec<u64> = exports.all.iter_mut().filter_map(|(&number, export)| which(export).then_some(number)).collect();
    numbers.into_iter().filter_map(|number| exports.all.remove(&number)).collect()
}
/// Ein Programm ist weg und braucht nichts mehr von hier.
pub unsafe fn forget(process: u32) {
    let gone = take(|export| export.holders.remove(&process).is_some() && export.holders.is_empty());
    drop_all(gone);
}
pub unsafe fn leave(home: Home) {
    let gone = take(|export| export.home == home);
    drop_all(gone);
}
/// Trennt ein eigenes Objekt von allen, die es woanders in der Hand halten.
pub unsafe fn disconnect(object: u64) {
    let mut unknown = 0;
    if com::query(object, &UNKNOWN, &mut unknown) as i32 >= 0 {
        let gone = take(|export| export.object == unknown);
        com::release(unknown);
        drop_all(gone);
    }
}
