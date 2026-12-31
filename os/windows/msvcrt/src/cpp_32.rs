// SPDX-License-Identifier: GPL-2.0-or-later
//! C++-Ausnahmen, wie sie der Compiler von Microsoft für x86 übersetzt.
//!
//! Die Tabelle je Funktion ist dieselbe wie mit 64 Bit, nur mit ganzen Adressen. Den Zustand, in dem eine Funktion gerade steckt,
//! schreibt sie hier selbst auf: in ihren Eintrag in der Liste aus dem TEB, gleich dahinter liegt ihr Rahmen (`ebp`). Auch ein
//! `catch`-Block arbeitet mit diesem Rahmen.
//!
//! Während ein `catch` läuft, steht darunter in der Liste ein Wächter. Er sucht zuerst in den `try`-Blöcken, die im `catch` liegen,
//! und merkt, wenn eine neue Ausnahme ihn verlässt.
pub use crate::objects::*;
use crate::*;
use core::arch::global_asm;

/// Eintrag einer Funktion, davor steht ihr Stapelzeiger im gewöhnlichen Ablauf.
#[repr(C)]
struct Node {
    next: u32,
    handler: u32,
    state: i32,
}
/// Vom Eintrag bis zum Rahmen
const FRAME: u32 = 12;

/// Nur bei neueren Tabellen: `catch (...)` fängt nur C++-Ausnahmen, `noexcept`
const ONLY_CPP: u32 = 1;
const NOTHING_ESCAPES: u32 = 4;
#[repr(C)]
struct Table {
    magic: u32,
    states: u32,
    unwinds: *const [i32; 2],
    count: u32,
    tries: *const Try,
    _places: [u32; 2],
    _expected: u32,
    flags: u32,
}
#[repr(C)]
struct Try {
    low: i32,
    high: i32,
    /// Bis hierher reichen die Zustände in den `catch`-Blöcken, los geht es hinter `high`.
    catch_high: i32,
    count: u32,
    /// Merkmale, Typ, Platz für das Objekt, Code
    catches: *const [i32; 4],
}
impl Table {
    fn flags(&self) -> u32 {
        if self.magic & 0x1fff_ffff >= MAGIC as u32 + 2 { self.flags } else { 0 }
    }
    unsafe fn tries(&self) -> &[Try] {
        if self.count == 0 { &[] } else { core::slice::from_raw_parts(self.tries, self.count as usize) }
    }
    /// Räumt im Rahmen dieser Funktion auf bis zum Zustand `target`.
    unsafe fn clean(&self, node: *mut Node, target: i32) {
        loop {
            let state = (*node).state;
            if state <= target || state < 0 || state as u32 >= self.states {
                return;
            }
            let [next, action] = self.unwinds.add(state as usize).read();
            // Erst merken: Geht beim Aufräumen etwas schief, kommt dasselbe nicht noch einmal dran.
            (*node).state = if next < state { next } else { -1 };
            if action != 0 {
                own().uncaught += 1;
                nyu_with_frame(action as u32, node as u32 + FRAME);
                own().uncaught -= 1;
            }
        }
    }
}

/// Ein laufender `catch`-Block, zugleich der Wächter in der Liste
#[repr(C)]
struct Catching {
    next: u32,
    handler: u32,
    running: Running,
    node: *mut Node,
    table: *const Table,
    /// `try`-Blöcke im `catch` fangen dahinter an.
    floor: i32,
    /// Was vor dem Eintrag der Funktion stand
    stack: u32,
}

