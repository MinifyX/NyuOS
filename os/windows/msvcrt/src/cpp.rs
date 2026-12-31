// SPDX-License-Identifier: GPL-2.0-or-later
//! C++-Ausnahmen, wie sie der Compiler von Microsoft für x64 übersetzt.
//!
//! Der Compiler legt zu jeder Funktion eine Tabelle an: Jeder Stelle im Code gehört ein
//! Zustand, zu jedem Zustand gibt es einen Aufräumer und den Zustand danach. Ein `try`
//! umfasst einen Bereich von Zuständen, seine `catch`-Blöcke einen zweiten dahinter.
//! `catch`-Blöcke sind eigene kleine Funktionen („Funclets“), die mit dem Rahmen der
//! ursprünglichen Funktion arbeiten.
//!
//! Zurückgesprungen wird erst nach dem `catch`. Solange er läuft, liegt der Stapel des
//! Werfers noch darunter, denn dort steht das geworfene Objekt.
pub use crate::objects::*;
use crate::*;
use core::{arch::global_asm, ptr::null_mut};

/// Der Unwinder ruft vor dem Zurückspringen noch eine Funktion auf, siehe `ntdll`.
pub const CONSOLIDATE: u32 = 0x8000_0029;
pub const LONG_JUMP: u32 = 0x8000_0026;
pub const TARGET_UNWIND: u32 = 0x20;

/// Anfang von DISPATCHER_CONTEXT
#[repr(C)]
pub struct Dispatcher {
    pub pc: u64,
    pub base: u64,
    pub function: *const u32,
    frame: u64,
    pub target: u64,
    context: u64,
    handler: u64,
    pub data: *const u32,
}
#[bridge::import]
#[link(name = "ntdll", kind = "raw-dylib")]
extern "system" {
    pub fn RtlUnwindEx(frame: u64, target: u64, record: *mut Record, value: u64, context: *mut u128, history: u64);
}

/// Ein laufender `catch`-Block
#[repr(C)]
struct Catching {
    running: Running,
    /// Rahmen, zu dessen `try` der Block gehört, und der Zustand außerhalb davon
    of: Left,
}
/// Ein `catch`-Block, den eine Ausnahme gerade verlassen hat. Sein Rahmen räumt als Nächstes auf.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Left {
    pub frame: u64,
    pub state: i32,
}
impl Default for Left {
    fn default() -> Left {
        NOTHING_LEFT
    }
}
pub const NOTHING_LEFT: Left = Left { frame: 0, state: -1 };
/// Zustand außerhalb des `try`, wenn zu diesem Rahmen gerade ein `catch` läuft
pub unsafe fn running_in(frame: u64) -> Option<i32> {
    let mut at = own().catching as *const Catching;
    while let Some(catching) = at.as_ref() {
        if catching.of.frame == frame {
            return Some(catching.of.state);
        }
        at = catching.running.previous.cast();
    }
    None
}

