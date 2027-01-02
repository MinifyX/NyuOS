// SPDX-License-Identifier: GPL-2.0-or-later
//! Lädt Bibliotheken und verbindet sie mit dem Programm.
//!
//! Das passiert absichtlich hier und nicht im Kernel: Eine kaputte oder bösartige Datei
//! kann so höchstens dem Programm schaden, das sie lädt.
use crate::{records::{self, Record}, sync::{CriticalSection, *}, unwind::Function, *};
use alloc::{boxed::Box, format, string::String, vec::Vec};
use base::text;
use core::{cell::UnsafeCell, ptr::null_mut, sync::atomic::{AtomicBool, AtomicPtr, AtomicUsize, Ordering::*}};
use nt::{access::*, *};

const EXPORTS: usize = 0;
const IMPORTS: usize = 1;
const FUNCTIONS: usize = 3;
const THREAD_LOCAL: usize = 9;
const DOT_NET: usize = 14;
const PAGE: u64 = 4096;
const SYSTEM: &str = r"C:\Windows\System32\";
/// Wo die Bibliotheken für dieses Programm wirklich liegen
#[cfg(target_arch = "x86_64")]
const LIBRARIES: &str = SYSTEM;
#[cfg(target_arch = "x86")]
const LIBRARIES: &str = r"C:\Windows\SysWOW64\";
/// Größe eines Zeigers in der Datei und wo hinter dem Kopf die Verzeichnisse stehen
const WORD: u64 = size_of::<Word>() as u64;
const DIRECTORIES: u64 = if WORD == 8 { 24 + 112 } else { 24 + 96 };

const PROCESS_DETACH: u32 = 0;
const PROCESS_ATTACH: u32 = 1;
const THREAD_ATTACH: u32 = 2;
const THREAD_DETACH: u32 = 3;

pub struct Module {
    pub base: u64,
    pub size: u64,
    entry: u64,
    /// Kleingeschrieben, ohne Pfad
    name: [u8; 64],
    name_length: usize,
    /// Danach steht immer noch eine 0.
    path: [u16; 261],
    path_length: usize,
    functions: (*const Function, usize),
    /// Nummer des threadeigenen Speichers und seine Beschreibung
    tls: Option<(usize, Tls)>,
    /// Nur mit der Sperre des Laders anfassen
    life: UnsafeCell<Life>,
    record: Box<UnsafeCell<Record>>,
}
/// Wer ein Modul noch braucht
#[derive(Default)]
struct Life {
    /// So oft hat das Programm es selbst geladen.
    uses: usize,
    /// So viele andere Module holen sich etwas daraus.
    users: usize,
    /// Von Anfang an dabei oder ein Teil des Systems: bleibt immer
    pinned: bool,
    /// Als wievieltes es fertig war. 0: noch nicht. Verabschiedet wird rückwärts.
    order: usize,
    leaving: bool,
    /// Es selbst oder etwas, das es braucht, wollte nicht starten. Dann ist es schon weg oder unauffindbar.
    broken: bool,
    needs: Vec<&'static Module>,
}
#[derive(Clone, Copy)]
struct Tls {
    start: u64,
    end: u64,
    callbacks: u64,
    zeros: u64,
}
impl Module {
    pub fn name(&self) -> &str {
        core::str::from_utf8(&self.name[..self.name_length]).unwrap_or("")
    }
    pub fn contains(&self, address: u64) -> bool {
        address >= self.base && address - self.base < self.size
    }
    unsafe fn directory(&self, index: usize) -> (u64, u64) {
        let header = self.base + u64::from(self.read::<u32>(0x3c));
        let count = ((header + DIRECTORIES - 4) as *const u32).read() as usize;
        if index >= count {
            return (0, 0);
        }
        let entry = (header + DIRECTORIES) as *const [u32; 2];
        let [at, size] = entry.add(index).read();
        if at == 0 || u64::from(at) + u64::from(size) > self.size { (0, 0) } else { (at.into(), size.into()) }
    }
    /// Nur Zwischencode von .NET: Darin gibt es nichts zu verbinden und nichts, das der Prozessor ausführt. Das macht alles die Laufzeit.
    unsafe fn is_dot_net(&self) -> bool {
        let (at, size) = self.directory(DOT_NET);
        size >= 20 && self.read::<u32>(at + 16) & 1 != 0
    }
    unsafe fn read<T: Copy>(&self, offset: u64) -> T {
        if offset + size_of::<T>() as u64 > self.size {
            die(Status::INVALID_IMAGE_FORMAT, format_args!("{} ist beschädigt", self.name()));
        }
        ((self.base + offset) as *const T).read_unaligned()
    }
    unsafe fn text(&self, offset: u64) -> &'static str {
        self.read::<u8>(offset);
        let bytes = text::slice((self.base + offset) as *const u8);
        core::str::from_utf8(bytes).unwrap_or("?")
    }

    /// Trägt es in die Listen ein, die Programme lesen.
    unsafe fn note(&self, flags: u32) {
        let path = &self.path[..self.path_length];
        let time = self.read(u64::from(self.read::<u32>(0x3c)) + 8);
        records::add(self.record.get(), records::About { base: self.base, entry: self.entry, size: self.size, path, name: &path[last_part(path)..],
            flags, has_tls: self.tls.is_some(), time });
    }
    /// Was nach dem Entladen von ihm bleibt
    unsafe fn last_words(&self) -> crate::gone::Gone {
        let header = u64::from(self.read::<u32>(0x3c));
        let mut name = [0; 32];
        let whole = &self.path[last_part(&self.path[..self.path_length])..self.path_length];
        let length = whole.len().min(name.len());
        name[..length].copy_from_slice(&whole[..length]);
        // VS_FIXEDFILEINFO steht auf einer durch vier teilbaren Stelle, an dritter Stelle die Dateiversion.
        let (at, size) = self.directory(2);
        let facts = (at..(at + size).saturating_sub(16)).step_by(4).find(|&at| self.read::<u32>(at) == 0xfeef_04bd);
        crate::gone::Gone { base: self.base as Word, size: self.size as Word, number: 0, time: self.read(header + 8), sum: self.read(header + 88), name,
            version: facts.map_or([0; 2], |at| self.read(at + 8)) }
    }
    /// Es ist fertig geladen.
    unsafe fn ready(&self) {
        self.life().order = MODULES.order.fetch_add(1, Relaxed) + 1;
        records::started(self.record.get());
    }
    #[allow(clippy::mut_from_ref)]
    unsafe fn life(&self) -> &mut Life {
        &mut *self.life.get()
    }
    /// Solange es dieses Modul gibt, bleibt auch `other`.
    unsafe fn needs(&self, other: &'static Module) {
        if self.base != other.base && !self.life().needs.iter().any(|known| known.base == other.base) {
            self.life().needs.push(other);
            other.life().users += 1;
        }
    }

    /// Steht `handler` in der Liste aller Ausnahmebehandler? Wer keine Liste hat, dem ist es egal.
    #[cfg(target_arch = "x86")]
    pub unsafe fn allows_handler(&self, handler: u32) -> bool {
        const LOAD_CONFIG: usize = 10;
        const NO_HANDLERS: u16 = 0x400;
        let header = u64::from(self.read::<u32>(0x3c));
        if self.read::<u16>(header + 24 + 70) & NO_HANDLERS != 0 {
            return false;
        }
        let (at, _) = self.directory(LOAD_CONFIG);
        if at == 0 || self.read::<u32>(at) < 0x48 {
            return true;
        }
        let [table, count]: [u32; 2] = self.read(at + 0x40);
        let Some(table) = u64::from(table).checked_sub(self.base).filter(|&table| table < self.size) else { return true };
        let wanted = (u64::from(handler) - self.base) as u32;
        count == 0 || (0..u64::from(count)).any(|i| self.read::<u32>(table + 4 * i) == wanted)
    }

    /// Bei eigenen Bibliotheken gelten nur vergebene Nummern. Sonst bekäme ein Programm, das etwas Fehlendes sucht, irgendeine Funktion.
    fn has_number(&self, number: u32) -> bool {
        let is_own = PROTECTED.iter().any(|own| self.name().eq_ignore_ascii_case(own));
        let library = self.name().rsplit_once('.').map_or(self.name(), |(library, _)| library);
        !is_own || NUMBERS.iter().any(|(name, list)| library.eq_ignore_ascii_case(name) && list.iter().any(|one| one.1 == number))
    }
    /// Adresse einer Funktion, die dieses Modul anbietet.
    unsafe fn export(&self, wanted: Wanted, depth: u32) -> Option<u64> {
        // Die eigene `kernelbase` ist leer, alles darin steht in der `kernel32`.
        if self.name() == "kernelbase.dll" && in_system(&self.path[..self.path_length]) {
            return find("kernel32.dll")?.export(wanted, depth);
        }
        let (table, length) = self.directory(EXPORTS);
        if table == 0 {
            return None;
        }
        let [first, functions, names, addresses, name_table, ordinals]: [u32; 6] = self.read(table + 16);
        let index = match wanted {
            Wanted::Number(number) if !self.has_number(number.into()) => return None,
            Wanted::Number(number) => u32::from(number).checked_sub(first)?,
            Wanted::Name(name) => {
                let (mut low, mut high) = (0, names);
                loop {
                    if low == high {
                        return None;
                    }
                    let middle = low + (high - low) / 2;
                    let at = self.read::<u32>(u64::from(name_table) + 4 * u64::from(middle));
                    match self.text(at.into()).cmp(name) {
                        core::cmp::Ordering::Less => low = middle + 1,
                        core::cmp::Ordering::Greater => high = middle,
                        core::cmp::Ordering::Equal => {
                            break self.read::<u16>(u64::from(ordinals) + 2 * u64::from(middle)).into();
                        }
                    }
                }
            }
        };
        if index >= functions {
            return None;
        }
        let at = u64::from(self.read::<u32>(u64::from(addresses) + 4 * u64::from(index)));
        if at == 0 {
            return None;
        }
        if !(table..table + length).contains(&at) {
            return Some(self.base + at);
        }
        // Zeigt auf einen Text wie "ntdll.RtlUnwind": Die Funktion steht woanders.
        let (library, name) = self.text(at).rsplit_once('.')?;
        let target = load(library, Search::default(), depth + 1).ok()?;
        self.needs(target);
        let wanted = match name.strip_prefix('#').and_then(|n| n.parse().ok()) {
            Some(number) => Wanted::Number(number),
            None => Wanted::Name(name),
        };
        target.export(wanted, depth + 1)
    }
}
#[derive(Clone, Copy)]
enum Wanted<'a> {
    Name(&'a str),
    Number(u16),
}