global_asm!(
    ".globl ___CxxFrameHandler, _nyu_translate, _nyu_translated, _nyu_with_frame, _nyu_catch, _nyu_continue",
    // Behandler aller Funktionen mit `try` oder mit Objekten, die aufzuräumen sind. Die Tabelle steht in eax.
    "___CxxFrameHandler:",
    "push ebp",
    "mov ebp, esp",
    "cld",
    "push dword ptr [ebp + 16]",
    "push eax",
    "push dword ptr [ebp + 12]",
    "push dword ptr [ebp + 8]",
    "call {handle}",
    "mov esp, ebp",
    "pop ebp",
    "ret",
    // nyu_with_frame(Code, Rahmen): ruft ein Stück einer Funktion auf, das ihren Rahmen erwartet, und liefert dessen Antwort.
    "_nyu_with_frame:",
    "push ebp",
    "push ebx",
    "push esi",
    "push edi",
    "mov eax, [esp + 20]",
    "mov ebp, [esp + 24]",
    "call eax",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
    // nyu_catch(Code, Rahmen, Wächter): dasselbe, solange steht der Wächter in der Liste. Liefert, wo es danach weitergeht.
    "_nyu_catch:",
    "push ebp",
    "push ebx",
    "push esi",
    "push edi",
    "mov eax, [esp + 20]",
    "mov ebp, [esp + 24]",
    "mov edx, [esp + 28]",
    "mov ecx, fs:[0]",
    "mov [edx], ecx",
    "mov fs:[0], edx",
    "push edx",
    "call eax",
    "pop edx",
    "mov ecx, [edx]",
    "mov fs:[0], ecx",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
    // nyu_continue(Code, Eintrag): Weiter in der Funktion, mit ihrem Stapel
    "_nyu_continue:",
    "mov eax, [esp + 4]",
    "mov ecx, [esp + 8]",
    "mov esp, [ecx - 4]",
    "lea ebp, [ecx + 12]",
    "jmp eax",
    // nyu_translate(Funktion des Programms, Fehler, Zeiger, `Ask`): Solange sie läuft, steht ein eigener Eintrag in der Liste.
    "_nyu_translate:",
    "push ebp",
    "push ebx",
    "push esi",
    "push edi",
    "mov eax, [esp + 20]",
    "mov ecx, [esp + 24]",
    "mov edx, [esp + 28]",
    "push dword ptr [esp + 32]",
    "mov ebx, offset _nyu_threw",
    "push ebx",
    "push dword ptr fs:[0]",
    "mov fs:[0], esp",
    "push edx",
    "push ecx",
    "call eax",
    "add esp, 8",
    "2:",
    "pop dword ptr fs:[0]",
    "add esp, 8",
    "pop edi",
    "pop esi",
    "pop ebx",
    "pop ebp",
    "ret",
    // nyu_translated(Eintrag): Weiter hinter dem Aufruf, was geworfen wurde, ist verfallen.
    "_nyu_translated:",
    "mov esp, [esp + 4]",
    "jmp 2b",
    "_nyu_threw:",
    "jmp {threw}",
    ".def _nyu_threw; .scl 3; .type 32; .endef",
    ".safeseh _nyu_threw",
    // Die Adresse des Wächters darf in der Liste stehen.
    "_nyu_guard:",
    "jmp {guard}",
    ".def _nyu_guard; .scl 3; .type 32; .endef",
    ".safeseh _nyu_guard",
    // Mit dieser Tabelle merkt sich der Linker, welche Behandler es hier gibt. Ohne sie gälte keiner davon.
    ".section .rdata,\"dr\"",
    ".balign 4",
    ".globl __load_config_used",
    "__load_config_used:",
    ".long 0x48",
    ".fill 15, 4, 0",
    ".long ___safe_se_handler_table, ___safe_se_handler_count",
    ".text",
    // __CxxLongjmpUnwind(Sprungziel): `longjmp` verlässt eine Funktion mit C++-Objekten.
    ".globl ___CxxLongjmpUnwind",
    "___CxxLongjmpUnwind:",
    "push dword ptr [esp + 4]",
    "call {jumped}",
    "add esp, 4",
    "ret 4",
    handle = sym handle,
    guard = sym guard,
    threw = sym threw,
    jumped = sym jumped,
);
// EXPORT: __CxxFrameHandler __CxxFrameHandler2=__CxxFrameHandler __CxxFrameHandler3=__CxxFrameHandler __CxxLongjmpUnwind
extern "C" {
    fn nyu_with_frame(code: u32, frame: u32) -> i32;
    fn nyu_catch(code: u32, frame: u32, catching: *mut Catching) -> u32;
    fn nyu_continue(code: u32, node: *mut Node) -> !;
    fn nyu_guard();
    #[link_name = "nyu_translate"]
    pub fn call_translator(translator: usize, code: u32, pointers: *const nt::Word, ask: *const Ask);
    fn nyu_translated(entry: *mut [u32; 3]) -> !;
}