/// Merkmale einer Funktion: `catch (...)` fängt nur C++-Ausnahmen, `noexcept`
const ONLY_CPP: u32 = 1;
const NOTHING_ESCAPES: u32 = 4;
/// Tabelle einer Funktion, alle Verweise relativ zum Modul
struct Table {
    base: u64,
    flags: u32,
    states: u32,
    unwinds: u64,
    tries: &'static [[i32; 5]],
    places: &'static [[i32; 2]],
    help: i64,
}
impl Table {
    unsafe fn new(base: u64, offset: u32) -> Option<Table> {
        let at = base + u64::from(offset);
        let words: [u32; 10] = core::array::from_fn(|i| if i < 8 { load(at + 4 * i as u64) } else { 0 });
        let magic = words[0] & 0x1fff_ffff;
        if !(MAGIC as u32..=MAGIC as u32 + 2).contains(&magic) {
            return None;
        }
        let list = |count: u32, offset: u32| (if count == 0 { 4 } else { base + u64::from(offset) }, count as usize);
        let (tries, places) = (list(words[3], words[4]), list(words[5], words[6]));
        Some(Table {
            base,
            flags: if magic == MAGIC as u32 + 2 { load(at + 36) } else { 0 },
            states: words[1],
            unwinds: base + u64::from(words[2]),
            tries: core::slice::from_raw_parts(tries.0 as *const _, tries.1),
            places: core::slice::from_raw_parts(places.0 as *const _, places.1),
            help: i64::from(words[7] as i32),
        })
    }
    /// Zustand an einer Stelle im Code
    fn state_at(&self, pc: u64) -> i32 {
        let at = (pc - self.base) as u32;
        self.places[..self.places.partition_point(|place| place[0] as u32 <= at)].last().map_or(-1, |place| place[1])
    }
    /// Folgezustand und Aufräumer
    unsafe fn unwind(&self, state: i32) -> (i32, u32) {
        if state < 0 || state as u32 >= self.states {
            return (-1, 0);
        }
        let [next, action]: [i32; 2] = load(self.unwinds + 8 * state as u64);
        (if next < state { next } else { -1 }, action as u32)
    }
    unsafe fn catches(&self, block: &[i32; 5]) -> &'static [[i32; 5]] {
        core::slice::from_raw_parts((self.base + block[4] as u32 as u64) as *const _, block[3] as usize)
    }
    /// Zustand außerhalb eines `try`
    unsafe fn outside(&self, block: &[i32; 5]) -> i32 {
        self.unwind(block[0]).0
    }
    /// Das innerste `try`, in dessen `catch`-Blöcken `state` liegt
    fn catching(&self, state: i32) -> Option<&'static [i32; 5]> {
        self.tries.iter().filter(|block| (block[1] + 1..=block[2]).contains(&state)).min_by_key(|block| block[2] - block[1])
    }
}

/// Alles über den Rahmen, für den der Behandler gerade gerufen wird
struct Place {
    table: Table,
    /// Rahmen der ursprünglichen Funktion
    root: u64,
    /// Das `try`, zu dessen `catch` dieser Rahmen gehört. `None` bei der Funktion selbst.
    block: Option<&'static [i32; 5]>,
    state: i32,
}
impl Place {
    unsafe fn new(frame: u64, found: &Dispatcher) -> Option<Place> {
        let table = Table::new(found.base, found.data.read())?;
        let start = found.function.read() as i32;
        let (mut root, mut block) = (frame, None);
        for candidate in table.tries {
            if let Some(catch) = table.catches(candidate).iter().find(|catch| catch[3] == start) {
                root = load(frame + catch[4] as u32 as u64);
                block = Some(candidate);
            }
        }
        // Läuft gerade ein `catch`, das zu diesem Rahmen gehört, steht in der Hilfsvariable der
        // Zustand außerhalb davon. Sonst zählt die Stelle im Code.
        let mut state = load::<i64>(root.wrapping_add_signed(table.help)) as i32;
        let level = |state: i32| table.catching(state).map(|block| block as *const _);
        let own = block.map(|block: &[i32; 5]| block as *const _);
        if state != -2 {
            while level(state) != own {
                match table.catching(state) {
                    Some(inner) => state = table.outside(inner),
                    None => {
                        state = -2;
                        break;
                    }
                }
            }
        }
        if state == -2 {
            state = table.state_at(found.pc);
        }
        Some(Place { table, root, block, state })
    }
    fn help(&self) -> *mut i64 {
        self.root.wrapping_add_signed(self.table.help) as *mut i64
    }
    /// Was in der Hilfsvariable steht, wenn in diesem Rahmen kein weiteres `catch` läuft
    unsafe fn normal(&self) -> i64 {
        self.block.map_or(-2, |block| self.table.outside(block).into())
    }
    /// Räumt auf bis zum Zustand `target`.
    unsafe fn clean(&self, target: i32) {
        // Ein `catch` räumt nur auf, was darin entstanden ist.
        let end = self.block.map_or(-1, |block| self.table.outside(block)).max(target);
        let mut state = self.state;
        while state > end {
            let (next, action) = self.table.unwind(state);
            if action != 0 {
                let code = self.table.base + u64::from(action);
                own().uncaught += 1;
                core::mem::transmute::<nt::Word, extern "system" fn(nt::Word, nt::Word)>(code)(code, self.root);
                own().uncaught -= 1;
            }
            state = next;
        }
    }
}