/// Geladene Module. Jeder darf ohne Sperre lesen, auch mitten in einer Ausnahme. Platz 0 ist das Programm, Platz 1 diese
/// Bibliothek. Geht eines, bleibt sein Platz leer, bis hinten keiner mehr frei ist.
const PLACES: usize = 1024;
struct Modules {
    list: [AtomicPtr<Module>; PLACES],
    count: AtomicUsize,
    /// Beschreibungen von Entladenem. Vielleicht liest gerade noch jemand darin, frei werden sie deshalb erst viel später.
    old: UnsafeCell<Vec<&'static Module>>,
    /// Zählt mit, wie viele fertig wurden
    order: AtomicUsize,
    /// Schon verbunden, aber noch nicht gestartet, in der Reihenfolge, in der sie dran sind. Nur mit der Sperre des Laders anfassen
    waiting: UnsafeCell<Vec<&'static Module>>,
}
unsafe impl Sync for Modules {}
static MODULES: Modules = Modules { list: [const { AtomicPtr::new(null_mut()) }; PLACES], count: AtomicUsize::new(0),
    old: UnsafeCell::new(Vec::new()), order: AtomicUsize::new(0), waiting: UnsafeCell::new(Vec::new()) };
/// Das Programm läuft, alles davor Geladene gehört fest dazu.
static RUNNING: AtomicBool = AtomicBool::new(false);

pub fn modules() -> impl DoubleEndedIterator<Item = &'static Module> {
    MODULES.list[..MODULES.count.load(Acquire)].iter().filter_map(|place| unsafe { place.load(Acquire).as_ref() })
}
/// Die fertigen Module in der Reihenfolge, in der sie es wurden
unsafe fn in_order() -> Vec<&'static Module> {
    let mut all: Vec<_> = modules().filter(|module| module.life().order != 0).collect();
    all.sort_by_key(|module| module.life().order);
    all
}
fn add(module: Module) -> Result<&'static Module, Status> {
    let count = MODULES.count.load(Relaxed);
    let index = match count {
        PLACES => MODULES.list.iter().position(|place| place.load(Relaxed).is_null()).ok_or(Status::INSUFFICIENT_RESOURCES)?,
        count => count,
    };
    let module = Box::into_raw(Box::new(module));
    MODULES.list[index].store(module, Release);
    if index == count {
        MODULES.count.store(count + 1, Release);
    }
    let module = unsafe { &*module };
    unsafe { module.note(if index == 0 { 0 } else { records::IS_LIBRARY }) };
    Ok(module)
}
/// Nimmt ein Modul aus dem Speicher und lässt los, was es brauchte. Niemand darf es mehr benutzen.
unsafe fn remove(module: &'static Module) {
    let place = MODULES.list.iter().find(|place| core::ptr::eq(place.load(Relaxed), module));
    if let Some(place) = place {
        place.store(null_mut(), Release);
    }
    (*MODULES.waiting.get()).retain(|other| !core::ptr::eq(*other, module));
    records::remove(module.record.get());
    if let Some((index, _)) = module.tls {
        for thread in (*THREADS.0.get()).iter() {
            let block = ((thread + TEB_TLS) as *const *mut *mut u8).read().add(index);
            heap::RtlFreeHeap(&raw mut heap::MAIN, 0, block.replace(null_mut()));
        }
    }
    crate::gone::note(module.last_words());
    drop(Area(module.base));
    let needs = core::mem::take(&mut module.life().needs);
    let old = &mut *MODULES.old.get();
    old.push(module);
    if old.len() > 64 {
        drop(Box::from_raw((&raw const *old.remove(0)).cast_mut()));
    }
    for other in needs {
        other.life().users -= 1;
        leave(other);
    }
}
/// Entlädt ein Modul, wenn es niemand mehr braucht.
unsafe fn leave(module: &'static Module) {
    let life = module.life();
    if life.pinned || life.leaving || life.uses + life.users > 0 {
        return;
    }
    life.leaving = true;
    if life.order != 0 {
        call(module, PROCESS_DETACH, false);
    }
    remove(module);
}

/// Nur einer lädt gleichzeitig, und solange starten und enden auch keine Threads.
struct LoaderLock(UnsafeCell<CriticalSection>);
unsafe impl Sync for LoaderLock {}
#[cfg(target_arch = "x86_64")]
const PEB_LOADER_LOCK: u64 = 0x110;
#[cfg(target_arch = "x86")]
const PEB_LOADER_LOCK: u64 = 0xa0;
static LOADER: LoaderLock = LoaderLock(UnsafeCell::new(unsafe { core::mem::zeroed() }));
/// Für alle, die sie von außen nehmen
pub fn section() -> *mut CriticalSection {
    LOADER.0.get()
}
struct LoaderGuard;
fn lock() -> LoaderGuard {
    unsafe { RtlEnterCriticalSection(LOADER.0.get()) };
    LoaderGuard
}
impl Drop for LoaderGuard {
    fn drop(&mut self) {
        unsafe { RtlLeaveCriticalSection(LOADER.0.get()) };
    }
}

#[cfg(target_arch = "x86_64")]
/// Tabelle für die Adresse, auch aus `RtlAddFunctionTable`.
pub fn functions(pc: u64) -> Option<(u64, &'static [Function])> {
    unsafe {
        if let Some(module) = modules().find(|m| m.contains(pc)) {
            if module.functions.1 > 0 {
                return Some((module.base, core::slice::from_raw_parts(module.functions.0, module.functions.1)));
            }
        }
        extra().filter_map(|place| *place).find_map(|Extra { base, end, table, count }| {
            if pc < base || pc >= end {
                return None;
            }
            let table = core::slice::from_raw_parts(table as *const Function, count);
            let at = u32::try_from(pc - base).ok()?;
            table.iter().any(|f| (f.start..f.end).contains(&at)).then_some((base, table))
        })
    }
}
/// Eine Tabelle, die das Programm für selbst erzeugten Code anmeldet
#[cfg(target_arch = "x86_64")]
#[derive(Clone, Copy)]
struct Extra {
    base: u64,
    end: u64,
    table: usize,
    count: usize,
}
/// Mono meldet für jedes Stück Code eine eigene an, es dürfen also beliebig viele sein. Ein voller Block bekommt einen Nachfolger. Freigegeben
/// wird keiner, denn beim Suchen hält niemand die Sperre.
#[cfg(target_arch = "x86_64")]
struct Tables {
    places: UnsafeCell<[Option<Extra>; 64]>,
    next: core::sync::atomic::AtomicPtr<Tables>,
}
#[cfg(target_arch = "x86_64")]
unsafe impl Sync for Tables {}
#[cfg(target_arch = "x86_64")]
impl Tables {
    const fn new() -> Self {
        Tables { places: UnsafeCell::new([None; 64]), next: core::sync::atomic::AtomicPtr::new(null_mut()) }
    }
}
#[cfg(target_arch = "x86_64")]
static EXTRA: Tables = Tables::new();
/// Alle Plätze, auch die freien
#[cfg(target_arch = "x86_64")]
unsafe fn extra() -> impl Iterator<Item = *mut Option<Extra>> {
    let blocks = core::iter::successors(Some(&raw const EXTRA), |block| {
        let next = (**block).next.load(core::sync::atomic::Ordering::Acquire);
        (!next.is_null()).then_some(next.cast_const())
    });
    blocks.flat_map(|block| (0..64).map(move |i| (*block).places.get().cast::<Option<Extra>>().add(i)))
}
/// Nur mit der Sperre des Laders
#[cfg(target_arch = "x86_64")]
unsafe fn announce_table(new: Extra) -> *mut Option<Extra> {
    let place = extra().find(|place| (**place).is_none()).unwrap_or_else(|| {
        let mut last = &raw const EXTRA;
        while !(*last).next.load(core::sync::atomic::Ordering::Acquire).is_null() {
            last = (*last).next.load(core::sync::atomic::Ordering::Acquire);
        }
        let block = Box::into_raw(Box::new(Tables::new()));
        (*last).next.store(block, core::sync::atomic::Ordering::Release);
        (*block).places.get().cast()
    });
    place.write(Some(new));
    place
}
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlAddFunctionTable(table: usize, count: u32, base: u64) -> u8 {
    let _guard = lock();
    announce_table(Extra { base, end: u64::MAX, table, count: count as usize });
    1
}
/// Tabellen, die noch wachsen. Was herauskommt, ist die Adresse ihres Platzes.
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlAddGrowableFunctionTable(number: *mut usize, table: usize, count: u32, most: u32, base: u64, end: u64) -> Status {
    if table == 0 || count > most || base >= end {
        return Status::INVALID_PARAMETER;
    }
    let _guard = lock();
    number.write(announce_table(Extra { base, end, table, count: count as usize }) as usize);
    Status::SUCCESS
}
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlGrowFunctionTable(number: usize, count: u32) {
    let _guard = lock();
    if let Some(Some(place)) = extra().find(|place| *place as usize == number).map(|place| &mut *place) {
        place.count = place.count.max(count as usize);
    }
}
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlDeleteGrowableFunctionTable(number: usize) {
    let _guard = lock();
    if let Some(place) = extra().find(|place| *place as usize == number) {
        *place = None;
    }
}
#[cfg(target_arch = "x86_64")]
#[bridge::export]
pub unsafe extern "system" fn RtlDeleteFunctionTable(table: usize) -> u8 {
    let _guard = lock();
    let found = extra().find(|place| (**place).is_some_and(|extra| extra.table == table));
    found.map(|place| *place = None).is_some().into()
}