/// So räumt `longjmp` auf.
const LEAVES: u32 = 0xc000_0027;
unsafe extern "C" fn handle(record: *mut Record, node: *mut Node, table: *const Table, context: u32) -> i32 {
    let (record, table) = (&*record, &*table);
    if !(MAGIC as u32..=MAGIC as u32 + 2).contains(&(table.magic & 0x1fff_ffff)) {
        return 1;
    }
    // Mit /EHs oder /EHsc gilt alles hier nur für C++ und `longjmp`, auch das Aufräumen.
    if table.flags() & ONLY_CPP != 0 && !matches!(record.code, THROWN | LEAVES) {
        return 1;
    }
    if record.flags & ANY_UNWIND != 0 {
        table.clean(node, -1);
        return 1;
    }
    if !table.tries().is_empty() {
        translate(record, context.into(), &Ask { entry: node as u32, node, table, floor: -1 });
    }
    search(record, node as u32, node, table, -1);
    if table.flags() & NOTHING_ESCAPES != 0 && record.code == THROWN {
        terminate();
    }
    1
}
unsafe extern "C" fn guard(record: *mut Record, catching: *mut Catching, context: u32) -> i32 {
    let (record, now) = (&*record, &mut *catching);
    if record.flags & ANY_UNWIND != 0 {
        (now.node as *mut u32).sub(1).write(now.stack);
        now.running.leave(Some(record));
    } else {
        translate(record, context.into(), &Ask { entry: catching as u32, node: now.node, table: now.table, floor: now.floor });
        search(record, catching as u32, now.node, &*now.table, now.floor);
    }
    1
}

/// Wo `translate` sucht, wenn das Programm eine Ausnahme wirft, wie bei `search`
#[repr(C)]
pub struct Ask {
    entry: u32,
    node: *mut Node,
    table: *const Table,
    floor: i32,
}
/// Passt sie zu einem `catch` der gefragten Funktion, geht es dort weiter, sonst hinter dem Aufruf.
unsafe extern "C" fn threw(record: *mut Record, entry: *mut [u32; 3]) -> i32 {
    if (*record).flags & ANY_UNWIND == 0 && (*record).code == THROWN {
        let ask = &*((*entry)[2] as *const Ask);
        search(&*record, ask.entry, ask.node, &*ask.table, ask.floor);
        old::RtlUnwind(entry as u64, 0, record as u64, 0);
        nyu_translated(entry);
    }
    1
}
/// Sucht einen passenden `catch`-Block in den `try`-Blöcken, deren Zustände hinter `floor` anfangen. Findet sich einer, kehrt das hier
/// nicht zurück. `entry` ist der Eintrag, bis zu dem dann alle anderen aufräumen.
unsafe fn search(record: &Record, entry: u32, node: *mut Node, table: &Table, floor: i32) {
    let state = (*node).state;
    let frame = node as u32 + FRAME;
    // Der innerste passende Bereich steht in der Tabelle zuerst.
    for block in table.tries().iter().filter(|block| block.low > floor && (block.low..=block.high).contains(&state)) {
        for i in 0..block.count as usize {
            let [properties, kind, place, code] = block.catches.add(i).read();
            let catch = [properties, kind, place, 0, 0];
            let Some(kind) = matches(0, table.flags() & ONLY_CPP != 0, &catch, record) else { continue };
            give_object(&catch, kind, frame.into(), word(record.information[1]));
            run(record, entry, node, table, block, code as u32);
        }
    }
}
/// Räumt alles bis zum `try` auf, führt den `catch`-Block aus und macht dahinter weiter.
unsafe fn run(record: &Record, entry: u32, node: *mut Node, table: &Table, block: &Try, code: u32) -> ! {
    // Die Wächter dazwischen sehen daran, welche Ausnahme sie ablöst.
    let mut order = *record;
    old::RtlUnwind(entry.into(), 0, &raw mut order as u64, 0);
    table.clean(node, block.low);
    (*node).state = block.high + 1;
    let stack = (node as *mut u32).sub(1);
    let mut catching = Catching { next: 0, handler: nyu_guard as *const () as u32, running: Running::new(*record), node, table,
        floor: block.high, stack: stack.read() };
    catching.running.enter();
    let next = nyu_catch(code, node as u32 + FRAME, &mut catching);
    stack.write(catching.stack);
    catching.running.leave(None);
    nyu_continue(next, node)
}

/// `_JUMP_BUFFER`: Register, Eintrag, Zustand, Kennzeichen, Aufräumer und dessen Werte
unsafe extern "C" fn jumped(buffer: *const [u32; 16]) {
    let [.., node, state, _, _, table, _, _, _, _, _] = *buffer;
    (*(table as *const Table)).clean(node as *mut Node, state as i32);
}