/// Mit /EHs oder /EHsc gilt der Behandler nur für C++ und `longjmp`, auch beim Aufräumen.
pub fn only_cpp(limited: bool, record: &Record) -> bool {
    limited && !matches!(record.code, THROWN | CONSOLIDATE | LONG_JUMP)
}
/// Behandler aller Funktionen mit `try` oder mit Objekten, die aufzuräumen sind.
#[bridge::export]
pub unsafe extern "system" fn __CxxFrameHandler(record: *mut Record, frame: u64, context: u64,
    found: *mut Dispatcher) -> i32 {
    let (record, found) = (&mut *record, &*found);
    let Some(place) = Place::new(frame, found) else { return 1 };
    let table = &place.table;
    if only_cpp(table.flags & ONLY_CPP != 0, record) {
        return 1;
    }
    if record.flags & ANY_UNWIND != 0 {
        place.clean(match record.flags & TARGET_UNWIND != 0 {
            false => -1,
            true if record.code == CONSOLIDATE => record.information[3] as i64 as i32,
            true => table.state_at(found.target),
        });
        return 1;
    }
    if !table.tries.is_empty() {
        translate(record, context, &Ask { handler: __CxxFrameHandler, frame, found });
    }
    // Der innerste passende Bereich steht in der Tabelle zuerst. Ein `catch` sieht nur, was in
    // ihm liegt, um den Rest kümmert sich danach der Rahmen der Funktion.
    let floor = place.block.map_or(-1, |block| block[1]);
    for block in table.tries.iter().filter(|b| b[0] > floor && (b[0]..=b[1]).contains(&place.state)) {
        for catch in table.catches(block) {
            let Some(kind) = matches(table.base, table.flags & ONLY_CPP != 0, catch, record) else { continue };
            give_object(catch, kind, place.root, record.information[1]);
            start_catch(Start { frame, root: place.root, pc: found.pc, code: table.base + catch[3] as u32 as u64,
                state: block[0], outside: table.outside(block), after: [0; 2], help: place.help(), normal: place.normal() }, record);
        }
    }
    if table.flags & NOTHING_ESCAPES != 0 && place.block.is_none() && record.code == THROWN {
        terminate();
    }
    1
}

type Handler = unsafe extern "system" fn(*mut Record, u64, u64, *mut Dispatcher) -> i32;
/// Wen `translate` fragt, was mit der Ausnahme des Programms geschieht
#[repr(C)]
pub struct Ask {
    pub handler: Handler,
    pub frame: u64,
    pub found: *const Dispatcher,
}
global_asm!(
    // rcx = Funktion des Programms, edx = Fehler, r8 = Zeiger auf Ausnahme und Register, r9 = `Ask`
    ".globl call_translator, translator_done",
    ".seh_proc call_translator",
    "call_translator:",
    "sub rsp, 0x38",
    ".seh_stackalloc 0x38",
    ".seh_endprologue",
    "mov [rsp + 0x20], r9",
    "mov rax, rcx",
    "mov ecx, edx",
    "mov rdx, r8",
    "call rax",
    "translator_done:",
    "nop",
    "add rsp, 0x38",
    "ret",
    ".seh_handler {asked}, @except",
    ".seh_endproc",
    asked = sym translator_threw,
);
extern "system" {
    pub fn call_translator(translator: usize, code: u32, pointers: *const nt::Word, ask: *const Ask);
    fn translator_done();
}
/// Das Programm hat eine Ausnahme geworfen. Passt sie zu einem `catch` der gefragten Funktion, geht es dort weiter, sonst hinter dem Aufruf.
#[bridge::callback]
unsafe extern "system" fn translator_threw(record: *mut Record, frame: u64, context: u64, _found: u64) -> i32 {
    if (*record).flags & ANY_UNWIND == 0 && (*record).code == THROWN {
        let ask = &*load::<*const Ask>(frame + 0x20);
        (ask.handler)(record, ask.frame, context, ask.found.cast_mut());
        let mut context = [0u128; nt::context::SIZE.div_ceil(16)];
        RtlUnwindEx(frame, translator_done as *const () as u64, record, 0, context.as_mut_ptr(), 0);
    }
    1
}