fn last_part(path: &[u16]) -> usize {
    path.iter().rposition(|&c| c == u16::from(b'\\')).map_or(0, |at| at + 1)
}

/// Nimmt ein schon im Speicher liegendes Modul auf.
unsafe fn describe(base: u64, path: &[u16]) -> Module {
    let mut module = Module { base, size: PAGE, entry: 0, name: [0; 64], name_length: 0, path: [0; 261],
        path_length: path.len().min(260), functions: (null_mut(), 0), tls: None, life: UnsafeCell::new(Life::default()),
        record: Box::new(Record::EMPTY) };
    module.path[..module.path_length].copy_from_slice(&path[..module.path_length]);
    for (to, &from) in module.name.iter_mut().zip(&path[last_part(path)..]) {
        *to = u8::try_from(from).map_or(b'?', |c| c.to_ascii_lowercase());
        module.name_length += 1;
    }
    let optional = u64::from(module.read::<u32>(0x3c)) + 24;
    module.size = module.read::<u32>(optional + 56).into();
    let entry = module.read::<u32>(optional + 16);
    module.entry = if entry == 0 || module.is_dot_net() { 0 } else { base + u64::from(entry) };
    let (at, length) = module.directory(FUNCTIONS);
    if length > 0 {
        module.functions = ((base + at) as *const Function, length as usize / size_of::<Function>());
    }
    module
}

/// Reserviert die Nummer für threadeigenen Speicher und trägt sie im Modul ein.
unsafe fn prepare_tls(module: &mut Module) {
    let (at, length) = module.directory(THREAD_LOCAL);
    if length == 0 {
        return;
    }
    let [start, end, index, callbacks, zeros] = module.read::<[Word; 5]>(at).map(u64::from);
    let used = |number| modules().any(|m| m.tls.is_some_and(|(taken, _)| taken == number));
    let Some(number) = (0..TLS_PLACES).find(|&number| !used(number)) else {
        die(Status::INSUFFICIENT_RESOURCES, format_args!("Zu viele Bibliotheken mit threadeigenem Speicher"));
    };
    Writer::default().set(index, number as u32);
    module.tls = Some((number, Tls { start, end, callbacks, zeros: zeros & 0xffff_ffff }));
}

unsafe fn protect(start: u64, size: u64, protection: u32) -> Result<u32, Status> {
    let (mut start, mut size, mut old) = (start, size, 0);
    match NtProtectVirtualMemory(CURRENT_PROCESS, &mut start, &mut size, protection, &mut old) {
        Status::SUCCESS => Ok(old),
        error => Err(error),
    }
}
/// Schreibt auch in eigentlich nur lesbare Seiten. Was dafür beschreibbar wurde, bleibt es, bis es woanders weitergeht:
/// Tabellen mit Hunderten von Adressen stehen in ein, zwei Seiten, und jeder Wechsel kostet.
#[derive(Default)]
struct Writer {
    start: u64,
    end: u64,
    /// So war dieser Bereich vorher geschützt. Fehlt, wenn er ohnehin beschreibbar ist.
    old: Option<u32>,
}
impl Writer {
    unsafe fn set<T>(&mut self, address: u64, value: T) {
        let stop = address + size_of::<T>() as u64;
        if address < self.start || stop > self.end {
            self.finish();
            let mut region = [0; 6];
            NtQueryVirtualMemory(CURRENT_PROCESS, address, 0, &mut region, 48, null_mut());
            let end = region[0] + region[3];
            if region[4] >> 32 == PAGE_READWRITE.into() && stop <= end {
                (self.start, self.end) = (region[0], end);
            } else {
                let (start, end) = (address & !(PAGE - 1), stop.next_multiple_of(PAGE));
                match protect(start, end - start, PAGE_READWRITE) {
                    Ok(old) => (self.start, self.end, self.old) = (start, end, Some(old)),
                    Err(status) => die(status, format_args!("Speicher bei {address:x} lässt sich nicht ändern")),
                }
            }
        }
        (address as *mut T).write_unaligned(value);
    }
    unsafe fn finish(&mut self) {
        if let Some(old) = self.old.take() {
            let _ = protect(self.start, self.end - self.start, old);
        }
        (self.start, self.end) = (0, 0);
    }
}
impl Drop for Writer {
    fn drop(&mut self) {
        unsafe { self.finish() };
    }
}

/// Holt alle Funktionen, die ein Modul aus anderen braucht. Nennt jede fehlende, statt
/// bei der ersten aufzuhören.
unsafe fn connect(module: &Module, search: Search, depth: u32) -> Result<(), Status> {
    let (mut at, length) = module.directory(IMPORTS);
    if length == 0 || module.is_dot_net() {
        return Ok(());
    }
    let mut result = Ok(());
    let mut writer = Writer::default();
    loop {
        let [names, _time, _chain, library, addresses]: [u32; 5] = module.read(at);
        if library == 0 || addresses == 0 {
            return result;
        }
        let library = module.text(library.into());
        let source = match load(library, search, depth + 1) {
            Ok(source) => {
                module.needs(source);
                source
            }
            Err(status) => {
                complain(&format!("{}: Bibliothek {library} fehlt", module.name()));
                return Err(status);
            }
        };
        let names = if names == 0 { addresses } else { names };
        for i in 0.. {
            let entry: Word = module.read(u64::from(names) + WORD * i);
            if entry == 0 {
                break;
            }
            let wanted = match entry >> (Word::BITS - 1) {
                1 => Wanted::Number(entry as u16),
                _ => Wanted::Name(module.text(u64::from(entry & 0x7fff_ffff) + 2)),
            };
            match source.export(wanted, depth) {
                Some(address) => writer.set(module.base + u64::from(addresses) + WORD * i, address as Word),
                None => {
                    let name = match wanted {
                        Wanted::Name(name) => String::from(name),
                        Wanted::Number(number) => format!("Nummer {number}"),
                    };
                    complain(&format!("{}: {name} fehlt in {library}", module.name()));
                    result = Err(Status::ENTRYPOINT_NOT_FOUND);
                }
            }
        }
        at += 20;
    }
}

/// Moderne Programme nennen statt einer Bibliothek nur eine Gruppe von Funktionen.
fn real_name(name: &str) -> &str {
    match name {
        // Eine einzige C-Bibliothek mit allen Namen. Speicher, Dateien und Ausnahmen passen so
        // auch dann zusammen, wenn Programm und DLLs verschieden alt sind.
        "ucrtbase.dll" | "vcruntime140.dll" | "vcruntime140_1.dll" | "msvcr120.dll" | "msvcr110.dll"
            | "msvcr100.dll" | "msvcr90.dll" | "msvcr80.dll" => "msvcrt.dll",
        "msvcp140_1.dll" | "msvcp140_2.dll" | "msvcp140_atomic_wait.dll" | "msvcp140_codecvt_ids.dll" => "msvcp140.dll",
        "msvcp110.dll" => "msvcp120.dll",
        // Microsofts Zusätze zu Winsock
        "mswsock.dll" => "ws2_32.dll",
        "wintrust.dll" => "crypt32.dll",
        "msxml6.dll" => "msxml3.dll",
        "sspicli.dll" | "schannel.dll" | "security.dll" => "secur32.dll",
        "riched32.dll" | "msftedit.dll" => "riched20.dll",
        // Viele kleine Bibliotheken, zusammen in einer
        "version.dll" | "uxtheme.dll" | "dwmapi.dll" | "msimg32.dll" | "dbghelp.dll"
            | "sensapi.dll" | "iphlpapi.dll" | "winspool.drv" | "psapi.dll" | "rstrtmgr.dll" | "userenv.dll"
            | "bcryptprimitives.dll" | "cfgmgr32.dll" | "setupapi.dll" | "hid.dll" | "ktmw32.dll" | "propsys.dll" | "oleacc.dll"
            | "uiautomationcore.dll" | "d3d11.dll" | "d3dcompiler_47.dll" | "dxgi.dll" | "audioses.dll" | "avrt.dll" | "dhcpcsvc.dll" | "dnsapi.dll"
            | "netapi32.dll" | "credui.dll" | "powrprof.dll" | "wtsapi32.dll" | "winmm.dll" | "rpcrt4.dll" | "rasapi32.dll" | "pdh.dll" | "tbs.dll"
            | "bthprops.cpl" | "cryptui.dll" | "d3d12.dll" | "dcomp.dll" | "esent.dll" | "mf.dll" | "mfplat.dll" | "mfsensorgroup.dll" | "mfreadwrite.dll" | "mmdevapi.dll"
            | "imagehlp.dll" | "msdelta.dll" | "ndfapi.dll" | "tdh.dll" | "wevtapi.dll" | "winusb.dll" | "webservices.dll" | "wer.dll" | "wldap32.dll"
            | "xinput1_4.dll" | "xinput1_3.dll" | "xinput9_1_0.dll" | "dinput8.dll" | "qwave.dll" | "winscard.dll" | "xmllite.dll" | "dsound.dll" => "sysmisc.dll",
        "shcore.dll" => "user32.dll",
        // Pseudo consoles to take along. The one that comes with a program brings its own console, and that needs a driver of Windows.
        "conpty.dll" => "sysmisc.dll",
        // Aus der Zeit vor Windows 2000. Setups von NSIS holen sich `SHGetFolderPathW` bis heute dort.
        "shfolder.dll" => "shell32.dll",
        _ if name.starts_with("api-ms-win-shcore-scaling-") || name.starts_with("api-ms-win-ntuser-sysparams-") => "user32.dll",
        // Groups of functions from `cfgmgr32` and from `shell32`
        _ if name.starts_with("api-ms-win-devices-config-") => "sysmisc.dll",
        _ if name.starts_with("api-ms-win-shcore-obsolete-") => "shell32.dll",
        _ if name.starts_with("api-ms-win-crt-") => "msvcrt.dll",
        _ if name.starts_with("api-ms-win-security-") || name.starts_with("api-ms-win-service-") || name.starts_with("api-ms-win-core-registry-") => "advapi32.dll",
        _ if name.starts_with("api-ms-win-core-version-") || name.starts_with("api-ms-win-power-") => "sysmisc.dll",
        "combase.dll" => "ole32.dll",
        _ if name.starts_with("api-ms-win-core-winrt-") || name.starts_with("api-ms-win-core-com-") => "ole32.dll",
        _ if name.starts_with("api-ms-win-core-") || name.starts_with("api-ms-win-appmodel-") => "kernelbase.dll",
        _ => name,
    }
}
include!("../../numbers.rs");

