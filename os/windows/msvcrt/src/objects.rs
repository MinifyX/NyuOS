// SPDX-License-Identifier: GPL-2.0-or-later
//! Geworfene Objekte und ihre Beschreibungen, gemeinsam für 64 und 32 Bit. Auch was geschieht, wenn niemand fängt.
//!
//! Beide Breiten benutzen dieselben Tabellen. Verweise darin sind mit 64 Bit relativ zum Modul, mit 32 Bit ganze Adressen. Dort
//! zählt das Modul hier als 0, dann passt dieselbe Rechnung.
use crate::*;
use core::ptr::null_mut;

/// So melden sich C++-Ausnahmen beim System.
pub const THROWN: u32 = 0xe06d_7363;
pub const MAGIC: u64 = 0x1993_0520;
pub const NONCONTINUABLE: u32 = 1;
pub const ANY_UNWIND: u32 = 0x66;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Record {
    pub code: u32,
    pub flags: u32,
    pub next: *mut Record,
    pub address: nt::Word,
    pub count: u32,
    /// Bei C++: `MAGIC`, Objekt, Beschreibung und mit 64 Bit das Modul der Beschreibung
    pub information: [nt::Word; 15],
}

pub unsafe fn load<T: Copy>(address: u64) -> T {
    (address as *const T).read_unaligned()
}

/// Ein Zeiger aus dem Speicher des Programms. Adressen über 2 GiB sind keine negativen Zahlen.
pub const fn word(value: nt::Word) -> u64 {
    #[allow(clippy::unnecessary_cast)]
    { value as u64 }
}
/// Worauf sich die Verweise in einer Tabelle an dieser Stelle beziehen
pub unsafe fn module_of(place: u64) -> u64 {
    let mut base = 0;
    if cfg!(target_pointer_width = "64") {
        ntdll::RtlPcToFileHeader(place, &mut base);
    }
    base
}
impl Default for Record {
    fn default() -> Record {
        Record::NONE
    }
}
impl Record {
    pub const NONE: Record = Record { code: 0, flags: 0, next: null_mut(), address: 0, count: 0, information: [0; 15] };
    pub unsafe fn thrown(object: u64, description: u64) -> Record {
        let mut information = [0; 15];
        information[..4].copy_from_slice(&[MAGIC, object, description, module_of(description)].map(|word| word as nt::Word));
        let count = if cfg!(target_pointer_width = "64") { 4 } else { 3 };
        Record { code: THROWN, flags: NONCONTINUABLE, next: null_mut(), address: 0, count, information }
    }
    pub fn module(&self) -> u64 {
        if cfg!(target_pointer_width = "64") { word(self.information[3]) } else { 0 }
    }
}
/// Ruft einen Kopierkonstruktor auf. Mit virtueller Basis bekommt er noch gesagt, dass er sie selbst anlegen soll.
pub unsafe fn construct(copy: u64, virtual_base: bool, target: u64, from: u64) {
    match virtual_base {
        true => bridge::call!(copy; unsafe extern "thiscall" fn(u64, u64, u32); target, from, 1),
        false => bridge::call!(copy; unsafe extern "thiscall" fn(u64, u64); target, from),
    }
}
/// `type_info`: Tabelle, Platz für den lesbaren Namen, dann der Name im Programm
pub const NAME: u64 = 2 * size_of::<nt::Word>() as u64;

/// Wirft `object`. Ohne Beschreibung (`throw;`) noch einmal das, was gerade behandelt wird.
#[bridge::export]
pub unsafe extern "system" fn _CxxThrowException(object: u64, description: u64) {
    let mut record = Record::thrown(object, description);
    if object == 0 && description == 0 {
        match (own().catching as *const Record).as_ref() {
            Some(current) => {
                // Ein Fehler, aus dem das Programm eine Ausnahme gemacht hat, kommt selbst noch einmal.
                record = match (*(own().catching as *const Running)).foreign {
                    Record { code: 0, .. } => *current,
                    fault => fault,
                };
                record.flags = NONCONTINUABLE;
            }
            None => terminate(),
        }
    }
    ntdll::RtlRaiseException((&raw mut record).cast());
}

const CONST: u32 = 1;
const VOLATILE: u32 = 2;
const REFERENCE: u32 = 8;
const SIMPLE: u32 = 1;
const ONLY_REFERENCE: u32 = 2;
const VIRTUAL_BASE: u32 = 4;