/// Was `run_catch` wissen muss
pub struct Start {
    /// Rahmen mit dem `try` und Rahmen der ursprünglichen Funktion
    pub frame: u64,
    pub root: u64,
    pub pc: u64,
    pub code: u64,
    /// Bis zu diesem Zustand wird vorher aufgeräumt
    pub state: i32,
    pub outside: i32,
    /// Wo es danach weitergeht. Beide 0: das sagt der Block selbst, beide gesetzt: er sagt, welche.
    pub after: [u64; 2],
    /// Hilfsvariable, falls es sie gibt, und ihr Wert danach
    pub help: *mut i64,
    pub normal: i64,
}
/// Räumt alles bis zum `try` auf und führt dann den `catch`-Block aus. Kehrt nicht zurück.
pub unsafe fn start_catch(start: Start, record: &Record) {
    let of = Left { frame: start.frame, state: start.outside };
    let mut catching = Catching { running: Running::new(*record), of };
    let mut order = Record { code: CONSOLIDATE, flags: NONCONTINUABLE, next: null_mut(), address: 0, count: 15, information: [0; 15] };
    order.information[..10].copy_from_slice(&[run_catch as *const () as u64, start.root, start.code, i64::from(start.state) as u64,
        &raw mut catching as u64, start.help as u64, i64::from(start.outside) as u64, start.normal as u64, start.after[0], start.after[1]]);
    let mut context = [0u128; nt::context::SIZE.div_ceil(16)];
    RtlUnwindEx(start.frame, start.pc, &mut order, 0, context.as_mut_ptr(), 0);
}

global_asm!(
    // rcx = `catch`-Block, rdx = Rahmen, r8 = `Catching`. Liefert, wo es danach weitergeht.
    ".seh_proc call_catch",
    "call_catch:",
    "sub rsp, 0x38",
    ".seh_stackalloc 0x38",
    ".seh_endprologue",
    "mov [rsp + 0x20], r8",
    "call rcx",
    "nop",
    "add rsp, 0x38",
    "ret",
    ".seh_handler {left}, @unwind",
    ".seh_endproc",
    left = sym catch_left,
);
extern "system" {
    fn call_catch(catch: u64, root: u64, catching: *mut Catching) -> u64;
}

/// Ruft der Unwinder auf, wenn alles bis zum `try` aufgeräumt ist.
#[bridge::callback]
unsafe extern "system" fn run_catch(order: *const Record) -> u64 {
    let [_, root, catch, _, catching, help, outside, normal, first, second, ..] = (*order).information;
    let (catching, help) = (catching as *mut Catching, help as *mut u64);
    (*catching).running.enter();
    if !help.is_null() {
        help.write(outside);
    }
    let next = call_catch(catch, root, catching);
    if !help.is_null() {
        help.write(normal);
    }
    (*catching).running.leave(None);
    match (first, second) {
        (0, _) => next,
        (_, 0) => first,
        _ => if next == 0 { first } else { second },
    }
}
/// Ein `catch` wird durch eine neue Ausnahme verlassen. Wirft es dasselbe Objekt weiter, lebt
/// das natürlich noch.
#[bridge::callback]
unsafe extern "system" fn catch_left(record: *mut Record, frame: u64, _context: u64, _found: u64) -> i32 {
    if (*record).flags & ANY_UNWIND != 0 {
        let catching = load::<*mut Catching>(frame + 0x20);
        own().left = (*catching).of;
        let new = match (*record).code {
            CONSOLIDATE => &(*((*record).information[4] as *const Catching)).running.record,
            _ => &*record,
        };
        (*catching).running.leave(Some(new));
    }
    1
}