/// Das steht bei uns in der `kernel32`, unter Windows aber nur in der `kernelbase`. Wer in der `kernel32` danach fragt, darf es nicht finden:
/// Programme erkennen daran, was für ein Windows sie vor sich haben.
const ONLY_IN_BASE: [&str; 23] = ["AppContainerFreeMemory", "AppContainerLookupMoniker", "AppContainerRegisterSid", "AppContainerUnregisterSid", "CompareObjectHandles",
    "CreateAppContainerToken", "DeriveCapabilitySidsFromName", "IsApiSetImplemented", "MapViewOfFile3", "PathCchAppend", "PathCchCanonicalize", "PathCchCombine", "PathCchRemoveBackslash", "PathCchRemoveExtension",
    "PathCchRemoveFileSpec", "QueryInterruptTime", "QueryInterruptTimePrecise", "QueryUnbiasedInterruptTimePrecise", "UnmapViewOfFile2", "VirtualAlloc2",
    "WaitOnAddress", "WakeByAddressAll", "WakeByAddressSingle"];

/// Diese kommen immer aus dem System, nie aus dem Ordner des Programms. Sonst käme eine dort abgelegte mit dessen Erlaubnis ins Netz.
const PROTECTED: [&str; 40] = ["ntdll.dll", "kernel32.dll", "kernelbase.dll", "msvcrt.dll", "msvcp140.dll", "msvcp120.dll", "msvcp100.dll", "user32.dll", "gdi32.dll",
    "advapi32.dll", "shell32.dll", "shlwapi.dll", "ole32.dll", "oleaut32.dll", "comdlg32.dll", "comctl32.dll", "imm32.dll", "msctf.dll", "ws2_32.dll", "wsock32.dll", "riched20.dll", "winhttp.dll",
    "crypt32.dll", "bcrypt.dll", "ncrypt.dll", "dwrite.dll", "d2d1.dll", "gdiplus.dll", "usp10.dll", "cabinet.dll", "msi.dll", "taskschd.dll", "msxml3.dll", "wininet.dll", "urlmon.dll", "secur32.dll", "mpr.dll", "mscoree.dll", "windowscodecs.dll", "sysmisc.dll"];

/// Programs may bring their own Direct3D, for example one that runs on Vulkan. As on Windows, it then counts for everything in the process.
const OWN_GRAPHICS: [&str; 3] = ["d3d11.dll", "d3d12.dll", "dxgi.dll"];
/// Is such a library loaded already, or does it lie where this search looks before the system?
fn brings_own(name: &str, search: Search) -> bool {
    if !OWN_GRAPHICS.contains(&name) {
        return false;
    }
    if find(name).is_some() {
        return true;
    }
    if search.known || search.list.is_some() || system_first() {
        return false;
    }
    let program = modules().next().filter(|_| search.places == 0 || search.places & PROGRAM != 0).map(|program| {
        let path = &program.path[..program.path_length];
        &path[..last_part(path)]
    });
    search.beside.into_iter().chain(program).any(|folder| {
        let full: Vec<u16> = r"\??\".encode_utf16().chain(folder.iter().copied()).chain(name.encode_utf16()).collect();
        let text = Text::new(&full);
        unsafe { NtQueryAttributesFile(&Attributes::new(&text), &mut [0; 5]) == Status::SUCCESS }
    })
}

/// Wo gesucht wird. Gilt auch für die Bibliotheken, die eine geladene selbst braucht.
#[derive(Clone, Copy, Default)]
struct Search<'a> {
    /// Ordner einer Bibliothek, neben der zuerst gesucht wird, weil das Programm es so will
    beside: Option<&'a [u16]>,
    /// `LOAD_LIBRARY_SEARCH_*`, 0 für die übliche Reihenfolge
    places: u32,
    /// Nur was schon geladen ist, alles andere passt nicht zusammen.
    known: bool,
    /// Ordner mit Strichpunkten dazwischen, statt aller anderen
    list: Option<&'a [u16]>,
    /// Verlangt mit `\\?\` davor. Das bleibt im Pfad der Bibliothek stehen, aber nicht bei denen, die sie selbst braucht.
    long: bool,
}
const LONG: &str = r"\\?\";
pub const BESIDE: u32 = 0x100;
pub const PROGRAM: u32 = 0x200;
pub const ADDED: u32 = 0x400;
pub const ONLY_SYSTEM: u32 = 0x800;
pub const USUAL: u32 = 0x1000;
/// LOAD_WITH_ALTERED_SEARCH_PATH
pub const ALTERED: u32 = 8;
/// Wie `ONLY_SYSTEM`. Der Zusatz betrifft Weiterleitungen, die es bei uns so nicht gibt.
const NO_FORWARD: u32 = 0x4000;

/// Ordner, in denen das Programm zusätzlich suchen lässt. Alle enden mit einem Schrägstrich.
struct Folders {
    /// `SetDllDirectory`: ein einziger, wörtlich gemerkt, weil man ihn wieder abfragen kann
    one: Vec<u16>,
    /// `AddDllDirectory`. Gesucht wird im zuletzt genannten zuerst.
    added: Vec<(u64, Vec<u16>)>,
    last: u64,
    /// `SetDefaultDllDirectories`: gilt, wenn ein Aufruf nichts anderes sagt
    places: u32,
}
struct FoldersCell(UnsafeCell<Folders>);
unsafe impl Sync for FoldersCell {}
/// Nur mit der Sperre des Laders anfassen.
static FOLDERS: FoldersCell = FoldersCell(UnsafeCell::new(Folders { one: Vec::new(), added: Vec::new(), last: 0, places: 0 }));

impl Folders {
    fn all(&self) -> impl Iterator<Item = Vec<u16>> + '_ {
        let one = (!self.one.is_empty()).then_some(&self.one);
        self.added.iter().rev().map(|(_, folder)| folder).chain(one).map(|folder| {
            let mut folder = folder.clone();
            if folder.last() != Some(&BACKSLASH) {
                folder.push(BACKSLASH);
            }
            folder
        })
    }
}
const BACKSLASH: u16 = b'\\' as u16;