/// Passt das geworfene Objekt zu diesem `catch`? Liefert die passende Umwandlung, bei
/// `catch (...)` die 0.
pub unsafe fn matches(base: u64, only_cpp: bool, catch: &[i32; 5], record: &Record) -> Option<u64> {
    let (qualifiers, wanted) = (catch[0] as u32, base + catch[1] as u32 as u64);
    let name = |type_info: u64| (type_info + NAME) as *const u8;
    if catch[1] == 0 || name(wanted).read() == 0 {
        return (record.code == THROWN || !only_cpp).then_some(0);
    }
    if record.code != THROWN || record.information[2] == 0 {
        return None;
    }
    let (description, base) = (word(record.information[2]), record.module());
    let [thrown, _, _, types]: [u32; 4] = load(description);
    if thrown & !qualifiers & (CONST | VOLATILE) != 0 {
        return None;
    }
    let types = base + u64::from(types);
    (0..u64::from(load::<u32>(types))).map(|i| base + u64::from(load::<u32>(types + 4 + 4 * i))).find(|&kind| {
        let [properties, info]: [u32; 2] = load(kind);
        let info = base + u64::from(info);
        (info == wanted || base::text::slice(name(info)) == base::text::slice(name(wanted)))
            && (properties & ONLY_REFERENCE == 0 || qualifiers & REFERENCE != 0)
    })
}

/// Zeiger auf den passenden Teil eines Objekts, etwa die Basisklasse
pub unsafe fn part_of(object: u64, kind: u64) -> u64 {
    let [offset, table, entry]: [i32; 3] = load(kind + 8);
    let mut part = object.wrapping_add_signed(offset.into());
    if table >= 0 {
        let place = object + table as u64;
        part = part.wrapping_add_signed(i64::from(table) + i64::from(load::<i32>(word(load(place)) + entry as u64)));
    }
    part
}

/// Legt das geworfene Objekt in die Variable des `catch`.
pub unsafe fn give_object(catch: &[i32; 5], kind: u64, root: u64, object: u64) {
    if kind == 0 || catch[2] == 0 {
        return;
    }
    let target = root.wrapping_add_signed(catch[2].into());
    let [properties, _, _, _, _, size, copy]: [u32; 7] = load(kind);
    if catch[0] as u32 & REFERENCE != 0 {
        (target as *mut nt::Word).write_unaligned(part_of(object, kind) as nt::Word);
    } else if properties & SIMPLE != 0 {
        core::ptr::copy(object as *const u8, target as *mut u8, size as usize);
        // Auch ein Zeiger ist einfach, muss aber auf die Basisklasse zeigen.
        let pointer = word(load(object));
        if size as usize == size_of::<nt::Word>() && pointer != 0 && load::<[i32; 3]>(kind + 8) != [0, -1, 0] {
            (target as *mut nt::Word).write_unaligned(part_of(pointer, kind) as nt::Word);
        }
    } else if copy == 0 {
        core::ptr::copy(part_of(object, kind) as *const u8, target as *mut u8, size as usize);
    } else {
        construct(module_of(kind) + u64::from(copy), properties & VIRTUAL_BASE != 0, target, part_of(object, kind));
    }
}

pub unsafe fn destroy(record: &Record) {
    let [object, description] = [record.information[1], record.information[2]].map(word);
    if record.code != THROWN || object == 0 || description == 0 {
        return;
    }
    let destructor = load::<u32>(description + 4);
    if destructor != 0 {
        let code = record.module() + u64::from(destructor);
        bridge::call!(code; unsafe extern "thiscall" fn(u64); object);
    }
}

/// Eine Ausnahme, deren `catch` gerade läuft
#[repr(C)]
pub struct Running {
    pub record: Record,
    pub previous: *mut Running,
    /// Der Fehler im Code, aus dem sie entstanden ist, sonst `NONE`
    foreign: Record,
}
/// Zeiger darauf je Thread, der innerste zuerst
pub type Innermost = usize;
impl Running {
    pub const fn new(record: Record) -> Running {
        Running { record, previous: null_mut(), foreign: Record::NONE }
    }
    /// Der `catch`-Block fängt an.
    pub unsafe fn enter(&mut self) {
        self.previous = own().catching as *mut Running;
        self.foreign = core::mem::take(&mut own().foreign);
        own().catching = self as *mut Running as usize;
    }
    /// Er ist zu Ende oder wird durch die Ausnahme `by` verlassen. Das Objekt lebt weiter, wenn die es wieder wirft oder ein
    /// `catch` weiter außen es noch benutzt.
    pub unsafe fn leave(&self, by: Option<&Record>) {
        own().catching = self.previous as usize;
        let object = self.record.information[1];
        let mut at = self.previous;
        let mut used = by.is_some_and(|by| by.information[1] == object);
        while let Some(outer) = at.as_ref() {
            used |= outer.record.information[1] == object;
            at = outer.previous;
        }
        if !used {
            destroy(&self.record);
        }
    }
}