fn load(name: &str, search: Search, depth: u32) -> Result<&'static Module, Status> {
    if depth > 32 {
        return Err(Status::DLL_INIT_FAILED);
    }
    // Der Pfad bleibt so geschrieben, wie er verlangt ist. Gesucht wird klein.
    let mut spelled = String::from(name);
    let short = name.rfind('\\').map_or(0, |at| at + 1);
    if !name[short..].contains('.') {
        spelled += ".DLL";
    }
    let name = spelled.to_ascii_lowercase();
    // This one comes from us even with the path of the program in front, see `real_name`.
    let (name, short) = if name.ends_with("\\conpty.dll") { (String::from("conpty.dll"), 0) } else { (name, short) };
    // Mit vollem Pfad ins System gelten dieselben Namen, nur der Ordner des Programms zählt dann nicht.
    let system = [SYSTEM, LIBRARIES].iter().any(|folder| short == folder.len() && name[..short].eq_ignore_ascii_case(folder));
    let whole = if system { LIBRARIES.to_ascii_lowercase() + real_name(&name[short..]) } else { String::new() };
    let real = if system { &whole } else if short == 0 && !brings_own(&name, search) { real_name(&name) } else { &name };
    let is_partial = short > 0 && !real.contains(':');
    // Heißt eine von uns anders, als das Programm denkt, zählt ihr eigener Name.
    let renamed = system.then(|| String::from(LIBRARIES) + if real[LIBRARIES.len()..] == name[short..] { &spelled[short..] } else { &real[LIBRARIES.len()..] });
    let shown = if let Some(path) = &renamed { path } else if *real == name { &spelled } else { real };
    if let Some(module) = find(real).filter(|_| !is_partial) {
        return Ok(module);
    }
    if search.known {
        return Err(Status::INVALID_PARAMETER);
    }
    let mut places = Vec::new();
    if real.contains(':') {
        places.push(shown.encode_utf16().collect::<Vec<_>>());
    } else {
        if !PROTECTED.contains(&real) {
            let usual = search.places == 0;
            let short = shown.encode_utf16().collect::<Vec<_>>();
            // Was im Manifest steht, gilt immer. Fehlt die Datei, sucht Windows nicht weiter.
            if let Some((_, path)) = unsafe { &*PACKED.0.get() }.iter().find(|(name, _)| name == real) {
                return match unsafe { read(path) } {
                    Ok(base) => unsafe { finish(base, path, search, depth) },
                    Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => Err(Status::DLL_NOT_FOUND),
                    Err(status) => Err(status),
                };
            }
            if let Some(folder) = search.beside {
                places.push([folder, &short].concat());
            }
            if let Some(list) = search.list {
                let folders = list.split(|&c| c == b';'.into()).filter(|folder| folder.len() > 2);
                places.extend(folders.map(|folder| [folder, &[BACKSLASH], &short].concat()));
            } else if usual || search.places & PROGRAM != 0 {
                let program = modules().next().ok_or(Status::DLL_NOT_FOUND)?;
                let path = &program.path[..program.path_length];
                places.push([&path[..last_part(path)], &short].concat());
            }
            // Wer lädt, hält die Sperre. In der üblichen Reihenfolge zählt nur der eine Ordner von `SetDllDirectory`.
            let folders = unsafe { &*FOLDERS.0.get() };
            let skip = if usual { folders.added.len() } else { 0 };
            if search.list.is_none() && (usual || search.places & ADDED != 0) {
                places.extend(folders.all().skip(skip).map(|folder| [&folder[..], &short].concat()));
            }
        }
        if search.places == 0 && search.list.is_none() || search.places & ONLY_SYSTEM != 0 || PROTECTED.contains(&real) {
            let system = LIBRARIES.encode_utf16().chain(shown.encode_utf16()).collect();
            places.insert(if system_first() { 0 } else { places.len() }, system);
        }
    }
    for path in places {
        if let Some(module) = find(&String::from_utf16_lossy(&path)).filter(|_| is_partial) {
            return Ok(module);
        }
        match unsafe { read(&path) } {
            Ok(base) => return unsafe { finish(base, &path, search, depth) },
            Err(Status::OBJECT_NAME_NOT_FOUND | Status::OBJECT_PATH_NOT_FOUND) => {}
            Err(status) => return Err(status),
        }
    }
    Err(Status::DLL_NOT_FOUND)
}

/// Was das Manifest des Programms in Unterordnern findet. Steht seit dem Start fest.
struct Packed(UnsafeCell<crate::assembly::Files>);
unsafe impl Sync for Packed {}
static PACKED: Packed = Packed(UnsafeCell::new(Vec::new()));
/// Das Manifest eines Programms: Art 24, Nummer 1
unsafe fn manifest(program: &Module) -> Option<&'static [u8]> {
    const RESOURCES: usize = 2;
    let (start, length) = program.directory(RESOURCES);
    if length == 0 {
        return None;
    }
    // Drei Ebenen: Art, Nummer, Sprache. Das oberste Bit sagt, dass noch eine Ebene kommt.
    let step = |at: u32, wanted: Option<u32>| {
        let at = start + u64::from(at & 0x7fff_ffff);
        let [named, numbered] = program.read::<[u16; 2]>(at + 12).map(u64::from);
        (named..named + numbered).map(|i| program.read::<[u32; 2]>(at + 16 + 8 * i)).find(|[id, _]| wanted.is_none_or(|wanted| *id == wanted)).map(|[_, to]| to)
    };
    let data = step(step(step(0, Some(24))?, Some(1))?, None)?;
    let [place, size] = program.read::<[u32; 2]>(start + u64::from(data));
    Some(core::slice::from_raw_parts((program.base + u64::from(place)) as *const u8, size as usize))
}

/// Schon geladen? Mit vollem Pfad zählt der ganze: Zwei Dateien mit gleichem Namen sind zwei Bibliotheken.
fn find(name: &str) -> Option<&'static Module> {
    let short = &name[name.rfind('\\').map_or(0, |at| at + 1)..];
    modules().find(|module| module.name().eq_ignore_ascii_case(short) && (!name.contains(':') || {
        let path = &module.path[..module.path_length];
        let path = if path.starts_with(&[BACKSLASH, BACKSLASH, b'?'.into(), BACKSLASH]) { &path[LONG.len()..] } else { path };
        char::decode_utf16(path.iter().copied()).map(|c| c.unwrap_or('?')).flat_map(char::to_lowercase).eq(name.chars().flat_map(char::to_lowercase))
    }))
}

/// Gibt eine geladene Bibliothek wieder frei, wenn danach noch etwas scheitert.
struct Area(u64);
impl Drop for Area {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { NtUnmapViewOfSection(CURRENT_PROCESS, self.0) };
        }
    }
}

/// Lässt den Kernel eine Bibliothek laden. Nur so entsteht ausführbarer Speicher auch dann, wenn sich das Programm neuen Code
/// selbst verboten hat.
///
/// Browser lenken `NtMapViewOfSection` in ihren Hilfsprozessen um und ändern Bibliotheken dort, bevor jemand sie benutzt. Dass
/// hier eine geladen wird, erkennen sie wie bei Windows an diesen Rechten, am Schutz und daran, dass keine Verschiebung
/// angegeben ist.
unsafe fn read(path: &[u16]) -> Result<u64, Status> {
    const ACCESS: u32 = SECTION_QUERY | SECTION_MAP_READ | SECTION_MAP_EXECUTE;
    let open = |section: &mut u64| {
        let full: Vec<u16> = r"\??\".encode_utf16().chain(path.iter().copied()).collect();
        let (mut file, name) = (0, Text::new(&full));
        let status = NtOpenFile(&mut file, FILE_READ_DATA | FILE_EXECUTE | SYNCHRONIZE, &Attributes::new(&name), &mut [0; 2], 1,
            FILE_SYNCHRONOUS_NONALERT | FILE_NON_DIRECTORY_FILE);
        if status != Status::SUCCESS {
            return status;
        }
        let status = NtCreateSection(section, ACCESS, core::ptr::null(), core::ptr::null(), PAGE_EXECUTE, SEC_IMAGE, file);
        NtClose(file);
        status
    };
    // Wer in den Ordner des Systems nicht mehr sehen darf, bekommt dessen Bibliotheken trotzdem.
    let known = |section: &mut u64| {
        let is_system = path.len() > LIBRARIES.len()
            && path.iter().zip(LIBRARIES.bytes()).all(|(&c, wanted)| u8::try_from(c).is_ok_and(|c| c.eq_ignore_ascii_case(&wanted)));
        if !is_system {
            return Status::ACCESS_DENIED;
        }
        let full: Vec<u16> = KNOWN_LIBRARIES.encode_utf16().chain(path[LIBRARIES.len()..].iter().map(|&c| u8::try_from(c).map_or(c, |c| c.to_ascii_lowercase().into()))).collect();
        let text = Text::new(&full);
        NtOpenSection(section, ACCESS, &Attributes::new(&text))
    };
    let mut section = 0;
    let mut status = open(&mut section);
    if status == Status::ACCESS_DENIED {
        status = known(&mut section);
    }
    if status != Status::SUCCESS {
        return Err(status);
    }
    let (mut base, mut size) = (0, 0);
    let status = NtMapViewOfSection(section, CURRENT_PROCESS, &mut base, 0, 0, null_mut(), &mut size, 2, 0, PAGE_READONLY);
    NtClose(section);
    if status == Status::SUCCESS { Ok(base) } else { Err(status) }
}
/// Verlangt eine Schutzregel, Bibliotheken zuerst im System zu suchen?
fn system_first() -> bool {
    let mut answer = [POLICY_LIBRARIES, 0];
    let status = unsafe { NtQueryInformationProcess(CURRENT_PROCESS, PROCESS_MITIGATION_POLICY, answer.as_mut_ptr().cast(), 8, null_mut()) };
    status == Status::SUCCESS && answer[1] & 4 != 0
}

/// Alles nach dem Einlesen: Importe und threadeigener Speicher. Starten muss es danach noch `start`.
unsafe fn finish(base: u64, path: &[u16], search: Search, depth: u32) -> Result<&'static Module, Status> {
    let mut area = Area(base);
    let long = search.long && depth == 0;
    let shown: Vec<u16> = LONG.encode_utf16().filter(|_| long).chain(path.iter().copied()).collect();
    let mut module = describe(base, &shown);
    // Ein Programm liegt wie bei Windows danach nur da: ohne Importe, eigenen Speicher und Start.
    let is_program = module.read::<u16>(u64::from(module.read::<u32>(0x3c)) + 22) & 0x2000 == 0;
    if is_program {
        module.entry = 0;
    } else {
        prepare_tls(&mut module);
    }
    let module = add(module)?;
    area.0 = 0;
    // Die eigenen Bibliotheken bleiben: Fenster, Threads und angemeldete Aufrufe hängen an ihnen.
    module.life().pinned = !RUNNING.load(Relaxed) || PROTECTED.contains(&module.name()) && in_system(path);
    if is_program {
        return Ok(module);
    }
    if let Err(status) = connect(module, search, depth) {
        give_up(module);
        return Err(status);
    }
    if let Some(tls) = &module.tls {
        // Auch schon laufende Threads brauchen den Speicher.
        for block in (*THREADS.0.get()).iter() {
            fill_tls(*block, tls);
        }
    }
    (*MODULES.waiting.get()).push(module);
    Ok(module)
}
/// Lädt und startet. So kommt alles an, was von außen verlangt wird.
unsafe fn load_and_start(name: &str, search: Search) -> Result<&'static Module, Status> {
    let mark = waiting();
    let found = load(name, search, 0);
    let started = start(mark, found.ok());
    found.and_then(|module| started.map(|()| module))
}
unsafe fn waiting() -> usize {
    (*MODULES.waiting.get()).len()
}
/// Startet, was seit `mark` dazukam, und alles, was `root` noch braucht. Wie bei Windows erst, wenn alle miteinander verbunden sind: Bei Vivaldi
/// ruft eine Bibliothek schon beim Start eine Funktion des Programms, und die braucht dessen Importe.
///
/// Lädt eine Bibliothek beim Start selbst etwas, läuft das hier verschachtelt.
unsafe fn start(mark: usize, root: Option<&'static Module>) -> Result<(), Status> {
    let list = MODULES.waiting.get();
    if (*list).is_empty() {
        return Ok(());
    }
    let wanted: Vec<_> = (*list).iter().enumerate()
        .filter(|(at, module)| *at >= mark || root.is_some_and(|root| reaches(root, module))).map(|(_, module)| *module).collect();
    let fixed = !RUNNING.load(Relaxed);
    while let Some(at) = (*list).iter().position(|module| wanted.iter().any(|one| core::ptr::eq(*one, *module))) {
        let module = (*list).remove(at);
        if call(module, PROCESS_ATTACH, fixed) {
            module.ready();
            continue;
        }
        // Auch wer ablehnt, bekommt noch Bescheid, dass er geht. Mit ihm gehen alle, die ihn brauchen und noch nicht dran waren.
        call(module, PROCESS_DETACH, fixed);
        let lost: Vec<_> = (*list).iter().copied().filter(|other| reaches(other, module)).chain([module]).collect();
        lost.iter().for_each(|one| one.life().broken = true);
        (*list).retain(|other| !other.life().broken);
        for one in lost {
            if modules().any(|known| core::ptr::eq(known, one)) {
                give_up(one);
            }
        }
    }
    let failed = root.is_some_and(|root| any_needed(root, |module| module.life().broken));
    if failed { Err(Status::DLL_INIT_FAILED) } else { Ok(()) }
}
/// Braucht `from` das andere, auch über Umwege?
unsafe fn reaches(from: &'static Module, to: &'static Module) -> bool {
    any_needed(from, |module| core::ptr::eq(module, to))
}
/// Trifft es auf ein Modul zu oder auf eines, das es braucht?
unsafe fn any_needed(from: &'static Module, test: impl Fn(&'static Module) -> bool) -> bool {
    let mut seen = Vec::from([from]);
    let mut at = 0;
    while let Some(module) = seen.get(at).copied() {
        if test(module) {
            return true;
        }
        for other in &module.life().needs {
            if !seen.iter().any(|known| core::ptr::eq(*known, *other)) {
                seen.push(other);
            }
        }
        at += 1;
    }
    false
}
fn in_system(path: &[u16]) -> bool {
    String::from_utf16_lossy(&path[..last_part(path)]).eq_ignore_ascii_case(LIBRARIES)
}
/// Das Laden ist gescheitert. Zeigt im Kreis schon jemand darauf, bleibt es im Speicher, aber niemand findet es mehr.
unsafe fn give_up(module: &'static Module) {
    if module.life().users == 0 {
        return remove(module);
    }
    records::remove(module.record.get());
    let module = (&raw const *module).cast_mut();
    (*module).name_length = 0;
    (*module).entry = 0;
}

/// TEBs aller laufenden Threads. Zugriff nur mit der Sperre des Laders.
struct Threads(UnsafeCell<Vec<u64>>);
unsafe impl Sync for Threads {}
static THREADS: Threads = Threads(UnsafeCell::new(Vec::new()));
const TEB_TLS: u64 = if WORD == 8 { 0x58 } else { 0x2c };
/// So viele Bibliotheken können threadeigenen Speicher haben.
const TLS_PLACES: usize = PLACES;

unsafe fn fill_tls(thread: u64, (index, tls): &(usize, Tls)) {
    let blocks = ((thread + TEB_TLS) as *const *mut *mut u8).read();
    let length = (tls.end - tls.start) as usize;
    let block = heap::RtlAllocateHeap(&raw mut heap::MAIN, 8, length + tls.zeros as usize);
    if block.is_null() {
        die(Status::NO_MEMORY, format_args!("Zu wenig Speicher für einen Thread"));
    }
    core::ptr::copy_nonoverlapping(tls.start as *const u8, block, length);
    blocks.add(*index).write(block);
}

/// Richtet den laufenden Thread ein.
unsafe fn add_thread() {
    let thread = base::thread_block(TEB_SELF);
    let blocks = heap::RtlAllocateHeap(&raw mut heap::MAIN, 8, TLS_PLACES * WORD as usize);
    if blocks.is_null() {
        die(Status::NO_MEMORY, format_args!("Zu wenig Speicher für einen Thread"));
    }
    ((thread + TEB_TLS) as *mut *mut u8).write(blocks);
    modules().filter_map(|m| m.tls.as_ref()).for_each(|tls| fill_tls(thread, tls));
    (*THREADS.0.get()).push(thread);
}

/// Meldet einem Modul Anfang oder Ende von Prozess oder Thread.
/// `whole`: Es ist von Anfang an dabei, oder das ganze Programm endet.
unsafe fn call(module: &Module, reason: u32, whole: bool) -> bool {
    type Entry = unsafe extern "system" fn(Word, u32, Word) -> i32;
    if let Some((_, tls)) = &module.tls {
        let mut at = tls.callbacks as *const Word;
        while !at.is_null() && at.read() != 0 {
            core::mem::transmute::<Word, Entry>(at.read())(module.base as Word, reason, 0);
            at = at.add(1);
        }
    }
    // Das Programm selbst und wir haben keinen solchen Einsprung.
    if module.entry == 0 || modules().take(2).any(|m| m.base == module.base) {
        return true;
    }
    core::mem::transmute::<Word, Entry>(module.entry as Word)(module.base as Word, reason, whole.into()) != 0
}

unsafe fn parameter_text(offset: u64) -> &'static [u16] {
    let text = base::parameters::<NativeText>(offset);
    core::slice::from_raw_parts((*text).start, usize::from((*text).length) / 2)
}

extern "C" {
    static __ImageBase: u8;
}

/// Liefert, wo das Programm anfängt, wenn das nicht in seinem Kopf steht.
pub unsafe fn start_process() -> Option<u64> {
    RtlInitializeCriticalSection(LOADER.0.get());
    // Chrome sieht dort nach, ob gerade der eigene Thread lädt.
    base::process_field::<*mut CriticalSection>(PEB_LOADER_LOCK).write(LOADER.0.get());
    let _guard = lock();
    locks::start();
    records::start();
    let path = parameter_text(PARAMETERS_IMAGE);
    let mut program = describe(base::process_field::<Word>(PEB_IMAGE_BASE).read().into(), path);
    prepare_tls(&mut program);
    let Ok(program) = add(program) else { unreachable!() };
    program.life().pinned = true;
    let own: Vec<u16> = LIBRARIES.encode_utf16().chain("ntdll.dll".encode_utf16()).collect();
    if let Ok(own) = add(describe(&raw const __ImageBase as u64, &own)) {
        own.life().pinned = true;
    }
    add_thread();
    // Wie bei Windows vor allem anderen, auch wenn das Programm sie nicht nennt. Die Sandbox der Browser hängt sich in unsere
    // Einblendungen und rechnet bis dahin nur mit Programmabbildern, nicht mit den Dateien, in denen wir nach Paketen sehen.
    for library in ["kernel32.dll", "kernelbase.dll"] {
        if let Err(status) = load_and_start(library, Search::default()) {
            die(status, format_args!("{} startet nicht: {}", program.name(), status.text()));
        }
    }
    match crate::assembly::files(path, manifest(program)) {
        Ok(files) => *PACKED.0.get() = files,
        Err(name) => die(Status::SXS_CANT_GEN_ACTCTX, format_args!("{} startet nicht: Das Paket {name} fehlt oder passt nicht", program.name())),
    }
    // Bei reinem Zwischencode fängt immer die Laufzeit an. Mit 64 Bit nennt das Programm sie oft nicht einmal.
    let runtime = if program.is_dot_net() { load("mscoree.dll", Search::default(), 0).map(Some) } else { Ok(None) };
    let entry = runtime.and_then(|runtime| {
        connect(program, Search::default(), 0)?;
        start(0, Some(program))?;
        let Some(runtime) = runtime else { return Ok(None) };
        start(0, Some(runtime))?;
        runtime.export(Wanted::Name("_CorExeMain"), 0).ok_or(Status::ENTRYPOINT_NOT_FOUND).map(Some)
    });
    let entry = match entry {
        Ok(entry) => entry,
        Err(status) => die(status, format_args!("{} startet nicht: {}", program.name(), status.text())),
    };
    program.ready();
    RUNNING.store(true, Relaxed);
    call(program, PROCESS_ATTACH, true);
    entry
}
pub unsafe fn start_thread() {
    let _guard = lock();
    add_thread();
    in_order().into_iter().for_each(|module| { call(module, THREAD_ATTACH, false); });
}
/// Während `work` läuft, beginnt und endet kein Thread.
pub unsafe fn for_each_thread(mut work: impl FnMut(u64)) {
    let _guard = lock();
    for i in 0.. {
        let Some(&thread) = (&*THREADS.0.get()).get(i) else { break };
        work(thread);
    }
}
pub unsafe fn end_thread() {
    let _guard = lock();
    local::end_thread();
    in_order().into_iter().rev().for_each(|module| { call(module, THREAD_DETACH, false); });
    let thread = base::thread_block(TEB_SELF);
    (*THREADS.0.get()).retain(|&t| t != thread);
    let blocks = ((thread + TEB_TLS) as *const *mut *mut u8).read();
    for (index, _) in modules().filter_map(|m| m.tls.as_ref()) {
        heap::RtlFreeHeap(&raw mut heap::MAIN, 0, blocks.add(*index).read());
    }
    heap::RtlFreeHeap(&raw mut heap::MAIN, 0, blocks.cast());
    alert::end_thread();
    local::free_blocks();
}
/// Vor `NtTerminateThread` für einen anderen Thread: Er meldet sich nicht mehr selbst ab. Eigener Name, kein Windows.
#[bridge::export]
pub unsafe extern "system" fn NyuForgetThread(thread: u64) {
    let _guard = lock();
    (*THREADS.0.get()).retain(|&t| t != thread);
}
static ENDING: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);
/// Melden sich die Bibliotheken gerade ab, weil das Programm endet?
pub fn is_ending() -> bool {
    ENDING.load(core::sync::atomic::Ordering::Relaxed)
}
pub unsafe fn end_process() {
    ENDING.store(true, core::sync::atomic::Ordering::Relaxed);
    // Ein beendeter Thread könnte die Sperre noch halten. Sonst läuft hier niemand mehr.
    RtlInitializeCriticalSection(LOADER.0.get());
    local::unlock();
    alert::unlock();
    // Der Speicher der anderen Threads ist weg. Die alte Liste bleibt liegen, vielleicht wurde gerade in ihr geschrieben.
    THREADS.0.get().write(alloc::vec![base::thread_block(TEB_SELF)]);
    local::end_thread();
    in_order().into_iter().rev().for_each(|module| { call(module, PROCESS_DETACH, true); });
}