/// Zeiger auf die Ausnahme, die der Thread gerade behandelt
#[bridge::export]
pub extern "C" fn __current_exception() -> *mut usize {
    &mut own().catching // zeigt auf ihren `Record`, siehe `Running`
}
/// Die Register dazu heben wir nicht auf.
#[bridge::export]
pub extern "C" fn __current_exception_context() -> *mut usize {
    static NOTHING: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
    NOTHING.store(0, core::sync::atomic::Ordering::Relaxed);
    NOTHING.as_ptr()
}

static TERMINATE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
//= ?terminate@@YAXXZ
pub unsafe extern "C" fn terminate() -> ! {
    let handler = TERMINATE.load(core::sync::atomic::Ordering::Acquire);
    if handler != 0 {
        core::mem::transmute::<usize, extern "C" fn()>(handler)();
    }
    start::abort()
}
//= ?set_terminate@@YAP6AXXZP6AXXZ@Z
pub extern "C" fn set_terminate(handler: usize) -> usize {
    TERMINATE.swap(handler, core::sync::atomic::Ordering::AcqRel)
}
#[export_name = "set_terminate"]
pub extern "C" fn set_terminate_plain(handler: usize) -> usize {
    set_terminate(handler)
}
//= ?_set_se_translator@@YAP6AXIPEAU_EXCEPTION_POINTERS@@@ZP6AXI0@Z@Z
pub extern "C" fn set_translator(translator: usize) -> usize {
    core::mem::replace(&mut own().translator, translator)
}
#[export_name = "_set_se_translator"]
pub extern "C" fn set_translator_plain(translator: usize) -> usize {
    set_translator(translator)
}
/// Lässt das Programm aus einem Fehler im Code eine C++-Ausnahme machen. Sie gilt nur für die Funktion, die `ask` nennt: Passt dort kein
/// `catch`, verfällt sie, und die nächste Funktion wird mit dem Fehler selbst gefragt. Dann kehrt das hier zurück, ebenso, wenn das
/// Programm nichts wirft. Es gilt nur für Funktionen mit `try`, die mit /EHa übersetzt sind.
pub unsafe fn translate(record: &Record, context: u64, ask: &cpp::Ask) {
    const BREAKPOINT: u32 = 0x8000_0003;
    let translator = own().translator;
    if translator == 0 || matches!(record.code, THROWN | BREAKPOINT) {
        return;
    }
    let pointers = [record as *const Record as nt::Word, context as nt::Word];
    // Mit 32 Bit wirft `throw;` die Ausnahme des Programms noch einmal, nicht den Fehler.
    if cfg!(target_pointer_width = "64") {
        own().foreign = *record;
    }
    cpp::call_translator(translator, record.code, pointers.as_ptr(), ask);
    own().foreign = Record::NONE;
}
//= ?uncaught_exception@@YA_NXZ
pub extern "C" fn uncaught_exception() -> bool {
    own().uncaught > 0
}
/// Aufruf einer Methode, die es nur in abgeleiteten Klassen gibt
#[bridge::export]
pub unsafe extern "C" fn _purecall() -> ! {
    let handler = ucrt::_get_purecall_handler();
    if handler != 0 {
        core::mem::transmute::<usize, unsafe extern "C" fn()>(handler)();
    }
    file::error_output(b"pure virtual function call\n");
    start::abort()
}
/// `type_info`: vftable, Platz für den lesbaren Namen, Name
//= ??1type_info@@UEAA@XZ
#[bridge::callback]
pub extern "thiscall" fn type_info_destructor(_this: u64) {}
//= ??8type_info@@QEBAHAEBV0@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn type_info_equal(this: u64, other: u64) -> i32 {
    (base::text::slice((this + NAME + 1) as *const u8) == base::text::slice((other + NAME + 1) as *const u8)).into()
}
//= ??9type_info@@QEBAHAEBV0@@Z
#[bridge::callback]
pub unsafe extern "thiscall" fn type_info_unequal(this: u64, other: u64) -> i32 {
    1 - wide_type_info_equal(this, other)
}