unsafe fn module_name(name: *const NativeText) -> String {
    let units = core::slice::from_raw_parts((*name).start, usize::from((*name).length) / 2);
    String::from_utf16_lossy(units)
}
/// Was für `LoadLibraryEx` `flags` ist, steht mit einer 1 unten in `path`. Mit 8 gelten Bibliotheken neben der geladenen, die sie selbst
/// braucht. Sonst ist `path` eine Liste von Ordnern oder leer. Der Arbeitsordner darin zählt nicht, dort sucht NyuOS nie von selbst.
#[bridge::export]
pub unsafe extern "system" fn LdrLoadDll(path: *const u16, _kind: *const u32, name: *const NativeText, base: *mut u64) -> Status {
    let _guard = lock();
    let given = module_name(name).replace('/', "\\");
    let given = given.trim_end_matches(' ');
    let is_flags = path as usize & 1 != 0;
    let flags = if is_flags { path as usize as u32 & !1 } else { 0 };
    let list = if is_flags || path.is_null() { None } else { Some(base::text::slice(path)) };
    let mut places = flags & (BESIDE | PROGRAM | ADDED | ONLY_SYSTEM | USUAL | NO_FORWARD);
    let is_rooted = given.starts_with('\\') || given.contains(':');
    if flags & ALTERED != 0 && places != 0 || places & BESIDE != 0 && !is_rooted {
        return Status::INVALID_PARAMETER;
    }
    // Was `SetDefaultDllDirectories` vorgibt, verträgt sich nur mit 8, wenn der Ordner dabei steht: erst neben der Bibliothek, dann dort.
    if places == 0 && list.is_none() {
        places = (*FOLDERS.0.get()).places;
    }
    let known = flags & ALTERED != 0 && places != 0 && !is_rooted;
    // Ein Pfad gilt vom Arbeitsordner aus. Sagt der Aufruf, wo gesucht wird, gilt er von dort aus.
    let near = given.contains('\\') && places == 0 && list.is_none();
    let whole = if is_rooted || near {
        path::full_path(&given.encode_utf16().collect::<Vec<_>>()).map(|full| String::from_utf16_lossy(&full))
    } else {
        None
    };
    if places & USUAL != 0 {
        places |= PROGRAM | ADDED | ONLY_SYSTEM;
    }
    if places & NO_FORWARD != 0 {
        places |= ONLY_SYSTEM;
    }
    let attempt = |name: &str| {
        let folder: Vec<u16> = name[..name.rfind('\\').map_or(0, |at| at + 1)].encode_utf16().collect();
        let beside = (flags & ALTERED != 0 || places & BESIDE != 0) && name.contains(':');
        load_and_start(name, Search { beside: beside.then_some(&folder), places, known, list, long: given.starts_with(LONG) })
    };
    // Liegt dort nichts, sucht der Lader den Pfad auch neben dem Programm.
    let found = match whole.as_deref().map(attempt) {
        Some(Err(Status::DLL_NOT_FOUND)) if !is_rooted => attempt(given),
        Some(found) => found,
        None => attempt(given),
    };
    match found {
        Ok(module) => {
            module.life().uses += 1;
            *base = module.base;
            Status::SUCCESS
        }
        Err(status) => status,
    }
}
/// Ohne Text gilt wieder die übliche Reihenfolge.
#[bridge::export]
pub unsafe extern "system" fn LdrSetDllDirectory(folder: *const NativeText) -> Status {
    let folder = if folder.is_null() || (*folder).start.is_null() { Vec::new() } else {
        core::slice::from_raw_parts((*folder).start, usize::from((*folder).length) / 2).to_vec()
    };
    if folder.contains(&u16::from(b';')) {
        return Status::INVALID_PARAMETER;
    }
    let _guard = lock();
    (*FOLDERS.0.get()).one = folder;
    Status::SUCCESS
}
/// Zu wenig Platz: Fehler, und `length` sagt, wie viele Bytes es mit der Null am Ende wären.
#[bridge::export]
pub unsafe extern "system" fn LdrGetDllDirectory(folder: *mut NativeText) -> Status {
    let _guard = lock();
    let known = &(*FOLDERS.0.get()).one;
    let folder = &mut *folder;
    let target = folder.start.cast_mut();
    if usize::from(folder.capacity) < 2 * (known.len() + 1) {
        folder.length = 2 * (known.len() as u16 + 1);
        if folder.capacity > 1 {
            target.write(0);
        }
        return Status::BUFFER_TOO_SMALL;
    }
    core::ptr::copy_nonoverlapping(known.as_ptr(), target, known.len());
    target.add(known.len()).write(0);
    folder.length = 2 * known.len() as u16;
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LdrSetDefaultDllDirectories(places: u32) -> Status {
    /// `LOAD_LIBRARY_SAFE_CURRENT_DIRS` nimmt Windows an. Im aktuellen Ordner sucht NyuOS ohnehin nie.
    const SAFE: u32 = 0x2000;
    if places == 0 || places & !(PROGRAM | ADDED | ONLY_SYSTEM | USUAL | SAFE | NO_FORWARD) != 0 {
        return Status::INVALID_PARAMETER;
    }
    let _guard = lock();
    (*FOLDERS.0.get()).places = places & !SAFE;
    Status::SUCCESS
}
/// Was `SetDllDirectory` festgelegt hat, sonst leer
pub unsafe fn extra_folder() -> Vec<u16> {
    let _guard = lock();
    (*FOLDERS.0.get()).one.clone()
}
pub unsafe fn added_folders() -> Vec<Vec<u16>> {
    let _guard = lock();
    (*FOLDERS.0.get()).added.iter().rev().map(|(_, folder)| folder.clone()).collect()
}
/// Voller Pfad des Programms
pub unsafe fn program_path() -> &'static [u16] {
    parameter_text(PARAMETERS_IMAGE)
}
/// Der Ordner muss vollständig angegeben sein, ob es ihn gibt, prüft `kernel32`.
#[bridge::export]
pub unsafe extern "system" fn LdrAddDllDirectory(folder: *const NativeText, cookie: *mut u64) -> Status {
    let folder = module_name(folder).replace('/', "\\");
    if !matches!(folder.as_bytes(), [_, b':', b'\\', ..] | [b'\\', ..]) {
        return Status::INVALID_PARAMETER;
    }
    let _guard = lock();
    let folders = &mut *FOLDERS.0.get();
    // Sieht aus wie ein Zeiger, damit niemand die Zahl mit einem Fehler verwechselt.
    folders.last += 0x10;
    folders.added.push((folders.last, folder.encode_utf16().collect()));
    cookie.write(folders.last);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LdrRemoveDllDirectory(cookie: u64) -> Status {
    let _guard = lock();
    let added = &mut (*FOLDERS.0.get()).added;
    let Some(at) = added.iter().position(|(id, _)| *id == cookie) else { return Status::INVALID_PARAMETER };
    added.remove(at);
    Status::SUCCESS
}
#[bridge::export]
pub unsafe extern "system" fn LdrGetDllHandle(_path: *const u16, _flags: *const u32, name: *const NativeText,
    base: *mut u64) -> Status {
    let mut name = module_name(name).to_ascii_lowercase().replace('/', "\\");
    let short = name.rfind('\\').map_or(0, |at| at + 1);
    if !name[short..].contains('.') {
        name += ".dll";
    }
    // Eine von uns heißt vielleicht anders, als das Programm denkt.
    let own = Some(&name[short..]).filter(|short| OWN_GRAPHICS.contains(short) && find(&name).is_some());
    let real = own.unwrap_or_else(|| real_name(&name[short..]));
    match if real == &name[short..] { find(&name) } else { find(real) } {
        Some(module) => {
            *base = module.base;
            Status::SUCCESS
        }
        None => Status::DLL_NOT_FOUND,
    }
}
/// Wie `LdrGetDllHandle`, hält das Modul aber einmal mehr fest. `flags`: 1 = nicht, 2 = für immer
#[bridge::export]
pub unsafe extern "system" fn LdrGetDllHandleEx(flags: u32, path: *const u16, kind: *const u32, name: *const NativeText, base: *mut u64) -> Status {
    const UNCHANGED: u32 = 1;
    const PIN: u32 = 2;
    // Mit 4 hängt Windows nur die Endung nicht an. Ohne sie findet sich auch so nichts anderes.
    if flags & !7 != 0 || flags & 3 == UNCHANGED | PIN {
        return Status::INVALID_PARAMETER;
    }
    let _guard = lock();
    let status = LdrGetDllHandle(path, kind, name, base);
    if status == Status::SUCCESS && flags & UNCHANGED == 0 {
        return LdrAddRefDll((flags & PIN) >> 1, *base);
    }
    status
}
/// Lässt ein Modul einmal los. Beim letzten Mal verschwindet es, samt allem, was nur dafür da war.
#[bridge::export]
pub unsafe extern "system" fn LdrUnloadDll(base: u64) -> Status {
    let _guard = lock();
    let Some(module) = modules().find(|m| m.base == base) else { return Status::DLL_NOT_FOUND };
    let life = module.life();
    if life.uses > 0 {
        life.uses -= 1;
        leave(module);
    }
    Status::SUCCESS
}
/// Hält ein Modul einmal mehr fest, mit 1 in `flags` für immer.
#[bridge::export]
pub unsafe extern "system" fn LdrAddRefDll(flags: u32, base: u64) -> Status {
    let _guard = lock();
    let Some(module) = modules().find(|m| m.base == base) else { return Status::DLL_NOT_FOUND };
    if flags & 1 != 0 {
        module.life().pinned = true;
    } else {
        module.life().uses += 1;
    }
    Status::SUCCESS
}
/// `name` ist ein ANSI_STRING oder null, dann zählt `number`.
#[bridge::export]
pub unsafe extern "system" fn LdrGetProcedureAddress(base: u64, name: *const NativeText, number: u32,
    address: *mut u64) -> Status {
    let _guard = lock();
    let Some(module) = modules().find(|m| m.base == base) else { return Status::DLL_NOT_FOUND };
    let mark = waiting();
    let found = if name.is_null() {
        module.export(Wanted::Number(number as u16), 0)
    } else {
        let bytes = core::slice::from_raw_parts((*name).start.cast::<u8>(), (*name).length.into());
        core::str::from_utf8(bytes).ok().filter(|name| module.name() != "kernel32.dll" || !ONLY_IN_BASE.contains(name))
            .and_then(|name| module.export(Wanted::Name(name), 0))
    };
    // Steht die Funktion in einer anderen Bibliothek, kann die gerade erst dazugekommen sein.
    let _ = start(mark, None);
    match found {
        Some(found) => {
            *address = found;
            Status::SUCCESS
        }
        None => Status::ENTRYPOINT_NOT_FOUND,
    }
}
/// Vollständiger Pfad eines Moduls. Liefert die Länge ohne die 0 am Ende.
#[bridge::export]
pub unsafe extern "system" fn LdrGetDllFullName(base: u64, name: *mut NativeText) -> Status {
    let Some(module) = modules().find(|m| base == 0 || m.base == base) else { return Status::DLL_NOT_FOUND };
    let whole = 2 * module.path_length as u16;
    // Es kommt so viel an, wie hineinpasst, auch ein halbes Zeichen.
    let count = whole.min((*name).capacity);
    (*name).length = count;
    core::ptr::copy_nonoverlapping(module.path.as_ptr().cast::<u8>(), (*name).start.cast_mut().cast(), count.into());
    if count < whole { Status::BUFFER_TOO_SMALL } else { Status::SUCCESS }
}
/// Anfang und Größe aller geladenen Module, zuerst das Programm. Liefert, wie viele es waren.
#[bridge::export]
pub unsafe extern "system" fn NyuGetModules(target: *mut [Full; 2], room: usize) -> usize {
    modules().take(room).enumerate().map(|(i, module)| target.add(i).write([module.base, module.size])).count()
}
/// LDR_DATA_TABLE_ENTRY des Moduls, in dem eine Adresse liegt
#[bridge::export]
pub unsafe extern "system" fn LdrFindEntryForAddress(address: u64, found: *mut *mut Record) -> Status {
    let _guard = lock();
    let Some(module) = modules().find(|module| module.contains(address)) else { return Status::NO_MORE_ENTRIES };
    found.write(module.record.get());
    Status::SUCCESS
}
/// Anfang des Moduls, in dem eine Adresse liegt, sonst 0.
#[bridge::export]
pub unsafe extern "system" fn RtlPcToFileHeader(address: u64, base: *mut u64) -> u64 {
    *base = modules().find(|m| m.contains(address)).map_or(0, |m| m.base);
    *base
}
/// Was ein Programm erst beim ersten Aufruf bindet. `thunk`: der Platz in der Tabelle, der gerade gebraucht wird
#[bridge::export]
pub unsafe extern "system" fn LdrResolveDelayLoadedAPI(parent: u64, descriptor: *const [u32; 8], failure: u64, system_failure: u64,
    thunk: *mut Word, _flags: u32) -> u64 {
    let [kind, library, handle, addresses, names, ..] = descriptor.read_unaligned();
    // Ganz alte Dateien nennen hier Adressen statt Abstände. Die gibt es nur für 32 Bit.
    let place = |at: u32| if kind & 1 != 0 { parent + u64::from(at) } else { at.into() };
    let index = (thunk as u64).wrapping_sub(place(addresses)) / WORD;
    let entry = ((place(names) + WORD * index) as *const Word).read_unaligned();
    let library = place(library) as *const u8;
    let wanted = match entry >> (Word::BITS - 1) {
        1 => Err(entry as u16),
        _ => Ok((if kind & 1 != 0 { parent + entry as u64 } else { entry as u64 } + 2) as *const u8),
    };
    let found = {
        let _guard = lock();
        resolve(place(handle) as *mut Word, library, wanted)
    };
    match found {
        Ok(address) => {
            let _guard = lock();
            Writer::default().set(thunk as u64, address as Word);
            address
        }
        Err((status, base)) => delay_failed(descriptor, thunk, library, wanted, (status, base), [failure, system_failure]),
    }
}
/// Lädt die Bibliothek, falls noch nötig, und sucht die Funktion. Sonst der Fehler und, wenn sie da ist, die Bibliothek.
unsafe fn resolve(handle: *mut Word, library: *const u8, wanted: Result<*const u8, u16>) -> Result<u64, (Status, u64)> {
    let mut base = u64::from(handle.read_unaligned());
    if base == 0 {
        let name: String = base::text::from_ansi(base::text::slice(library)).collect();
        let module = load_and_start(&name, Search { places: (*FOLDERS.0.get()).places, ..Search::default() }).map_err(|status| (status, 0))?;
        module.life().uses += 1;
        base = module.base;
        Writer::default().set(handle as u64, base as Word);
    }
    let module = modules().find(|module| module.base == base).ok_or((Status::DLL_NOT_FOUND, 0))?;
    let mark = waiting();
    let address = match wanted {
        Err(number) => module.export(Wanted::Number(number), 0),
        Ok(name) => core::str::from_utf8(base::text::slice(name)).ok().and_then(|name| module.export(Wanted::Name(name), 0)),
    };
    let _ = start(mark, None);
    address.ok_or((Status::ENTRYPOINT_NOT_FOUND, base))
}
/// DELAYLOAD_INFO
#[repr(C)]
struct DelayInfo {
    size: u32,
    descriptor: *const [u32; 8],
    thunk: *mut Word,
    library: *const u8,
    by_name: u32,
    wanted: Word,
    base: Word,
    unused: Word,
    error: u32,
}
/// Erst darf das Programm selbst Ersatz liefern, dann der Haken des Systems. Ohne beide gibt es keine Adresse.
unsafe fn delay_failed(descriptor: *const [u32; 8], thunk: *mut Word, library: *const u8, wanted: Result<*const u8, u16>,
    (status, base): (Status, u64), [failure, system_failure]: [u64; 2]) -> u64 {
    type Hook = unsafe extern "system" fn(u32, *mut DelayInfo) -> Word;
    type SystemHook = unsafe extern "system" fn(*const u8, *const u8) -> Word;
    let name = wanted.map_or_else(|number| Word::from(number), |name| name as usize as Word);
    let mut info = DelayInfo { size: size_of::<DelayInfo>() as u32, descriptor, thunk, library, by_name: wanted.is_ok().into(), wanted: name,
        base: base as Word, unused: 0, error: crate::error::RtlNtStatusToDosError(status) };
    if failure != 0 {
        const NO_LIBRARY: u32 = 3;
        const NO_FUNCTION: u32 = 4;
        let given = core::mem::transmute::<Word, Hook>(failure as Word)(if base == 0 { NO_LIBRARY } else { NO_FUNCTION }, &mut info);
        if given != 0 {
            return given.into();
        }
    }
    if system_failure != 0 {
        return core::mem::transmute::<Word, SystemHook>(system_failure as Word)(library, name as usize as *const u8).into();
    }
    0
}
